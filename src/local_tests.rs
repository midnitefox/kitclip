use super::*;
use crate::media::{self, Container};
use std::{os::windows::ffi::OsStrExt, path::Path, sync::atomic::AtomicBool};
use windows_sys::Win32::{
    System::Memory::{GMEM_ZEROINIT, GlobalAlloc},
    UI::Shell::DROPFILES,
};

fn fixture(dir: &Path) -> PathBuf {
    let path = dir.join("Sample video 旅行 100%.MP4");
    let status = crate::process::command("ffmpeg")
        .unwrap()
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=420",
            "-t",
            "5",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "1",
            "-g",
            "25",
            "-bf",
            "0",
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

fn packets(file: &Path) -> Vec<String> {
    let result = crate::process::command("ffprobe")
        .unwrap()
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_packets",
            "-show_entries",
            "packet=data_hash",
            "-show_data_hash",
            "sha256",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
#[ignore = "requires bundled FFmpeg and FFprobe"]
fn offline_local_exports() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let path = fixture(dir);
    let original = fs::read(&path).unwrap();
    let mut app = isolated(dir);
    let stop = AtomicBool::new(false);
    let track = media::local::inspect(&path, &stop).unwrap();
    assert!(!track.silent);
    assert_eq!(track.frame_interval, Some(0.04));
    app.local = Some(path.clone());
    app.media = Some(track.clone());
    app.from = 1.4;
    app.to = 3.4;
    app.advanced.fast_cut = true;
    let save =
        |app: &App| media::local::export(&path, &track, app.options(), dir, &stop, |_| {}).unwrap();
    let copy = save(&app);
    let before = packets(&path);
    let after = packets(&copy);
    assert!(after.len() >= 50 && before.windows(after.len()).any(|w| w == after));
    assert!((crate::tests::duration(&copy) - 2.4).abs() < 0.10);
    let duplicate = save(&app);
    assert_ne!(duplicate, copy);
    assert!(
        duplicate
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .ends_with("(1)")
    );
    app.advanced.fast_cut = false;
    app.video_container = Container::Mkv;
    app.advanced.name = "Trimmed".into();
    let precise = save(&app);
    assert_eq!(precise, dir.join("Trimmed.mkv"));
    assert_eq!(packets(&precise).len(), 50);
    let readback = media::local::inspect(&precise, &stop).unwrap();
    assert!(!readback.silent);
    app.audio = true;
    for (format, ext) in [
        (Container::Auto, "mp3"),
        (Container::Wav, "wav"),
        (Container::Flac, "flac"),
    ] {
        app.audio_container = format;
        let audio = save(&app);
        assert_eq!(audio.extension().unwrap(), ext);
        assert!((crate::tests::duration(&audio) - 2.).abs() < 0.10);
    }
    app.audio = false;
    app.video_container = Container::Mp4;
    app.advanced.name = "Sample video 旅行 100%.mp4".into();
    let named = save(&app);
    assert_ne!(named, path);
    assert_eq!(fs::read(&path).unwrap(), original);
    let count = fs::read_dir(dir).unwrap().count();
    let canceled = media::local::export(
        &path,
        &track,
        app.options(),
        dir,
        &AtomicBool::new(true),
        |_| {},
    );
    assert_eq!(canceled.unwrap_err(), "Canceled");
    assert_eq!(fs::read_dir(dir).unwrap().count(), count);
    let silent = dir.join("Silent video.webm");
    let ok = crate::process::command("ffmpeg")
        .unwrap()
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=red:size=128x72:rate=12",
            "-t",
            "1",
            "-c:v",
            "libvpx-vp9",
            "-threads",
            "1",
        ])
        .arg(&silent)
        .status()
        .unwrap();
    assert!(ok.success());
    let silent_media = media::local::inspect(&silent, &stop).unwrap();
    assert!(silent_media.silent);
    app.media = Some(silent_media.clone());
    app.from = 0.;
    app.to = 1.;
    app.advanced.name.clear();
    let converted =
        media::local::export(&silent, &silent_media, app.options(), dir, &stop, |_| {}).unwrap();
    assert_eq!(packets(&converted).len(), 12);
    assert!(media::local::inspect(&converted, &stop).unwrap().silent);
    let invalid = dir.join("not a video.mp4");
    fs::write(&invalid, b"invalid").unwrap();
    assert!(media::local::inspect(&invalid, &stop).is_err());
    println!(
        "Verified packet-identical fast cut, precise MKV, MP3, WAV, FLAC, duplicate and original protection, cancellation and invalid input"
    );
}

