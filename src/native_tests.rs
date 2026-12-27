use super::*;
use crate::{
    Color,
    model::{self, Choice},
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[path = "h3_tests.rs"]
mod h3_tests;
#[path = "local_tests.rs"]
mod local_tests;

fn isolated(dir: &std::path::Path) -> App {
    let config = dir.join("settings.json");
    let mut settings = Preferences::read(&config);
    settings.folder = dir.to_owned();
    App::new(settings, config)
}

#[test]
fn links_times_and_clip_constraints() {
    assert_eq!(
        model::pasted("Watch this (https://x.com/a/status/42?ref=abc).").as_deref(),
        Some("https://x.com/a/status/42?ref=abc")
    );
    assert_eq!(
        model::pasted("Share youtu.be/abc").as_deref(),
        Some("https://youtu.be/abc")
    );
    assert!(model::pasted("file://example.org/video.mp4").is_none());
    assert!(model::pasted("https://user:password@example.org/").is_none());
    assert_eq!(parse_time("01:02:03.45"), Some(3723.45));
    assert_eq!(time(3723.45), "01:02:03.45");
    assert!(parse_time("1:86").is_none());
    assert!(parse_time("NaN").is_none());
}

// Regenerate the static Explorer icon from the same vector paths used for
// the live window and taskbar. An ICO entry with size zero means 256 pixels.
#[test]
#[ignore = "updates the checked-in Windows resource"]
fn shell_icon() {
    let _engine = Engine::start().unwrap();
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let mut ico = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut pixels = vec![];
    let header = 6 + sizes.len() * 16;
    for size in sizes {
        let c = Canvas::new(size, size, 96);
        c.logo(0, 0, size, Color::Dark);
        c.save("target/fox-icon.png");
        let png = fs::read("target/fox-icon.png").unwrap();
        ico.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(((pixels.len() + header) as u32).to_le_bytes());
        pixels.extend(png);
    }
    ico.extend(pixels);
    fs::write("ui/kitclip.ico", ico).unwrap();
}

#[test]
#[ignore = "render README screenshots with the example thumbnail"]
fn readme_screenshots() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut app = isolated(dir.path());
    // Only the public screenshots use a display label in place of a real path.
    app.settings.folder = PathBuf::from("Downloads");
    let pixels = fs::read("target/sample.bgra").unwrap();
    assert_eq!(pixels.len(), 640 * 360 * 4);
    app.url = "https://example.org/summer.mp4".into();
    app.media = Some(crate::media::Media {
        url: app.url.clone(),
        details: Default::default(),
        title: "A summer evening in the mountains".into(),
        creator: "Outdoor Films".into(),
        source: "example.org".into(),
        thumbnail: None,
        preview: Some(app.url.clone()),
        preview_muted: false,
        duration: Some(210.89),
        frame_interval: None,
        heights: vec![1080, 720, 360],
        audio_only: false,
        silent: false,
    });
    app.frame = Some(crate::preview::Frame {
        pixels,
        w: 640,
        h: 360,
        at: None,
    });
    // The README demo is a still image used as a video fixture.
    for tile in &mut app.tiles {
        *tile = app.frame.clone();
    }
    app.set_range(false, 125.);
    app.set_range(true, 35.);
    let mut ui = Ui::default();
    let mut c = Canvas::new(1024, 740, 96);
    for (color, name) in [
        (Color::Dark, "dark"),
        (Color::Light, "light"),
        (Color::Mocha, "mocha"),
    ] {
        app.settings.theme = color;
        view::render(&mut c, &mut ui, &app);
        assert!(ui.bounds(Download).is_some());
        for id in [Download, Reset] {
            check_center(&c, &ui, id);
        }
        c.save(&format!("target/demo-{name}.png"));
    }
}

