use crate::{
    AtomicBool, Settings,
    media::{self, Advanced, Container, Format, Media, Options, Range},
    preview,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

pub const IDLE: &str = "YouTube, Facebook, Instagram, TikTok, X and other yt-dlp sites.";
pub fn pasted(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let tokens = raw.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'));
    for bare in [false, true] {
        for part in tokens.clone() {
            let lower = part.to_ascii_lowercase();
            let mut url = if bare {
                let s = part.trim_start_matches(['(', '[', '{']);
                let Some((host, _)) = s.split_once('/') else {
                    continue;
                };
                if !host.contains('.') || host.contains([':', '@']) || s.contains("://") {
                    continue;
                }
                s
            } else {
                let Some(i) = lower.find("https://").or_else(|| lower.find("http://")) else {
                    continue;
                };
                &part[i..]
            };
            if part != raw || url != raw {
                url = url.trim_end_matches([',', '!', ';', ']', '}', '.', '。', '，', '”', '’']);
                while url.ends_with(')') && url.matches(')').count() > url.matches('(').count() {
                    url = &url[..url.len() - 1];
                }
            }
            let valid = if bare {
                media::web_url(&format!("https://{url}"))
            } else {
                media::web_url(url)
            };
            if valid.is_some() {
                return valid;
            }
        }
    }
    None
}

pub fn time(seconds: f64) -> String {
    let n = (seconds * 100.).round() as u64;
    let short = format!("{:02}:{:02}.{:02}", n / 6000 % 60, n / 100 % 60, n % 100);
    if n >= 360000 {
        format!("{:02}:{short}", n / 360000)
    } else {
        short
    }
}
pub fn parse_time(s: &str) -> Option<f64> {
    let mut total = 0.;
    let s = s.trim().replace(',', ".");
    let parts: Vec<_> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    for (i, t) in parts.iter().enumerate() {
        if t.is_empty()
            || !t
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' && i + 1 == parts.len())
        {
            return None;
        }
        let n: f64 = t.parse().ok()?;
        if !n.is_finite() || i > 0 && n >= 60. {
            return None;
        }
        total = total * 60. + n;
    }
    Some(total)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Quality,
    Container,
    Cut,
    Rate,
    Retries,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Link,
    Name,
    Start,
    End,
}

pub enum Event {
    Loaded(Result<Media, String>),
    Progress(f64),
    Finished(Result<PathBuf, String>),
    FrameReady,
    Stopped(u64, bool),
}
#[derive(Clone)]
pub struct Notify {
    pub window: usize,
    pub id: u64,
    tx: Sender<(u64, Event)>,
    frame: Arc<std::sync::Mutex<Option<(u64, u64, preview::Frame)>>>,
}
impl Notify {
    pub fn frame(&self, seq: u64, frame: preview::Frame) {
        let mut pending = self.frame.lock().unwrap();
        if pending
            .as_ref()
            .is_some_and(|(id, n, _)| (*id, *n) > (self.id, seq))
        {
            return;
        }
        if pending.replace((self.id, seq, frame)).is_none() {
            self.send(Event::FrameReady)
        }
    }
    pub fn send(&self, e: Event) {
        if self.tx.send((self.id, e)).is_ok() {
            crate::native::wake(self.window)
        }
    }
}
pub struct App {
    pub settings: Settings,
    pub config: PathBuf,
    pub url: String,
    pub media: Option<Media>,
    pub status: String,
    pub error: bool,
    pub busy: bool,
    pub loading: bool,
    pub saved: Option<PathBuf>,
    pub progress: f64,
    pub from: f64,
    pub to: f64,
    pub audio: bool,
    pub advanced: Advanced,
    pub video_container: Container,
    pub audio_container: Container,
    pub height: u64,
    pub bitrate: u64,
    pub frame: Option<preview::Frame>,
    pub playing: bool,
    pub position: f64,
    pub sink: Notify,
    rx: Receiver<(u64, Event)>,
    stop: Arc<AtomicBool>,
    player: Arc<AtomicBool>,
    play_id: u64,
}
impl App {
    pub fn new(settings: Settings, config: PathBuf) -> Self {
        let (tx, rx) = channel();
        Self {
            settings,
            config,
            url: String::new(),
            media: None,
            status: IDLE.to_owned(),
            error: false,
            busy: false,
            loading: false,
            saved: None,
            progress: 0.,
            from: 0.,
            to: 0.,
            audio: false,
            advanced: Advanced::default(),
            video_container: Container::Auto,
            audio_container: Container::Auto,
            height: 0,
            bitrate: 192,
            frame: None,
            playing: false,
            position: 0.,
            sink: Notify {
                window: 0,
                id: 0,
                tx,
                frame: Arc::default(),
            },
            rx,
            stop: Arc::default(),
            player: Arc::default(),
            play_id: 0,
        }
    }
    pub fn note(&mut self, s: impl Into<String>, error: bool) {
        self.status = s.into();
        self.error = error;
    }
    pub fn persist(&mut self) {
        if self.settings.save(&self.config).is_err() {
            self.note("Couldn’t save your preferences.", true);
        }
    }
    pub fn duration(&self) -> f64 {
        self.media.as_ref().and_then(|m| m.duration).unwrap_or(0.)
    }
    pub fn clipped(&self) -> bool {
        self.duration() > 0. && (self.from > 0. || self.to < self.duration())
    }
    pub fn set_range(&mut self, first: bool, t: f64) {
        let max = self.duration();
        if max < 0.01 || self.busy {
            return;
        }
        let value = (t * 100.).round() / 100.;
        if first {
            self.from = value.max(0.).min(self.to - 0.01)
        } else {
            self.to = if value >= max - 0.005 {
                max
            } else {
                value.max(self.from + 0.01).min(max)
            }
        }
        if self.playing {
            self.stop_preview();
        }
        self.position = self.from;
        self.frame.take_if(|f| f.at.is_some());
        self.note(
            if self.clipped() {
                "Range updated."
            } else {
                "Full length selected."
            },
            false,
        );
    }
    pub fn reset_advanced(&mut self) {
        self.advanced = Advanced::default();
        self.video_container = Container::Auto;
        self.audio_container = Container::Auto;
    }
    pub fn container(&self) -> Container {
        if self.audio {
            self.audio_container
        } else {
            self.video_container
        }
    }
    pub fn choices(&self, kind: Choice) -> (Vec<String>, usize) {
        use Choice::*;
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        match kind {
            Quality if self.audio => (
                list(&["128 kbps", "192 kbps", "320 kbps"]),
                [128, 192, 320]
                    .iter()
                    .position(|v| *v == self.bitrate)
                    .unwrap_or(1),
            ),
            Quality => {
                let mut items = vec!["Best available".into()];
                let mut active = 0;
                if let Some(m) = &self.media {
                    for h in &m.heights {
                        if *h == self.height {
                            active = items.len()
                        }
                        items.push(format!("{h}p"));
                    }
                }
                (items, active)
            }
            Container if self.audio => (
                list(&["MP3", "FLAC", "WAV"]),
                match self.audio_container {
                    media::Container::Flac => 1,
                    media::Container::Wav => 2,
                    _ => 0,
                },
            ),
            Container => (
                list(&["Auto format", "MP4", "MKV"]),
                match self.video_container {
                    media::Container::Mp4 => 1,
                    media::Container::Mkv => 2,
                    _ => 0,
                },
            ),
            Cut => (
                list(&["Precise", "Fast · keyframes"]),
                self.advanced.fast_cut as usize,
            ),
            Rate => (
                list(&[
                    "Unlimited",
                    "1 MB/s",
                    "2 MB/s",
                    "5 MB/s",
                    "10 MB/s",
                    "25 MB/s",
                ]),
                [0, 1, 2, 5, 10, 25]
                    .iter()
                    .position(|n| *n == self.advanced.rate)
                    .unwrap_or(0),
            ),
            Retries => (
                [0, 1, 3, 5, 10].iter().map(|n| n.to_string()).collect(),
                [0, 1, 3, 5, 10]
                    .iter()
                    .position(|n| *n == self.advanced.retries.unwrap_or(10))
                    .unwrap_or(4),
            ),
        }
    }
    pub fn choose(&mut self, kind: Choice, index: usize) {
        if index >= self.choices(kind).0.len() {
            return;
        }
        match kind {
            Choice::Quality if self.audio => self.bitrate = [128, 192, 320][index],
            Choice::Quality => {
                self.height = self
                    .media
                    .as_ref()
                    .and_then(|m| m.heights.get(index.wrapping_sub(1)))
                    .copied()
                    .unwrap_or(0)
            }
            Choice::Container if self.audio => {
                self.audio_container = [Container::Auto, Container::Flac, Container::Wav][index]
            }
            Choice::Container => {
                self.video_container = [Container::Auto, Container::Mp4, Container::Mkv][index]
            }
            Choice::Rate => self.advanced.rate = [0, 1, 2, 5, 10, 25][index],
            Choice::Cut => self.advanced.fast_cut = index == 1,
            Choice::Retries => {
                self.advanced.retries = [Some(0), Some(1), Some(3), Some(5), None][index]
            }
        }
    }
    pub fn options(&self) -> Options {
        let mut advanced = self.advanced.clone();
        advanced.container = self.container();
        if self.audio || !self.clipped() {
            advanced.fast_cut = false
        }
        if self.clipped() {
            advanced.rate = 0;
            advanced.retries = None;
        }
        Options {
            format: if self.audio {
                Format::Audio
            } else {
                Format::Video
            },
            quality: if self.audio {
                self.bitrate
            } else {
                self.height
            },
            advanced,
            clip: self.clipped().then_some(Range {
                start: self.from,
                end: self.to,
            }),
        }
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed)
    }
    pub fn clear(&mut self) {
        if self.busy {
            return;
        }
        self.cancel();
        self.stop_preview();
        self.sink.id += 1;
        self.frame = None;
        self.position = 0.;
        self.loading = false;
        self.media = None;
        self.saved = None;
        self.url.clear();
        self.height = 0;
        self.from = 0.;
        self.to = 0.;
        self.advanced.name.clear();
        self.note(IDLE, false);
    }
    pub fn inspect(&mut self, input: &str) {
        if self.busy {
            return;
        }
        let Some(url) = pasted(input) else {
            self.note("Paste a video or audio link.", true);
            return;
        };
        if self.url == url && self.loading {
            return;
        }
        self.clear();
        self.url = url.clone();
        self.loading = true;
        self.note("Reading link…", false);
        self.stop = Arc::default();
        let stop = self.stop.clone();
        let sink = self.sink.clone();
        thread::spawn(move || {
            let result = media::inspect(&url, &stop);
            if !stop.load(Ordering::Relaxed) {
                sink.send(Event::Loaded(result))
            }
        });
    }
    pub fn download(&mut self) {
        if self.busy || self.loading {
            return;
        }
        let Some(source) = self.media.clone() else {
            return;
        };
        self.stop_preview();
        self.saved = None;
        self.busy = true;
        self.progress = 0.;
        self.note("Preparing download…", false);
        let opts = self.options();
        let folder = self.settings.folder.clone();
        self.stop = Arc::default();
        let stop = self.stop.clone();
        let sink = self.sink.clone();
        thread::spawn(move || {
            let res = media::download(&source, opts, &folder, &stop, |p| {
                sink.send(Event::Progress(p))
            });
            sink.send(Event::Finished(res))
        });
    }
    pub fn stop_preview(&mut self) {
        self.player.store(true, Ordering::Relaxed);
        self.play_id += 1;
        self.playing = false;
    }
    pub fn preview(&mut self, play: bool) {
        self.stop_preview();
        let Some(m) = &self.media else { return };
        let url = if play { &m.preview } else { &m.thumbnail };
        let Some(url) = url.clone() else { return };
        self.player = Arc::default();
        if play && self.position >= self.to - 0.02 {
            self.position = self.from
        }
        self.playing = play;
        preview::start(
            preview::Request {
                url,
                play,
                audio: play && !m.silent && !m.preview_muted,
                audio_only: m.audio_only && play,
                start: if play { self.position } else { 0. },
                end: self.to,
                id: self.play_id,
            },
            self.player.clone(),
            self.sink.clone(),
        );
    }
    pub fn pump(&mut self) {
        while let Ok((id, e)) = self.rx.try_recv() {
            if id != self.sink.id && !matches!(e, Event::FrameReady) {
                continue;
            }
            match e {
                Event::Loaded(result) => {
                    self.loading = false;
                    match result {
                        Ok(m) => {
                            if m.silent {
                                self.audio = false
                            } else if m.audio_only {
                                self.audio = true
                            }
                            self.media = Some(m);
                            self.to = self.duration();
                            self.note(
                                if self.to > 0. {
                                    "Drag the handles to trim, or download the full file."
                                } else {
                                    "Duration unavailable. You can download the full file."
                                },
                                false,
                            );
                            self.preview(false);
                        }
                        Err(e) => self.note(e, true),
                    }
                }
                Event::Finished(result) => {
                    self.busy = false;
                    match result {
                        Ok(p) => {
                            self.note(
                                format!(
                                    "Saved {}",
                                    p.file_name().unwrap_or_default().to_string_lossy()
                                ),
                                false,
                            );
                            self.saved = Some(p);
                        }
                        Err(e) if e == "Canceled" => self.note("Download canceled.", false),
                        Err(e) => self.note(e, true),
                    }
                }
                Event::Progress(p) if self.busy => {
                    self.progress = p;
                    self.note(format!("Downloading… {p:.0}%"), false);
                }
                Event::FrameReady => {
                    let Some((id, seq, frame)) = self.sink.frame.lock().unwrap().take() else {
                        continue;
                    };
                    if seq != self.play_id || id != self.sink.id {
                        continue;
                    }
                    if let Some(at) = frame.at {
                        self.position = at;
                    }
                    self.frame = Some(frame);
                }
                Event::Stopped(seq, ok) if seq == self.play_id => {
                    self.playing = false;
                    self.position = self.from;
                    if !ok {
                        self.note("Preview unavailable. You can still download.", true)
                    }
                }
                _ => {}
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.cancel();
        self.stop_preview();
    }
}
