//! Windows video files are opened explicitly. Never pass a pasted URL to the
//! file demuxers or a local filename to yt-dlp.
use super::{
    Container, Format, Media, Options, command, filename, move_unique, run, seconds, validate_clip,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub const VIDEO_TYPES: &[&str] = &[
    "mp4", "mov", "mkv", "webm", "avi", "m4v", "mpg", "mpeg", "ts", "mts", "m2ts", "wmv", "flv",
    "3gp", "ogv",
];

pub fn input(cmd: &mut Command) {
    // Only self-contained media. No HLS playlists, concat scripts or HTTP.
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi,mpegts,mpeg,flv,asf,ogg",
    ]);
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub(super) fn probe(path: &Path, stop: &AtomicBool) -> Result<Value, String> {
    let mut cmd = command("ffprobe")?;
    cmd.args(["-v", "error"]);
    input(&mut cmd);
    cmd.args(["-show_entries",concat!("format=duration:stream=codec_type,width,height,duration,codec_name,",
        "avg_frame_rate,r_frame_rate,nb_frames,pix_fmt,sample_aspect_ratio,sample_rate,channels",
        ":stream_disposition=attached_pic:stream_side_data=rotation"),
        "-of","json","-i"]).arg(path);
    let mut data = String::new();
    run(&mut cmd, stop, Some(Duration::from_secs(20)), |s| {
        data.push_str(s)
    })
    .map_err(|e| {
        if e == "Canceled" {
            e
        } else {
            "Couldn’t read this video. The file may be damaged or unsupported.".into()
        }
    })?;
    serde_json::from_str(&data).map_err(|_| "Couldn’t read video information.".into())
}

pub(super) fn video_stream(info: &Value) -> Result<&Value, String> {
    info["streams"]
        .as_array()
        .and_then(|streams| {
            streams
                .iter()
                .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        })
        .ok_or_else(|| "This file has no video track.".into())
}

pub fn inspect(path: &Path, stop: &AtomicBool) -> Result<Media, String> {
    let ext = extension(path);
    if !VIDEO_TYPES.contains(&ext.as_str()) {
        return Err("Open a video file such as MP4, MKV, MOV or WebM.".into());
    }
    if !path.is_absolute() || !path.is_file() {
        return Err("Can’t find that video. Check its location and try again.".into());
    }
    let info = probe(path, stop)?;
    let streams = info["streams"].as_array().ok_or("No media tracks found.")?;
    let video = video_stream(&info)?;
    let duration = |v: &Value| v.as_str()?.parse::<f64>().ok().and_then(seconds);
    let length = duration(&video["duration"])
        .or_else(|| duration(&info["format"]["duration"]))
        .ok_or("Couldn’t determine the video length.")?;
    let frame_interval = video["avg_frame_rate"].as_str().and_then(|s| {
        let (frames, span) = s.split_once('/')?;
        seconds(span.parse::<f64>().ok()? / frames.parse::<f64>().ok()?)
    });
    let title = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let silent = !streams.iter().any(|s| s["codec_type"] == "audio");
    Ok(Media {
        url: String::new(),
        details: super::source::Details {
            local_height: video["height"].as_u64().unwrap_or_default(),
            size: path.metadata().ok().map(|m| m.len()),
            ..Default::default()
        },
        title,
        source: "Local video".into(),
        creator: format!(
            "{} × {}  ·  {}{}",
            video["width"],
            video["height"],
            video["codec_name"]
                .as_str()
                .unwrap_or(&ext)
                .to_ascii_uppercase(),
            if silent { "  ·  No audio" } else { "" }
        ),
        thumbnail: None,
        preview: None,
        preview_muted: false,
        duration: Some(length),
        frame_interval,
        heights: vec![],
        audio_only: false,
        silent,
    })
}

