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
            ..Default::default()
        }
    }
    pub fn direct(&mut self, url: &str, size: Option<u64>) {
        if size.is_some_and(|n| n <= LIMIT) {
            self.file = Some(FilePlan {
                url: url.into(),
                format: None,
                downloader: false,
                original: true,
            })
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
    fn load(&self, d: f64, info: Option<&str>, stop: &AtomicBool) -> Option<Asset> {
        let dir = tempfile::Builder::new()
            .prefix("kitclip-preview-")
            .tempdir()
            .ok()?;
        let path = dir.path().join("source.mp4");
        if self.downloader || fetch(&self.url, &path, LIMIT, 12, stop).is_none() {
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
            cmd.current_dir(dir.path()).args([
                "--no-simulate",
                "--quiet",
                "--no-progress",
                "--no-continue",
                "--force-overwrites",
                "--no-mtime",
                "--retries",
                "0",
                "--max-filesize",
                &LIMIT.to_string(),
                "--limit-rate",
                "6M",
                "-f",
                id,
                "-o",
                "source.mp4",
            ]);
            run_info(&mut cmd, info?, stop, Some(Duration::from_secs(16)), |_| {}).ok()?;
        }
        if !(1..=LIMIT).contains(&path.metadata().ok()?.len()) {
            return None;
        }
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
