use super::local_tests::wait_until;
use super::*;
use crate::media::h3::Rotation::{Deg0, Deg90, Deg180, Deg270};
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
       "-show_entries","stream=codec_name,width,height,r_frame_rate,avg_frame_rate,nb_read_frames,pix_fmt,sample_rate,channels,duration,sample_aspect_ratio:stream_side_data=rotation","-of","json"])
       .arg(path).output().unwrap();
    assert!(output.status.success());
    let info: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let streams = info["streams"].as_array().unwrap();
    let video = &streams[0];
    assert_eq!(video["width"], width);
    assert_eq!(video["height"], height);
    assert_eq!(video["sample_aspect_ratio"], "1:1");
    assert_eq!(video["codec_name"], "h264");
    assert!(!video["side_data_list"].as_array().is_some_and(|items| {
        items
            .iter()
            .any(|s| s["rotation"].as_f64().unwrap_or(0.) != 0.)
    }));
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
        if size == "1920x1080" {
            app.set_h3_rotation(Deg90);
            app.advanced.name = "Rotated portrait".into();
            let rotated =
                media::local::export(&path, &media, app.options(), dir.path(), &stop, |_| {})
                    .unwrap();
            verify_target(&rotated, 704, 1248, n, audio);
        }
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
    assert_eq!(s.app.h3_rotation(), Some(Deg0));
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
        for angle in [Deg0, Deg90, Deg180, Deg270] {
            let control = s.ui.bounds(Rotate(angle)).unwrap();
            assert!(control.right() <= s.ui.bounds(H3).unwrap().right());
            s.activate(s.ui.hit(control.cx(), control.cy()));
            assert_eq!(s.app.h3_rotation(), Some(angle));
            assert_eq!(s.app.options().advanced.h3, Some(angle));
            assert_eq!(h3::frames(s.app.to - s.app.from), 124);
        }
        s.activate(Rotate(Deg90));
        s.activate(Length(h3::Length::Five));
        view::render(&mut c, &mut s.ui, &s.app);
        let rotation = s.ui.bounds(Rotate(Deg0)).unwrap();
        let duration = s.ui.bounds(Length(h3::Length::Five)).unwrap();
        assert_eq!((rotation.x, rotation.w), (duration.x, duration.w));
        assert!(duration.y > rotation.bottom());
        assert!(duration.bottom() < s.ui.bounds(Edit(Name)).unwrap().y);
        assert!(s.ui.bounds(Edit(Name)).unwrap().bottom() < s.ui.bounds(Choose).unwrap().y);
        assert!(s.ui.bounds(MoveRange).unwrap().bottom() < s.ui.track.y);
        c.save(&format!("target/native-h3-{name}.png"));
        s.activate(Length(h3::Length::Five));
        assert!(s.app.locked_length().is_none());
        view::render(&mut c, &mut s.ui, &s.app);
    }
    s.ui.focus = Handle(false);
    s.key_with_modifiers(VK_RIGHT, false, false);
    assert_eq!(h3::frames(s.app.to - s.app.from), 141);
    s.activate(Reset);
    assert_eq!(s.app.from, 0.);
    assert_eq!(s.app.to, 345. / 24.);
    s.activate(H3);
    assert!(s.app.h3_rotation().is_none());
    assert!(s.app.options().advanced.h3.is_none());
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

