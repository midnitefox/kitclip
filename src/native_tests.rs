use super::*;
use crate::{
    Color,
    model::{self, Choice},
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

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
    let mut app = example_video(dir.path(), fs::read("target/sample.bgra").unwrap());
    // Show the size estimate alongside the selected 90-second duration.
    app.media.as_mut().unwrap().details.size = Some(40_100_000);
    render_examples(&mut app);
    render_timeline_cases(&mut app, true);
}

fn example_video(dir: &std::path::Path, pixels: Vec<u8>) -> App {
    let mut app = isolated(dir);
    app.settings.folder = PathBuf::from("Downloads");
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
    // A reproducible level envelope for layout checks. Actual decoding is
    // verified independently with a synthetic recording in the loopback test.
    app.waveform = Some(
        (0..2048)
            .map(|i| {
                let t = i as f32;
                let envelope = (t * 0.022).sin().abs() * 0.52 + (t * 0.073).cos().abs() * 0.41;
                (0.16 + 0.84 * (t * 12.933).sin().abs()) * envelope
            })
            .collect(),
    );
    app.set_range(false, 125.);
    app.set_range(true, 35.);
    app
}

fn render_timeline_cases(app: &mut App, export: bool) {
    let m = app.media.as_mut().unwrap();
    m.duration = Some(2284.);
    m.details.size = Some(945600000);
    m.details.heat = (0..100)
        .map(|i| {
            let center = i as f64;
            let peak = |idx: f64| 1. / (1. + (center - idx).powi(2) * 0.25);
            let popularity = 0.06 + 0.33 * peak(15.) + 0.85 * peak(47.) + 0.5 * peak(85.);
            (center * 22.84, (center + 1.) * 22.84, popularity)
        })
        .collect();
    app.from = 806.21;
    app.to = 1204.51;
    let mut ui = Ui::default();
    for (w, h, dpi, theme, name) in [
        (2560, 1408, 96, Color::Dark, "wide"),
        (1920, 1040, 96, Color::Light, "large"),
        (MIN_W, MIN_H, 96, Color::Mocha, "minimum"),
        (1024, 740, 120, Color::Dark, "scale"),
        (1024, 740, 96, Color::Dark, "standard"),
    ] {
        let mut canvas = Canvas::new(px(w, dpi), px(h, dpi), dpi);
        app.settings.theme = theme;
        view::render(&mut canvas, &mut ui, app);
        for hit in [
            Edit(Link),
            OpenFile,
            Video,
            Edit(Start),
            Edit(End),
            Choose,
            Download,
            Replay,
            Reset,
            Handle(true),
            Handle(false),
        ] {
            let b = ui
                .bounds(hit)
                .unwrap_or_else(|| panic!("{hit:?} missing at {w}x{h}"));
            assert_eq!(ui.hit(b.cx(), b.cy()), hit, "{w} x {h}");
            assert!(b.x >= 0 && b.right() <= w && b.y >= 0 && b.bottom() <= h);
        }
        let preview = ui.bounds(Play).unwrap();
        let track = ui.track;
        assert!(track.x <= 60 && w - track.right() <= 61 && track.h >= 40);
        assert!(preview.y < 150 && preview.bottom() < track.y);
        assert!(ui.bounds(Download).unwrap().bottom() >= h - 24);
        assert!(ui.bounds(Edit(Start)).unwrap().y > track.bottom());
        assert!(
            ui.bounds(Select(Choice::Quality)).unwrap().bottom() < ui.bounds(Choose).unwrap().y
        );
        if w == 2560 {
            assert!(preview.w > 1850 && preview.h > 850 && track.h >= 100);
            assert!(ui.bounds(Edit(Name)).is_some() && ui.bounds(More).is_none());
        } else if w == 1920 {
            let name = ui.bounds(Edit(Name)).unwrap();
            let container = ui.bounds(Select(Choice::Container)).unwrap();
            assert_eq!(name.y, container.y);
            assert!(name.right() < container.x);
            assert!(
                ui.bounds(Metadata).unwrap().x > ui.bounds(Select(Choice::Cut)).unwrap().right()
            );
            assert_eq!(ui.max_scroll, 0);
        } else {
            assert!(ui.bounds(More).is_some());
        }
        if export {
            canvas.save(&format!("target/timeline-{name}.png"));
        }
    }
    // Even a clip narrower than one screen pixel needs two separate handles.
    app.from = 1234.;
    app.to = 1234.05;
    let mut c = Canvas::new(1024, 740, 96);
    view::render(&mut c, &mut ui, app);
    let left = ui.bounds(Handle(true)).unwrap();
    let right = ui.bounds(Handle(false)).unwrap();
    assert!(left.right() <= right.x);
    assert_eq!(ui.hit(left.cx(), left.cy()), Handle(true));
    assert_eq!(ui.hit(right.cx(), right.cy()), Handle(false));
    let old = (app.from, app.to);
    app.jump();
    let target = (app.from, app.to);
    assert_ne!(target, old);
    ui.animate_range(app, old);
    assert!(ui.range_moving());
    assert_eq!((app.from, app.to), target);
    ui.cancel_range();
    assert_eq!(ui.displayed_range(app), target);
    if export {
        app.from = 806.21;
        app.to = 1204.51;
        app.target = Some(crate::preview::Seek {
            at: app.to,
            end: true,
        });
        app.still = Some(app.frame.clone());
        ui.down = Handle(false);
        view::render(&mut c, &mut ui, app);
        c.save("target/timeline-hover.png");
    }
}

