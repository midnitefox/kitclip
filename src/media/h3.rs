//! MiniMax H3 reference video for ComfyUI. Snap the selection before
//! rendering so the node never needs to discard the end of a finished clip.
use super::{
    Format, Media, Options, Range, command, filename, local, move_unique, run, validate_clip,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Clockwise, relative to the normal display orientation of the source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rotation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub fn swaps_axes(self) -> bool {
        matches!(self, Self::Deg90 | Self::Deg270)
    }
    fn filter(self) -> &'static str {
        match self {
            Self::Deg0 => "",
            Self::Deg90 => "transpose=clock,",
            Self::Deg180 => "hflip,vflip,",
            Self::Deg270 => "transpose=cclock,",
        }
    }
}

pub const FPS: f64 = 24.0;
pub const STEP: f64 = 17.0 / FPS;
// Intersection of the 2–15 s reference window with the 17k+5 frame grid.
pub const MIN: u32 = 56;
pub const MAX: u32 = 345;
// ffprobe reports decimal seconds with six fractional digits. Allow that
// rounding when a previously exported H3 clip is loaded again.
const TIME_EPS: f64 = 1e-6;

/// The labels are rounded. The actual window always spans whole H3 frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Five,
    Six,
    Seven,
    Eight,
}

impl Length {
    pub const ALL: [Self; 4] = [Self::Five, Self::Six, Self::Seven, Self::Eight];

    pub fn label(self) -> &'static str {
        match self {
            Self::Five => "5s",
            Self::Six => "6s",
            Self::Seven => "7s",
            Self::Eight => "8s",
        }
    }

    pub fn seconds(self) -> f64 {
        // Nearest 17k + 5 counts at 24 fps.
        let count = match self {
            Self::Five => 124,
            Self::Six => 141,
            Self::Seven => 175,
            Self::Eight => 192,
        };
        count as f64 / FPS
    }

    pub fn fits(self, total: f64) -> bool {
        total.is_finite() && total + TIME_EPS >= self.seconds()
    }

    pub fn positioned(self, total: f64, start: f64) -> Range {
        let length = self.seconds();
        let start = start.clamp(0., (total - length).max(0.));
        Range {
            start,
            end: (start + length).min(total),
        }
    }
}

pub fn frames(seconds: f64) -> u32 {
    (seconds * FPS).round() as u32
}

pub fn snap(total: f64, first: bool, at: f64, other: f64) -> Option<Range> {
    if !total.is_finite()
        || total + TIME_EPS < MIN as f64 / FPS
        || !at.is_finite()
        || !other.is_finite()
    {
        return None;
    }
    let last = ((((total + TIME_EPS) * FPS).floor() as u32).min(MAX) - 5) / 17;
    let at = at.clamp(0., total);
    let requested = if first { other - at } else { at - other };
    let steps = ((requested * FPS - 5.) / 17.)
        .round()
        .clamp(3., last as f64) as u32;
    let length = (5 + 17 * steps) as f64 / FPS;
    // Hold the opposite marker while resizing. At the limits slide the
    // selection with the dragged marker so a long recording stays navigable.
    let slide = requested < MIN as f64 / FPS || requested > MAX as f64 / FPS;
    let start = if first {
        if slide { at } else { other - length }
    } else if slide {
        at - length
    } else {
        other
    };
    let start = start.clamp(0., (total - length).max(0.));
    Some(Range {
        start,
        end: (start + length).min(total),
    })
}

pub fn check(media: &Media, opts: &Options) -> Result<u32, String> {
    if media.audio_only || opts.format != Format::Video {
        return Err("H3 needs a video track.".into());
    }
    let range = opts.clip.ok_or("Choose a clip for H3.")?;
    validate_clip(media, range)?;
    let n = frames(range.end - range.start);
    if !(MIN..=MAX).contains(&n)
        || n % 17 != 5
        || ((range.end - range.start) - n as f64 / FPS).abs() > TIME_EPS
    {
        return Err("Choose a compatible H3 clip length.".into());
    }
    Ok(n)
}

#[derive(Debug, PartialEq)]
struct Canvas {
    width: u32,
    height: u32,
    picture_w: u32,
    picture_h: u32,
}

