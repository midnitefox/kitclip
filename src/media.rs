use crate::process::{command, run, tool};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use url::Url;
use windows_sys::Win32::Storage::FileSystem::MoveFileW;

#[derive(Debug, Clone, Serialize)]
pub struct Media {
    #[serde(skip)]
    pub url: String,
    pub title: String,
    pub creator: String,
    pub source: String,
    pub thumbnail: Option<String>,
    pub preview: Option<String>,
    pub preview_muted: bool,
    pub duration: Option<f64>,
    #[serde(skip)]
    pub frame_interval: Option<f64>,
    pub heights: Vec<u64>,
    pub audio_only: bool,
    pub silent: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Range {
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    #[default]
    Auto,
    Mp4,
    Mkv,
    Flac,
    Wav,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Advanced {
    pub name: String,
    pub container: Container,
    pub fast_cut: bool,
    #[serde(skip)]
    pub h3: Option<h3::Rotation>,
    pub metadata: bool,
    pub rate: u16,
    pub retries: Option<u8>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Options {
    pub format: Format,
    pub quality: u64,
    pub clip: Option<Range>,
    #[serde(default)]
    pub advanced: Advanced,
}

pub use crate::clip::web_url;
pub mod h3;
pub mod local;

fn ytdlp() -> Result<Command, String> {
    let mut cmd = command("yt-dlp")?;
    cmd.args([
        "--ignore-config",
        "--no-playlist",
        "--playlist-items",
        "1",
        "--no-warnings",
        "--encoding",
        "utf-8",
        "--socket-timeout",
        "15",
        "--no-color",
        "--windows-filenames",
    ]);
    for (name, engine) in [("qjs", "quickjs"), ("node", "node")] {
        if let Some(runtime) = tool(name) {
            cmd.args(["--js-runtimes", &format!("{engine}:{}", runtime.display())]);
            break;
        }
    }
    if let Some(ffmpeg) = tool("ffmpeg") {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    }
    Ok(cmd)
}

fn seconds(value: f64) -> Option<f64> {
    (value.is_finite() && value > 0.0).then_some(value)
}

fn describe(url: String, info: &Value) -> Result<Media, String> {
    if info["is_live"] == true || info["live_status"] == "is_upcoming" {
        return Err(
            "This is a live or upcoming stream. Try the recording once it’s available.".into(),
        );
    }
    let text = |key: &str| info[key].as_str().unwrap_or_default().trim().to_owned();
    let formats = info["formats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut heights: Vec<_> = formats
        .iter()
        .filter(|f| f["vcodec"] != "none")
        .filter_map(|f| f["height"].as_u64())
        .filter(|n| *n > 0)
        .collect();
    heights.sort_unstable_by(|a, b| b.cmp(a));
    heights.dedup();
    let audio_only = info["vcodec"] == "none" && heights.is_empty();
    let silent = info["acodec"] == "none" && formats.iter().all(|f| f["acodec"] == "none");
    let preview_format = formats
        .iter()
        .filter(|f| {
            matches!(f["protocol"].as_str(), Some("http" | "https"))
                && (audio_only || f["vcodec"] != "none")
                && matches!(
                    f["ext"].as_str(),
                    Some("mp4" | "webm" | "mp3" | "m4a" | "ogg" | "wav" | "opus")
                )
        })
        .max_by_key(|f| {
            let height = f["height"].as_u64().unwrap_or(0);
            (
                f["acodec"] != "none",
                height <= 720,
                f["ext"] == "mp4",
                f["vcodec"].as_str().is_some_and(|v| v.starts_with("avc")),
                height,
            )
        });
    let preview_muted = !silent && preview_format.is_some_and(|f| f["acodec"] == "none");
    let preview = preview_format
        .and_then(|f| f["url"].as_str())
        .and_then(web_url);
    let host = Url::parse(&url)
        .ok()
        .and_then(|u| u.host_str().map(String::from))
        .unwrap_or_default();
    let source = match text("extractor_key").as_str() {
        "" | "Generic" => host.trim_start_matches("www.").to_owned(),
        "Youtube" => "YouTube".into(),
        "Twitter" => "X / Twitter".into(),
        s => s.to_owned(),
    };
    let creator = ["uploader", "channel", "artist", "creator"]
        .into_iter()
        .map(text)
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    let title = text("title");
    Ok(Media {
        url,
        source,
        creator,
        title: if title.is_empty() {
            "Untitled".into()
        } else {
            title
        },
        thumbnail: web_url(&text("thumbnail")),
        preview,
        preview_muted,
        heights,
        audio_only,
        silent,
        duration: info["duration"].as_f64().and_then(seconds),
        frame_interval: None,
    })
}

pub fn inspect(input: &str, stop: &AtomicBool) -> Result<Media, String> {
    let _guard = crate::updater::MEDIA.read().unwrap();
    let url = web_url(input).ok_or("Paste an HTTP or HTTPS link without embedded credentials.")?;
    let mut cmd = ytdlp()?;
    cmd.args([
        "--dump-json",
        "--no-progress",
        "--extractor-retries",
        "1",
        "--",
        &url,
    ]);
    let mut metadata = None;
    run(&mut cmd, stop, Some(Duration::from_secs(55)), |line| {
        if metadata.is_none()
            && line.starts_with('{')
            && let Ok(value) = serde_json::from_str::<Value>(line)
        {
            metadata = Some(describe(url.clone(), &value));
        }
    })?;
    let mut media = metadata.ok_or("No media found. Try a direct link to a video or post.")??;
    // Generic direct-file links often have no duration in the extractor result.
    if media.duration.is_none()
        && let Some(preview) = &media.preview
        && let Ok(mut probe) = command("ffprobe")
    {
        probe.args([
            "-v",
            "error",
            "-protocol_whitelist",
            "http,https,tcp,tls",
            "-rw_timeout",
            "6500000",
            "-show_entries",
            "format=duration:stream=codec_type",
            "-of",
            "json",
            preview,
        ]);
        let mut result = String::new();
        if run(&mut probe, stop, Some(Duration::from_secs(10)), |line| {
            result.push_str(line)
        })
        .is_ok()
            && let Ok(value) = serde_json::from_str::<Value>(&result)
        {
            media.duration = value["format"]["duration"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .and_then(seconds);
            if let Some(tracks) = value["streams"].as_array() {
                media.audio_only = !tracks.iter().any(|s| s["codec_type"] == "video");
                media.silent = !tracks.iter().any(|s| s["codec_type"] == "audio");
            }
        }
    }
    Ok(media)
}

fn validate_clip(media: &Media, range: Range) -> Result<(), String> {
    let Range { start, end } = range;
    let duration = media
        .duration
        .ok_or("The duration is unknown. Use the full file instead.")?;
    if !start.is_finite()
        || !end.is_finite()
        || start < 0.
        || end <= start
        || end > duration + 0.001
        || end - start < 0.009
    {
        return Err("Select a valid start and end time.".into());
    }
    Ok(())
}

fn configure(cmd: &mut Command, media: &Media, opt: &Options) -> Result<(), String> {
    let height = opt.quality;
    let extra = &opt.advanced;
    if extra.metadata {
        cmd.arg("--embed-metadata");
    }
    // FFmpeg handles ranged downloads itself, outside yt-dlp's transfer controls.
    if opt.clip.is_none() {
        if extra.rate != 0 {
            if ![1, 2, 5, 10, 25].contains(&extra.rate) {
                return Err("Select an available speed limit.".into());
            }
            cmd.args(["--limit-rate", &format!("{}M", extra.rate)]);
        }
        if let Some(retries) = extra.retries {
            if retries > 10 {
                return Err("Choose at most 10 retries.".into());
            }
            let count = retries.to_string();
            cmd.args(["--retries", &count, "--fragment-retries", &count]);
        }
    }
    match opt.format {
        Format::Audio => {
            if media.silent {
                return Err("This source has no audio track.".into());
            }
            cmd.args(["-f", "ba/b", "-x"]);
            match extra.container {
                Container::Auto => {
                    if ![128, 192, 320].contains(&height) {
                        return Err("Select an audio quality.".into());
                    }
                    cmd.args([
                        "--audio-format",
                        "mp3",
                        "--audio-quality",
                        &format!("{height}K"),
                    ]);
                }
                Container::Flac => {
                    cmd.args(["--audio-format", "flac"]);
                }
                Container::Wav => {
                    cmd.args(["--audio-format", "wav"]);
                }
                _ => return Err("Choose an audio format.".into()),
            }
        }
        Format::Video => {
            if media.audio_only {
                return Err("This source only contains audio.".into());
            }
            let container = match extra.container {
                Container::Auto => None,
                Container::Mp4 => Some("mp4"),
                Container::Mkv => Some("mkv"),
                _ => return Err("Choose a video format.".into()),
            };
            if let Some(container) = container {
                cmd.args([
                    "--merge-output-format",
                    container,
                    "--remux-video",
                    container,
                ]);
            }
            if height != 0 {
                if !media.heights.contains(&height) {
                    return Err("Select an available resolution.".into());
                }
                cmd.args([
                    "-f",
                    &format!("bv[height={height}]+ba/b[height={height}]/bv[height={height}]"),
                ]);
            }
        }
    }
    if let Some(Range { start, end }) = opt.clip {
        validate_clip(media, Range { start, end })?;
        // YouTube's direct streams can hang on FFmpeg range requests.
        // Prefer its seekable HLS segments at the selected resolution.
        if media.source == "YouTube" {
            cmd.args(["-S", "res,proto:m3u8,vcodec:h264,acodec:aac"]);
        }
        if !extra.fast_cut || opt.format == Format::Audio {
            cmd.arg("--force-keyframes-at-cuts");
        }
        cmd.args([
            "--download-sections",
            &format!("*{start:.3}-{end:.3}"),
            "--downloader-args",
            "ffmpeg_i:-rw_timeout 15000000 -timeout 15000000",
            "--downloader-args",
            if extra.h3.is_some() {
                "ffmpeg_o:-threads 2 -preset veryfast -crf 12"
            } else {
                "ffmpeg_o:-threads 2"
            },
        ]);
    }
    cmd.args([
        "--no-simulate",
        "--no-overwrites",
        "--newline",
        "--progress",
        "--progress-delta",
        "0.25",
        "--progress-template",
        "download:STEP %(progress._percent_str)s",
        "--print",
        "after_move:FILE %(filepath)j",
        "-o",
        "media.%(ext)s",
        "--",
        &media.url,
    ]);
    Ok(())
}

fn filename(media: &Media, options: &Options, extension: &str) -> String {
    // The optional name never becomes an output template or a filesystem path.
    let custom = options.advanced.name.trim();
    let raw = if custom.is_empty() {
        &media.title
    } else {
        custom
            .rsplit_once('.')
            .filter(|(_, ext)| ext.eq_ignore_ascii_case(extension))
            .map(|(stem, _)| stem)
            .unwrap_or(custom)
    };
    let title: String = raw
        .chars()
        .take(90)
        .map(|c| {
            if c.is_control()
                || r#"<>:"/\|?*"#.contains(c)
                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = title.trim_matches([' ', '.']);
    let reserved = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let prefix = if name.is_empty()
        || matches!(
            reserved.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || ((reserved.starts_with("COM") || reserved.starts_with("LPT"))
            && reserved.chars().count() == 4)
    {
        "Kitclip - "
    } else {
        ""
    };
    let section = options
        .clip
        .filter(|_| custom.is_empty())
        .map(|r| format!(" [{:.2}-{:.2}]", r.start, r.end))
        .unwrap_or_default();
    let suffix = if options.advanced.h3.is_some() {
        "_H3"
    } else {
        ""
    };
    format!("{prefix}{name}{section}{suffix}")
}

// MoveFileW fails on an existing path, including races with another instance.
fn move_unique(from: &Path, folder: &Path, stem: &str, ext: &str) -> Result<PathBuf, String> {
    let wide = |s: &OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<_>>();
    let src = wide(from.as_os_str());
    for n in 0..10000 {
        let suffix = if n == 0 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let dest = folder.join(format!("{stem}{suffix}.{ext}"));
        let dst = wide(dest.as_os_str());
        // SAFETY: both UTF-16 buffers remain valid and NUL-terminated for the call.
        if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } != 0 {
            return Ok(dest);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::AlreadyExists {
            return Err(format!("Couldn’t save the file. {e}"));
        }
    }
    Err("Too many copies of this file already exist.".into())
}

pub fn download(
    media: &Media,
    opts: Options,
    folder: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(f64) + Send,
) -> Result<PathBuf, String> {
    let _guard = crate::updater::MEDIA.read().unwrap();
    if opts.advanced.h3.is_some() {
        h3::check(media, &opts)?;
    }
    if (opts.clip.is_some()
        || opts.format == Format::Audio
        || opts.advanced.metadata
        || opts.advanced.container != Container::Auto)
        && (tool("ffmpeg").is_none() || tool("ffprobe").is_none())
    {
        return Err("FFmpeg and ffprobe are required for these download options.".into());
    }
    let mut cmd = ytdlp()?;
    configure(&mut cmd, media, &opts)?;
    let stage = tempfile::Builder::new()
        .prefix(".kitclip-")
        .tempdir_in(folder)
        .map_err(|e| format!("Choose a writable download folder. {e}"))?;
    cmd.current_dir(stage.path());
    let mut saved = None;
    run(&mut cmd, stop, None, |line| {
        if let Some(raw) = line.strip_prefix("STEP ")
            && let Ok(n) = raw.trim_end_matches('%').trim().parse::<f64>()
        {
            progress(n.clamp(0., 100.) * if opts.advanced.h3.is_some() { 0.5 } else { 1. });
        } else if let Some(raw) = line.strip_prefix("FILE ") {
            saved = serde_json::from_str::<PathBuf>(raw).ok();
        }
    })?;
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    let path = saved.ok_or("yt-dlp didn’t return a file. Try another format.")?;
    let ext = path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "mp4"
            | "webm"
            | "mkv"
            | "m4a"
            | "mp3"
            | "ogg"
            | "ogv"
            | "opus"
            | "wav"
            | "flac"
            | "mov"
            | "avi"
            | "m4v"
            | "ts"
            | "m2ts"
            | "mpeg"
            | "mpg"
            | "flv"
            | "aac"
            | "wmv"
            | "3gp"
            | "asf"
            | "mka"
            | "wma"
            | "weba"
    ) {
        return Err("The source didn’t return a recognized media file.".into());
    }
    let file = stage.path().join(format!("media.{ext}"));
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err("The download was empty. Try another quality or time range.".into());
    }
    if opts.advanced.h3.is_some() {
        // yt-dlp has already sought to the requested time. Encode only the
        // temporary download, and retain the original range in the name.
        return h3::export(&file, 0., media, &opts, folder, stop, |n| {
            progress(50. + n * 0.5)
        });
    }
    move_unique(&file, folder, &filename(media, &opts, &ext), &ext)
}