// Check the rendered glyphs, including each half of the icon/text buttons.
// Hit rectangles alone do not catch differences in Windows font bearings.
fn check_center(c: &Canvas, ui: &Ui, id: Hit) {
    let b = ui.bounds(id).unwrap();
    let dpi = c.dpi;
    let green = |x, y| (c.pixel(x, y) >> 8) as u8;
    let bg = green(px(b.x + 8, dpi), px(b.y + 4, dpi));
    let (mut left, mut right) = (c.width, 0);
    let mut rows = [(c.height, 0); 2];
    let pair = matches!(id, Folder | Paste | OpenFile);
    for x in px(b.x + 4, dpi)..px(b.right() - 4, dpi) {
        let part = usize::from(pair && x >= px(b.x + 32, dpi));
        for y in px(b.y + 4, dpi)..px(b.bottom() - 4, dpi) {
            if green(x, y).abs_diff(bg) > 65 {
                left = left.min(x);
                right = right.max(x + 1);
                rows[part].0 = rows[part].0.min(y);
                rows[part].1 = rows[part].1.max(y + 1);
            }
        }
    }
    let scale = dpi as f32 / 96.;
    let dx = ((left + right) as f32 - (b.x + b.right()) as f32 * scale) / 2.;
    assert!(
        left < right && dx.abs() <= 1.,
        "{id:?} at {dpi} dpi, horizontal offset {dx}"
    );
    for &(top, bottom) in &rows[..=usize::from(pair)] {
        let dy = ((top + bottom) as f32 - (b.y + b.bottom()) as f32 * scale) / 2.;
        assert!(
            top < bottom && dy.abs() <= 1.,
            "{id:?} at {dpi} dpi, vertical offset {dy}"
        );
    }
}