#[test]
fn play_button_is_filled_and_visually_centered() {
    let _engine = Engine::start().unwrap();
    for dpi in [96, 120, 144, 168, 192] {
        let c = Canvas::new(px(64, dpi), px(64, dpi), dpi);
        for playing in [false, true] {
            c.clear(0);
            c.playback(crate::paint::r(11, 11, 42, 42), 21., playing, 0xffffff, 0);
            let center = px(32, dpi);
            let radius = px(12, dpi);
            let (mut weight, mut dx, mut dy) = (0., 0., 0.);
            for x in center - radius..center + radius {
                for y in center - radius..center + radius {
                    let ink = (255 - (c.pixel(x, y) & 255)) as f64 / 255.;
                    weight += ink;
                    dx += ink * (x - center) as f64;
                    dy += ink * (y - center) as f64;
                }
            }
            assert!(weight > 100. * (dpi as f64 / 96.).powi(2));
            assert!(
                (dx / weight).abs() < 1. && (dy / weight).abs() < 1.,
                "{dpi}dpi: ({},{})",
                dx / weight,
                dy / weight
            );
            if !playing {
                assert_eq!(c.pixel(center, center) & 255, 0);
            }
        }
    }
}

#[test]
fn waveform_reveals_from_center_at_device_resolution() {
    let _engine = Engine::start().unwrap();
    let mut ui = Ui::default();
    ui.wave_motion = Some(Instant::now() - Duration::from_millis(420));
    ui.tick();
    assert!(ui.wave_motion.is_none());
    for dpi in [96, 120, 144, 192] {
        let mut canvas = Canvas::new(px(240, dpi), px(80, dpi), dpi);
        let band = crate::paint::r(8, 8, 220, 64);
        let center = px(40, dpi);
        let x = px(8, dpi) + 10;
        for (progress, extent) in [(0., 0), (0.5, px(16, dpi)), (1., px(32, dpi) - 1)] {
            canvas.clear(0);
            canvas.waveform(band, &[1., 0.], (8, 220), (0xcccccc, 0xffffff), progress);
            assert_ne!(canvas.pixel(x, center), 0xff000000);
            for off in 1..px(32, dpi) {
                // One solid column, followed by exactly one empty device pixel.
                assert_eq!(canvas.pixel(x, center - off), canvas.pixel(x, center + off));
                assert_eq!(canvas.pixel(x, center - off) != 0xff000000, off <= extent);
                assert_eq!(canvas.pixel(x + 1, center - off), 0xff000000);
                assert_eq!(canvas.pixel(x + px(160, dpi), center - off), 0xff000000);
            }
        }
    }
}

