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
    let started = std::time::Instant::now();
    let media = media::inspect(&fixture(), &stop).unwrap();
    println!("Read direct link in {:?}", started.elapsed());
    assert_eq!(media.duration, Some(12.));
    let mut opts = Options {
        format: Format::Video,
        quality: 0,
        clip: None,
        advanced: Default::default(),
    };
    let download = |options| media::download(&media, options, folder.path(), &stop, |_| {});
    let started = std::time::Instant::now();
    let video = download(opts.clone()).unwrap();
    println!("Saved in {:?}", started.elapsed());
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
        // Give cancellation a deterministic in-flight transfer on fast PCs.
        let mut delayed = media.clone();
        delayed.url = delayed.url.replace("synthetic.mp4", "slow.mp4");
        assert_eq!(
            media::download(&delayed, opts, folder.path(), &stop, |_| {}).unwrap_err(),
            "Canceled"
        );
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

#[test]
#[ignore = "synthetic loopback extractor test"]
fn fixture_extractor_reuse() {
    use std::{sync::Arc, time::Instant};
    let stop = Arc::new(AtomicBool::new(false));
    let input = fixture().replace("synthetic.mp4", "synthetic");
    let t = Instant::now();
    let cold = media::inspect(&input, &stop).unwrap();
    println!("Cold extractor {:?}", t.elapsed());
    assert!(cold.details.info.is_some());
    let warm = media::source::warm();
    thread::sleep(Duration::from_secs(3));
    let t = Instant::now();
    let source = media::source::lookup(&input, &stop, Some(warm)).unwrap();
    println!("Warm extractor {:?}", t.elapsed());
    assert_eq!(source.duration, Some(12.));
    let folder = tempfile::tempdir().unwrap();
    for clip in [None, Some(Range { start: 1., end: 4. })] {
        let opts = Options {
            format: Format::Video,
            quality: 0,
            clip,
            advanced: Default::default(),
        };
        let mut stages = vec![];
        let saved =
            media::download(&source, opts, folder.path(), &stop, |s| stages.push(s.0)).unwrap();
        println!("Stages {stages:?}");
        assert!(!stages.iter().any(|s| s.starts_with("Refreshing")));
        assert!(stages.iter().any(|s| s.contains('%')));
        assert!((duration(&saved) - if clip.is_some() { 3. } else { 12. }).abs() < 0.2);
    }
}

#[test]
fn batch_links_and_replay_selection() {
    let links = batch::links(
        "https://example.org/a\r\nhttps://example.org/b https://example.org/a file:///unsafe",
    );
    assert_eq!(links, ["https://example.org/a", "https://example.org/b"]);
    assert!(batch::playlist("https://example.org/playlist?list=1"));
    let dir = tempfile::tempdir().unwrap();
    let mut app = model::App::new(Settings::read(&dir.path().join("a")), dir.path().join("a"));
    let m=media::describe("https://example.org/video".into(),&json!({"duration":120.0,"formats":[{"height":4320,"filesize":10000000,"vcodec":"av01"}],"heatmap":[{"start_time":20,"end_time":23,"value":0.2},{"start_time":115,"end_time":119,"value":1.0}]})).unwrap();
    assert_eq!(m.heights, [4320]);
    app.media = Some(m);
    app.to = 120.;
    app.jump();
    assert_eq!((app.from, app.to), (90., 120.));
    assert_eq!(
        app.media.as_ref().unwrap().estimate(&app.options()),
        Some(2500000)
    );
    app.from = 40.;
    app.to = 45.;
    app.jump();
    assert_eq!(app.to - app.from, 5.);
    assert!(app.from <= 117. && app.to >= 117.);
}

#[test]
#[ignore = "synthetic loopback, validates temporary video cleanup"]
fn fixture_release_preview_on_exit() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("preferences.json");
    let mut app = model::App::new(Settings::read(&cfg), cfg);
    app.inspect(&fixture());
    let start = std::time::Instant::now();
    let path = loop {
        app.pump();
        if let Some(asset) = app.media.as_ref().and_then(|m| m.details.plan.ready.get()) {
            break asset.path.clone();
        }
        assert!(
            !app.error && start.elapsed() < Duration::from_secs(8),
            "{}",
            app.status
        );
        thread::sleep(Duration::from_millis(10));
    };
    assert!(path.is_file());
    app.media.as_mut().unwrap().preview_muted = true;
    app.preview(true);
    drop(app);
    assert!(
        !path.exists(),
        "a worker retained the temporary source after exit"
    );
}
