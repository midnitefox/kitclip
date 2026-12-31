//! FFmpeg decodes direct HTTP previews and explicitly selected local files. No embedded browser or media server.
//! Bounded read-ahead isolates both pipes from renderer and device delays.
use crate::{
    model::{Event, Notify},
    process,
};
use std::{
    io::Read,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::Media::Audio::*;

#[derive(Clone)]
pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
    pub at: Option<f64>,
}
impl Frame {
    // Strip frames arrive at poster resolution. Retain only the first
    // one at full size so a dozen scene samples cost less than 2 MiB.
    fn thumbnail(&self) -> Self {
        let (w, h) = (self.w / 4, self.h / 4);
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let offset = (((y * 4 + 2) * self.w + (x * 4 + 2)) * 4) as usize;
                pixels.extend_from_slice(&self.pixels[offset..offset + 4]);
            }
        }
        Self {
            w,
            h,
            pixels,
            at: None,
        }
    }
    /// Keep the fixed-size pipe, but exclude the transparent padding added by
    /// the decoder. Real black borders in a recording are opaque and remain.
    pub fn picture_rect(&self) -> (i32, i32, i32, i32) {
        let opaque = |x: i32, y: i32| self.pixels[((y * self.w + x) * 4 + 3) as usize] != 0;
        let (cx, cy) = (self.w / 2, self.h / 2);
        let x = (0..cx).find(|&x| opaque(x, cy)).unwrap_or(0);
        let y = (0..cy).find(|&y| opaque(cx, y)).unwrap_or(0);
        let right = (cx..self.w)
            .rev()
            .find(|&x| opaque(x, cy))
            .unwrap_or(self.w - 1);
        let bottom = (cy..self.h)
            .rev()
            .find(|&y| opaque(cx, y))
            .unwrap_or(self.h - 1);
        (x, y, right + 1 - x, bottom + 1 - y)
    }
}
#[derive(Clone)]
pub enum Input {
    Url(String),
    File(std::path::PathBuf),
    Cached(Arc<crate::media::preview_source::Asset>),
}
pub struct Request {
    pub input: Input,
    pub play: bool,
    pub fps: f64,
    pub audio: bool,
    pub audio_only: bool,
    pub start: f64,
    pub end: f64,
    pub id: u64,
}

// Pacing belongs at presentation, not at the demuxer. Interleaved network
// packets can contain half a second of audio before the next batch of video.
#[derive(Default)]
struct PlaybackClock(std::sync::Mutex<Option<(Instant, f64)>>);
impl PlaybackClock {
    fn update(&self, device: HWAVEOUT) {
        use windows_sys::Win32::Media::{MMTIME, TIME_BYTES, TIME_MS, TIME_SAMPLES};
        let mut t = MMTIME {
            wType: TIME_SAMPLES,
            ..Default::default()
        };
        // Called only on the device's owning thread while its handle is live.
        let seconds = unsafe {
            if waveOutGetPosition(device, &mut t, size_of::<MMTIME>() as u32) != 0 {
                return;
            }
            match t.wType {
                TIME_SAMPLES => t.u.sample as f64 / 48000.,
                TIME_BYTES => t.u.cb as f64 / 192000.,
                TIME_MS => t.u.ms as f64 / 1000.,
                _ => return,
            }
        };
        let mut anchor = self.0.lock().unwrap();
        // Ignore small jitter from the device's reporting granularity.
        if anchor.is_none_or(|(at, pos)| (seconds - pos - at.elapsed().as_secs_f64()).abs() > 0.025)
        {
            *anchor = Some((Instant::now(), seconds));
        }
    }
    fn wait(&self, at: f64, step: f64, base: &mut Instant, stop: &AtomicBool) -> bool {
        loop {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            let audio = *self.0.lock().unwrap();
            let elapsed = audio.map_or_else(
                || base.elapsed().as_secs_f64(),
                |(t, n)| n + t.elapsed().as_secs_f64(),
            );
            let delay = at - elapsed;
            if delay <= 0.001 {
                // Rebase a silent stream after buffering instead of rushing to
                // catch up. With sound, drop stale frames against device time.
                if audio.is_none() && delay < -step {
                    *base = Instant::now() - Duration::from_secs_f64(at);
                }
                return audio.is_none() || delay > -step;
            }
            thread::sleep(Duration::from_secs_f64(delay.min(0.012)));
        }
    }
}