#[test]
fn adaptive_timeline() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut app = example_video(dir.path(), vec![0xaa; 640 * 360 * 4]);
    render_timeline_cases(&mut app, false);
}

fn render_examples(app: &mut App) {
    let mut ui = Ui::default();
    let mut c = Canvas::new(1024, 740, 96);
    for (color, name) in [
        (Color::Dark, "dark"),
        (Color::Light, "light"),
        (Color::Mocha, "mocha"),
    ] {
        app.settings.theme = color;
        view::render(&mut c, &mut ui, app);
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
    for id in [
        AppDaily,
        AppRelease,
        Daily,
        AutoInstall,
        KeepPrevious,
        Channel(true),
        CheckUpdate,
    ] {
        let b = s.ui.bounds(id).expect("update controls");
        assert_eq!(s.ui.hit(b.cx(), b.cy()), id);
    }
    assert!(s.app.settings.updates.app_daily);
    s.activate(AppDaily);
    assert!(!Preferences::read(&s.app.config).updates.app_daily);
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
#[ignore = "synthetic audio-only stream from the loopback server"]
fn fixture_waveform() {
    use local_tests::wait_until;
    let _engine = Engine::start().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let win = Window::create(isolated(tmp.path())).unwrap();
    let root = PathBuf::from(std::env::var_os("KITCLIP_TEST_TEMP").unwrap());
    assert_eq!(std::env::temp_dir(), root);
    let scratch_exists = || {
        fs::read_dir(&root).unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("kitclip-audio-")
        })
    };
    let link = std::env::var("KITCLIP_FIXTURE").unwrap();
    let source = |file: &str| {
        let mut app = win.state.borrow_mut();
        app.app.clear();
        let media=crate::media::describe(link.clone(),&serde_json::json!({
            "title":"Synthetic recording","duration":4.0,
            "formats":[
                {"protocol":"http","ext":"mp4","acodec":"none","vcodec":"h264","height":180,"url":link.replace("synthetic.mp4","slow.mp4")},
                {"protocol":"http","ext":"wav","acodec":"pcm_s16le","vcodec":"none","filesize":200000,"url":link.replace("synthetic.mp4",if file=="invalid.wav" {"levels.wav"} else {"large.wav"})},
                {"protocol":"http","ext":"wav","acodec":"pcm_s16le","vcodec":"none","filesize":128044,"url":link.replace("synthetic.mp4",file)}
            ]
        })).unwrap();
        app.app.sink.send(crate::model::Event::Loaded(Ok(media)));
        app.app.pump();
        assert_eq!(app.app.duration(), 4.);
        assert!(!app.app.loading);
    };
    let timer = Instant::now();
    source("levels.wav");
    let metadata = timer.elapsed();
    wait_until(&win, |a| a.waveform.is_some());
    eprintln!(
        "Injected formats: UI ready {metadata:.2?}, audio analysed and cleaned up {:.2?}",
        timer.elapsed()
    );
    assert!(!scratch_exists());
    {
        let s = win.state.borrow();
        let levels = s.app.waveform.as_ref().unwrap();
        assert_eq!(levels.len(), 2000);
        let at = |i: usize| levels[250 + 500 * i];
        assert_eq!(at(0), 0.);
        assert!(at(1) > 0. && at(1) < at(2) && at(2) < at(3));
        assert!(at(3) > 0.45); // RMS of the loudest sine is about 0.52.
    }
    // The smallest track downloads but cannot decode. A second format works.
    source("invalid.wav");
    wait_until(&win, |a| a.waveform.is_some());
    assert!(!win.state.borrow().app.waveform_failed());
    assert!(!scratch_exists());

    // Exhaust the formats, retry through the actual control and preserve trim.
    source("recover.wav");
    wait_until(&win, |a| a.waveform_failed());
    let layout = |state: &str| {
        let mut ui = Ui::default();
        let a = &win.state.borrow().app;
        let mut canvas = Canvas::new(1024, 740, 96);
        view::render(&mut canvas, &mut ui, a);
        if std::env::var_os("KITCLIP_WAVE_SHOTS").is_some() {
            canvas.save(&format!("target/wave-{state}.png"));
        }
        let retry = ui.bounds(RetryWaveform);
        assert_eq!(retry.is_some(), state == "failed");
        if let Some(b) = retry {
            assert_eq!(ui.hit(b.cx(), b.cy()), RetryWaveform);
        }
        (ui.track.y, ui.track.h)
    };
    {
        let mut state = win.state.borrow_mut();
        state.app.from = 0.5;
        state.app.to = 3.25;
    }
    let failed = layout("failed");
    win.state.borrow_mut().activate(RetryWaveform);
    assert!(win.state.borrow().app.waveform_loading());
    assert_eq!(failed, layout("loading"));
    wait_until(&win, |a| a.waveform.is_some());
    assert!(!win.state.borrow().app.waveform_failed());
    assert_eq!(failed, layout("ready"));
    assert_eq!(
        (win.state.borrow().app.from, win.state.borrow().app.to),
        (0.5, 3.25)
    );
    assert!(!scratch_exists());

    // The previous direct audio timeout was 12 seconds.
    source("slow.wav");
    wait_until(&win, |a| a.waveform.is_some());
    assert!(!win.state.borrow().app.waveform_failed());
    assert!(!scratch_exists());
    source("pending.wav");
    wait_until(&win, |a| {
        !a.loading && a.duration() == 4. && a.waveform.is_none() && scratch_exists()
    });
    win.state.borrow_mut().app.clear();
    wait_until(&win, |a| a.waveform.is_none() && !scratch_exists());
    eprintln!(
        "Verified smallest track, silence, rising levels, slow transfer, format fallback, manual retry, fixed layout, cleanup and cancellation"
    );
}

