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
        let ok = decode(&req, &stop, &sink).unwrap_or(false);
        if req.play && !stop.load(Ordering::Relaxed) {
            sink.send(Event::Stopped(req.id, ok))
        }
    });
}
fn decode(req: &Request, stop: &AtomicBool, sink: &Notify) -> Option<bool> {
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
    if req.start > 0. {
        cmd.args(["-ss", &req.start.to_string()]);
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
            "scale=640:360:force_original_aspect_ratio=decrease:reset_sar=1,format=bgra,lutrgb=a=255,pad=640:360:(ow-iw)/2:(oh-ih)/2:color=black@0",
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
                    let mut pixels = vec![0u8; 640 * 360 * 4];
                    if output.read_exact(&mut pixels).is_err() {
                        break;
                    }
                    let frame = Frame {
                        pixels,
                        w: 640,
                        h: 360,
                        at: req.play.then_some(req.start + n as f64 / 24.),
                    };
                    sink.frame(req.id, frame);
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
