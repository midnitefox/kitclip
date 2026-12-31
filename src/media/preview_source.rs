//! Only one source is resident per selection. Prefer publisher storyboards,
//! otherwise spool a bounded, progressive stream once for repeated local seeks.
use super::*;
use crate::{
    model::{Event, Notify},
    preview::{CELLS, Frame},
};
use std::{
    fs,
    sync::{Arc, OnceLock},
};
const LIMIT: u64 = 40 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct Plan {
    sheets: Option<Sheets>,
    file: Option<FilePlan>,
    audio: Vec<FilePlan>,
    pub ready: Arc<OnceLock<Arc<Asset>>>,
}
#[derive(Debug)]
pub struct Asset {
    _dir: tempfile::TempDir,
    pub path: PathBuf,
    pub original: bool,
    pub short_side: u64,
}
#[derive(Clone, Debug)]
struct FilePlan {
    url: String,
    // The downloader retains the per-extractor request context.
    format: Option<String>,
    downloader: bool,
    original: bool,
}
#[derive(Clone, Debug)]
struct Sheets {
    columns: usize,
    rows: usize,
    w: usize,
    h: usize,
    pages: Vec<(String, f64)>,
    fps: f64,
}
impl Sheets {
    fn parse(f: &Value, d: f64) -> Option<Self> {
        if f["ext"] != "mhtml" || f["has_drm"] == true {
            return None;
        }
        let dim = |k: &str, lo, hi| {
            f[k].as_u64()
                .filter(|n| (lo..=hi).contains(n))
                .map(|n| n as usize)
        };
        let (columns, rows) = (dim("columns", 1, 32)?, dim("rows", 1, 32)?);
        let (w, h) = (dim("width", 32, 512)?, dim("height", 18, 320)?);
        if w * h * columns * rows > 3_000_000 {
            return None;
        }
        let fps = seconds(f["fps"].as_f64()?)?;
        let parts = f["fragments"].as_array()?;
        if parts.is_empty() || parts.len() > 128 {
            return None;
        }
        let pages = parts
            .iter()
            .map(|p| {
                Some((
                    web_url(p["url"].as_str()?)?,
                    seconds(p["duration"].as_f64()?)?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        if pages.iter().map(|p| p.1).sum::<f64>() < 0.95 * d {
            return None;
        }
        Some(Self {
            columns,
            rows,
            w,
            h,
            pages,
            fps,
        })
    }
    fn location(&self, at: f64) -> Option<(usize, usize)> {
        let mut offset = at;
        for (page, (_, duration)) in self.pages.iter().enumerate() {
            if offset < *duration {
                let cell = ((offset * self.fps) as usize).min(self.columns * self.rows - 1);
                return Some((page, cell));
            }
            offset -= duration;
        }
        None
    }
    fn page(&self, url: &str, stop: &AtomicBool) -> Option<Vec<u8>> {
        let dir = tempfile::tempdir().ok()?;
        let image = dir.path().join("sheet.jpg");
        fetch(url, &image, 4 * 1024 * 1024, 4, stop)?;
        let raw = dir.path().join("pixels");
        let mut cmd = command("ffmpeg").ok()?;
        cmd.args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "image2,jpeg_pipe,png_pipe,webp_pipe",
            "-i",
        ])
        .arg(image)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={}:{}", self.w * self.columns, self.h * self.rows),
            "-pix_fmt",
            "bgra",
            "-threads",
            "1",
            "-f",
            "rawvideo",
        ])
        .arg(&raw);
        run(&mut cmd, stop, Some(Duration::from_secs(3)), |_| {}).ok()?;
        let pixels = fs::read(raw).ok()?;
        (pixels.len() == self.w * self.h * self.columns * self.rows * 4).then_some(pixels)
    }
    fn paint(&self, d: f64, missing: &mut Vec<usize>, sink: &Notify, stop: &AtomicBool) {
        let mut loaded = None;
        let mut pixels = vec![];
        let mut count = 0;
        // Limit remote work even when the source is hours long.
        for &i in &missing.clone() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Some((page, cell)) = self.location(d * (i as f64 + 0.5) / CELLS as f64) else {
                continue;
            };
            if loaded != Some(page) {
                if count == CELLS {
                    break;
                }
                let Some(data) = self.page(&self.pages[page].0, stop) else {
                    break;
                };
                pixels = data;
                loaded = Some(page);
                count += 1;
            }
            let start =
                (cell / self.columns * self.h * self.columns + cell % self.columns) * self.w * 4;
            let mut data = Vec::with_capacity(self.w * self.h * 4);
            for y in 0..self.h {
                let p = start + y * self.columns * self.w * 4;
                data.extend_from_slice(&pixels[p..p + self.w * 4]);
            }
            sink.send(Event::Tile(
                i,
                Frame {
                    w: self.w as i32,
                    h: self.h as i32,
                    pixels: data,
                    at: None,
                },
            ));
            missing.retain(|k| *k != i);
        }
    }
}