#[test]
fn native_themes_window_and_controls() {
    let start = Instant::now();
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let window = Window::create(isolated(dir.path())).unwrap();
    println!(
        "Hidden window and first complete frame in {:?}",
        start.elapsed()
    );
    let hwnd = window.hwnd;
    unsafe {
        assert_eq!(IsWindowVisible(hwnd), 0);
        assert_eq!(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION, 0);
        let (w, h) = window_area(hwnd);
        let mut bounds = RECT::default();
        GetWindowRect(hwnd, &mut bounds);
        assert_eq!(
            (w, h),
            (bounds.right - bounds.left, bounds.bottom - bounds.top)
        );
        let mut limits = MINMAXINFO::default();
        SendMessageW(hwnd, WM_GETMINMAXINFO, 0, (&raw mut limits) as isize);
        assert!(limits.ptMaxSize.x > 0 && limits.ptMaxSize.y > 0);
    }
    let mut state = window.state.borrow_mut();
    let s = &mut *state;
    for (color, name) in [
        (Color::Dark, "dark"),
        (Color::Light, "light"),
        (Color::Mocha, "mocha"),
    ] {
        s.activate(Theme(color));
        s.icons();
        assert!(s.icons.iter().all(|i| !i.is_null()));
        let logo = Canvas::new(256, 256, 96);
        logo.logo(0, 0, 256, color);
        assert_eq!(logo.pixel(10, 10) >> 24, 0);
        assert_eq!(logo.pixel(128, 103) >> 24, 255);
        logo.save(&format!("target/fox-{name}.png"));
        assert_eq!(Preferences::read(&s.app.config).theme, color);
        for (w, h, dpi) in [
            (MIN_W, MIN_H, 96),
            (1024, 740, 96),
            (1024, 740, 106),
            (1024, 740, 120),
            (1024, 740, 144),
            (1024, 740, 168),
            (1024, 740, 192),
            (1280, 800, 120),
        ] {
            let mut c = Canvas::new(px(w, dpi), px(h, dpi), dpi);
            view::render(&mut c, &mut s.ui, &s.app);
            for id in [Folder, Settings, Paste, OpenFile, Minimize, Maximize, Close] {
                check_center(&c, &s.ui, id);
            }
            if w == 1024 && dpi == 120 && color == Color::Dark {
                c.save("target/native-125.png");
            }
            assert_eq!(c.pixel(1, 1), 0xff000000 | color.colors().bg);
            assert_eq!(hit_test(&s.ui, 110, 18, w, h), HTCAPTION);
            assert_eq!(hit_test(&s.ui, 2, 2, w, h), HTTOPLEFT);
            assert_eq!(hit_test(&s.ui, w - 1, h - 1, w, h), HTBOTTOMRIGHT);
            for id in [
                Minimize,
                Maximize,
                Close,
                More,
                ThemeSwitch,
                Edit(Link),
                OpenFile,
                Choose,
                Select(Choice::Quality),
                Paste,
            ] {
                let b = s.ui.bounds(id).unwrap();
                assert_eq!(s.ui.hit(b.cx(), b.cy()), id);
                if id == Maximize {
                    assert_eq!(hit_test(&s.ui, b.cx(), b.cy(), w, h), HTMAXBUTTON);
                }
            }
            assert!(s.ui.bounds(More).unwrap().bottom() < s.ui.bounds(Choose).unwrap().y);
            if w == 1024 && dpi == 96 {
                c.save(&format!("target/native-{name}.png"));
            }
            if color == Color::Dark && w == MIN_W {
                c.save("target/native-small.png");
            }
        }
    }
    s.activate(ThemeSwitch);
    assert_eq!(s.app.settings.theme, Color::Light);
    assert_eq!(Preferences::read(&s.app.config).night, Some(Color::Mocha));
    s.activate(ThemeSwitch);
    assert_eq!(s.app.settings.theme, Color::Mocha);
    s.activate(Theme(Color::Dark));
    s.ui.change_page(true, false);
    let mut c = Canvas::new(1024, 740, 96);
    view::render(&mut c, &mut s.ui, &s.app);
    assert!(s.ui.max_scroll > 0);
    c.save("target/native-advanced.png");
    s.scroll(900);
    view::render(&mut c, &mut s.ui, &s.app);
    assert_eq!(s.ui.scroll, s.ui.max_scroll);
    assert!(s.ui.bounds(Select(Choice::Retries)).is_some());
    c.save("target/native-scroll.png");
    s.ui.change_page(false, false);
    view::render(&mut c, &mut s.ui, &s.app);
    s.activate(Select(Choice::Quality));
    view::render(&mut c, &mut s.ui, &s.app);
    assert!(s.ui.bounds(Item(0)).is_some());
    s.key(VK_ESCAPE);
    s.activate(Audio);
    s.activate(Select(Choice::Quality));
    s.key(VK_DOWN);
    s.key(VK_RETURN);
    assert_eq!(s.app.options().quality, 320);
    s.activate(Video);
    s.activate(Settings);
    view::render(&mut c, &mut s.ui, &s.app);
    assert!(s.ui.bounds(Paste).is_none());
    c.save("target/native-settings.png");
    for id in [Daily, AutoInstall, KeepPrevious, Channel(true), CheckUpdate] {
        let b = s.ui.bounds(id).expect("update controls");
        assert_eq!(s.ui.hit(b.cx(), b.cy()), id);
    }
    s.activate(Channel(true));
    s.activate(AutoInstall);
    let saved = Preferences::read(&s.app.config);
    assert!(saved.updates.nightly && !saved.updates.install);
    s.key(VK_ESCAPE);
    assert!(!s.ui.modal);
    assert_eq!(window_command(Maximize, true), Some(SC_RESTORE));
    assert_eq!(window_command(Maximize, false), Some(SC_MAXIMIZE));
    assert_eq!(window_command(Minimize, false), Some(SC_MINIMIZE));
    assert_eq!(window_command(Close, false), Some(SC_CLOSE));
    s.layout();
    s.begin_edit(Link);
    assert!(!s.edit.is_null());
    unsafe {
        SetWindowTextW(s.edit, wide("testing edit").as_ptr());
    }
    assert_eq!(s.value(), "testing edit");
    s.key(VK_ESCAPE);
    assert!(s.app.url.is_empty());
    for field in [Start, End] {
        s.begin_edit(field);
        unsafe {
            assert_ne!(GetWindowLongPtrW(s.edit, GWL_STYLE) as i32 & ES_CENTER, 0);
            let mut rect = RECT::default();
            GetWindowRect(s.edit, &mut rect);
            let mut origin = POINT::default();
            ClientToScreen(hwnd, &mut origin);
            let dpi = GetDpiForWindow(hwnd);
            let b = s.ui.editor;
            let dx = rect.left + rect.right - 2 * origin.x - px(b.x, dpi) - px(b.right(), dpi);
            let dy = rect.top + rect.bottom - 2 * origin.y - px(b.y, dpi) - px(b.bottom(), dpi);
            assert!(dx.abs() <= 1 && dy.abs() <= 1);
        }
        s.key(VK_ESCAPE);
    }
    drop(state);
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        for (id, expected) in [
            (Minimize, SC_MINIMIZE),
            (Maximize, SC_MAXIMIZE),
            (Close, SC_CLOSE),
        ] {
            let b = window.state.borrow().ui.bounds(id).unwrap();
            let pt = (px(b.cx(), dpi) | (px(b.cy(), dpi) << 16)) as isize;
            if id == Maximize {
                let mut p = POINT {
                    x: px(b.cx(), dpi),
                    y: px(b.cy(), dpi),
                };
                ClientToScreen(hwnd, &mut p);
                let screen = (p.x & 65535 | p.y << 16) as isize;
                assert_eq!(
                    SendMessageW(hwnd, WM_NCHITTEST, 0, screen),
                    HTMAXBUTTON as isize
                );
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTMAXBUTTON as usize, screen);
            } else {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 0, pt);
            }
            SendMessageW(hwnd, WM_LBUTTONUP, 0, pt);
            let mut msg = MSG::default();
            assert_ne!(
                PeekMessageW(&mut msg, hwnd, WM_SYSCOMMAND, WM_SYSCOMMAND, PM_REMOVE),
                0
            );
            assert_eq!(msg.wParam, expected as usize);
        }
        assert_eq!(IsWindowVisible(hwnd), 0);
    }
}

