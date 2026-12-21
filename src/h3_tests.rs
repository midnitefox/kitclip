use super::local_tests::wait_until;
use super::*;
use crate::media::{self, Container, Format, h3};
use std::{path::Path, sync::atomic::AtomicBool};

#[test]
fn h3_grid_handles_both_ends_and_long_recordings() {
    assert!(h3::snap(2.3, false, 2.3, 0.).is_none());
    for total in [56. / 24., 2.4, 4.95, 10., 15., 50., 7200.] {
        for first in [true, false] {
            for at in [0., 0.3, 4.2, 6., 14.9, 20., total - 1., total] {
                let r = h3::snap(total, first, at, if first { total } else { 0. }).unwrap();
                let n = (r.end - r.start) * 24.;
                assert!((n - n.round()).abs() < 0.000001);
                assert!((56..=345).contains(&(n.round() as u32)));
                assert_eq!(n.round() as u32 % 17, 5);
                assert!(r.start >= 0. && r.end <= total);
            }
        }
    }
    for n in (56..=345).step_by(17) {
        let reported_duration = (n as f64 / 24.0 * 1e6).round() / 1e6;
        let reopened = h3::snap(reported_duration, false, reported_duration, 0.).unwrap();
        assert_eq!(h3::frames(reopened.end - reopened.start), n);
        let range = h3::snap(36., false, 10. + n as f64 / 24., 10.).unwrap();
        assert_eq!(range.start, 10.);
        assert_eq!(h3::frames(range.end - range.start), n);
    }
}

