use crate::{
    AtomicBool, Settings, batch,
    media::tools::Extra,
    media::{self, Advanced, Container, Format, Media, Options, Range},
    preview,
    updater::{self, Report, Request},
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
pub use crate::clip::{parse_time, pasted, time};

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
    Update(Request, Result<Report, String>),
    Progress(media::Status),
    List(Vec<String>),
    Scanned(usize, Result<Media, String>),
    ScanDone(Result<(), String>),
    Current(usize),
    Complete(usize, Result<PathBuf, String>),
    BatchDone,
    Tile(usize, preview::Frame),
    Still(preview::Seek, Option<preview::Frame>),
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
struct H3Session {
    rotation: media::h3::Rotation,
    length: Option<media::h3::Length>,
    range: Range,
    audio: bool,
    name: String,
}

pub struct App {
    h3_session: Option<H3Session>,
    pub settings: Settings,
    pub updating: Option<Request>,
    pub update_note: String,
    pub available: Option<String>,
    pub backup: bool,
    pub offer: bool,
    update_stop: Arc<AtomicBool>,
    retry_after: u64,
    pub config: PathBuf,
    pub url: String,
    pub local: Option<PathBuf>,
    pub media: Option<Media>,
    pub status: String,
    pub error: bool,
    pub busy: bool,
    pub loading: bool,
    pub saved: Option<PathBuf>,
    pub progress: f64,
    pub started: std::time::Instant,
    pub warm: Option<media::source::Warm>,
    pub queue: Vec<batch::Row>,
    pub current: Option<usize>,
    pub extra: Extra,
    pub tiles: [Option<preview::Frame>; preview::CELLS],
    pub target: Option<preview::Seek>,
    pub still: Option<Option<preview::Frame>>,
    film: Option<preview::Film>,
    recent: std::collections::VecDeque<(preview::Seek, preview::Frame)>,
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
    preview_workers: Vec<thread::JoinHandle<()>>,
    play_id: u64,
}
impl App {
    pub fn new(settings: Settings, config: PathBuf) -> Self {
        let (tx, rx) = channel();
        Self {
            settings,
            config,
            updating: None,
            update_note: String::new(),
            available: None,
            backup: updater::has_backup(&updater::bin()),
            offer: false,
            update_stop: Arc::default(),
            retry_after: 0,
            h3_session: None,
            url: String::new(),
            local: None,
            media: None,
            status: IDLE.to_owned(),
            error: false,
            busy: false,
            loading: false,
            saved: None,
            progress: 0.,
            started: std::time::Instant::now(),
            warm: None,
            queue: vec![],
            current: None,
            extra: Extra::Off,
            tiles: Default::default(),
            target: None,
            still: None,
            film: None,
            recent: Default::default(),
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
            preview_workers: vec![],
            play_id: 0,
        }
    }
    pub fn note(&mut self, s: impl Into<String>, error: bool) {
        self.status = s.into();
        self.error = error;
        self.offer = error && !self.url.is_empty() && crate::process::retryable(&self.status);
    }
    pub fn schedule_update(&mut self) {
        let now = updater::now();
        if !self.busy
            && !self.loading
            && !self.playing
            && self.local.is_none()
            && !self.offer
            && self.updating.is_none()
            && self.settings.updates.due(now)
            && now >= self.retry_after
            && updater::bin().join("yt-dlp.exe").is_file()
        {
            self.update(Request::Automatic);
        }
    }
    pub fn update(&mut self, request: Request) {
        if self.updating.is_some() || self.busy || self.loading {
            return;
        }
        if request == Request::Retry {
            if !self.offer || self.url.is_empty() {
                return;
            }
            self.stop_preview();
            self.busy = true;
            self.progress = 0.;
            self.started = std::time::Instant::now();
            self.note("Checking yt-dlp before retrying…", false);
        }
        self.warm = None;
        self.updating = Some(request);
        self.update_note = match request {
            Request::Rollback => "Restoring previous version…",
            Request::Install => "Verifying and installing…",
            _ => "Checking for updates…",
        }
        .into();
        self.update_stop = Arc::default();
        let stop = self.update_stop.clone();
        if request == Request::Retry {
            self.stop = stop.clone();
        }
        let prefs = self.settings.updates.clone();
        let sink = self.sink.clone();
        thread::spawn(move || {
            sink.send(Event::Update(
                request,
                updater::run(&updater::bin(), &prefs, request, &stop),
            ));
        });
    }
    pub fn stop_update(&self) {
        self.update_stop.store(true, Ordering::Relaxed);
    }
    fn finish_update(&mut self, request: Request, result: Result<Report, String>) {
        if self.updating != Some(request) {
            return;
        }
        self.updating = None;
        self.backup = updater::has_backup(&updater::bin());
        let retry = request == Request::Retry;
        if retry {
            self.busy = false;
        }
        let cancelled = self.update_stop.load(Ordering::Relaxed);
        match result {
            Ok(report) => {
                self.update_note = report.message;
                self.available = report.available;
                self.settings.updates.version = report.version;
                self.settings.updates.last = updater::now();
                if request == Request::Rollback {
                    self.settings.updates.install = false;
                }
                self.persist();
                if retry && !cancelled {
                    if self.media.is_some() {
                        self.download()
                    } else {
                        self.inspect(&self.url.clone())
                    }
                }
            }
            Err(msg) => {
                self.update_note = msg.clone();
                self.retry_after = updater::now()
                    + if msg == "Downloader in use. Try again when idle." {
                        60
                    } else {
                        3600
                    };
                if retry && !cancelled {
                    self.note(msg, true);
                    self.offer = true;
                }
            }
        }
        if retry && cancelled {
            self.note("Update and retry canceled.", false);
        }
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
    pub fn h3(&self) -> bool {
        self.h3_session.is_some()
    }

    pub fn h3_rotation(&self) -> Option<media::h3::Rotation> {
        self.h3_session.as_ref().map(|s| s.rotation)
    }

    pub fn set_h3_rotation(&mut self, rotation: media::h3::Rotation) {
        if !self.busy
            && let Some(session) = self.h3_session.as_mut()
        {
            session.rotation = rotation;
        }
    }

    pub fn locked_length(&self) -> Option<media::h3::Length> {
        self.h3_session.as_ref().and_then(|s| s.length)
    }

    pub fn set_length(&mut self, length: Option<media::h3::Length>) {
        if self.busy || length.is_some_and(|p| !p.fits(self.duration())) {
            return;
        }
        let Some(session) = &mut self.h3_session else {
            return;
        };
        session.length = length;
        if length.is_some() {
            self.set_range(true, self.from);
        } else {
            self.note(
                "Length unlocked. Drag either marker to adjust the clip.",
                false,
            );
        }
    }

    pub fn toggle_h3(&mut self) {
        if self.busy || self.loading {
            return;
        }
        if let Some(previous) = self.h3_session.take() {
            self.audio = previous.audio;
            self.advanced.name = previous.name;
            self.from = previous.range.start;
            self.to = previous.range.end;
            self.note("Original clip and export settings restored.", false);
        } else {
            if !self
                .media
                .as_ref()
                .is_some_and(|m| !m.audio_only && m.duration.is_some())
            {
                self.note("Open a video with a known duration to use H3.", true);
                return;
            }
            let length = (self.to - self.from).clamp(
                media::h3::MIN as f64 / media::h3::FPS,
                media::h3::MAX as f64 / media::h3::FPS,
            );
            let Some(range) =
                media::h3::snap(self.duration(), false, self.from + length, self.from)
            else {
                self.note(
                    "H3 needs at least 56 frames at 24 fps (about 2.33 s).",
                    true,
                );
                return;
            };
            self.h3_session = Some(H3Session {
                rotation: media::h3::Rotation::default(),
                length: None,
                range: Range {
                    start: self.from,
                    end: self.to,
                },
                audio: self.audio,
                name: self.advanced.name.clone(),
            });
            self.audio = false;
            self.from = range.start;
            self.to = range.end;
            self.note(
                "MiniMax H3 · Rotation is clockwise. Clip lengths snap to fit.",
                false,
            );
        }
        self.stop_preview();
        self.position = self.from;
        self.saved = None;
        if self.local.is_some() {
            self.preview_at(false, self.from);
        }
    }
    pub fn set_range(&mut self, first: bool, t: f64) {
        let max = self.duration();
        if max < 0.01 || self.busy {
            return;
        }
        if let Some(length) = self.locked_length() {
            let start = if first { t } else { t - length.seconds() };
            let fixed = length.positioned(max, start);
            self.from = fixed.start;
            self.to = fixed.end;
        } else if self.h3() {
            let other = if first { self.to } else { self.from };
            let Some(r) = media::h3::snap(max, first, t, other) else {
                return;
            };
            self.from = r.start;
            self.to = r.end;
        } else if first {
            self.from = crate::clip::marker(true, t, self.to, max);
        } else {
            self.to = crate::clip::marker(false, t, self.from, max);
        }
        if self.playing {
            self.stop_preview();
        }
        self.position = self.from;
        self.frame.take_if(|f| f.at.is_some());
        if self.target.is_some() {
            self.hover(Some(preview::Seek {
                at: if first { self.from } else { self.to },
                end: !first,
            }));
        }
        self.note(
            if self.locked_length().is_some() {
                "Drag anywhere on the timeline. Click the selected length to unlock."
            } else if self.clipped() {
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
            Cut if self.local.is_some() => (
                list(&["Precise · re-encode", "Lossless · keyframes"]),
                self.advanced.fast_cut as usize,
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
    pub fn estimate(&self, m: &Media, opts: &Options) -> Option<u64> {
        match self.extra {
            Extra::Transcript => None,
            Extra::Instrumental => {
                Some((opts.clip.map(|r| r.end - r.start).or(m.duration)? * 24000.) as u64)
            }
            _ => m.estimate(opts),
        }
    }
    pub fn options(&self) -> Options {
        if self.h3() {
            return Options {
                format: Format::Video,
                quality: 0,
                clip: Some(Range {
                    start: self.from,
                    end: self.to,
                }),
                advanced: Advanced {
                    h3: self.h3_rotation(),
                    name: self.advanced.name.clone(),
                    ..Advanced::default()
                },
            };
        }
        let mut advanced = self.advanced.clone();
        advanced.container = self.container();
        if self.audio || (!self.clipped() && self.local.is_none()) {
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
        self.queue.clear();
        self.current = None;
        self.film = None;
        self.target = None;
        self.still = None;
        self.tiles = Default::default();
        self.recent.clear();
        self.extra = Extra::Off;
        self.frame = None;
        self.position = 0.;
        self.loading = false;
        self.media = None;
        self.saved = None;
        self.url.clear();
        self.local = None;
        if let Some(previous) = self.h3_session.take() {
            self.audio = previous.audio;
        }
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
        let links = batch::links(input);
        let Some(url) = links.first().cloned() else {
            self.note("Paste a video or audio link.", true);
            return;
        };
        if links.len() > 1 || batch::playlist(&url) {
            self.clear();
            self.url = links.join(" ");
            self.started = std::time::Instant::now();
            self.loading = true;
            self.note("Reading playlist and checking sizes…", false);
            self.stop = Arc::default();
            let stop = self.stop.clone();
            let sink = self.sink.clone();
            thread::spawn(move || sink.send(Event::ScanDone(batch::scan(links, &stop, &sink))));
            return;
        }
        if self.url == url && self.media.is_some() && !self.error {
            self.note("Already loaded. Your selection is unchanged.", false);
            return;
        }
        if self.url == url && self.loading {
            return;
        }
        self.clear();
        self.url = url;
        self.begin_load();
    }
    pub fn open_file(&mut self, path: PathBuf) {
        if self.busy {
            return;
        }
        self.clear();
        self.local = Some(path);
        self.audio = false;
        self.begin_load();
    }
    fn begin_load(&mut self) {
        self.started = std::time::Instant::now();
        let warm = if self.local.is_none() && !media::source::direct(&self.url) {
            self.warm.take()
        } else {
            None
        };
        self.loading = true;
        let local = self.local.clone();
        let url = self.url.clone();
        self.note(
            if local.is_some() {
                "Reading video…"
            } else {
                "Reading link…"
            },
            false,
        );
        self.stop = Arc::default();
        let stop = self.stop.clone();
        let sink = self.sink.clone();
        thread::spawn(move || {
            let result = match local {
                Some(path) => media::local::inspect(&path, &stop),
                None => media::source::lookup(&url, &stop, warm),
            };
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
        self.warm = None;
        self.film = None;
        self.target = None;
        self.still = None;
        self.saved = None;
        self.busy = true;
        self.started = std::time::Instant::now();
        self.progress = 0.;
        let local = self.local.clone();
        self.note(
            if local.is_some() {
                "Opening video…"
            } else {
                "Connecting to source…"
            },
            false,
        );
        let opts = self.options();
        let extra = if self.h3() { Extra::Off } else { self.extra };
        let folder = self.settings.folder.clone();
        self.stop = Arc::default();
        let stop = self.stop.clone();
        let sink = self.sink.clone();
        let pending = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, row)| row.saved.is_none())
            .filter_map(|(i, row)| Some((i, row.media.clone()?)))
            .collect::<Vec<_>>();
        let batch = !self.queue.is_empty();
        thread::spawn(move || {
            let save = |m: &Media, options: Options| {
                let progress = |p| sink.send(Event::Progress(p));
                if extra != Extra::Off {
                    return media::tools::save(
                        extra,
                        local.as_deref(),
                        m,
                        options,
                        &folder,
                        &stop,
                        progress,
                    );
                }
                match &local {
                    Some(path) => media::local::export(path, m, options, &folder, &stop, |p| {
                        progress(media::Status::percent(
                            if opts.advanced.h3.is_some() {
                                "Encoding H3 video"
                            } else {
                                "Saving"
                            },
                            p,
                        ))
                    }),
                    None => media::download(m, options, &folder, &stop, progress),
                }
            };
            if batch {
                for (i, m) in pending {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    sink.send(Event::Current(i));
                    let res = save(&m, batch::options(&m, &opts));
                    sink.send(Event::Complete(i, res));
                }
                sink.send(Event::BatchDone);
            } else {
                sink.send(Event::Finished(save(&source, opts.clone())))
            }
        });
    }
    pub fn start_film(&mut self) {
        let Some(m) = &self.media else { return };
        if self.film.is_some()
            || self.busy
            || m.audio_only
            || self.duration() <= 0.
            || !self.queue.is_empty()
        {
            return;
        }
        let Some(input) = self
            .local
            .clone()
            .map(preview::Input::File)
            .or_else(|| m.preview.clone().map(preview::Input::Url))
        else {
            return;
        };
        let missing = self
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.is_none().then_some(i))
            .collect();
        let (film, worker) = preview::Film::new(
            input,
            self.duration(),
            self.sink.clone(),
            missing,
            m.details.plan.clone(),
            m.details.info.as_ref().map(|(_, s)| s.clone()),
        );
        self.film = Some(film);
        self.watch_preview(worker);
    }
    pub fn hover(&mut self, seek: Option<preview::Seek>) {
        if self.target == seek {
            return;
        }
        self.target = None;
        self.still = None;
        if let (Some(target), Some(film)) = (seek, &self.film) {
            self.target = Some(target);
            if let Some(pos) = self.recent.iter().position(|(s, _)| *s == target) {
                let (_, frame) = self.recent.remove(pos).unwrap();
                self.present_still(target, Some(frame));
            } else {
                film.seek(target)
            }
        }
    }
    fn present_still(&mut self, s: preview::Seek, f: Option<preview::Frame>) {
        if let Some(frame) = &f {
            if !self.playing && (if s.end { self.to } else { self.from }) == s.at {
                self.frame = Some(frame.clone())
            }
            self.recent.push_front((s, frame.clone()));
            // Eight 640 × 360 BGRA frames stay under 8 MiB.
            self.recent.truncate(8);
        }
        self.still = Some(f);
    }
    pub fn jump(&mut self) {
        if self.busy {
            return;
        }
        let Some(peak) = self.media.as_ref().and_then(Media::peak) else {
            return;
        };
        let len = if self.clipped() || self.h3() {
            self.to - self.from
        } else {
            self.duration().min(30.)
        };
        let start = (peak - len * 0.5).clamp(0., (self.duration() - len).max(0.));
        if self.h3() && self.locked_length().is_none() {
            self.from = start;
            self.set_range(false, start + len);
        } else if self.locked_length().is_some() {
            self.set_range(true, start)
        } else {
            self.to = self.duration();
            self.set_range(true, start);
            self.set_range(false, start + len);
        }
        self.position = self.from;
        self.note("Most replayed section selected.", false);
    }
    fn watch_preview(&mut self, worker: thread::JoinHandle<()>) {
        self.preview_workers.retain(|w| !w.is_finished());
        self.preview_workers.push(worker);
    }
    pub fn stop_preview(&mut self) {
        self.player.store(true, Ordering::Relaxed);
        self.play_id += 1;
        self.playing = false;
    }
    pub fn preview(&mut self, play: bool) {
        self.preview_at(play, 0.);
    }
    pub fn preview_at(&mut self, play: bool, still: f64) {
        self.stop_preview();
        let Some(m) = &self.media else { return };
        let input = if let Some(path) = &self.local {
            preview::Input::File(path.clone())
        } else if play && let Some(cached) = m.details.plan.ready.get() {
            preview::Input::Cached(cached.clone())
        } else {
            let url = if play { &m.preview } else { &m.thumbnail };
            let Some(url) = url.clone() else { return };
            preview::Input::Url(url)
        };
        self.player = Arc::default();
        if play && self.position >= self.to - 0.02 {
            self.position = self.from
        }
        self.playing = play;
        let worker = preview::start(
            preview::Request {
                input,
                play,
                audio: play && !m.silent && !m.preview_muted,
                audio_only: m.audio_only && play,
                start: if play { self.position } else { still },
                end: self.to,
                id: self.play_id,
            },
            self.player.clone(),
            self.sink.clone(),
        );
        self.watch_preview(worker);
    }
    pub fn pump(&mut self) {
        while let Ok((id, e)) = self.rx.try_recv() {
            if id != self.sink.id && !matches!(e, Event::FrameReady | Event::Update(..)) {
                continue;
            }
            match e {
                Event::Update(req, result) => self.finish_update(req, result),
                Event::Loaded(result) => {
                    self.loading = false;
                    match result {
                        Ok(m) => {
                            if m.silent {
                                self.extra = Extra::Off;
                                self.audio = false
                            } else if m.audio_only {
                                self.audio = true
                            }
                            self.media = Some(m);
                            self.to = self.duration();
                            self.note(
                                if self.local.is_some() {
                                    "Drag the markers to trim. Your original file stays unchanged."
                                } else if self.to > 0. {
                                    "Drag the handles to trim, or download the full file."
                                } else {
                                    "Duration unavailable. You can download the full file."
                                },
                                false,
                            );
                            if self.local.is_some()
                                || self.media.as_ref().is_some_and(|m| m.thumbnail.is_some())
                            {
                                self.preview(false);
                            }
                            self.start_film();
                        }
                        Err(e) => self.note(e, true),
                    }
                }
                Event::Finished(result) => {
                    self.busy = false;
                    self.start_film();
                    match result {
                        Ok(p) => {
                            self.note(
                                format!(
                                    "Saved  ·  {}  ·  {:.1}s  ·  {}",
                                    media::source::size(p.metadata().map_or(0, |m| m.len())),
                                    self.started.elapsed().as_secs_f64(),
                                    p.file_name().unwrap_or_default().to_string_lossy()
                                ),
                                false,
                            );
                            self.saved = Some(p);
                        }
                        Err(e) if e == "Canceled" => self.note(
                            if self.local.is_some() {
                                "Export canceled."
                            } else {
                                "Download canceled."
                            },
                            false,
                        ),
                        Err(e) => self.note(e, true),
                    }
                }
                Event::Progress(media::Status(label, p))
                    if self.busy && !self.stop.load(Ordering::Relaxed) =>
                {
                    self.progress = p.unwrap_or_default();
                    if let Some(i) = self.current {
                        self.note(
                            format!("{} of {}  ·  {label}", i + 1, self.queue.len()),
                            false,
                        )
                    } else {
                        self.note(label, false)
                    }
                }
                Event::Tile(i, f) if !self.busy => {
                    if self.frame.is_none() && i == 0 && !self.playing {
                        self.frame = Some(preview::Frame {
                            w: f.w,
                            h: f.h,
                            pixels: f.pixels.clone(),
                            at: None,
                        })
                    }
                    self.tiles[i] = Some(f);
                }
                Event::Still(s, f) if self.target == Some(s) => self.present_still(s, f),
                Event::List(links) => self.queue = links.into_iter().map(batch::Row::new).collect(),
                Event::Scanned(i, result) => {
                    let row = &mut self.queue[i];
                    match result {
                        Ok(m) => row.media = Some(m),
                        Err(e) => row.error = Some(e),
                    }
                    self.note(
                        format!("Checking sizes  ·  {} of {}", i + 1, self.queue.len()),
                        false,
                    );
                }
                Event::ScanDone(result) => {
                    self.loading = false;
                    self.media = self
                        .queue
                        .iter()
                        .filter_map(|r| r.media.as_ref())
                        .find(|m| !m.audio_only)
                        .or_else(|| self.queue.iter().find_map(|r| r.media.as_ref()))
                        .cloned();
                    if let Some(m) = &self.media {
                        self.audio = m.audio_only || self.audio;
                        self.note("Review the queue and file sizes before downloading.", false);
                    } else {
                        self.note(
                            result
                                .err()
                                .unwrap_or_else(|| "No playable items found.".into()),
                            true,
                        )
                    }
                }
                Event::Current(i) => {
                    self.current = Some(i);
                    self.queue[i].error = None;
                    self.progress = 0.;
                    self.note(
                        format!("{} of {}  ·  Opening streams…", i + 1, self.queue.len()),
                        false,
                    );
                }
                Event::Complete(i, result) => {
                    let r = &mut self.queue[i];
                    match result {
                        Ok(p) => {
                            r.error = None;
                            r.bytes = p.metadata().map_or(0, |m| m.len());
                            r.saved = Some(p.clone());
                            self.saved = Some(p)
                        }
                        Err(e) => r.error = Some(e),
                    }
                }
                Event::BatchDone => {
                    self.current = None;
                    self.busy = false;
                    let count = self.queue.iter().filter(|r| r.saved.is_some()).count();
                    let canceled = self.stop.load(Ordering::Relaxed);
                    self.note(
                        format!(
                            "{}  ·  {count} of {} saved",
                            if canceled { "Canceled" } else { "Finished" },
                            self.queue.len()
                        ),
                        false,
                    );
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
                        self.note(
                            if self.local.is_some() {
                                "Preview unavailable. You can still export."
                            } else {
                                "Preview unavailable. You can still download."
                            },
                            true,
                        )
                    }
                }
                _ => {}
            }
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.stop_update();
        self.cancel();
        self.stop_preview();
        // Only wait during shutdown. Release every temporary preview, even
        // when the user closes the window in the middle of the transfer.
        self.film = None;
        for worker in self.preview_workers.drain(..) {
            let _ = worker.join();
        }
    }
}
