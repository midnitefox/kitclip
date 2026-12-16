use super::*;
use crate::media::{Format, Range};
use std::{sync::atomic::Ordering, thread, time::Duration};

#[test]
fn urls_preserve_queries_and_do_not_use_a_platform_allowlist() {
    for host in [
        "youtu.be",
        "www.facebook.com",
        "instagram.com",
        "tiktok.com",
        "twitter.com",
        "x.com",
        "other.example",
    ] {
        let url = format!("https://{host}/video?id=234&start=12#test");
        assert_eq!(media::web_url(&url), Some(url));
    }
    for input in [
        "file://example.org/video.mp4",
        "--exec",
        "javascript:void(0)",
        "https://name:pass@site.test",
        "https://site.test/\n",
    ] {
        assert!(media::web_url(input).is_none());
    }
}

#[test]
fn default_theme_and_folder() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("settings.json");
    let mut settings = Settings::read(&path);
    assert!(matches!(settings.theme, Color::Dark));
    assert!(settings.folder.is_absolute());
    settings.theme = Color::Light;
    settings.folder = folder.path().to_path_buf();
    fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
    assert!(matches!(Settings::read(&path).theme, Color::Light));
    assert_eq!(Settings::read(&path).folder, folder.path());
}

#[test]
fn imports_previous_preferences_only_on_first_launch() {
    let dir = tempfile::tempdir().unwrap();
    let previous = dir.path().join("previous.json");
    let current = dir.path().join("settings.json");
    let mut prefs = Settings {
        theme: Color::Light,
        folder: dir.path().join("My clips"),
        night: None,
        updates: Default::default(),
    };
    let original = serde_json::to_vec(&prefs).unwrap();
    fs::write(&previous, &original).unwrap();
    let imported = Settings::load(&current, &previous);
    assert!(matches!(imported.theme, Color::Light));
    assert_eq!(Settings::read(&current).folder, prefs.folder);
    prefs.theme = Color::Mocha;
    fs::write(&current, serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(matches!(
        Settings::load(&current, &previous).theme,
        Color::Mocha
    ));
    assert_eq!(fs::read(&previous).unwrap(), original);
}

pub(crate) fn duration(path: &Path) -> f64 {
    let result = process::command("ffprobe")
        .unwrap()
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}
fn fixture() -> String {
    std::env::var("KITCLIP_FIXTURE").expect("Start via node tests/media.cjs")
}

#[test]
#[ignore = "requires yt-dlp and FFmpeg, invoked by tests/media.cjs"]
fn fixture_video_audio_and_cancellation() {
    let stop = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let media = media::inspect(&fixture(), &stop).unwrap();
    assert_eq!(media.duration, Some(12.));
    let mut opts = Options {
        format: Format::Video,
        quality: 0,
        clip: None,
        advanced: Default::default(),
    };
    let download = |options| media::download(&media, options, folder.path(), &stop, |_| {});
    let video = download(opts.clone()).unwrap();
    let full = duration(&video);
    assert!((full - 12.).abs() < 0.1);
    let copy = download(opts.clone()).unwrap();
    assert_ne!(video, copy);
    assert_eq!(fs::read(copy).unwrap(), fs::read(video).unwrap());
    opts.format = Format::Audio;
    opts.quality = 192;
    opts.clip = Some(Range {
        start: 1.2,
        end: 3.7,
    });
    let audio = download(opts.clone()).unwrap();
    let part = duration(&audio);
    println!("Full video {full:.3}s, MP3 clip {part:.3}s");
    assert_eq!(audio.extension().unwrap(), "mp3");
    assert!((part - 2.5).abs() < 0.12);
    opts.clip = Some(Range { start: 4., end: 3. });
    assert!(download(opts.clone()).is_err());
    opts.clip = None;
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(Duration::from_millis(170));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(download(opts).unwrap_err(), "Canceled");
    });
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 3);
}

#[test]
#[ignore = "requires yt-dlp and FFmpeg, invoked by tests/media.cjs"]
fn fixture_advanced_downloads() {
    let stop = AtomicBool::new(false);
    let folder = tempfile::tempdir().unwrap();
    let source = media::inspect(&fixture(), &stop).unwrap();
    let save = |value| {
        let options: Options = serde_json::from_value(value).unwrap();
        media::download(&source, options, folder.path(), &stop, |_| {}).unwrap()
    };
    let mkv = save(json!({"format":"video","quality":0,"advanced":{
        "container":"mkv","name":"Review: test.mkv","metadata":true,"rate":5,"retries":3
    }}));
    assert_eq!(mkv.file_name().unwrap(), "Review_ test.mkv");
    assert_eq!(mkv.parent().unwrap(), folder.path());
    let info = process::command("ffprobe")
        .unwrap()
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=format_name:format_tags=title",
            "-of",
            "json",
        ])
        .arg(&mkv)
        .output()
        .unwrap();
    let parsed: Value = serde_json::from_slice(&info.stdout).unwrap();
    assert!(
        parsed["format"]["format_name"]
            .as_str()
            .unwrap()
            .contains("matroska")
    );
    assert_eq!(parsed["format"]["tags"]["title"], source.title);
    println!("MKV container, sanitized name and embedded title passed");
    let fast = save(
        json!({"format":"video","quality":0,"clip":{"start":0.0,"end":3.0},
        "advanced":{"container":"mp4","fastCut":true,"name":"Short sample"}}),
    );
    assert_eq!(fast.file_name().unwrap(), "Short sample.mp4");
    assert!((duration(&fast) - 3.).abs() < 0.3);
    for format in ["wav", "flac"] {
        let file = save(json!({"format":"audio","quality":0,"advanced":{"container":format}}));
        assert_eq!(file.extension().unwrap(), format);
        assert!((duration(&file) - 12.).abs() < 0.15);
        println!("{format} full audio export passed");
    }
}

#[test]
#[ignore = "uses a public Creative Commons film from Blender Foundation"]
fn youtube_clip() {
    let video = media::inspect(
        "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
        &AtomicBool::new(false),
    )
    .unwrap();
    println!(
        "{} · {:?} seconds · {:?} · preview available {}",
        video.source,
        video.duration,
        video.heights,
        video.preview.is_some()
    );
    assert_eq!(video.source, "YouTube");
    assert!(video.duration.unwrap() > 600.);
    let folder = tempfile::tempdir().unwrap();
    let options = Options {
        format: Format::Video,
        quality: 360,
        advanced: Default::default(),
        clip: Some(Range {
            start: 10.,
            end: 13.,
        }),
    };
    let file = media::download(
        &video,
        options,
        folder.path(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let length = duration(&file);
    let tracks = process::command("ffprobe")
        .unwrap()
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,height",
            "-of",
            "csv=p=0",
        ])
        .arg(&file)
        .output()
        .unwrap();
    let streams = String::from_utf8(tracks.stdout).unwrap();
    println!("Measured {length:.3}s, tracks {streams}");
    assert!(streams.contains("video,360") && streams.contains("audio"));
    assert!((length - 3.).abs() < 0.16);
}
