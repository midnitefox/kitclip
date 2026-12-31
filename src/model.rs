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
    AppChecked(Option<String>),
    AppStage(updater::app::Stage),
    AppInstalled(Result<(), String>),
    Update(Request, Result<Report, String>),
    Progress(media::Status),
    List(Vec<String>),
    Scanned(usize, Result<Media, String>),
    ScanDone(Result<(), String>),
    Current(usize),
    Complete(usize, Result<PathBuf, String>),
    BatchDone,
    Tile(usize, preview::Frame),
    PreviewPrepared,
    Waveform(Arc<AtomicBool>, Vec<f32>),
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
pub struct App {
    pub settings: Settings,
    pub app_check: Option<Arc<AtomicBool>>,
    pub installing: bool,
    pub restarting: bool,
    pub exit_after_update: bool,
    pub app_note: &'static str,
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
    pub waveform: Option<Vec<f32>>,
    wave_stop: Option<Arc<AtomicBool>>,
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
            app_check: None,
            installing: false,
            restarting: false,
            exit_after_update: false,
            app_note: "",
            updating: None,
            update_note: String::new(),
            available: None,
            backup: updater::has_backup(&updater::bin()),
            offer: false,
            update_stop: Arc::default(),
            retry_after: 0,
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
            waveform: None,
            wave_stop: None,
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
    pub fn app_available(&self) -> bool {
        updater::app::newer(&self.settings.updates.app_tag)
    }
    pub fn can_install(&self) -> bool {
        !self.busy && !self.loading && self.updating.is_none() && self.app_check.is_none()
    }
    pub fn install_app(&mut self) {
        if !self.app_available() || !self.can_install() {
            return;
        }
        if self.settings.save(&self.config).is_err() {
            self.note(
                "Couldn't save your preferences. Check folder permissions.",
                true,
            );
            return;
        }
        let tag = self.settings.updates.app_tag.clone();
        let confirm = !self.url.is_empty() || self.local.is_some() || !self.queue.is_empty();
        self.stop_preview();
        self.busy = true;
        self.installing = true;
        self.progress = 0.;
        self.started = std::time::Instant::now();
        self.stop = Arc::default();
        let stop = self.stop.clone();
        let sink = self.sink.clone();
        self.note("Preparing the Kitclip update…", false);
        thread::spawn(move || {
            if confirm {
                let dialog = rfd::MessageDialog::new()
                    .set_title("Update Kitclip")
                    .set_description(format!("Install Kitclip {tag} and restart? Your current selection and queue will be cleared. Saved files and settings are kept."))
                    .set_buttons(rfd::MessageButtons::OkCancel);
                if dialog.show() != rfd::MessageDialogResult::Ok {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            let result = if stop.load(Ordering::Relaxed) {
                Err("Update canceled.".into())
            } else {
                updater::app::install(&tag, &stop, |stage| sink.send(Event::AppStage(stage)))
            };
            sink.send(Event::AppInstalled(result));
        });
    }
    pub fn check_app(&mut self) {
        if self.app_check.is_some() || self.installing {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.app_check = Some(stop.clone());
        self.app_note = "Checking…";
        let sink = self.sink.clone();
        thread::spawn(move || sink.send(Event::AppChecked(updater::app::check(&stop))));
    }
    pub fn schedule_update(&mut self) {
        let now = updater::now();
        if !self.busy && !self.loading && !self.playing && self.settings.updates.app_due(now) {
            self.check_app();
        }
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
    pub fn set_range(&mut self, first: bool, t: f64) {
        let max = self.duration();
        if max < 0.01 || self.busy {
            return;
        }
        if first {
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
        self.stop_waveform();
        self.waveform = None;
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
        self.stop_waveform();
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
        let extra = self.extra;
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
                        progress(media::Status::percent("Saving", p))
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
    fn stop_waveform(&mut self) {
        if let Some(stop) = self.wave_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }
    pub fn waveform_failed(&self) -> bool {
        self.waveform.as_ref().is_some_and(Vec::is_empty)
    }
    pub fn waveform_loading(&self) -> bool {
        self.waveform.is_none()
            && self.duration() > 0.
            && !self.busy
            && self.queue.is_empty()
            && self.media.as_ref().is_some_and(|m| !m.silent)
    }
    pub fn retry_waveform(&mut self) {
        if self.busy || !self.waveform_failed() || self.wave_stop.is_some() {
            return;
        }
        self.waveform = None;
        self.read_waveform(true);
    }
    fn start_waveform(&mut self) {
        self.read_waveform(false);
    }
    fn read_waveform(&mut self, retry: bool) {
        let Some(m) = &self.media else { return };
        let d = self.duration();
        if self.busy
            || self.wave_stop.is_some()
            || self.waveform.is_some()
            || m.silent
            || d <= 0.
            || !self.queue.is_empty()
        {
            return;
        }
        let url = m.url.clone();
        let plan = m.details.plan.clone();
        let info = m.details.info.as_ref().map(|(_, data)| data.clone());
        let local = self.local.clone();
        let sink = self.sink.clone();
        let stop = Arc::new(AtomicBool::new(false));
        self.wave_stop = Some(stop.clone());
        self.watch_preview(thread::spawn(move || {
            let levels = if retry && local.is_none() {
                plan.retry_levels(&url, info.as_deref(), d, &stop)
            } else if local.is_none() && plan.ready.get().is_some() {
                plan.cached_levels(d, &stop)
            } else {
                plan.levels(local.as_deref(), info.as_deref(), d, &stop)
            };
            if !stop.load(Ordering::Relaxed) {
                sink.send(Event::Waveform(stop, levels.unwrap_or_default()));
            }
        }));
    }
    pub fn start_film(&mut self) {
        let Some(m) = &self.media else { return };
        if self.film.is_some() || self.busy || self.duration() <= 0. || !self.queue.is_empty() {
            return;
        }
        let input = self
            .local
            .clone()
            .map(preview::Input::File)
            .or_else(|| m.preview.clone().map(preview::Input::Url));
        if m.audio_only || input.is_none() {
            self.start_waveform();
            return;
        }
        let input = input.unwrap();
        let immediate = self.local.is_some() || m.details.plan.has_audio_stream();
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
        if immediate {
            self.start_waveform();
        }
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
        let len = if self.clipped() {
            self.to - self.from
        } else {
            self.duration().min(30.)
        };
        let start = (peak - len * 0.5).clamp(0., (self.duration() - len).max(0.));
        {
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
                fps: m.frame_interval.map_or(30., |step| step.recip()),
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
    pub fn pump(&mut self) -> bool {
        let mut only_frames = self.playing;
        while let Ok((id, e)) = self.rx.try_recv() {
            if id != self.sink.id
                && !matches!(
                    e,
                    Event::FrameReady
                        | Event::Update(..)
                        | Event::AppChecked(..)
                        | Event::AppStage(..)
                        | Event::AppInstalled(..)
                )
            {
                continue;
            }
            only_frames &= matches!(e, Event::FrameReady);
            match e {
                Event::AppStage(stage) => {
                    self.restarting = matches!(stage, updater::app::Stage::Restart);
                    self.note(stage.label(), false);
                }
                Event::AppInstalled(result) => {
                    self.busy = false;
                    self.installing = false;
                    if let Err(message) = result {
                        let canceled = !self.restarting && self.stop.load(Ordering::Relaxed);
                        self.restarting = false;
                        if canceled {
                            self.note("Update canceled.", false)
                        } else {
                            self.note(message, true);
                            self.offer = false;
                            self.settings.updates.app_tag.clear();
                            self.settings.updates.app_last = 0;
                            self.persist();
                        }
                    } else {
                        self.exit_after_update = true;
                    }
                }
                Event::AppChecked(result) => {
                    if let Some(stop) = self.app_check.take() {
                        self.app_note = "";
                        if !stop.load(Ordering::Relaxed) {
                            self.settings.updates.app_last = updater::now();
                            if let Some(tag) = result {
                                self.settings.updates.app_tag = tag;
                                if !self.app_available() {
                                    self.app_note = "Up to date";
                                }
                            } else {
                                self.app_note = "Check failed";
                            }
                            self.persist();
                        }
                    }
                }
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
                Event::PreviewPrepared => {
                    // A video preview with sound can finish after the separate
                    // audio attempts. Use it without downloading another track.
                    if self.waveform_failed()
                        && self
                            .media
                            .as_ref()
                            .is_some_and(|m| m.details.plan.ready.get().is_some())
                    {
                        self.waveform = None;
                    }
                    self.start_waveform();
                }
                Event::Waveform(task, levels)
                    if self
                        .wave_stop
                        .as_ref()
                        .is_some_and(|active| Arc::ptr_eq(active, &task)) =>
                {
                    self.wave_stop = None;
                    self.waveform = Some(levels);
                }
                Event::Tile(i, f) if !self.busy || self.installing => {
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
        only_frames && self.playing
    }
}
impl Drop for App {
    fn drop(&mut self) {
        if let Some(stop) = &self.app_check {
            stop.store(true, Ordering::Relaxed);
        }
        self.stop_update();
        self.cancel();
        self.stop_preview();
        // Only wait during shutdown. Release every temporary preview, even
        // when the user closes the window in the middle of the transfer.
        self.film = None;
        self.stop_waveform();
        for worker in self.preview_workers.drain(..) {
            let _ = worker.join();
        }
    }
}