fn first_corner(path: &Path) -> [u8; 3] {
    // Decode raw pixels without applying orientation tags. A correct player
    // must not need to know about a display matrix to see the requested turn.
    let frame = crate::process::command("ffmpeg")
        .unwrap()
        .args(["-v", "error", "-nostdin", "-noautorotate", "-i"])
        .arg(path)
        .args([
            "-vf",
            "crop=16:16:32:32",
            "-an",
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(frame.status.success());
    frame.stdout[0..3].try_into().unwrap()
}

#[test]
#[ignore = "uses synthetic four-color video and bundled tools"]
fn offline_h3_rotation_pixels() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corners.mp4");
    let status = crate::process::command("ffmpeg")
        .unwrap()
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            concat!(
                "color=red:s=320x192:r=24,drawbox=160:0:160:96:lime:t=fill,",
                "drawbox=0:96:160:96:blue:t=fill,drawbox=160:96:160:96:white:t=fill"
            ),
            "-t",
            "3",
            "-threads",
            "1",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    let phone = dir.path().join("phone.mp4");
    let status = crate::process::command("ffmpeg")
        .unwrap()
        .args(["-nostdin", "-v", "error", "-display_rotation", "90", "-i"])
        .arg(&path)
        .args(["-c", "copy"])
        .arg(&phone)
        .status()
        .unwrap();
    assert!(status.success());
    let stop = AtomicBool::new(false);
    let win = Window::create(isolated(dir.path())).unwrap();
    for (source, phone_turn) in [(&path, 0), (&phone, 3)] {
        win.state.borrow_mut().open_video(source.to_owned());
        wait_until(&win, |a| a.frame.is_some());
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        assert!(!s.app.h3());
        s.activate(H3);
        let media = s.app.media.as_ref().unwrap().clone();
        for (i, angle) in [Deg0, Deg90, Deg180, Deg270].into_iter().enumerate() {
            let net = (i + phone_turn) % 4;
            let target = [[255, 0, 0], [0, 0, 255], [255, 255, 255], [0, 255, 0]][net];
            let (w, h) = if net % 2 == 0 { (320, 192) } else { (192, 320) };
            s.activate(Rotate(angle));
            s.app.advanced.name = format!("turn-{phone_turn}-{i}");
            let out =
                media::local::export(source, &media, s.app.options(), dir.path(), &stop, |_| {})
                    .unwrap();
            verify_target(&out, w, h, 56, false);
            let c = Canvas::new(320, 320, 96);
            c.frame(
                crate::paint::r(0, 0, 320, 320),
                s.app.frame.as_ref().unwrap(),
                s.app.h3_rotation().unwrap(),
            );
            let [_, r, g, b] = c.pixel(95, 95).to_be_bytes();
            for corner in [[r, g, b], first_corner(&out)] {
                assert!(
                    corner.iter().zip(target).all(|(v, e)| v.abs_diff(e) < 12),
                    "source={phone_turn}, rotation={angle:?}, got {corner:?}, expected {target:?}"
                );
            }
        }
    }
}

#[test]
#[ignore = "local synthetic patterns only, requires bundled media tools"]
fn offline_h3_locked_timeline() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = synthetic(dir.path(), "320x192", "24", "18", true);
    let win = Window::create(isolated(dir.path())).unwrap();
    win.state.borrow_mut().open_video(path.clone());
    wait_until(&win, |a| a.frame.is_some());
    let mut state = win.state.borrow_mut();
    let s = &mut *state;
    s.app.from = 2.;
    s.app.to = 12.;
    s.activate(H3);
    s.layout();
    let dpi = unsafe { GetDpiForWindow(win.hwnd) };
    let point = |x: i32, y: i32| (px(x, dpi) | (px(y, dpi) << 16)) as isize;
    let stop = AtomicBool::new(false);
    for (preset, n) in h3::Length::ALL.into_iter().zip([124, 141, 175, 192]) {
        let button = s.ui.bounds(Length(preset)).unwrap();
        s.activate(s.ui.hit(button.cx(), button.cy()));
        s.layout();
        assert_eq!(s.app.locked_length(), Some(preset));
        assert!(s.ui.bounds(Handle(true)).is_none());
        let t = s.ui.track;
        // Start in the unselected area, then cross both edges.
        let press = point(t.x + 10, t.cy());
        s.pointer(WM_LBUTTONDOWN, press);
        assert_eq!(s.ui.down, MoveRange);
        assert_eq!(s.app.from, 0.);
        s.layout();
        let left = s.ui.bounds(MoveRange).unwrap();
        s.pointer(WM_MOUSEMOVE, point(t.right() + 12, t.cy()));
        s.pointer(WM_LBUTTONUP, point(t.right() + 12, t.cy()));
        s.layout();
        let right = s.ui.bounds(MoveRange).unwrap();
        assert!(right.cx() > left.cx());
        assert!((s.app.to - 18.).abs() < 1e-6);
        assert_eq!(h3::frames(s.app.to - s.app.from), n);
        // Existing selection and badge both preserve the grab point.
        let start = s.app.from;
        let grab = point(t.right() - 18, t.cy());
        s.pointer(WM_LBUTTONDOWN, grab);
        assert!((s.app.from - start).abs() < 1e-6);
        s.pointer(WM_MOUSEMOVE, point(t.cx(), t.cy()));
        s.pointer(WM_LBUTTONUP, point(t.cx(), t.cy()));
        assert!(s.app.from < start);
        s.layout();
        let tag = s.ui.bounds(MoveRange).unwrap();
        s.pointer(WM_LBUTTONDOWN, point(tag.cx(), tag.cy()));
        s.pointer(WM_LBUTTONUP, point(t.x, tag.cy()));
        assert_eq!(s.app.from, 0.);
        s.layout();
        s.key_with_modifiers(VK_END, false, false);
        assert!((s.app.to - 18.).abs() < 1e-6);
        s.range(false, 10.);
        assert!((s.app.to - 10.).abs() < 1e-6);
        s.range(true, 2.);
        assert_eq!(s.app.from, 2.);
        let opts = s.app.options();
        let source = s.app.media.as_ref().unwrap();
        assert_eq!(h3::check(source, &opts).unwrap(), n);
        let output = media::local::export(&path, source, opts, dir.path(), &stop, |_| {}).unwrap();
        verify_target(&output, 320, 192, n, true);
    }
    s.activate(Reset);
    assert!(s.app.locked_length().is_none());
    s.activate(Length(h3::Length::Seven));
    s.activate(H3);
    assert_eq!((s.app.from, s.app.to), (2., 12.));
    assert!(s.app.locked_length().is_none());
    s.app.media.as_mut().unwrap().duration = Some(6.);
    s.app.from = 0.;
    s.app.to = 6.;
    s.activate(H3);
    s.layout();
    assert!(s.ui.bounds(Length(h3::Length::Six)).is_some());
    assert!(s.ui.bounds(Length(h3::Length::Seven)).is_none());
    s.activate(Length(h3::Length::Eight));
    assert!(s.app.locked_length().is_none());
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
    app.set_h3_rotation(Deg270);
    app.set_length(Some(h3::Length::Six));
    app.set_range(true, 2.5);
    let output = media::download(&media, app.options(), dir.path(), &stop, |_| {}).unwrap();
    assert_eq!(output.file_name().unwrap(), "Test target_H3.mp4");
    verify_target(&output, 192, 320, 141, true);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
