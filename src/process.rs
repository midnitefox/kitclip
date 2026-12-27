use std::io::{self, BufRead, BufReader, Read};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, path::PathBuf, thread};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{
        JobObjects::*,
        Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW},
    },
};

pub fn tool(name: &str) -> Option<PathBuf> {
    let beside = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from));
    let path = env::var_os("PATH").unwrap_or_default();
    beside
        .into_iter()
        .flat_map(|dir| [dir.join("bin"), dir])
        .chain(env::split_paths(&path))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(format!("{name}.exe")))
        .find(|file| file.is_file())
}

pub fn command(name: &str) -> Result<Command, String> {
    let path =
        tool(name).ok_or_else(|| format!("Missing {name}.exe. Check Kitclip’s bin folder."))?;
    let mut cmd = Command::new(path);
    cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

// One handle per worker. Closing it also stops child processes (FFmpeg and
// launcher shims), including when Windows shuts the application down.
pub(crate) struct Job(HANDLE);
impl Job {
    pub(crate) fn attach(child: &Child) -> io::Result<Self> {
        // SAFETY: initialized limits, valid process handle, and unique ownership
        // of the non-inheritable job handle until Drop.
        unsafe {
            let job = Self(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            if job.0.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this is the sole owner of the handle returned above.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub const EXTRACTOR_ERROR: &str =
    "The downloader couldn’t read this source. A yt-dlp update may help.";
pub const SITE_CHANGED: &str = "The site did not return a video. A yt-dlp update may help.";
pub fn retryable(err: &str) -> bool {
    matches!(err, EXTRACTOR_ERROR | SITE_CHANGED)
}

fn friendly_error(stderr: &str) -> String {
    let msg = stderr.to_ascii_lowercase();
    if msg.contains("unsupported url") {
        "yt-dlp couldn’t find media at this address. Try the original post or video link."
    } else if [
        "login",
        "sign in",
        "log in",
        "private video",
        "cookies",
        "age-restricted",
        "requires authentication",
        "protected tweet",
        "nsfwloggedout",
    ]
    .iter()
    .any(|s| msg.contains(s))
    {
        "This site requires sign-in or verification. Try a public link."
    } else if msg.contains("429") || msg.contains("too many requests") || msg.contains("rate-limit")
    {
        "The site is limiting requests. Wait a while and try again."
    } else if msg.contains("requested format") || msg.contains("no video formats") {
        "That format is unavailable. Try Best available or a different link."
    } else if msg.contains("ffmpeg") && (msg.contains("not found") || msg.contains("not installed"))
    {
        "FFmpeg is missing. Install FFmpeg and ffprobe to use this format."
    } else if msg.contains("no space") || msg.contains("disk full") {
        "There isn’t enough space in this folder."
    } else if msg.contains("timed out") || msg.contains("network") || msg.contains("getaddrinfo") {
        "Couldn’t reach the site. Check the connection and try again."
    } else if msg.contains("403") || msg.contains("forbidden") {
        "The site refused access. Check that the link is public and yt-dlp is up to date."
    } else if msg.contains("postprocessing")
        || msg.contains("conversion failed")
        || msg.contains("ffmpeg exited")
    {
        "Conversion failed. Try another format or the full recording."
    } else if msg.contains("permission denied") || msg.contains("access is denied") {
        "Access denied. Check the download folder and tool permissions."
    } else if msg.contains("unavailable") || msg.contains("404") || msg.contains("removed") {
        "This media is unavailable. Check the link or try another post."
    } else if msg.contains("no video could be found")
        || msg.contains("empty json")
        || msg.contains("guest token")
    {
        SITE_CHANGED
    } else {
        EXTRACTOR_ERROR
    }
    .into()
}

// Drain both pipes while polling cancellation. Never forward extractor logs,
// which may include private media URLs, to the UI or a log file.
#[test]
fn offers_an_update_only_for_downloader_failures() {
    for error in [
        "Unable to extract playback data",
        "No video could be found",
        "Empty JSON response",
    ] {
        assert!(retryable(&friendly_error(error)), "{error}");
    }
    for error in [
        "Sign in",
        "HTTP Error 429",
        "Private video",
        "Access is denied",
        "No space left",
        "Postprocessing failed",
        "Requested format is unavailable",
        "Unsupported URL",
        "Network error",
        "HTTP Error 404",
    ] {
        assert!(!retryable(&friendly_error(error)), "{error}");
    }
}

pub fn run(
    cmd: &mut Command,
    stop: &AtomicBool,
    timeout: Option<Duration>,
    line: impl FnMut(&str) + Send,
) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    let (child, job) = spawn(cmd)?;
    collect(child, job, stop, timeout, line)
}

pub fn spawn(cmd: &mut Command) -> Result<(Child, Job), String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn’t launch the media tool. {e}"))?;
    let job = Job::attach(&child).map_err(|err| {
        let _ = child.kill();
        let _ = child.wait();
        format!("Couldn’t manage the media process. {err}")
    })?;
    Ok((child, job))
}

pub fn collect(
    mut child: Child,
    job: Job,
    stop: &AtomicBool,
    timeout: Option<Duration>,
    line: impl FnMut(&str) + Send,
) -> Result<(), String> {
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let started = Instant::now();
    let line = std::sync::Mutex::new(line);
    thread::scope(|scope| {
        let line = &line;
        let out = scope.spawn(move || {
            let mut input = BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                let n = input
                    .by_ref()
                    .take(32 * 1024 * 1024)
                    .read_until(b'\n', &mut buf)?;
                if n == 0 {
                    break;
                }
                if n == 32 * 1024 * 1024 {
                    return Err(io::Error::other("Media description too large"));
                }
                line.lock().unwrap()(String::from_utf8_lossy(&buf).trim());
            }
            Ok::<_, io::Error>(())
        });
        let err = scope.spawn(move || {
            let mut tail = Vec::new();
            let mut data = [0; 4096];
            // With --print, yt-dlp writes progress to stderr. Keep diagnostics
            // separate from metadata and forward only known progress records.
            let mut record = Vec::new();
            let mut reader = stderr;
            while let Ok(n) = reader.read(&mut data) {
                if n == 0 {
                    break;
                }
                for &c in &data[..n] {
                    if c == b'\n' || c == b'\r' {
                        if record.starts_with(b"STEP ")
                            || record.starts_with(b"out_time_us=")
                            || record.starts_with(b"STAGE ")
                            || record.starts_with(b"total_size=")
                        {
                            line.lock().unwrap()(String::from_utf8_lossy(&record).trim());
                        }
                        record.clear();
                    } else if record.len() < 2048 {
                        record.push(c)
                    }
                }
                tail.extend_from_slice(&data[..n]);
                if tail.len() > 16384 {
                    tail.drain(..tail.len() - 16384);
                }
            }
            String::from_utf8_lossy(&tail).into_owned()
        });
        let result = loop {
            if stop.load(Ordering::Relaxed) {
                break Err("Canceled".to_owned());
            }
            if timeout.is_some_and(|t| started.elapsed() > t) {
                break Err("The site took too long to respond. Try again.".to_owned());
            }
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status.success()),
                Err(e) => break Err(e.to_string()),
                Ok(None) => thread::sleep(Duration::from_millis(20)),
            }
        };
        drop(job);
        let _ = child.wait();
        let ok = result?;
        out.join()
            .map_err(|_| "Media reader stopped.")?
            .map_err(|e| e.to_string())?;
        let errors = err.join().unwrap_or_default();
        if ok {
            Ok(())
        } else {
            Err(friendly_error(&errors))
        }
    })
}