const HEADER: u32 = size_of::<WAVEHDR>() as u32;
struct Wave(HWAVEOUT);
impl Wave {
    fn open() -> Option<Self> {
        let mut h = null_mut();
        let format = WAVEFORMATEX {
            wFormatTag: 1,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 192000,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        if unsafe { waveOutOpen(&mut h, WAVE_MAPPER, &format, 0, 0, 0) } == 0 {
            Some(Self(h))
        } else {
            None
        }
    }
    fn play(&self, mut reader: impl Read, stop: &AtomicBool, clock: &PlaybackClock) -> bool {
        // Headers and their PCM buffers remain pinned until the device returns them.
        const SLOTS: usize = 18;
        let mut buffers = vec![[0u8; 7680]; SLOTS];
        let mut heads = [WAVEHDR::default(); SLOTS];
        let mut n = 0;
        unsafe {
            while !stop.load(Ordering::Relaxed) {
                let index = n % SLOTS;
                let header = &raw mut heads[index];
                if n >= SLOTS {
                    while waveOutUnprepareHeader(self.0, header, HEADER) == WAVERR_STILLPLAYING {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
                let buf = &mut buffers[index];
                let mut size = 0;
                while size < buf.len() {
                    match reader.read(&mut buf[size..]) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => size += count,
                    }
                }
                size -= size % 4;
                if size == 0 {
                    break;
                }
                #[cfg(test)]
                if std::env::var_os("KITCLIP_PREVIEW_PROBE").is_some() {
                    buf.fill(0);
                }
                header.write(WAVEHDR {
                    lpData: buf.as_mut_ptr(),
                    dwBufferLength: size as u32,
                    ..Default::default()
                });
                if waveOutPrepareHeader(self.0, header, HEADER) != 0
                    || waveOutWrite(self.0, header, HEADER) != 0
                {
                    break;
                }
                if n == 0 || n >= SLOTS {
                    clock.update(self.0);
                }
                n += 1;
            }
            if stop.load(Ordering::Relaxed) {
                waveOutReset(self.0);
            }
            for h in &mut heads {
                while waveOutUnprepareHeader(self.0, h, HEADER) == WAVERR_STILLPLAYING {
                    if stop.load(Ordering::Relaxed) {
                        waveOutReset(self.0);
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
        n != 0
    }
}
impl Drop for Wave {
    fn drop(&mut self) {
        unsafe {
            waveOutClose(self.0);
        }
    }
}

pub fn start(req: Request, stop: Arc<AtomicBool>, sink: Notify) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let ok = decode(&req, &stop, Decode::Preview, |f| sink.frame(req.id, f)).unwrap_or(false);
        if req.play && !stop.load(Ordering::Relaxed) {
            sink.send(Event::Stopped(req.id, ok))
        }
    })
}
#[derive(Clone, Copy, PartialEq)]
enum Decode {
    Preview,
    End,
    Tile,
    Strip,
}
fn decode(
    req: &Request,
    stop: &AtomicBool,
    mode: Decode,
    mut frame_out: impl FnMut(Frame) + Send,
) -> Option<bool> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let last = mode == Decode::End;
    let strip = mode == Decode::Strip;
    let (w, h) = if mode == Decode::Tile {
        (160, 90)
    } else {
        (640, 360)
    };
    let seek = if last {
        (req.start - 0.6).max(0.)
    } else {
        req.start
    };
    let mut cmd = process::command("ffmpeg").ok()?;
    cmd.args([
        "-nostdin",
        "-loglevel",
        "quiet",
        "-threads",
        "1",
        "-filter_threads",
        "1",
    ]);
    match &req.input {
        Input::File(_) | Input::Cached(_) => crate::media::local::input(&mut cmd),
        Input::Url(_) => {
            cmd.args([
                "-protocol_whitelist",
                "http,https,tcp,tls",
                "-rw_timeout",
                "8000000",
            ]);
        }
    }
    if strip && req.end > 24. {
        cmd.args(["-skip_frame", "nokey"]);
    }
    let fps = if req.fps.is_finite() {
        req.fps.clamp(12., 30.)
    } else {
        30.
    };
    if seek > 0. {
        cmd.args(["-ss", &seek.to_string()]);
    }
    if req.play && req.end > req.start {
        cmd.args(["-t", &(req.end - req.start).to_string()]);
    }
    cmd.arg("-i");
    match &req.input {
        Input::Url(url) => cmd.arg(url),
        Input::File(path) => cmd.arg(path),
        Input::Cached(file) => cmd.arg(&file.path),
    };
    if !req.audio_only {
        if strip {
            cmd.args(["-frames:v", &CELLS.to_string()]);
        } else if !req.play {
            cmd.args(["-frames:v", "1"]);
        }
        // End is exclusive. Decode a short window and keep the final
        // included frame, even when the marker falls between two frames.
        let trim = if req.play {
            format!("fps=fps={fps:.8}:start_time=0:round=near,")
        } else if strip {
            format!(
                "fps=fps={:.10}:start_time=0:round=near,",
                CELLS as f64 / req.end
            )
        } else if last {
            format!("settb=AVTB,trim=end={:.8},", req.start - seek)
        } else {
            String::new()
        };
        let reverse = if last { ",reverse" } else { "" };
        cmd.args([
            "-map",
            if !matches!(&req.input, Input::Url(_)) {
                "0:V:0"
            } else {
                "0:v:0"
            },
            "-an",
            "-vf",
            // Reserve zero alpha for our padding so transparent source pixels
            // can never be mistaken for borders when the picture turns.
            &format!("{trim}scale={w}:{h}:force_original_aspect_ratio=decrease:reset_sar=1,format=bgra,lutrgb=a=255,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0{reverse}"),
            "-pix_fmt",
            "bgra",
            "-threads",
            "1",
        ]);
        if req.play {
            cmd.args(["-fps_mode", "passthrough", "-flush_packets", "1"]);
        }
        cmd.args(["-f", "rawvideo", "pipe:1"]);
    }
    // stderr is reserved for PCM only. FFmpeg logging is disabled above.
    if req.audio {
        cmd.args([
            "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-f", "s16le", "pipe:2",
        ]);
    }
    let mut child = cmd.spawn().ok()?;
    let Ok(job) = process::Job::attach(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let mut output = child.stdout.take().unwrap();
    let mut audio = child.stderr.take().unwrap();
    let started = Instant::now();
    let clock = PlaybackClock::default();
    let ok = thread::scope(|scope| {
        let playback = &clock;
        let sound = scope.spawn(move || {
            if req.audio
                && let Some(device) = Wave::open()
            {
                return device.play(audio, stop, playback);
            }
            let _ = std::io::copy(&mut audio, &mut std::io::sink());
            false
        });
        let pacing = &clock;
        let video = scope.spawn(move || {
            if req.audio_only {
                return false;
            }
            // Drain the video pipe independently so it can't starve the audio
            // output while a decoded frame is waiting for its display time.
            let (tx, rx) = std::sync::mpsc::sync_channel(if req.play { 18 } else { 0 });
            thread::scope(|threads| {
                threads.spawn(move || {
                    let mut n = 0u64;
                    while !stop.load(Ordering::Relaxed) {
                        let mut pixels = vec![0u8; (w * h * 4) as usize];
                        if output.read_exact(&mut pixels).is_err() {
                            break;
                        }
                        let at = req.play.then_some(req.start + n as f64 / fps);
                        if tx.send(Frame { pixels, w, h, at }).is_err() {
                            break;
                        }
                        n += 1;
                    }
                });
                let mut base = None;
                let mut shown = false;
                for frame in rx {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Some(at) = frame.at {
                        let origin = base.get_or_insert_with(Instant::now);
                        if shown && !pacing.wait(at - req.start, 1. / fps, origin, stop) {
                            continue;
                        }
                    }
                    frame_out(frame);
                    shown = true;
                }
                shown
            })
        });
        while matches!(child.try_wait(), Ok(None)) {
            if stop.load(Ordering::Relaxed)
                || (!req.play && started.elapsed() > Duration::from_secs(12))
            {
                break;
            }
            thread::sleep(Duration::from_millis(if req.play { 40 } else { 12 }));
        }
        drop(job);
        let _ = child.wait();
        let video = video.join().unwrap_or(false);
        let audio = sound.join().unwrap_or(false);
        if req.audio_only { audio } else { video }
    });
    Some(ok)
}

pub const CELLS: usize = 12;
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Seek {
    pub at: f64,
    pub end: bool,
}

pub struct Film {
    tx: std::sync::mpsc::Sender<Seek>,
    interrupt: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}
impl Drop for Film {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.interrupt.store(true, Ordering::SeqCst);
    }
}
impl Film {
    pub fn seek(&self, seek: Seek) {
        let _ = self.tx.send(seek);
        self.interrupt.store(true, Ordering::SeqCst);
    }
    pub fn new(
        input: Input,
        d: f64,
        sink: Notify,
        mut missing: Vec<usize>,
        plan: crate::media::preview_source::Plan,
        info: Option<Arc<str>>,
    ) -> (Self, thread::JoinHandle<()>) {
        let (tx, rx) = std::sync::mpsc::channel::<Seek>();
        let film = Self {
            tx,
            interrupt: Arc::default(),
            stopped: Arc::default(),
        };
        let stop = film.interrupt.clone();
        let stopped = film.stopped.clone();
        let worker = thread::spawn(move || {
            plan.prepare(d, info.as_deref(), &mut missing, &sink, &stopped);
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            if matches!(input, Input::Url(_))
                && (!plan.has_audio_stream() || plan.ready.get().is_some())
            {
                sink.send(Event::PreviewPrepared);
            }
            let input = plan
                .ready
                .get()
                .cloned()
                .map(Input::Cached)
                .unwrap_or(input);
            let mut failed = 0;
            let mut req = Request {
                input,
                play: false,
                fps: 30.,
                audio: false,
                audio_only: false,
                start: 0.,
                end: d,
                id: 0,
            };
            // Decode the local preview once. For longer sources the demuxer
            // can skip inter frames. A seek interrupts this pass and only
            // unfinished cells need to be filled individually.
            if missing.len() == CELLS && matches!(req.input, Input::Cached(_)) {
                let mut index = 0;
                decode(&req, &stop, Decode::Strip, |frame| {
                    if index < CELLS {
                        let tile = if index == 0 { frame } else { frame.thumbnail() };
                        sink.send(Event::Tile(index, tile));
                        index += 1;
                    }
                });
                missing.drain(..index);
            }
            let mut cells = missing.into_iter().peekable();
            loop {
                stop.store(false, Ordering::SeqCst);
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let next = if failed >= 2 || cells.peek().is_none() {
                    match rx.recv() {
                        Ok(s) => Some(s),
                        Err(_) => return,
                    }
                } else {
                    rx.try_recv().ok()
                };
                if let Some(mut target) = next {
                    let delay = if matches!(req.input, Input::Url(_)) {
                        65
                    } else {
                        25
                    };
                    while let Ok(new) = rx.recv_timeout(Duration::from_millis(delay)) {
                        target = new
                    }
                    stop.store(false, Ordering::SeqCst);
                    if stopped.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Ok(new) = rx.try_recv() {
                        target = new;
                    }
                    req.start = target.at;
                    let ok = decode(
                        &req,
                        &stop,
                        if target.end {
                            Decode::End
                        } else {
                            Decode::Preview
                        },
                        |f| sink.send(Event::Still(target, Some(f))),
                    );
                    if ok != Some(true) && !stop.load(Ordering::SeqCst) {
                        sink.send(Event::Still(target, None))
                    }
                } else if let Some(&i) = cells.peek() {
                    req.start = d * (i as f64 + 0.5) / CELLS as f64;
                    // The first sample can double as the main poster when a
                    // source supplies no artwork. Keep that sample sharp.
                    let ok = decode(
                        &req,
                        &stop,
                        if i == 0 {
                            Decode::Preview
                        } else {
                            Decode::Tile
                        },
                        |f| sink.send(Event::Tile(i, f)),
                    );
                    if !stop.load(Ordering::SeqCst) {
                        cells.next();
                        if ok == Some(true) {
                            failed = 0
                        } else {
                            failed += 1
                        }
                    }
                }
            }
        });
        (film, worker)
    }
}