#[test]
#[ignore = "synthetic timeline and queue on loopback"]
fn fixture_filmstrip_and_queue() {
    use local_tests::wait_until;
    let _engine = Engine::start().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let win = Window::create(isolated(tmp.path())).unwrap();
    let link = std::env::var("KITCLIP_FIXTURE").unwrap();
    let started = Instant::now();
    win.state.borrow_mut().app.inspect(&link);
    wait_until(&win, |a| !a.loading && a.duration() > 0.);
    let read = started.elapsed();
    wait_until(&win, |a| a.tiles.iter().all(Option::is_some));
    let tiles = started.elapsed();
    wait_until(&win, |a| a.waveform.is_some());
    let wave = started.elapsed();
    assert!(
        win.state
            .borrow()
            .app
            .waveform
            .as_ref()
            .unwrap()
            .iter()
            .any(|v| *v > 0.05)
    );
    eprintln!(
        "Synthetic MP4 from paste: info {read:.2?}, filmstrip {tiles:.2?}, all ready {wave:.2?}"
    );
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

// Optional timing probe. URLs and temporary media details stay out of logs.
#[test]
#[ignore = "requires KITCLIP_PREVIEW_PROBE"]
fn preview_cadence() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = std::env::var("KITCLIP_PREVIEW_PROBE").unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut a = example_video(dir.path(), vec![0x7f; 640 * 360 * 4]);
    let now = Instant::now();
    let m = if input.starts_with("http") {
        crate::media::inspect(&input, &stop).unwrap()
    } else {
        let file = PathBuf::from(&input);
        a.local = Some(file.clone());
        crate::media::local::inspect(&file, &stop).unwrap()
    };
    let fps = m.frame_interval.map(|step| 1. / step).unwrap_or_default();
    eprintln!(
        "Inspect {:.2?}, fps {fps:.2}, audio {}, preview {}",
        now.elapsed(),
        !m.silent && !m.preview_muted,
        m.preview.is_some()
    );
    let start = std::env::var("KITCLIP_PROBE_START")
        .unwrap_or_default()
        .parse::<f64>()
        .unwrap_or(0.);
    let length = std::env::var("KITCLIP_PROBE_LENGTH")
        .unwrap_or_default()
        .parse::<f64>()
        .unwrap_or(6.);
    a.to = (start + length).min(m.duration.unwrap_or(start + length));
    a.from = start;
    a.position = start;
    a.media = Some(m);
    let mut ui = Ui::default();
    let mut c = Canvas::screen(1024, 740, 96);
    let mut timings = vec![];
    for (w, h) in [(1024, 740), (2560, 1408)] {
        c.resize(w, h, 96);
        a.playing = true;
        view::render(&mut c, &mut ui, &a);
        let t = Instant::now();
        for _ in 0..8 {
            view::render(&mut c, &mut ui, &a);
        }
        eprintln!("Layout {w}: {:.2?} per frame", t.elapsed() / 8);
    }
    if std::env::var_os("KITCLIP_PROBE_HOVER").is_some() {
        ui.hover = Play;
    }
    a.playing = false;
    let began = Instant::now();
    a.preview(true);
    let mut prev = None;
    let mut changes = 0;
    let mut last = 0;
    while a.playing && began.elapsed().as_secs_f64() < length + 14. {
        a.pump();
        if let Some(f) = &a.frame
            && f.at.is_some()
            && f.at != prev
        {
            prev = f.at;
            let hash = f
                .pixels
                .iter()
                .step_by(997)
                .fold(0u32, |s, &v| s.wrapping_mul(31).wrapping_add(v as u32));
            if hash != last {
                changes += 1;
                last = hash;
            }
            timings.push(began.elapsed().as_secs_f64());
            if std::env::var_os("KITCLIP_PROBE_DRAW").is_some() {
                if !view::playback_frame(&mut c, &mut ui, &a) {
                    view::render(&mut c, &mut ui, &a);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    eprintln!(
        "Frames {}, changes {changes}, elapsed {:.2?}, completed {}",
        timings.len(),
        began.elapsed(),
        !a.playing
    );
    let mut gaps: Vec<_> = timings.windows(2).map(|t| (t[1] - t[0]) * 1000.).collect();
    assert!(!gaps.is_empty());
    gaps.sort_by(f64::total_cmp);
    eprintln!(
        "First {:.3}s, shown {:.1} fps, gaps in ms p50 {:.1} p95 {:.1} max {:.1}, bursts {}",
        timings[0],
        gaps.len() as f64 / (timings.last().unwrap() - timings[0]),
        gaps[gaps.len() / 2],
        gaps[gaps.len() * 95 / 100],
        gaps.last().unwrap(),
        gaps.iter().filter(|&&t| t < 10.).count()
    );
}

// Exercise the real back buffer without showing a window or playing audio.
#[test]
fn playback_repaints_only_video_and_playhead() {
    let _engine = Engine::start().unwrap();
    let temp = tempfile::tempdir().unwrap();
    for dpi in [96, 120, 144] {
        let mut app = example_video(temp.path(), [0x33, 0x55, 0x44, 0xff].repeat(640 * 360));
        app.playing = true;
        app.position = 60.;
        let mut ui = Ui::default();
        let mut c = Canvas::screen(px(1024, dpi), px(740, dpi), dpi);
        view::render(&mut c, &mut ui, &app);
        let rect = ui.bounds(Play).unwrap();
        let x = px(rect.cx(), dpi);
        let y = px(rect.cy(), dpi);
        let old_x = px(
            ui.track.x + (ui.track.w as f64 * app.position / app.duration()).round() as i32,
            dpi,
        );
        let old_y = px(ui.track.cy(), dpi);
        let head = c.pixel(old_x, old_y);
        let controls = ui.controls.len();
        for (i, color) in [0xff118855u32, 0xff6633ee].into_iter().enumerate() {
            app.position += 10.;
            let f = app.frame.as_mut().unwrap();
            f.at = Some(app.position);
            for pixel in f.pixels.chunks_exact_mut(4) {
                pixel.copy_from_slice(&color.to_le_bytes());
            }
            assert!(view::playback_frame(&mut c, &mut ui, &app));
            assert_eq!(c.pixel(x, y) & 0xffffff, color & 0xffffff);
            assert_eq!(ui.controls.len(), controls);
            let h = c.pixel(old_x, old_y);
            if i == 0 {
                assert_ne!(head, h);
            }
            assert_eq!(h & 0xffffff, 0x445533);
        }
        ui.modal = true;
        assert!(!view::playback_frame(&mut c, &mut ui, &app));
    }
}

#[test]
#[ignore = "loopback MP4 via tests/media.cjs"]
fn fixture_preview_pause_and_seek() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = isolated(dir.path());
    let url = std::env::var("KITCLIP_FIXTURE").unwrap();
    let mut m = crate::media::inspect(&url, &std::sync::atomic::AtomicBool::new(false)).unwrap();
    m.preview_muted = true;
    a.media = Some(m);
    a.to = 10.;
    for start in [0., 4.2] {
        a.position = start;
        a.preview(true);
        let begin = Instant::now();
        let mut seen = vec![];
        while a.playing && begin.elapsed() < Duration::from_secs(8) {
            a.pump();
            if let Some(at) = a.frame.as_ref().and_then(|f| f.at) {
                if at >= start && seen.last() != Some(&at) {
                    seen.push(at);
                }
                if at >= start + 1. {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        a.stop_preview();
        let paused = a.position;
        std::thread::sleep(Duration::from_millis(155));
        a.pump();
        assert_eq!(paused, a.position);
        assert!(!a.playing);
        assert!(seen.len() >= 15 && seen[0] - start < 0.15 && seen.windows(2).all(|v| v[1] > v[0]));
        eprintln!(
            "{start:.1}s: {} frames through one second before pause",
            seen.len()
        );
    }
}

#[test]
fn playback_blends_edges_into_scaled_video() {
    let _engine = Engine::start().unwrap();
    let frame = crate::preview::Frame {
        pixels: [0x28, 0x12, 0x10, 0xff].repeat(640 * 360),
        w: 640,
        h: 360,
        at: Some(0.),
    };
    for dpi in [96, 120, 144, 168, 192] {
        let c = Canvas::screen(px(128, dpi), px(72, dpi), dpi);
        c.clear(0x101228);
        assert!(c.movie(crate::paint::r(0, 0, 128, 72), &frame));
        let base = c.pixel(px(60, dpi), px(32, dpi));
        c.playback(crate::paint::r(41, 13, 46, 46), 23., true, 0xffffff, 0);
        let mut blended = 0;
        let mut shades = std::collections::BTreeSet::new();
        for y in px(10, dpi)..px(62, dpi) {
            for x in px(38, dpi)..px(90, dpi) {
                let r = ((x - px(64, dpi)) as f32).hypot((y - px(36, dpi)) as f32);
                if (r - 23. * dpi as f32 / 96.).abs() < 2. {
                    let blue = c.pixel(x, y) & 255;
                    if blue > 0x28 + 2 && blue < 253 {
                        blended += 1;
                        shades.insert(blue);
                    }
                }
            }
        }
        // A transparent high byte turns the outside edge into a binary mask.
        assert_eq!(base, 0xff101228);
        assert!(
            blended >= dpi && shades.len() >= 16,
            "{dpi} dpi: {blended} blended, {} shades",
            shades.len()
        );
        if std::env::var_os("KITCLIP_BUTTON_PROOF").is_some() {
            c.save(&format!("target/button-check/proof-{dpi}.png"));
        }
    }
}

#[test]
fn play_hover_uses_preview_only_and_leaves_no_halo() {
    let _engine = Engine::start().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut app = example_video(dir.path(), [0x28, 0x12, 0x10, 0xff].repeat(640 * 360));
    let mut c = Canvas::screen(2560, 1408, 96);
    let mut ui = Ui::default();
    view::render(&mut c, &mut ui, &app);
    let play = ui.bounds(Play).unwrap();
    let (x, y) = (play.cx() + 22, play.cy());
    let outside = c.pixel(x, y);
    ui.set_hover(Play, true);
    assert!(ui.play_motion_only());
    let now = Instant::now();
    for _ in 0..8 {
        assert!(view::playback_frame(&mut c, &mut ui, &app));
    }
    eprintln!("Paused hover, 2560x1408, repaint {:.3?}", now.elapsed() / 8);
    ui.set_hover(Blank, false);
    ui.set_hover(Play, false);
    assert!(view::playback_frame(&mut c, &mut ui, &app));
    assert_ne!(c.pixel(x, y), outside);
    ui.set_hover(Blank, false);
    assert!(view::playback_frame(&mut c, &mut ui, &app));
    assert_eq!(c.pixel(x, y), outside);
    app.frame.as_mut().unwrap().at = Some(app.position);
    app.playing = true;
    view::render(&mut c, &mut ui, &app);
    ui.set_hover(Play, true);
    assert!(ui.play_motion_only());
    assert!(view::playback_frame(&mut c, &mut ui, &app));
    ui.set_hover(Blank, true);
    assert!(view::playback_frame(&mut c, &mut ui, &app));
    ui.set_hover(Audio, true);
    assert!(!view::playback_frame(&mut c, &mut ui, &app));
}

// Check the visible glyphs, not the font line boxes. Short all-caps labels
// and mixed-case labels have different heights in Segoe UI.
#[test]
fn format_button_spacing() {
    let _engine = Engine::start().unwrap();
    for dpi in [96, 120, 144, 168, 192] {
        let scale = |n| px(n, dpi);
        let mut c = Canvas::new(scale(500), scale(64), dpi);
        for w in [272, 320, 356, 478] {
            let area = crate::paint::r(5, 5, w, 54);
            for details in [
                ["Auto", "MP3", "TXT"],
                ["MKV", "Music", "TXT"],
                ["MP4", "FLAC", "TXT"],
            ] {
                let buttons = c.format_row(area);
                assert_eq!(buttons[0].0.x, area.x);
                assert_eq!(buttons[2].0.right(), area.right());
                let mut margins = Vec::new();
                c.clear(0);
                for pair in buttons.windows(2) {
                    assert_eq!(pair[1].0.x - pair[0].0.right(), 6);
                }
                for ((b, heading), detail) in buttons.into_iter().zip(details) {
                    c.format_content(b, heading, detail, 0xffffff, 0xffffff);
                    let mut rows = [(c.width, c.height, -1, -1); 2];
                    for y in scale(b.y)..scale(b.bottom()) {
                        let row = &mut rows[usize::from(y >= scale(b.cy()))];
                        for x in scale(b.x)..scale(b.right()) {
                            if (c.pixel(x, y) >> 8) & 255 >= 80 {
                                row.0 = row.0.min(x);
                                row.1 = row.1.min(y);
                                row.2 = row.2.max(x + 1);
                                row.3 = row.3.max(y + 1);
                            }
                        }
                    }
                    margins.extend([rows[0].0 - scale(b.x), scale(b.right()) - rows[0].2]);
                    for (l, _, r, _) in rows {
                        assert!(l < r && l >= scale(b.x + 2) && r <= scale(b.right() - 2));
                        assert!(
                            (l + r - scale(b.x) - scale(b.right())).abs() <= 1,
                            "{detail} at {dpi} dpi: {rows:?}"
                        );
                    }
                    let gaps = [
                        rows[0].1 - scale(b.y + 1),
                        rows[1].1 - rows[0].3,
                        scale(b.bottom() - 1) - rows[1].3,
                    ];
                    assert!(
                        gaps.iter().max().unwrap() - gaps.iter().min().unwrap() <= 1,
                        "{detail} at {dpi} dpi: {gaps:?}"
                    );
                }
                let spread = margins.iter().max().unwrap() - margins.iter().min().unwrap();
                assert!(spread <= scale(1), "{dpi} dpi, {w} wide: {margins:?}");
                if dpi == 96 && details[0] == "Auto" {
                    eprintln!("Row {w}: margins {margins:?}");
                }
            }
        }
    }
}
