//! One window, one UI thread. Workers post wake-ups, never pointers. No render
//! loop: Windows wakes us on input, media events, or the short panel animation.
use crate::{
    Settings as Preferences,
    model::{App, Field, parse_time, time},
    paint::{Canvas, Engine, wide},
    updater::Request,
    view::{self, Hit, Ui},
};
use Field::*;
use Hit::*;
use std::{
    cell::RefCell,
    fs,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::{EM_LIMITTEXT, EM_SETSEL, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{DragFinish, DragQueryFileW, HDROP},
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const WAKE: u32 = WM_APP + 12;
const PICK: u32 = WM_APP + 13;
const REICON: u32 = WM_APP + 14;
const OPEN_VIDEO: u32 = WM_APP + 15;
const STILL: usize = 4;
const ACTIVITY: usize = 5;
const SLIDE: usize = 1;
const TYPING: usize = 2;
const UPDATES: usize = 3;
const MIN_W: i32 = 760;
const MIN_H: i32 = 610;
#[cfg(test)]
#[path = "native_tests.rs"]
mod native_tests;

pub fn wake(window: usize) {
    if window != 0 {
        unsafe {
            PostMessageW(window as HWND, WAKE, 0, 0);
        }
    }
}
fn px(n: i32, dpi: u32) -> i32 {
    (n * dpi as i32 + 48) / 96
}
fn rgb(x: u32) -> u32 {
    x.swap_bytes() >> 8
}
fn held(key: u16) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}
fn animate() -> bool {
    let mut on = 1i32;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
    }
    on != 0
}
fn hit_test(ui: &Ui, x: i32, y: i32, w: i32, h: i32) -> u32 {
    if !ui.zoom {
        let (left, right, top, bottom) = (x < 6, x >= w - 6, y < 6, y >= h - 6);
        match (left, right, top, bottom) {
            (true, _, true, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, true, _, _) => return HTRIGHT,
            (_, _, true, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    match ui.hit(x, y) {
        Maximize => HTMAXBUTTON,
        Blank if y < 62 => HTCAPTION,
        _ => HTCLIENT,
    }
}
fn coords(hwnd: HWND, l: LPARAM, screen: bool, dpi: u32) -> (i32, i32) {
    let mut p = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    if screen {
        unsafe {
            ScreenToClient(hwnd, &mut p);
        }
    }
    (p.x * 96 / dpi as i32, p.y * 96 / dpi as i32)
}
fn window_area(hwnd: HWND) -> (i32, i32) {
    let mut b = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut b);
    }
    (b.right, b.bottom)
}
fn redraw(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, null(), 0);
    }
}
fn command(hwnd: HWND, sys: u32) {
    unsafe {
        PostMessageW(hwnd, WM_SYSCOMMAND, sys as usize, 0);
    }
}
fn window_command(k: Hit, zoom: bool) -> Option<u32> {
    match k {
        Close => Some(SC_CLOSE),
        Minimize => Some(SC_MINIMIZE),
        Maximize => Some(if zoom { SC_RESTORE } else { SC_MAXIMIZE }),
        _ => None,
    }
}

// Query the full UTF-16 path and always release the shell's HDROP handle.
unsafe fn dropped_video(drop: HDROP) -> Option<PathBuf> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        let path = if count == 1 {
            let len = DragQueryFileW(drop, 0, null_mut(), 0);
            let mut path = vec![0u16; len as usize + 1];
            let n = DragQueryFileW(drop, 0, path.as_mut_ptr(), len + 1);
            (n > 0 && n == len)
                .then(|| PathBuf::from(std::ffi::OsString::from_wide(&path[..n as usize])))
        } else {
            None
        };
        DragFinish(drop);
        path
    }
}