fn synthetic(dir: &Path, size: &str, rate: &str, seconds: &str, audio: bool) -> PathBuf {
    let path = dir.join(format!("Pattern {size}.mp4"));
    let mut cmd = crate::process::command("ffmpeg").unwrap();
    cmd.args([
        "-v",
        "error",
        "-nostdin",
        "-filter_threads",
        "1",
        "-f",
        "lavfi",
        "-i",
        &format!("testsrc2=size={size}:rate={rate}"),
    ]);
    if audio {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=650:sample_rate=48000",
            "-c:a",
            "aac",
        ]);
    }
    let ok = cmd
        .args([
            "-t",
            seconds,
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-preset",
            "ultrafast",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(ok.success());
    path
}

fn verify_target(path: &Path, width: u32, height: u32, n: u32, sound: bool) {
    assert!(path.file_stem().unwrap().to_string_lossy().ends_with("_H3"));
    assert_eq!(path.extension().unwrap(), "mp4");
    let output=crate::process::command("ffprobe").unwrap().args(["-v","error","-threads","1","-count_frames",
       "-show_entries","stream=codec_name,width,height,r_frame_rate,avg_frame_rate,nb_read_frames,pix_fmt,sample_rate,channels,duration,sample_aspect_ratio","-of","json"])
       .arg(path).output().unwrap();
    assert!(output.status.success());
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let streams = info["streams"].as_array().unwrap();
    let video = &streams[0];
    assert_eq!(video["width"], width);
    assert_eq!(video["height"], height);
    assert_eq!(video["sample_aspect_ratio"], "1:1");
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["pix_fmt"], "yuv420p");
    assert_eq!(video["r_frame_rate"], "24/1");
    assert_eq!(video["avg_frame_rate"], "24/1");
    assert_eq!(video["nb_read_frames"], n.to_string());
    assert_eq!(streams.len(), if sound { 2 } else { 1 });
    if sound {
        assert_eq!(streams[1]["codec_name"], "aac");
        assert_eq!(streams[1]["sample_rate"], "32000");
        assert_eq!(streams[1]["channels"], 2);
        let length = streams[1]["duration"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!((length - n as f64 / 24.).abs() < 0.04);
    }
    println!("Decoded {width}x{height}, {n} frames at 24 fps, audio {sound}");
}

#[test]
#[ignore = "requires bundled media tools, uses generated test patterns only"]
fn offline_h3_files() {
    let dir = tempfile::tempdir().unwrap();
    let stop = AtomicBool::new(false);
    for (size, rate, seconds, width, height, n, audio) in [
        ("1920x1080", "30", "3", 1248, 704, 56, true),
        ("1080x1920", "30000/1001", "3", 704, 1248, 56, true),
        ("1080x1080", "25", "2.6", 704, 704, 56, false),
        ("320x180", "24", "16", 320, 192, 345, true),
        ("640x360", "60", "6", 640, 352, 124, true),
    ] {
        let path = synthetic(dir.path(), size, rate, seconds, audio);
        let media = media::local::inspect(&path, &stop).unwrap();
        let mut app = isolated(dir.path());
        app.media = Some(media.clone());
        app.from = 0.12;
        app.to = 0.12 + n as f64 / 24.;
        app.advanced.fast_cut = true;
        app.video_container = Container::Mkv;
        app.toggle_h3();
        let out =
            media::local::export(&path, &media, app.options(), dir.path(), &stop, |_| {}).unwrap();
        verify_target(&out, width, height, n, audio);
        let reopened = media::local::inspect(&out, &stop).unwrap();
        let mut second = isolated(dir.path());
        second.to = reopened.duration.unwrap();
        second.media = Some(reopened.clone());
        second.toggle_h3();
        assert_eq!(h3::check(&reopened, &second.options()).unwrap(), n);
    }
}

#[test]
#[ignore = "requires bundled media tools, uses generated test patterns only"]
fn offline_h3_controls() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = synthetic(dir.path(), "640x360", "30", "18", true);
    let win = Window::create(isolated(dir.path())).unwrap();
    win.state.borrow_mut().open_video(path);
    wait_until(&win, |a| a.frame.is_some());
    let mut state = win.state.borrow_mut();
    let s = &mut *state;
    s.app.settings.folder = PathBuf::from("Downloads");
    s.app.audio = true;
    s.app.audio_container = Container::Flac;
    s.app.advanced.fast_cut = true;
    s.app.advanced.name = "Before".into();
    s.app.from = 2.;
    s.app.to = 7.;
    s.layout();
    let b = s.ui.bounds(H3).unwrap();
    s.activate(s.ui.hit(b.cx(), b.cy()));
    assert!(s.app.h3());
    assert_eq!(s.app.options().format, Format::Video);
    assert_eq!(h3::frames(s.app.to - s.app.from), 124);
    s.app.advanced.name.clear();
    for (width, height, theme, name) in [
        (1024, 740, Color::Dark, "dark"),
        (MIN_W, MIN_H, Color::Light, "small"),
        (1024, 740, Color::Mocha, "mocha"),
    ] {
        s.app.settings.theme = theme;
        let mut c = Canvas::new(width, height, 96);
        view::render(&mut c, &mut s.ui, &s.app);
        assert!(s.ui.bounds(Audio).is_none() && s.ui.bounds(More).is_none());
        assert!(s.ui.bounds(H3).is_some());
        assert!(s.ui.bounds(Edit(Name)).unwrap().bottom() < s.ui.bounds(Choose).unwrap().y);
        c.save(&format!("target/native-h3-{name}.png"));
    }
    s.ui.focus = Handle(false);
    s.key_with_modifiers(VK_RIGHT, false, false);
    assert_eq!(h3::frames(s.app.to - s.app.from), 141);
    s.activate(Reset);
    assert_eq!(s.app.from, 0.);
    assert_eq!(s.app.to, 345. / 24.);
    s.activate(H3);
    assert_eq!((s.app.from, s.app.to), (2., 7.));
    assert_eq!(s.app.options().format, Format::Audio);
    assert_eq!(s.app.options().advanced.container, Container::Flac);
    assert!(s.app.advanced.fast_cut);
    assert_eq!(s.app.advanced.name, "Before");
    s.app.media.as_mut().unwrap().duration = Some(2.);
    s.app.to = 2.;
    s.app.from = 0.;
    s.activate(H3);
    assert!(!s.app.h3() && s.app.error);
}

#[test]
#[ignore = "only the synthetic loopback video from tests/media.cjs"]
fn fixture_h3_download() {
    let dir = tempfile::tempdir().unwrap();
    let url = std::env::var("KITCLIP_FIXTURE").unwrap();
    assert!(url.starts_with("http://127.0.0.1:"));
    let stop = AtomicBool::new(false);
    let media = media::inspect(&url, &stop).unwrap();
    let mut app = isolated(dir.path());
    app.media = Some(media.clone());
    app.from = 1.2;
    app.to = 9.2;
    app.advanced.name = "Test target".into();
    app.toggle_h3();
    let output = media::download(&media, app.options(), dir.path(), &stop, |_| {}).unwrap();
    assert_eq!(output.file_name().unwrap(), "Test target_H3.mp4");
    verify_target(&output, 320, 192, 192, true);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