fn fetch(url: &str, path: &Path, max: u64, timeout: u64, stop: &AtomicBool) -> Option<()> {
    let mut cmd = crate::updater::command(&crate::updater::system_tool("curl.exe").ok()?);
    cmd.args([
        "-q",
        "--globoff",
        "--silent",
        "--fail",
        "--location",
        "--proto",
        "=http,https",
        "--proto-redir",
        "=http,https",
        "--max-redirs",
        "4",
        "--connect-timeout",
        "4",
        "--max-time",
        &timeout.to_string(),
        "--limit-rate",
        "6M",
        "--max-filesize",
        &max.to_string(),
        "--output",
    ])
    .arg(path)
    .arg(url);
    run(
        &mut cmd,
        stop,
        Some(Duration::from_secs(timeout + 1)),
        |_| {},
    )
    .ok()?;
    (1..=max)
        .contains(&path.metadata().ok()?.len())
        .then_some(())
}

impl Plan {
    pub fn from_info(info: &Value, preview: Option<&str>, duration: f64) -> Self {
        let formats = info["formats"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let audio = audio_plan(info, duration);
        let sheets = formats
            .iter()
            .filter_map(|f| Sheets::parse(f, duration))
            .min_by_key(|s| {
                (
                    s.pages.len() > 2,
                    s.pages.len().div_ceil(2).min(CELLS),
                    s.w.abs_diff(160),
                )
            });
        if sheets.is_some() {
            return Self {
                sheets,
                audio,
                ..Default::default()
            };
        }
        let chosen = info["url"].as_str().and_then(web_url);
        let progressive = |f: &&Value| {
            matches!(f["protocol"].as_str(), Some("https" | "http"))
                && f["vcodec"] != "none"
                && f["acodec"] != "none"
                && f["has_drm"] != true
                && matches!(f["ext"].as_str(), Some("mp4" | "webm"))
                && f["filesize"].as_u64().is_none_or(|b| b <= LIMIT)
        };
        let candidates = || formats.iter().filter(progressive);
        let tiktok = info["extractor_key"]
            .as_str()
            .is_some_and(|k| k.starts_with("TikTok"));
        let selected =
            candidates().find(|f| f["url"].as_str().and_then(web_url).as_ref() == chosen.as_ref());
        let sd = candidates().find(|f| f["format_id"] == "sd" && duration > 60.);
        let fallback =
            candidates().find(|f| f["url"].as_str().and_then(web_url).as_deref() == preview);
        let file = sd.or(selected).or(fallback).and_then(|f| {
            let url = f["url"].as_str().and_then(web_url)?;
            let original = Some(&url) == chosen.as_ref() && !info["requested_formats"].is_array();
            Some(FilePlan {
                url,
                format: f["format_id"].as_str().map(str::to_owned),
                downloader: tiktok,
                original,
            })
        });
        Self {
            file,
            audio,
            ..Default::default()
        }
    }
    pub fn has_audio_stream(&self) -> bool {
        !self.audio.is_empty()
    }
    pub fn direct(&mut self, url: &str, size: Option<u64>, audio_only: bool) {
        if size.is_some_and(|n| n <= LIMIT) {
            let direct = FilePlan {
                url: url.into(),
                format: None,
                downloader: false,
                original: true,
            };
            if audio_only {
                self.audio = vec![direct];
            } else {
                self.file = Some(direct);
            }
        }
    }
    pub fn prepare(
        &self,
        d: f64,
        info: Option<&str>,
        missing: &mut Vec<usize>,
        sink: &Notify,
        stop: &AtomicBool,
    ) {
        if self.ready.get().is_some() || missing.is_empty() {
            return;
        }
        if let Some(sheet) = &self.sheets {
            sheet.paint(d, missing, sink, stop);
            return;
        }
        if d > 240. || stop.load(Ordering::Relaxed) {
            return;
        }
        if let Some(f) = &self.file
            && let Some(asset) = f.load(d, info, stop)
        {
            let _ = self.ready.set(Arc::new(asset));
        }
    }
}
impl FilePlan {
    fn spool(
        &self,
        info: Option<&str>,
        stop: &AtomicBool,
        audio: bool,
    ) -> Option<(tempfile::TempDir, PathBuf)> {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let prefix = if audio {
            "kitclip-audio-"
        } else {
            "kitclip-preview-"
        };
        let dir = tempfile::Builder::new().prefix(prefix).tempdir().ok()?;
        let path = dir.path().join("source.mp4");
        if self.downloader
            || fetch(&self.url, &path, LIMIT, if audio { 60 } else { 12 }, stop).is_none()
        {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let id = self.format.as_deref()?;
            if !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            {
                return None;
            }
            let _guard = crate::updater::MEDIA.read().ok()?;
            let mut cmd = ytdlp().ok()?;
            if audio {
                cmd.args([
                    "--socket-timeout",
                    "25",
                    "--fragment-retries",
                    "1",
                    "--abort-on-unavailable-fragments",
                ]);
            }
            cmd.current_dir(dir.path()).args([
                "--no-simulate",
                "--quiet",
                "--no-progress",
                "--no-continue",
                "--force-overwrites",
                "--no-mtime",
                "--retries",
                if audio { "1" } else { "0" },
                "--max-filesize",
                &LIMIT.to_string(),
                "--limit-rate",
                "6M",
                "-f",
                id,
                "-o",
                "source.mp4",
            ]);
            run_info(
                &mut cmd,
                info?,
                stop,
                Some(Duration::from_secs(if audio { 75 } else { 16 })),
                |_| {},
            )
            .ok()?;
        }
        if !(1..=LIMIT).contains(&path.metadata().ok()?.len()) {
            return None;
        }
        Some((dir, path))
    }
    fn load(&self, d: f64, info: Option<&str>, stop: &AtomicBool) -> Option<Asset> {
        let (dir, path) = self.spool(info, stop, false)?;
        let data = local::probe(&path, stop).ok()?;
        let duration = data["format"]["duration"]
            .as_str()?
            .parse::<f64>()
            .ok()
            .and_then(seconds)?;
        if (duration - d).abs() > 1.5 {
            return None;
        }
        let video = local::video_stream(&data).ok()?;
        let short_side = video["width"].as_u64()?.min(video["height"].as_u64()?);
        Some(Asset {
            _dir: dir,
            path,
            original: self.original,
            short_side,
        })
    }
}

// Pick a compact copy of the same audio track, independently of export quality.
fn audio_plan(info: &Value, d: f64) -> Vec<FilePlan> {
    let formats = info["formats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let language = info["requested_formats"]
        .as_array()
        .and_then(|f| f.iter().find(|f| f["vcodec"] == "none"))
        .and_then(|f| f["language"].as_str());
    let mut candidates: Vec<_> = formats
        .iter()
        .chain(std::iter::once(info))
        .filter_map(|f| {
            if f["vcodec"] != "none"
                || f["acodec"] == "none"
                || f["has_drm"] == true
                || !matches!(
                    f["protocol"].as_str(),
                    Some("http" | "https" | "http_dash_segments" | "m3u8" | "m3u8_native")
                )
                || !matches!(
                    f["ext"].as_str(),
                    Some("webm" | "m4a" | "mp4" | "ogg" | "opus" | "mp3" | "flac" | "wav")
                )
            {
                return None;
            }
            let bitrate = f["abr"]
                .as_f64()
                .or_else(|| f["tbr"].as_f64())
                .and_then(seconds);
            let size = f["filesize"]
                .as_u64()
                .filter(|v| *v > 0)
                .or_else(|| f["filesize_approx"].as_u64().filter(|v| *v > 0))
                .or_else(|| {
                    bitrate
                        .filter(|_| d > 0.)
                        .map(|rate| (rate * 125. * d) as u64)
                });
            if size.is_some_and(|n| n > LIMIT) {
                return None;
            }
            let url = web_url(f["url"].as_str()?)?;
            let preferred = language.is_none_or(|lang| f["language"] == lang);
            Some((
                (
                    !preferred,
                    size.unwrap_or(u64::MAX),
                    bitrate.unwrap_or(f64::MAX) as u64,
                ),
                FilePlan {
                    url,
                    format: f["format_id"].as_str().map(str::to_owned),
                    downloader: !matches!(f["protocol"].as_str(), Some("http" | "https")),
                    original: false,
                },
            ))
        })
        .collect();
    candidates.sort_by_key(|(key, _)| *key);
    let mut tracks: Vec<FilePlan> = Vec::new();
    for (_, plan) in candidates {
        if plan.downloader && plan.format.is_none() {
            continue;
        }
        if tracks
            .iter()
            .any(|p| p.url == plan.url || (p.format.is_some() && p.format == plan.format))
        {
            continue;
        }
        tracks.push(plan);
        if tracks.len() == 3 {
            break;
        }
    }
    tracks
}

impl Plan {
    pub fn levels(
        &self,
        local_path: Option<&Path>,
        info: Option<&str>,
        d: f64,
        stop: &AtomicBool,
    ) -> Option<Vec<f32>> {
        if let Some(file) = local_path {
            return measure(file, d, stop);
        }
        // Try each distinct track serially. A valid HTTP response can still
        // contain a damaged file, so decoding is part of each attempt.
        for audio in &self.audio {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            if let Some((_temp, path)) = audio.spool(info, stop, true)
                && let Some(levels) = measure(&path, d, stop)
            {
                return Some(levels);
            }
        }
        self.cached_levels(d, stop)
    }
    pub fn cached_levels(&self, d: f64, stop: &AtomicBool) -> Option<Vec<f32>> {
        measure(&self.ready.get()?.path, d, stop)
    }

    // Retry with fresh stream URLs without replacing the user's media,
    // clip selection, playback or export settings.
    pub fn retry_levels(
        &self,
        url: &str,
        info: Option<&str>,
        d: f64,
        stop: &AtomicBool,
    ) -> Option<Vec<f32>> {
        if info.is_some()
            && let Ok(fresh) = source::inspect(url, stop)
            && fresh
                .duration
                .is_some_and(|duration| (duration - d).abs() <= 1.5)
        {
            let plan = &fresh.details.plan;
            let data = fresh.details.info.as_ref().map(|(_, data)| data.as_ref());
            if plan.has_audio_stream() {
                return plan
                    .levels(None, data, d, stop)
                    .or_else(|| self.cached_levels(d, stop));
            }
        }
        if !self.has_audio_stream() && self.ready.get().is_none() && d <= 240. {
            let asset = self.file.as_ref()?.load(d, info, stop)?;
            return measure(&asset.path, d, stop);
        }
        self.levels(None, info, d, stop)
    }
}

// Measure RMS across channels before any downmix (out-of-phase stereo
// should still register). FFmpeg sends only one number per time window.
fn measure(path: &Path, d: f64, stop: &AtomicBool) -> Option<Vec<f32>> {
    const WINDOWS: usize = 8192;
    if stop.load(Ordering::Relaxed) || !d.is_finite() || d <= 0. {
        return None;
    }
    let samples = (d * 48000.).ceil();
    let block = (samples / WINDOWS as f64).ceil().clamp(96., 1_048_576.) as usize;
    let count = (samples / block as f64).ceil() as usize;
    if count == 0 || count > WINDOWS {
        return None;
    }
    let mut cmd = command("ffmpeg").ok()?;
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg,flac,mp3,wav",
        "-t",
        &d.to_string(),
        "-i",
    ])
    .arg(path);
    let filters = format!(
        "aresample=48000:async=1:first_pts=0,asetnsamples=n={block}:p=0,astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=RMS_level,ametadata=mode=print:key=lavfi.astats.Overall.RMS_level:file=-"
    );
    cmd.args([
        "-map", "0:a:0", "-vn", "-sn", "-dn", "-af", &filters, "-f", "null", "-",
    ]);
    let mut levels = Vec::with_capacity(count);
    run(&mut cmd, stop, Some(Duration::from_secs(75)), |line| {
        if levels.len() < count
            && let Some(value) = line.strip_prefix("lavfi.astats.Overall.RMS_level=")
            && let Ok(db) = value.parse::<f32>()
        {
            // Keep linear RMS until the display width and time span per bar are known.
            levels.push(if db.is_finite() {
                10_f32.powf(db.min(0.) / 20.)
            } else {
                0.
            });
        }
    })
    .ok()?;
    if levels.is_empty() {
        return None;
    }
    levels.resize(count, 0.);
    Some(levels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn storyboard_pages_use_source_times_and_reject_invalid_sheets() {
        let mut format = json!({
            "ext":"mhtml","width":80,"height":45,"columns":2,"rows":2,"fps":0.5,
            "fragments":[{"url":"https://example.org/one","duration":8.},{"url":"https://example.org/two","duration":4.}]
        });
        let sheets = Sheets::parse(&format, 12.).unwrap();
        assert_eq!(sheets.location(7.99), Some((0, 3)));
        assert_eq!(sheets.location(8.), Some((1, 0)));
        assert_eq!(sheets.location(11.99), Some((1, 1)));
        format["fragments"][1]["url"] = json!("file:///bad");
        assert!(Sheets::parse(&format, 12.).is_none());
        format["fragments"][1]["url"] = json!("https://example.org/two");
        format["rows"] = json!(0);
        assert!(Sheets::parse(&format, 12.).is_none());
    }
    #[test]
    fn previews_cannot_replace_a_different_export_format() {
        let hd = "https://example.org/high.mp4";
        let mut info = json!({"url":hd,"formats":[
            {"format_id":"sd","url":"https://example.org/small.mp4","ext":"mp4","protocol":"https"},
            {"format_id":"hd","url":hd,"ext":"mp4","protocol":"https"}
        ]});
        let long = Plan::from_info(&info, Some(hd), 100.);
        assert!(!long.file.unwrap().original);
        let short = Plan::from_info(&info, Some(hd), 20.);
        assert!(short.file.unwrap().original);
        info["requested_formats"] = json!([{}, {}]);
        assert!(!Plan::from_info(&info, Some(hd), 20.).file.unwrap().original);
        info["formats"][1]["filesize"] = json!(LIMIT + 1);
        assert!(Plan::from_info(&info, Some(hd), 20.).file.is_none());
    }
}
