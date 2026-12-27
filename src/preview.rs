//! FFmpeg decodes direct HTTP previews and explicitly selected local files. No embedded browser or media server.
//! Keep at most one unpainted video frame and a short bounded audio queue.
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

pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
    pub at: Option<f64>,
}
impl Frame {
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
}
pub struct Request {
    pub input: Input,
    pub play: bool,
    pub audio: bool,
    pub audio_only: bool,
    pub start: f64,
    pub end: f64,
    pub id: u64,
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
    fn play(&self, mut reader: impl Read, stop: &AtomicBool) -> bool {
        // Headers and their PCM buffers remain pinned until the device returns them.
        let mut buffers = [[0u8; 7680]; 4];
        let mut heads = [WAVEHDR::default(); 4];
        let mut n = 0;
        unsafe {
            while !stop.load(Ordering::Relaxed) {
                let index = n % 4;
                let header = &raw mut heads[index];
                if n >= 4 {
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

pub fn start(req: Request, stop: Arc<AtomicBool>, sink: Notify) {
    thread::spawn(move || {
        let ok = decode(&req, &stop, false, false, |f| sink.frame(req.id, f)).unwrap_or(false);
        if req.play && !stop.load(Ordering::Relaxed) {
            sink.send(Event::Stopped(req.id, ok))
        }
    });
}
fn decode(
    req: &Request,
    stop: &AtomicBool,
    small: bool,
    last: bool,
    frame_out: impl Fn(Frame) + Send,
) -> Option<bool> {
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let (w, h) = if small { (160, 90) } else { (640, 360) };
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
        Input::File(_) => crate::media::local::input(&mut cmd),
        Input::Url(_) => {
            cmd.args([
                "-protocol_whitelist",
                "http,https,tcp,tls",
                "-rw_timeout",
                "8000000",
            ]);
        }
    }
    if req.play {
        cmd.arg("-re");
    }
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
    };
    if !req.audio_only {
        if !req.play {
            cmd.args(["-frames:v", "1"]);
        }
        // End is exclusive. Decode a short window and keep the final
        // included frame, even when the marker falls between two frames.
        let trim = if last {
            format!("settb=AVTB,trim=end={:.8},", req.start - seek)
        } else {
            String::new()
        };
        let reverse = if last { ",reverse" } else { "" };
        cmd.args([
            "-map",
            if matches!(&req.input, Input::File(_)) {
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
            cmd.args(["-r", "24"]);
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
    let ok = thread::scope(|scope| {
        let sound = scope.spawn(move || {
            if req.audio
                && let Some(device) = Wave::open()
            {
                return device.play(audio, stop);
            }
            let _ = std::io::copy(&mut audio, &mut std::io::sink());
            false
        });
        let video = scope.spawn(move || {
            let mut n = 0;
            if !req.audio_only {
                while !stop.load(Ordering::Relaxed) {
                    let mut pixels = vec![0u8; (w * h * 4) as usize];
                    if output.read_exact(&mut pixels).is_err() {
                        break;
                    }
                    let frame = Frame {
                        pixels,
                        w,
                        h,
                        at: req.play.then_some(req.start + n as f64 / 24.),
                    };
                    frame_out(frame);
                    n += 1;
                }
            }
            n > 0
        });
        while matches!(child.try_wait(), Ok(None)) {
            if stop.load(Ordering::Relaxed)
                || (!req.play && started.elapsed() > Duration::from_secs(12))
            {
                break;
            }
            thread::sleep(Duration::from_millis(40));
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
    pub fn new(input: Input, d: f64, sink: Notify, missing: Vec<usize>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Seek>();
        let film = Self {
            tx,
            interrupt: Arc::default(),
            stopped: Arc::default(),
        };
        let stop = film.interrupt.clone();
        let stopped = film.stopped.clone();
        thread::spawn(move || {
            let mut cells = missing.into_iter().peekable();
            let mut failed = 0;
            let mut req = Request {
                input,
                play: false,
                audio: false,
                audio_only: false,
                start: 0.,
                end: d,
                id: 0,
            };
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
                    while let Ok(new) = rx.recv_timeout(Duration::from_millis(80)) {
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
                    let ok = decode(&req, &stop, false, target.end, |f| {
                        sink.send(Event::Still(target, Some(f)))
                    });
                    if ok != Some(true) && !stop.load(Ordering::SeqCst) {
                        sink.send(Event::Still(target, None))
                    }
                } else if let Some(&i) = cells.peek() {
                    req.start = d * (i as f64 + 0.5) / CELLS as f64;
                    // The first sample can double as the main poster when a
                    // source supplies no artwork. Keep that sample sharp.
                    let ok = decode(&req, &stop, i != 0, false, |f| sink.send(Event::Tile(i, f)));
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
        film
    }
}