pub fn export(
    path: &Path,
    media: &Media,
    opts: Options,
    folder: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(f64) + Send,
) -> Result<PathBuf, String> {
    let height = if media.details.local_height != 0 {
        media.details.local_height
    } else {
        media.heights.first().copied().unwrap_or_default()
    };
    if opts.format == Format::Video
        && !opts.advanced.fast_cut
        && opts.advanced.h3.is_none()
        && (!media.details.direct || opts.clip.is_some())
        && super::use_nvenc(height, stop)
    {
        let result = encode(path, media, opts.clone(), folder, stop, &mut progress, true);
        if result.is_ok() || stop.load(Ordering::Relaxed) {
            return result;
        }
    }
    encode(path, media, opts, folder, stop, &mut progress, false)
}
fn encode(
    path: &Path,
    media: &Media,
    opts: Options,
    folder: &Path,
    stop: &AtomicBool,
    progress: &mut (impl FnMut(f64) + Send),
    gpu: bool,
) -> Result<PathBuf, String> {
    let remote = media.details.direct;
    if !remote && !path.is_file() {
        return Err("The original video is no longer available.".into());
    }
    if opts.advanced.h3.is_some() {
        return super::h3::export(
            path,
            opts.clip.map_or(0., |r| r.start),
            media,
            &opts,
            folder,
            stop,
            progress,
        );
    }
    if let Some(range) = opts.clip {
        validate_clip(media, range)?;
    }
    let mut cmd = command("ffmpeg")?;
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-n",
        "-loglevel",
        "error",
        "-xerror",
        "-abort_on",
        "empty_output+empty_output_stream",
        "-nostats",
        "-progress",
        "pipe:1",
        "-threads",
        "2",
        "-filter_threads",
        "1",
    ]);
    if remote {
        cmd.args([
            "-protocol_whitelist",
            "http,https,tcp,tls",
            "-rw_timeout",
            "15000000",
        ]);
    } else {
        input(&mut cmd);
    }
    if let Some(range) = opts.clip {
        cmd.args(["-ss", &format!("{:.6}", range.start)]);
    }
    cmd.arg("-i");
    if remote {
        cmd.arg(&media.url);
    } else {
        cmd.arg(path);
    }
    let length = if let Some(range) = opts.clip {
        let length = range.end - range.start;
        cmd.args(["-t", &format!("{length:.6}")]);
        length
    } else {
        media.duration.unwrap_or_default()
    };
    cmd.args([
        "-map_metadata",
        if opts.advanced.metadata { "0" } else { "-1" },
        "-map_chapters",
        "-1",
    ]);
    if remote && opts.advanced.metadata {
        cmd.args(["-metadata", &format!("title={}", media.title)]);
    }
    let copy =
        opts.format == Format::Video && (opts.advanced.fast_cut || (remote && opts.clip.is_none()));
    let ext = match opts.format {
        Format::Video => {
            cmd.args(["-map", "0:V:0", "-map", "0:a?"]);
            if copy {
                // Preserve compressed packets, including the leading keyframe.
                cmd.args(["-c", "copy"]);
                if opts.clip.is_some() {
                    cmd.args(["-avoid_negative_ts", "make_zero"]);
                }
            } else {
                cmd.args(["-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2"]);
                if gpu {
                    cmd.args([
                        "-c:v",
                        "h264_nvenc",
                        "-preset",
                        "p4",
                        "-rc",
                        "vbr",
                        "-cq",
                        "18",
                        "-b:v",
                        "0",
                    ]);
                } else {
                    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"]);
                }
                cmd.args([
                    "-pix_fmt",
                    "yuv420p",
                    "-threads:v",
                    "2",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                ]);
            }
            match opts.advanced.container {
                Container::Auto if copy => match extension(path).as_str() {
                    "mp4" | "m4v" => "mp4",
                    "mov" => "mov",
                    "webm" => "webm",
                    _ => "mkv",
                },
                Container::Auto | Container::Mp4 => "mp4",
                Container::Mkv => "mkv",
                _ => return Err("Choose a video container.".into()),
            }
        }
        Format::Audio => {
            if media.silent {
                return Err("This video has no audio track.".into());
            }
            cmd.args(["-map", "0:a:0", "-vn"]);
            match opts.advanced.container {
                Container::Auto if matches!(opts.quality, 128 | 192 | 320) => {
                    cmd.args(["-c:a", "libmp3lame", "-b:a", &format!("{}k", opts.quality)]);
                    "mp3"
                }
                Container::Flac => {
                    cmd.args(["-c:a", "flac"]);
                    "flac"
                }
                Container::Wav => {
                    cmd.args(["-c:a", "pcm_s16le"]);
                    "wav"
                }
                _ => return Err("Choose an audio format and quality.".into()),
            }
        }
    };
    let stage = tempfile::Builder::new()
        .prefix(".kitclip-")
        .tempdir_in(folder)
        .map_err(|_| "Choose a writable save folder.")?;
    let file = stage.path().join(format!("clip.{ext}"));
    cmd.arg(&file);
    run(&mut cmd, stop, None, |line| {
        if let Some(us) = line
            .strip_prefix("out_time_us=")
            .and_then(|n| n.parse::<u64>().ok())
            && length > 0.
        {
            progress((us as f64 / 10_000. / length).min(99.));
        }
    })
    .map_err(|msg| {
        if !crate::process::retryable(&msg) {
            msg
        } else if copy {
            "Couldn’t copy these tracks. Try MKV or Precise mode.".into()
        } else {
            "Couldn’t export this selection. Check the file and clip range.".into()
        }
    })?;
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    if !file.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err("No frames exported. Try a longer selection.".into());
    }
    move_unique(&file, folder, &filename(media, &opts, ext), ext)
}