struct State {
    hwnd: HWND,
    app: App,
    ui: Ui,
    canvas: Option<Canvas>,
    edit: HWND,
    font: HFONT,
    edit_dpi: u32,
    line_height: i32,
    brush: HBRUSH,
    icons: [HICON; 2],
    closing: bool,
    still: Option<(u64, f64)>,
}
impl State {
    fn new(hwnd: HWND, mut app: App) -> Self {
        app.sink.window = hwnd as usize;
        Self {
            hwnd,
            app,
            ui: Ui::default(),
            canvas: None,
            edit: null_mut(),
            font: null_mut(),
            edit_dpi: 0,
            line_height: 0,
            brush: null_mut(),
            icons: [null_mut(); 2],
            closing: false,
            still: None,
        }
    }
    fn icons(&mut self) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            for (i, sz) in [16, 40].into_iter().enumerate() {
                let icon = Canvas::window_icon(px(sz, dpi), self.app.settings.theme);
                if !icon.is_null() {
                    SendMessageW(self.hwnd, WM_SETICON, i, icon as isize);
                    if !self.icons[i].is_null() {
                        DestroyIcon(self.icons[i]);
                    }
                    self.icons[i] = icon;
                }
            }
        }
    }
    fn layout(&mut self) {
        let (w, h) = window_area(self.hwnd);
        if w < 1 || h < 1 {
            return;
        }
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(1);
        self.ui.zoom = unsafe { IsZoomed(self.hwnd) != 0 };
        let canvas = self.canvas.get_or_insert_with(|| Canvas::screen(w, h, dpi));
        canvas.resize(w, h, dpi);
        view::render(canvas, &mut self.ui, &self.app);
        if !self.edit.is_null() {
            self.position_editor(dpi);
        }
    }
    // A single-line Windows EDIT starts at the top of its window. Center its
    // actual line box in the same field used to render the inactive value.
    fn position_editor(&mut self, dpi: u32) {
        let b = self.ui.editor;
        unsafe {
            if self.edit_dpi != dpi {
                let font = CreateFontW(
                    -px(14, dpi),
                    0,
                    0,
                    0,
                    400,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w!("Segoe UI"),
                );
                SendMessageW(self.edit, WM_SETFONT, font as usize, 0);
                DeleteObject(self.font);
                self.font = font;
                self.edit_dpi = dpi;
                let dc = GetDC(self.edit);
                let old = SelectObject(dc, font);
                let mut metrics = TEXTMETRICW::default();
                GetTextMetricsW(dc, &mut metrics);
                SelectObject(dc, old);
                ReleaseDC(self.edit, dc);
                self.line_height = metrics.tmHeight.max(px(14, dpi));
            }
            let y = (px(b.y, dpi) + px(b.bottom(), dpi) - self.line_height + 1) / 2;
            SetWindowPos(
                self.edit,
                null_mut(),
                px(b.x, dpi),
                y,
                px(b.right(), dpi) - px(b.x, dpi),
                self.line_height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    fn begin_edit(&mut self, field: Field) {
        if self.app.busy {
            return;
        }
        self.ui.active = Some(field);
        self.ui.keyboard = false;
        self.layout();
        let theme = self.app.settings.theme.colors();
        let initial = match field {
            Link => self.app.url.clone(),
            Name => self.app.advanced.name.clone(),
            Start => time(self.app.from),
            End => time(self.app.to),
        };
        let b = self.ui.editor;
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            self.brush = CreateSolidBrush(rgb(theme.input));
            let align = if matches!(field, Start | End) {
                ES_CENTER
            } else {
                ES_LEFT
            };
            self.edit = CreateWindowExW(
                0,
                w!("EDIT"),
                wide(&initial).as_ptr(),
                WS_CHILD | (ES_AUTOHSCROLL | align) as u32,
                px(b.x, dpi),
                px(b.y, dpi),
                px(b.w, dpi),
                px(b.h, dpi),
                self.hwnd,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if self.edit.is_null() {
                self.end_edit(false);
                return;
            }
            self.position_editor(dpi);
            SendMessageW(
                self.edit,
                EM_LIMITTEXT,
                match field {
                    Link => 16384,
                    Name => 90,
                    _ => 16,
                },
                0,
            );
            ShowWindow(self.edit, SW_SHOW);
            SetFocus(self.edit);
            SendMessageW(self.edit, EM_SETSEL, 0, -1);
        }
    }
    fn value(&self) -> String {
        unsafe {
            let mut text = vec![0u16; GetWindowTextLengthW(self.edit) as usize + 1];
            let count = GetWindowTextW(self.edit, text.as_mut_ptr(), text.len() as i32);
            String::from_utf16_lossy(&text[..count as usize])
        }
    }
    fn end_edit(&mut self, apply: bool) {
        let Some(k) = self.ui.active.take() else {
            return;
        };
        let text = if apply && !self.edit.is_null() {
            self.value()
        } else {
            String::new()
        };
        unsafe {
            KillTimer(self.hwnd, TYPING);
            if !self.edit.is_null() {
                if GetFocus() == self.edit {
                    SetFocus(self.hwnd);
                }
                DestroyWindow(self.edit);
                self.edit = null_mut();
            }
            DeleteObject(self.font);
            DeleteObject(self.brush);
            self.brush = null_mut();
            self.font = null_mut();
            self.edit_dpi = 0;
        }
        if !apply {
            return;
        }
        match k {
            Link if text.trim().is_empty() && self.app.local.is_none() => self.app.clear(),
            Link if text != self.app.url => self.app.inspect(&text),
            Name => self.app.advanced.name = text.trim().to_owned(),
            Start if text == time(self.app.from) => {}
            End if text == time(self.app.to) => {}
            Start | End => match parse_time(&text) {
                Some(t) => self.range(k == Start, t),
                None => self.app.note("Enter seconds, mm:ss or hh:mm:ss.", true),
            },
            _ => {}
        }
    }
    fn open_video(&mut self, path: PathBuf) {
        if self.app.busy || self.ui.modal || self.closing {
            return;
        }
        self.end_edit(false);
        self.ui.menu = None;
        self.ui.down = Blank;
        self.ui.change_page(false, false);
        self.app.open_file(path);
        redraw(self.hwnd);
    }
    fn range(&mut self, first: bool, t: f64) {
        self.app.set_range(first, t);
        self.seek_marker(first);
    }
    fn seek_marker(&mut self, first: bool) {
        // A live hover seek also supplies the main still. Avoid two
        // concurrent decodes while dragging a local marker.
        if self.app.target.is_some() {
            self.still = None;
            return;
        }
        if self.app.local.is_some() && self.app.media.is_some() && !self.app.busy {
            // Debounce drag input, so a seek doesn't spawn one decoder per pixel.
            let at = if first {
                self.app.from
            } else {
                let interval = self
                    .app
                    .media
                    .as_ref()
                    .and_then(|m| m.frame_interval)
                    .unwrap_or(1. / 30.);
                (self.app.to - interval).max(self.app.from)
            };
            self.still = Some((self.app.sink.id, at));
            unsafe {
                SetTimer(self.hwnd, STILL, 110, None);
            }
        }
    }
    fn paste(&mut self) {
        if self.app.busy || self.ui.modal {
            return;
        }
        self.end_edit(false);
        self.ui.menu = None;
        match clipboard_win::get_clipboard_string() {
            Ok(text) => self.app.inspect(&text),
            Err(_) => self.app.note("Copy a video or audio link first.", true),
        }
    }
    fn slide(&mut self, forward: bool) {
        self.ui.change_page(forward, animate());
        if self.ui.motion.is_some() {
            unsafe {
                SetTimer(self.hwnd, SLIDE, 15, None);
            }
        }
    }
    fn activate(&mut self, id: Hit) {
        if let Some(cmd) = window_command(id, self.ui.zoom) {
            command(self.hwnd, cmd);
            return;
        }
        if self.app.installing && (id != Download || self.app.restarting) {
            return;
        }
        let previous = self.ui.displayed_range(&self.app);
        let a = &mut self.app;
        match id {
            Folder | Reveal => {
                let mut cmd = Command::new("explorer.exe");
                if id == Reveal
                    && let Some(f) = &a.saved
                    && f.is_file()
                {
                    cmd.arg("/select,").arg(f);
                } else if a.settings.folder.is_dir() {
                    cmd.arg(&a.settings.folder);
                } else {
                    a.note("Choose an available download folder.", true);
                    return;
                }
                if cmd.spawn().is_err() {
                    a.note("Couldn’t open the folder.", true)
                }
            }
            Settings | Dismiss => {
                self.ui.modal = !self.ui.modal;
                self.ui.menu = None;
                self.ui.focus = if self.ui.modal {
                    Theme(a.settings.theme)
                } else {
                    Settings
                };
            }
            ThemeSwitch => {
                let next = if a.settings.theme == crate::Color::Light {
                    a.settings.night.unwrap_or(crate::Color::Dark)
                } else {
                    crate::Color::Light
                };
                self.select_theme(next);
            }
            AppDaily => {
                let prefs = &mut a.settings.updates;
                prefs.app_daily = !prefs.app_daily;
                if !prefs.app_daily {
                    prefs.app_tag.clear();
                    a.app_note = "";
                    if let Some(stop) = &a.app_check {
                        stop.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                } else {
                    prefs.app_last = 0;
                }
                a.persist();
            }
            AppRelease if a.app_available() => {
                if a.can_install() {
                    self.ui.modal = false;
                    self.ui.menu = None;
                    self.ui.focus = Blank;
                    a.install_app();
                }
            }
            AppRelease => a.check_app(),
            UpdateRetry => a.update(Request::Retry),
            CheckUpdate => a.update(if a.available.is_some() {
                Request::Install
            } else {
                Request::Check
            }),
            RollBack => a.update(Request::Rollback),
            Daily | AutoInstall | KeepPrevious | Channel(_) if a.updating.is_none() => {
                let prefs = &mut a.settings.updates;
                match id {
                    Daily => prefs.daily = !prefs.daily,
                    AutoInstall => prefs.install = !prefs.install,
                    KeepPrevious => prefs.backup = !prefs.backup,
                    Channel(nightly) if nightly != prefs.nightly => {
                        prefs.nightly = nightly;
                        a.available = None;
                        a.update_note = "Channel changed. Check for updates to apply.".into();
                    }
                    _ => {}
                }
                a.persist()
            }
            Theme(color) => {
                if color != crate::Color::Light {
                    a.settings.night = Some(color)
                } else if a.settings.theme == crate::Color::Mocha {
                    a.settings.night = Some(crate::Color::Mocha)
                }
                self.ui.switch_motion = None;
                self.ui.switch_drag = None;
                a.settings.theme = color;
                a.persist();
                unsafe {
                    PostMessageW(self.hwnd, REICON, 0, 0);
                }
            }
            Overlay => {
                self.ui.modal = false;
                self.ui.menu = None;
                self.ui.focus = Blank;
            }
            Edit(k) => self.begin_edit(k),
            Paste => self.paste(),
            OpenFile if !a.busy && !self.ui.modal => unsafe {
                self.end_edit(false);
                self.ui.menu = None;
                PostMessageW(self.hwnd, OPEN_VIDEO, 0, 0);
            },
            Clear => a.clear(),
            Retry => {
                if let Some(path) = a.local.clone() {
                    self.open_video(path)
                } else {
                    a.inspect(&a.url.clone())
                }
            }
            Video | Audio | Transcript | Instrumental if !a.busy => {
                use crate::media::tools::Extra;
                a.audio = id != Video;
                a.extra = match id {
                    Transcript => Extra::Transcript,
                    Instrumental if a.extra != Extra::Instrumental => Extra::Instrumental,
                    _ => Extra::Off,
                };
                if a.extra != Extra::Off {
                    a.audio_container = crate::media::Container::Auto;
                    let mb = a.extra.needed();
                    a.note(if mb>0{format!("First use downloads {mb} MB of offline tools. Audio stays on this PC.")}else{"Audio is processed locally on this PC.".into()},false)
                } else if !a.loading {
                    a.note("Format updated.", false)
                }
            }
            RetryWaveform => a.retry_waveform(),
            Replay => {
                a.jump();
                self.seek_marker(true)
            }
            Page(forward) => {
                self.ui.row = if forward {
                    self.ui.row.saturating_add(self.ui.page)
                } else {
                    self.ui.row.saturating_sub(self.ui.page)
                };
            }
            Select(kind) => self.ui.menu = Some((kind, a.choices(kind).1)),
            Item(i) => {
                if let Some((kind, _)) = self.ui.menu.take() {
                    a.choose(kind, i);
                    self.ui.focus = Select(kind);
                }
            }
            More | Back => self.slide(id == More),
            Metadata if !a.busy => a.advanced.metadata = !a.advanced.metadata,
            ResetAdvanced if !a.busy => a.reset_advanced(),
            Choose if !a.busy => unsafe {
                PostMessageW(self.hwnd, PICK, 0, 0);
            },
            Reset if !a.busy => {
                a.set_range(false, a.duration());
                self.range(true, 0.);
            }
            Play => {
                if a.playing {
                    a.stop_preview()
                } else {
                    a.preview(true)
                }
            }
            Download if a.busy => {
                a.cancel();
                a.note("Canceling…", false);
            }
            Download if self.edit.is_null() => a.download(),
            _ => {}
        }
        if matches!(id, Reset | Replay) && previous != (self.app.from, self.app.to) && animate() {
            self.ui.animate_range(&self.app, previous);
            unsafe {
                SetTimer(self.hwnd, SLIDE, 15, None);
            }
        }
    }
    fn select_theme(&mut self, color: crate::Color) {
        let from = self.ui.switch_position(self.app.settings.theme);
        self.activate(Theme(color));
        if animate() {
            self.ui.switch_motion = Some((std::time::Instant::now(), from));
            unsafe {
                SetTimer(self.hwnd, SLIDE, 15, None);
            }
        }
    }
    fn drag(&mut self, x: i32, y: i32) {
        match self.ui.down {
            ThemeSwitch => {
                if let (Some(start), Some(b)) = (self.ui.switch_press, self.ui.bounds(ThemeSwitch))
                    && (self.ui.switch_drag.is_some() || (start - x).abs() > 3)
                {
                    self.ui.switch_drag = Some((0.5 + (x - b.cx()) as f32 / 34.).clamp(0., 1.));
                }
            }
            Handle(first) => {
                let b = self.ui.track;
                self.range(
                    first,
                    (x - b.x) as f64 * self.app.duration() / b.w as f64 - self.ui.grab_offset,
                );
            }
            Scroll => {
                let b = self.ui.scroll_area;
                let max = self.ui.max_scroll;
                let knob = b.h * b.h / (max + b.h);
                self.ui.scroll = ((y - b.y - knob / 2) * max / (b.h - knob).max(1)).clamp(0, max);
            }
            _ => {}
        }
    }
    fn pointer(&mut self, msg: u32, l: LPARAM) {
        let screen = matches!(msg, WM_NCMOUSEMOVE | WM_NCLBUTTONDOWN | WM_NCLBUTTONUP);
        let (x, y) = coords(self.hwnd, l, screen, unsafe { GetDpiForWindow(self.hwnd) });
        let mut hit = self.ui.hit(x, y);
        if matches!(msg, WM_LBUTTONDOWN | WM_NCLBUTTONDOWN) {
            self.end_edit(!matches!(hit, Clear | Paste | OpenFile | Close));
            self.ui.keyboard = false;
            if matches!(hit, Track | Handle(_)) {
                self.ui.cancel_range();
            }
            if let Handle(first) = hit {
                let t = self.ui.track;
                let marker = if first { self.app.from } else { self.app.to };
                self.ui.grab_offset = (x - t.x) as f64 * self.app.duration() / t.w as f64 - marker;
            } else if hit == Track {
                self.ui.grab_offset = 0.;
                let t = self.ui.track;
                let a = &self.app;
                let value = (x - t.x) as f64 / t.w as f64 * a.duration();
                hit = Handle(if a.to - a.from < 26. * a.duration() / t.w as f64 {
                    value <= (a.from + a.to) / 2.
                } else {
                    (value - a.from).abs() < (a.to - value).abs()
                });
            }
            if hit == ThemeSwitch {
                self.ui.switch_press = Some(x);
            }
            self.ui.down = hit;
            self.ui.focus = hit;
            unsafe {
                SetCapture(self.hwnd);
            }
            self.drag(x, y);
        } else if matches!(msg, WM_LBUTTONUP | WM_NCLBUTTONUP) {
            if matches!(self.ui.down, Handle(_)) {
                self.drag(x, y);
            }
            let pressed = std::mem::take(&mut self.ui.down);
            let dragged = self.ui.switch_drag;
            self.ui.switch_press = None;
            unsafe {
                ReleaseCapture();
            }
            if pressed == ThemeSwitch
                && let Some(v) = dragged
            {
                self.ui.switch_drag = Some(v);
                let target = if v >= 0.5 {
                    crate::Color::Light
                } else if self.app.settings.theme == crate::Color::Mocha {
                    crate::Color::Mocha
                } else {
                    self.app.settings.night.unwrap_or(crate::Color::Dark)
                };
                self.select_theme(target);
            } else if pressed == hit {
                self.activate(hit)
            }
        } else {
            unsafe {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | if screen { TME_NONCLIENT } else { 0 },
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
            }
            if self.ui.down != Blank {
                self.drag(x, y)
            } else if self.ui.hover == hit && !matches!(hit, Track | Handle(_)) {
                return;
            }
        }
        let a = &mut self.app;
        let t = self.ui.track;
        let hover = if matches!(self.ui.down, Handle(_)) {
            self.ui.down
        } else {
            hit
        };
        let seek = match hover {
            Handle(true) => Some(crate::preview::Seek {
                at: a.from,
                end: false,
            }),
            Handle(false) => Some(crate::preview::Seek {
                at: a.to,
                end: true,
            }),
            Track if t.w > 0 => {
                let at = ((x - t.x) as f64 * a.duration() / t.w as f64).clamp(0., a.duration());
                let end = at >= a.duration();
                Some(crate::preview::Seek { at, end })
            }
            _ => None,
        };
        a.hover(seek);
        self.set_hover(hit);
        if msg == WM_MOUSEMOVE && self.ui.play_motion_only() {
            self.redraw_preview();
        } else {
            redraw(self.hwnd);
        }
    }
    fn redraw_preview(&self) {
        let Some(v) = self.ui.bounds(Play) else {
            return redraw(self.hwnd);
        };
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd).max(1);
            let invalidate = |area: crate::paint::Rect| {
                InvalidateRect(
                    self.hwnd,
                    &RECT {
                        left: px(area.x, dpi),
                        top: px(area.y, dpi),
                        right: px(area.right(), dpi),
                        bottom: px(area.bottom(), dpi),
                    },
                    0,
                );
            };
            if self.app.playing {
                invalidate(v.inset(-1, -1));
                invalidate(self.ui.track.inset(-10, -11));
            } else {
                invalidate(crate::paint::r(v.cx() - 26, v.cy() - 26, 52, 52));
            }
        }
    }
    fn set_hover(&mut self, hit: Hit) {
        if self.ui.hover != hit {
            self.ui.set_hover(hit, animate());
            if self.ui.has_motion() {
                unsafe {
                    SetTimer(self.hwnd, SLIDE, 15, None);
                }
            }
        }
    }
    fn scroll(&mut self, delta: i32) {
        self.end_edit(true);
        if let Some((kind, i)) = self.ui.menu {
            let next =
                (i as i32 + delta.signum()).clamp(0, self.app.choices(kind).0.len() as i32 - 1);
            self.ui.menu = Some((kind, next as usize));
        } else if !self.ui.modal && !self.app.queue.is_empty() && !self.ui.advanced {
            let max = self.app.queue.len().saturating_sub(self.ui.page);
            self.ui.row = self
                .ui
                .row
                .saturating_add_signed(delta.signum() as isize)
                .min(max);
        } else if self.ui.advanced && !self.ui.modal {
            self.ui.scroll = (self.ui.scroll + delta).clamp(0, self.ui.max_scroll);
        }
        redraw(self.hwnd)
    }
    fn key(&mut self, key: u16) -> bool {
        self.key_with_modifiers(key, held(VK_CONTROL), held(VK_SHIFT))
    }
    fn key_with_modifiers(&mut self, key: u16, ctrl: bool, shift: bool) -> bool {
        if ctrl && key == VK_O && !self.ui.modal {
            self.activate(OpenFile);
            return true;
        }
        if let Some(field) = self.ui.active {
            match key {
                VK_ESCAPE => self.end_edit(false),
                VK_RETURN => self.end_edit(true),
                VK_TAB => {
                    self.end_edit(true);
                    self.ui.travel(shift);
                }
                VK_A if ctrl => unsafe {
                    SendMessageW(self.edit, EM_SETSEL, 0, -1);
                },
                VK_V if ctrl && field == Link => self.paste(),
                _ => return false,
            }
        } else if let Some((kind, i)) = self.ui.menu {
            match key {
                VK_ESCAPE => {
                    self.ui.menu = None;
                    self.ui.focus = Select(kind);
                }
                VK_UP => self.scroll(-1),
                VK_DOWN => self.scroll(1),
                VK_RETURN | VK_SPACE => self.activate(Item(i)),
                _ => {}
            }
        } else {
            let focus = self.ui.focus;
            match key {
                VK_V if ctrl => self.paste(),
                VK_L if ctrl && !self.ui.modal => self.begin_edit(Link),
                VK_ESCAPE if self.ui.modal => self.activate(Dismiss),
                VK_ESCAPE if self.ui.advanced => self.slide(false),
                VK_ESCAPE if self.app.playing => self.app.stop_preview(),
                VK_ESCAPE if !self.app.busy => self.app.clear(),
                VK_TAB => self.ui.travel(shift),
                VK_F1 => self.activate(Settings),
                VK_RETURN | VK_SPACE if self.ui.bounds(focus).is_some() => self.activate(focus),
                VK_SPACE if !self.ui.modal && self.ui.bounds(Play).is_some() => self.activate(Play),
                VK_PRIOR | VK_NEXT if self.ui.advanced => {
                    self.scroll(if key == VK_PRIOR { -174 } else { 174 })
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END
                    if matches!(focus, Handle(_))
                        && !self.ui.modal
                        && self.ui.bounds(focus).is_some() =>
                {
                    let first = matches!(focus, Handle(true));
                    let current = if first { self.app.from } else { self.app.to };
                    let step = if shift { 1. } else { 0.01 };
                    self.range(
                        first,
                        match key {
                            VK_HOME => 0.,
                            VK_END => self.app.duration(),
                            VK_LEFT | VK_DOWN => current - step,
                            _ => current + step,
                        },
                    );
                }
                _ => return false,
            }
        }
        redraw(self.hwnd);
        true
    }
}
impl Drop for State {
    fn drop(&mut self) {
        self.app.cancel();
        self.app.stop_preview();
        self.end_edit(false);
        for icon in self.icons {
            if !icon.is_null() {
                unsafe {
                    DestroyIcon(icon);
                }
            }
        }
    }
}

// The client covers the *entire* window. Windows still owns move/resize,
// keyboard system commands, multi-monitor work areas and snapping.
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: message-specific pointers provided by user32 are only used for the
    // duration of that message. The UI thread installs a stable RefCell at create
    // time and removes it before the box goes away. Never borrow across DefWindowProc.
    unsafe {
        match msg {
            WM_NCCALCSIZE => return 0,
            WM_NCACTIVATE => return 1,
            WM_NCPAINT | WM_ERASEBKGND => return 1,
            WM_GETMINMAXINFO => {
                let bounds = &mut *(l as *mut MINMAXINFO);
                let dpi = GetDpiForWindow(hwnd).max(96);
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    let b = mi.rcWork;
                    bounds.ptMaxPosition = POINT {
                        x: b.left - mi.rcMonitor.left,
                        y: b.top - mi.rcMonitor.top,
                    };
                    bounds.ptMaxSize = POINT {
                        x: b.right - b.left,
                        y: b.bottom - b.top,
                    };
                }
                bounds.ptMinTrackSize = POINT {
                    x: px(MIN_W, dpi),
                    y: px(MIN_H, dpi),
                };
                return 0;
            }
            WM_DPICHANGED => {
                let b = &*(l as *const RECT);
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    b.left,
                    b.top,
                    b.right - b.left,
                    b.bottom - b.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                PostMessageW(hwnd, REICON, 0, 0);
                redraw(hwnd);
                return 0;
            }
            WM_SIZE => {
                redraw(hwnd);
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<State>;
        let Some(cell) = ptr.as_ref() else {
            return DefWindowProcW(hwnd, msg, w, l);
        };
        if msg == WM_DROPFILES {
            let path = dropped_video(w as HDROP);
            if let Ok(mut s) = cell.try_borrow_mut()
                && !s.app.busy
                && !s.ui.modal
            {
                if let Some(path) = path {
                    s.open_video(path)
                } else {
                    s.app.note("Drop one video at a time.", true);
                    redraw(hwnd);
                }
            }
            return 0;
        }
        if msg == OPEN_VIDEO {
            {
                let s = cell.borrow();
                if s.app.busy || s.ui.modal || s.closing {
                    return 0;
                }
            }
            EnableWindow(hwnd, 0);
            let chosen = rfd::FileDialog::new()
                .set_title("Open video")
                .add_filter("Video files", crate::media::local::VIDEO_TYPES)
                .pick_file();
            EnableWindow(hwnd, 1);
            SetActiveWindow(hwnd);
            if let Some(path) = chosen {
                cell.borrow_mut().open_video(path);
            }
            redraw(hwnd);
            return 0;
        }
        if msg == PICK {
            let folder = cell.borrow().app.settings.folder.clone();
            EnableWindow(hwnd, 0);
            let chosen = rfd::FileDialog::new()
                .set_title("Save to")
                .set_directory(folder)
                .pick_folder();
            EnableWindow(hwnd, 1);
            SetActiveWindow(hwnd);
            if let Some(path) = chosen {
                let mut s = cell.borrow_mut();
                s.app.settings.folder = path;
                s.app.persist();
                redraw(hwnd)
            }
            return 0;
        }
        if msg == WM_COMMAND && (w >> 16) as u32 == EN_CHANGE {
            SetTimer(hwnd, TYPING, 480, None);
            return 0;
        }
        if let Ok(mut state) = cell.try_borrow_mut() {
            let s = &mut *state;
            match msg {
                WM_NCHITTEST => {
                    let dpi = GetDpiForWindow(hwnd);
                    let (x, y) = coords(hwnd, l, true, dpi);
                    let (width, height) = window_area(hwnd);
                    return hit_test(
                        &s.ui,
                        x,
                        y,
                        width * 96 / dpi as i32,
                        height * 96 / dpi as i32,
                    ) as isize;
                }
                WM_NCLBUTTONDOWN | WM_NCLBUTTONUP | WM_NCLBUTTONDBLCLK
                    if w == HTMAXBUTTON as usize =>
                {
                    s.pointer(
                        if msg == WM_NCLBUTTONDBLCLK {
                            WM_NCLBUTTONDOWN
                        } else {
                            msg
                        },
                        l,
                    );
                    return 0;
                }
                WM_NCMOUSEMOVE if w == HTMAXBUTTON as usize => s.pointer(msg, l),
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    s.pointer(msg, l);
                    return 0;
                }
                WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                    s.set_hover(Blank);
                    s.app.hover(None);
                    if s.ui.play_motion_only() {
                        s.redraw_preview();
                    } else {
                        redraw(hwnd);
                    }
                    return 0;
                }
                WM_CAPTURECHANGED => {
                    s.ui.switch_press = None;
                    s.ui.switch_drag = None;
                    s.ui.down = Blank;
                    redraw(hwnd);
                    return 0;
                }
                WM_MOUSEWHEEL => {
                    let delta = (w >> 16) as i16 as i32;
                    s.scroll(-delta * 44 / 120);
                    return 0;
                }
                WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
                    let mut point = POINT::default();
                    GetCursorPos(&mut point);
                    ScreenToClient(hwnd, &mut point);
                    let dpi = GetDpiForWindow(hwnd) as i32;
                    let id = s.ui.hit(point.x * 96 / dpi, point.y * 96 / dpi);
                    let cursor = match id {
                        Handle(_) | Track => IDC_SIZEWE,
                        Edit(_) => IDC_IBEAM,
                        Blank | Overlay => IDC_ARROW,
                        _ => IDC_HAND,
                    };
                    SetCursor(LoadCursorW(null_mut(), cursor));
                    return 1;
                }
                WM_CTLCOLOREDIT => {
                    let p = s.app.settings.theme.colors();
                    SetTextColor(w as HDC, rgb(p.fg));
                    SetBkColor(w as HDC, rgb(p.input));
                    return s.brush as isize;
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(hwnd, &mut ps);
                    if IsIconic(hwnd) == 0 {
                        // Normal input and resize invalidate the whole window.
                        // A playback wake only invalidates the picture and timeline.
                        let fast = ps.rcPaint.top > 0
                            && s.canvas
                                .as_mut()
                                .is_some_and(|c| view::playback_frame(c, &mut s.ui, &s.app));
                        if !fast {
                            s.layout();
                        }
                        if let Some(c) = &s.canvas {
                            c.present(dc)
                        }
                    }
                    EndPaint(hwnd, &ps);
                    return 0;
                }
                REICON => {
                    s.icons();
                    redraw(hwnd);
                    return 0;
                }
                WAKE => {
                    let waiting = s.app.waveform.is_none();
                    let mut tiles = s.app.tiles.each_ref().map(Option::is_none);
                    let frames = s.app.pump();
                    if frames {
                        s.redraw_preview();
                        return 0;
                    }
                    for (missing, cell) in tiles.iter_mut().zip(&s.app.tiles) {
                        *missing &= cell.is_some();
                    }
                    let wave = waiting && s.app.waveform.as_ref().is_some_and(|v| !v.is_empty());
                    if (wave || tiles.contains(&true)) && !s.closing && animate() {
                        if wave {
                            s.ui.wave_motion = Some(std::time::Instant::now());
                        }
                        s.ui.reveal_tiles(tiles);
                        SetTimer(hwnd, SLIDE, 15, None);
                    }
                    if s.app.exit_after_update
                        || (s.closing && !s.app.busy && s.app.updating.is_none())
                    {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    redraw(hwnd);
                    return 0;
                }
                WM_TIMER if w == TYPING => {
                    KillTimer(hwnd, TYPING);
                    if s.ui.active == Some(Link) && crate::model::pasted(&s.value()).is_some() {
                        s.end_edit(true);
                        redraw(hwnd)
                    }
                    return 0;
                }
                WM_TIMER if w == ACTIVITY => {
                    if s.app.loading || s.app.busy || (s.app.waveform_loading() && animate()) {
                        redraw(hwnd)
                    }
                    return 0;
                }
                WM_TIMER if w == STILL => {
                    KillTimer(hwnd, STILL);
                    if let Some((id, at)) = s.still.take()
                        && id == s.app.sink.id
                        && !s.app.playing
                        && !s.app.busy
                        && !s.closing
                    {
                        s.app.preview_at(false, at);
                    }
                    return 0;
                }
                WM_TIMER if w == UPDATES => {
                    if !s.closing && !s.ui.modal {
                        s.app.schedule_update();
                    }
                    return 0;
                }
                WM_TIMER if w == SLIDE => {
                    let preview_only = s.ui.play_motion_only();
                    s.ui.tick();
                    if !s.ui.has_motion() {
                        KillTimer(hwnd, SLIDE);
                    }
                    if preview_only {
                        s.redraw_preview();
                    } else {
                        redraw(hwnd);
                    }
                    return 0;
                }
                WM_CLOSE => {
                    s.app.stop_preview();
                    s.app.cancel();
                    s.app.stop_update();
                    s.end_edit(false);
                    if s.app.busy || s.app.updating.is_some() {
                        s.closing = true;
                        ShowWindow(hwnd, SW_HIDE);
                        return 0;
                    }
                }
                WM_CANCELMODE | WM_KILLFOCUS if w != s.edit as usize => {
                    s.ui.menu = None;
                    s.ui.switch_press = None;
                    s.ui.switch_drag = None;
                    s.ui.down = Blank;
                    redraw(hwnd);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

struct Window {
    hwnd: HWND,
    state: Box<RefCell<State>>,
}
impl Window {
    fn create(app: App) -> Result<Self, std::io::Error> {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = w!("Kitclip.Native");
            let descriptor = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc),
                hInstance: instance,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassW(&descriptor) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(std::io::Error::last_os_error());
            }
            let dpi = GetDpiForSystem();
            let mut work = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0);
            let width = px(1024, dpi)
                .min(work.right - work.left)
                .max(px(MIN_W, dpi));
            let height = px(740, dpi).min(work.bottom - work.top).max(px(MIN_H, dpi));
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_ACCEPTFILES,
                class,
                w!("Kitclip"),
                WS_POPUP
                    | WS_THICKFRAME
                    | WS_MINIMIZEBOX
                    | WS_MAXIMIZEBOX
                    | WS_SYSMENU
                    | WS_CLIPCHILDREN,
                (work.left + work.right - width) / 2,
                (work.top + work.bottom - height) / 2,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let state = Box::new(RefCell::new(State::new(hwnd, app)));
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&*state as *const RefCell<State>) as isize,
            );
            let border = DWMWA_COLOR_NONE;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&raw const border).cast(),
                4,
            );
            let corners = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const corners).cast(),
                4,
            );
            // Never expose a default white client before the theme has been applied.
            state.borrow_mut().icons();
            state.borrow_mut().layout();
            Ok(Self { hwnd, state })
        }
    }
    fn dispatch(&self, m: &MSG) {
        unsafe {
            let edit = self.state.borrow().edit;
            if m.message == WM_KEYDOWN
                && (m.hwnd == self.hwnd || m.hwnd == edit)
                && self.state.borrow_mut().key(m.wParam as u16)
            {
                return;
            }
            TranslateMessage(m);
            DispatchMessageW(m);
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
        }
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _graphics = Engine::start()?;
    let base = std::env::current_exe()?.parent().unwrap().to_owned();
    let root = dirs::data_local_dir().ok_or("No local application folder.")?;
    let portable = base.join("portable.flag").is_file();
    let data = if portable {
        base.join("data")
    } else {
        root.join("Kitclip")
    };
    fs::create_dir_all(&data)?;
    let config = data.join("settings.json");
    let settings = if portable {
        Preferences::read(&config)
    } else {
        Preferences::load(&config, &root.join("Clipline").join("settings.json"))
    };
    let window = Window::create(App::new(settings, config))?;
    if let Some(arg) = std::env::args_os().nth(1) {
        let path = PathBuf::from(arg);
        window
            .state
            .borrow_mut()
            .open_video(std::path::absolute(&path).unwrap_or(path));
    }
    unsafe {
        ShowWindow(window.hwnd, SW_SHOW);
        UpdateWindow(window.hwnd);
        window.state.borrow_mut().app.schedule_update();
        if window.state.borrow().app.local.is_none() && window.state.borrow().app.updating.is_none()
        {
            window.state.borrow_mut().app.warm = Some(crate::media::source::warm());
        }
        SetTimer(window.hwnd, ACTIVITY, 350, None);
        SetTimer(window.hwnd, UPDATES, 60_000, None);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(std::io::Error::last_os_error().into()),
                0 => break,
                _ => window.dispatch(&msg),
            }
        }
    }
    Ok(())
}