pub(super) fn wait_until(win: &Window, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(18),
            "{}",
            win.state.borrow().app.status
        );
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, win.hwnd, 0, 0, PM_REMOVE) != 0 {
                win.dispatch(&msg);
            }
        }
        {
            let mut s = win.state.borrow_mut();
            s.app.pump();
            assert!(!s.app.error, "{}", s.app.status);
            if done(&s.app) {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
#[ignore = "requires bundled FFmpeg and FFprobe"]
fn offline_local_window() {
    let _engine = Engine::start().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = fixture(tmp.path());
    let win = Window::create(isolated(tmp.path())).unwrap();
    unsafe {
        assert_eq!(IsWindowVisible(win.hwnd), 0);
        assert_ne!(
            GetWindowLongPtrW(win.hwnd, GWL_EXSTYLE) as u32 & WS_EX_ACCEPTFILES,
            0
        );
        assert!(win.state.borrow_mut().key_with_modifiers(VK_O, true, false));
        let mut message = MSG::default();
        assert_ne!(
            PeekMessageW(&mut message, win.hwnd, OPEN_VIDEO, OPEN_VIDEO, PM_REMOVE),
            0
        );
        let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
        let offset = size_of::<DROPFILES>();
        let block = GlobalAlloc(GMEM_ZEROINIT, offset + 2 * names.len()).cast::<u8>();
        assert!(!block.is_null());
        block.cast::<DROPFILES>().write_unaligned(DROPFILES {
            pFiles: offset as u32,
            pt: POINT::default(),
            fNC: 0,
            fWide: 1,
        });
        std::ptr::copy_nonoverlapping(names.as_ptr(), block.add(offset).cast::<u16>(), names.len());
        SendMessageW(win.hwnd, WM_DROPFILES, block as usize, 0);
    }
    wait_until(&win, |a| a.frame.is_some());
    {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        assert_eq!(s.app.local.as_ref(), Some(&path));
        assert!(s.app.url.is_empty());
        s.layout();
        assert!(s.ui.bounds(Select(Choice::Cut)).is_some());
        assert!(s.ui.bounds(Select(Choice::Quality)).is_none());
        s.range(true, 1.40);
        s.range(false, 3.40);
        s.app.frame = None;
    }
    wait_until(&win, |a| a.frame.is_some());
    {
        let mut state = win.state.borrow_mut();
        let s = &mut *state;
        let mut c = Canvas::new(1024, 740, 96);
        s.app.settings.folder = PathBuf::from("Downloads");
        view::render(&mut c, &mut s.ui, &s.app);
        c.save("target/native-local.png");
        s.app.settings.folder = tmp.path().to_owned();
        s.ui.change_page(true, false);
        s.layout();
        assert!(s.ui.bounds(Select(Choice::Rate)).is_none());
        s.ui.change_page(false, false);
        s.app.media.as_mut().unwrap().preview_muted = true;
        s.activate(Play);
    }
    wait_until(&win, |a| a.frame.as_ref().is_some_and(|f| f.at.is_some()));
    win.state.borrow_mut().activate(Download);
    wait_until(&win, |a| a.saved.is_some());
    let mut s = win.state.borrow_mut();
    let output = s.app.saved.as_ref().unwrap();
    assert_eq!(output.extension().unwrap(), "mp4");
    assert!(
        output
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("[1.40-3.40]")
    );
    assert_eq!(packets(output).len(), 50);
    assert!((crate::tests::duration(output) - 2.).abs() < 0.06);
    s.activate(Clear);
    assert!(s.app.local.is_none() && s.app.media.is_none());
    println!(
        "Window accepted a Unicode shell drop, decoded stills and playback, and saved the selected 50 video frames"
    );
}