fn canvas(video: &Value, rotation: Rotation) -> Result<Canvas, String> {
    let sar = video["sample_aspect_ratio"]
        .as_str()
        .and_then(|s| {
            let (w, h) = s.split_once(':')?;
            let ratio = w.parse::<f64>().ok()? / h.parse::<f64>().ok()?;
            (ratio.is_finite() && ratio > 0.).then_some(ratio)
        })
        .unwrap_or(1.);
    let mut w = video["width"].as_f64().unwrap_or_default() * sar;
    let mut h = video["height"].as_f64().unwrap_or_default();
    if w < 2. || h < 2. {
        return Err("Can’t read the dimensions of this video.".into());
    }
    // FFmpeg auto-rotates phone footage before applying our filters.
    let source_swaps_axes = video["side_data_list"].as_array().is_some_and(|list| {
        list.iter().any(|s| {
            s["rotation"]
                .as_f64()
                .is_some_and(|angle| angle.round().abs() % 180. == 90.)
        })
    });
    if source_swaps_axes != rotation.swaps_axes() {
        std::mem::swap(&mut w, &mut h);
    }
    // 704 is the largest multiple of 32 below the requested 720p ceiling.
    let scale = (704. / w.min(h)).min(1280. / w.max(h)).min(1.);
    let axis = |x: f64| ((x * scale / 32.).round().max(1.) as u32) * 32;
    let (width, height) = (axis(w), axis(h));
    let fit = (width as f64 / w).min(height as f64 / h).min(1.);
    let even = |x: f64| ((x * fit / 2.).round().max(1.) as u32) * 2;
    Ok(Canvas {
        width,
        height,
        picture_w: even(w),
        picture_h: even(h),
    })
}

fn verify(
    path: &Path,
    size: &Canvas,
    n: u32,
    audio: bool,
    stop: &AtomicBool,
) -> Result<(), String> {
    let info = local::probe(path, stop)?;
    let video = local::video_stream(&info)?;
    if video["width"] != size.width
        || video["height"] != size.height
        || video["codec_name"] != "h264"
        || video["pix_fmt"] != "yuv420p"
        || video["avg_frame_rate"] != "24/1"
        || video["r_frame_rate"] != "24/1"
        || video["nb_frames"]
            .as_str()
            .and_then(|v| v.parse::<u32>().ok())
            != Some(n)
    {
        return Err(
            "H3 export did not match the selected frames. Try moving the end earlier.".into(),
        );
    }
    if audio
        && !info["streams"].as_array().is_some_and(|streams| {
            streams.iter().any(|s| {
                s["codec_type"] == "audio"
                    && s["codec_name"] == "aac"
                    && s["sample_rate"] == "32000"
                    && s["channels"] == 2
            })
        })
    {
        return Err("H3 audio could not be verified.".into());
    }
    Ok(())
}

pub fn export(
    path: &Path,
    offset: f64,
    media: &Media,
    opts: &Options,
    folder: &Path,
    stop: &AtomicBool,
    mut progress: impl FnMut(f64) + Send,
) -> Result<PathBuf, String> {
    let n = check(media, opts)?;
    let info = local::probe(path, stop)?;
    let rotation = opts.advanced.h3.ok_or("Select the H3 preset first.")?;
    let size = canvas(local::video_stream(&info)?, rotation)?;
    let audio = info["streams"]
        .as_array()
        .is_some_and(|s| s.iter().any(|s| s["codec_type"] == "audio"));
    let duration = n as f64 / FPS;
    let stage = tempfile::Builder::new()
        .prefix(".kitclip-")
        .tempdir_in(folder)
        .map_err(|_| "Choose a writable save folder.")?;
    let file = stage.path().join("target.mp4");
    let mut cmd = command("ffmpeg")?;
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-v",
        "error",
        "-xerror",
        "-n",
        "-nostats",
        "-progress",
        "pipe:1",
        "-threads",
        "2",
        "-filter_threads",
        "1",
    ]);
    local::input(&mut cmd);
    if offset > 0. {
        cmd.args(["-ss", &format!("{offset:.8}")]);
    }
    cmd.arg("-i").arg(path);
    let vf = format!(
        "fps=24:start_time=0:round=near:eof_action=pass,trim=end_frame={n},{}scale={}:{}:flags=lanczos,setsar=1,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black,format=yuv420p",
        rotation.filter(),
        size.picture_w,
        size.picture_h,
        size.width,
        size.height
    );
    cmd.args([
        "-t",
        &format!("{duration:.8}"),
        "-map",
        "0:V:0",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
        "-vf",
        &vf,
        "-fps_mode",
        "cfr",
        "-c:v",
        "libx264",
        "-threads:v",
        "2",
        "-preset",
        "veryfast",
        "-crf",
        "16",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
    ]);
    if audio {
        cmd.args([
            "-map", "0:a:0", "-c:a", "aac", "-ar", "32000", "-ac", "2", "-b:a", "192k",
        ]);
    }
    cmd.arg(&file);
    run(&mut cmd, stop, None, |line| {
        if let Some(us) = line
            .strip_prefix("out_time_us=")
            .and_then(|s| s.parse::<u64>().ok())
        {
            progress((us as f64 / 10000. / duration).min(99.));
        }
    })
    .map_err(|e| {
        if crate::process::retryable(&e) {
            "Unable to prepare this H3 video. Check the source.".to_string()
        } else {
            e
        }
    })?;
    verify(&file, &size, n, audio, stop)?;
    if stop.load(Ordering::Relaxed) {
        return Err("Canceled".into());
    }
    move_unique(&file, folder, &filename(media, opts, "mp4"), "mp4")
}