#[test]
#[ignore = "local FFmpeg video via tests/media.cjs"]
fn fixture_native_window() {
    native_clip(false);
}

#[test]
#[ignore = "uses GitHub and a disposable copy of the bundled tools via tests/media.cjs"]
fn live_native_update_retry() {
    let expected = std::fs::canonicalize("target/updater-qa/test-app/bin").unwrap();
    assert_eq!(crate::updater::bin().canonicalize().unwrap(), expected);
    native_clip(true);
}

fn native_clip(retry: bool) {
    use crate::model::Event;
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let a = isolated(dir.path());
    let win = Window::create(a).unwrap();
    let url = std::env::var("KITCLIP_FIXTURE").unwrap();
    if retry {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        s.app.url = url.clone();
        s.app
            .sink
            .send(Event::Loaded(Err(crate::process::SITE_CHANGED.into())));
        s.app.pump();
        s.layout();
        let b = s.ui.bounds(UpdateRetry).expect("link update action");
        s.activate(s.ui.hit(b.cx(), b.cy()));
        assert!(s.app.busy && s.app.updating == Some(Request::Retry));
    } else {
        win.state
            .borrow_mut()
            .app
            .inspect(&format!("Watch this ({url})"));
    }
    let deadline = Instant::now() + Duration::from_secs(65);
    let mut downloading = false;
    let mut preview = false;
    loop {
        assert!(Instant::now() < deadline, "timed out");
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, win.hwnd, 0, 0, PM_REMOVE) != 0 {
                win.dispatch(&msg);
            }
        }
        {
            let mut s = win.state.borrow_mut();
            s.app.pump();
            assert!(!s.app.error, "{}", s.app.status);
            if !s.app.busy && !s.app.loading && !downloading {
                assert_eq!(s.app.duration(), 12.);
                if !preview {
                    s.app.media.as_mut().unwrap().preview_muted = true;
                    s.activate(Play);
                    preview = true;
                } else if s.app.frame.is_some() {
                    s.app.stop_preview();
                    s.layout();
                    let t = s.ui.track;
                    for (first, percent) in [(true, 20), (false, 50)] {
                        s.ui.down = Handle(first);
                        s.drag(t.x + t.w * percent / 100, t.cy());
                    }
                    s.ui.down = Blank;
                    assert!((s.app.from - 2.4).abs() < 0.04 && (s.app.to - 6.).abs() < 0.04);
                    if retry {
                        let s = &mut *s;
                        assert_eq!(s.app.url, url);
                        assert!(!s.app.settings.updates.version.is_empty());
                        s.app.advanced.name = "kitclip-retry".into();
                        s.app
                            .sink
                            .send(Event::Finished(Err(crate::process::EXTRACTOR_ERROR.into())));
                        s.app.pump();
                        let mut c = Canvas::new(1024, 740, 96);
                        view::render(&mut c, &mut s.ui, &s.app);
                        c.save("target/native-retry.png");
                        let b = s.ui.bounds(UpdateRetry).expect("clip update action");
                        s.activate(s.ui.hit(b.cx(), b.cy()));
                        assert!(s.app.busy && s.app.updating == Some(Request::Retry));
                    } else {
                        s.activate(Download);
                    }
                    downloading = true;
                }
            }
            if let Some(path) = &s.app.saved {
                if retry {
                    assert!(path.starts_with(dir.path()));
                    assert!(
                        path.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .contains("kitclip-retry")
                    );
                    assert!(!s.app.audio);
                }
                let measured = crate::tests::duration(path);
                assert!((measured - 3.6).abs() < 0.15);
                println!("Native preview decoded and saved a {measured:.3}s timeline clip");
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "synthetic timeline and queue on loopback"]
fn fixture_filmstrip_and_queue() {
    use local_tests::wait_until;
    let _engine = Engine::start().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let win = Window::create(isolated(tmp.path())).unwrap();
    let link = std::env::var("KITCLIP_FIXTURE").unwrap();
    win.state.borrow_mut().app.inspect(&link);
    wait_until(&win, |a| a.tiles.iter().all(Option::is_some));
    let dpi = unsafe { GetDpiForWindow(win.hwnd) };
    let point = |x: i32, y: i32| (px(x, dpi) | (px(y, dpi) << 16)) as isize;
    {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        assert!(
            s.app.tiles[0].as_ref().unwrap().pixels != s.app.tiles[10].as_ref().unwrap().pixels
        );
        s.app.media.as_mut().unwrap().details.heat = (0..80)
            .map(|i| {
                (
                    i as f64 * 0.15,
                    (i + 1) as f64 * 0.15,
                    1. / (1. + (i as f64 - 59.).abs() * 0.2),
                )
            })
            .collect();
        s.app.set_range(true, 2.);
        s.app.set_range(false, 6.);
        s.layout();
        let h = s.ui.bounds(Handle(false)).unwrap();
        s.pointer(WM_MOUSEMOVE, point(h.cx(), h.cy()));
    }
    // A hidden HWND immediately receives WM_MOUSELEAVE from Windows.
    // Pump worker notifications without dispatching that synthetic leave.
    let start = Instant::now();
    loop {
        let mut state = win.state.borrow_mut();
        state.app.pump();
        assert_eq!(
            state.app.target,
            Some(crate::preview::Seek { at: 6., end: true })
        );
        if state.app.still.is_some() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        assert_eq!(s.app.frame.as_ref().unwrap().w, 640);
        let cached = s
            .app
            .media
            .as_ref()
            .unwrap()
            .details
            .plan
            .ready
            .get()
            .expect("expected a local preview for a small MP4");
        assert!(cached.path.is_file());
        let last = s.app.still.as_ref().unwrap().as_ref().unwrap();
        let reference = crate::process::command("ffmpeg")
            .unwrap()
            .args([
                "-v",
                "error",
                "-ss",
                "5.96",
                "-i",
                &link,
                "-frames:v",
                "1",
                "-vf",
                "scale=640:360,format=bgra",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(reference.status.success());
        assert!(
            last.pixels == reference.stdout,
            "end preview should be the last included frame"
        );
        let mut c = Canvas::new(1024, 740, 96);
        s.app.settings.folder = PathBuf::from("Downloads");
        view::render(&mut c, &mut s.ui, &s.app);
        c.save("target/quick-qa/film.png");
        let at = s.app.target.unwrap();
        s.app.hover(None);
        s.app.hover(Some(at));
        assert!(
            s.app
                .still
                .as_ref()
                .and_then(Option::as_ref)
                .is_some_and(|f| f.pixels == reference.stdout),
            "a repeated hover should render synchronously"
        );
        s.app.inspect(&link.replace("synthetic.mp4", "playlist"));
        assert!(s.app.still.is_none());
        assert!(s.app.tiles.iter().all(Option::is_none));
    }
    wait_until(&win, |a| !a.loading);
    {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        assert_eq!(s.app.queue.len(), 2);
        assert!(
            s.app
                .queue
                .iter()
                .all(|r| r.media.as_ref().is_some_and(|m| m.details.size.is_some()))
        );
        let mut c = Canvas::new(1024, 740, 96);
        view::render(&mut c, &mut s.ui, &s.app);
        c.save("target/quick-qa/queue.png");
        s.app.settings.folder = tmp.path().to_owned();
        s.activate(Download);
    }
    wait_until(&win, |a| !a.busy);
    let s = win.state.borrow();
    assert!(
        s.app
            .queue
            .iter()
            .all(|r| r.saved.as_ref().is_some_and(|p| p.is_file()))
    );
    assert_ne!(s.app.queue[0].saved, s.app.queue[1].saved);
}
