//! Kitclip's custom controls. The hit list is built from the same rectangles
//! we paint, including the moving/scrolling areas and the title bar.
use crate::{
    Color,
    media::{Container, h3::Rotation},
    model::{App, Choice, Field, time},
    paint::{CENTER, Canvas, LEFT, RIGHT, Rect, r},
};
use Field::*;
use Hit::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Hit {
    #[default]
    Blank,
    Minimize,
    Maximize,
    Close,
    Folder,
    Settings,
    Theme(Color),
    ThemeSwitch,
    Daily,
    AutoInstall,
    KeepPrevious,
    Channel(bool),
    CheckUpdate,
    RollBack,
    UpdateRetry,
    Dismiss,
    Edit(Field),
    Clear,
    Paste,
    OpenFile,
    H3,
    Rotate(Rotation),
    Length(crate::media::h3::Length),
    MoveRange,
    Play,
    Video,
    Audio,
    Transcript,
    Instrumental,
    Replay,
    Page(bool),
    Select(Choice),
    Item(usize),
    Back,
    More,
    ResetAdvanced,
    Metadata,
    Choose,
    Reset,
    Track,
    Handle(bool),
    Download,
    Reveal,
    Scroll,
    Overlay,
    Retry,
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    card: u32,
    foot: u32,
    pub input: u32,
    pub fg: u32,
    sub: u32,
    line: u32,
    rim: u32,
    over: u32,
    selected: u32,
    accent: u32,
    on: u32,
    muted: u32,
    danger: u32,
}
impl Color {
    pub fn colors(self) -> Palette {
        match self {
            Self::Dark => Palette {
                bg: 0x09090b,
                card: 0x19191b,
                foot: 0x202023,
                input: 0x232326,
                fg: 0xf4f4f5,
                sub: 0xaaaab4,
                line: 0x303034,
                rim: 0x424247,
                over: 0x323236,
                selected: 0x2d2d30,
                accent: 0xe4e4e7,
                on: 0x111113,
                muted: 0x74747e,
                danger: 0xff777c,
            },
            Self::Light => Palette {
                bg: 0xf4f4f5,
                card: 0xffffff,
                foot: 0xfafafa,
                input: 0xffffff,
                fg: 0x18181b,
                sub: 0x666670,
                line: 0xe2e2e7,
                rim: 0xdadade,
                over: 0xededf0,
                selected: 0xf2f2f3,
                accent: 0x18181b,
                on: 0xffffff,
                muted: 0x8a8a93,
                danger: 0xb91c1c,
            },
            Self::Mocha => Palette {
                bg: 0x181825,
                card: 0x1e1e2e,
                foot: 0x242438,
                input: 0x29293e,
                fg: 0xcdd6f4,
                sub: 0xa6adc8,
                line: 0x343449,
                rim: 0x45475a,
                over: 0x39394f,
                selected: 0x353348,
                accent: 0xcba6f7,
                on: 0x1e1e2e,
                muted: 0x7f849c,
                danger: 0xf38ba8,
            },
        }
    }
}

#[derive(Default)]
pub struct Ui {
    pub controls: Vec<(Hit, Rect)>,
    pub hover: Hit,
    pub focus: Hit,
    pub down: Hit,
    pub keyboard: bool,
    pub active: Option<Field>,
    pub modal: bool,
    pub menu: Option<(Choice, usize)>,
    pub advanced: bool,
    pub slide: f32,
    pub motion: Option<(Instant, f32)>,
    pub scroll: i32,
    pub max_scroll: i32,
    pub scroll_area: Rect,
    pub track: Rect,
    pub row: usize,
    pub page: usize,
    pub grab_offset: f64,
    pub editor: Rect,
    pub zoom: bool,
    pub switch_motion: Option<(Instant, f32)>,
    pub switch_press: Option<i32>,
    pub switch_drag: Option<f32>,
}
impl Ui {
    pub fn hit(&self, x: i32, y: i32) -> Hit {
        self.controls
            .iter()
            .rev()
            .find(|(_, b)| b.contains(x, y))
            .map(|(h, _)| *h)
            .unwrap_or_default()
    }
    pub fn bounds(&self, h: Hit) -> Option<Rect> {
        self.controls
            .iter()
            .rev()
            .find(|(k, _)| *k == h)
            .map(|(_, b)| *b)
    }
    pub fn switch_position(&self, theme: Color) -> f32 {
        let end = if theme == Color::Light { 1. } else { 0. };
        if let Some(x) = self.switch_drag {
            return x;
        }
        if let Some((start, from)) = self.switch_motion {
            let t = (start.elapsed().as_secs_f32() / 0.205).min(1.);
            return from + (end - from) * t * t * (3. - 2. * t);
        }
        end
    }
    pub fn tick(&mut self) -> bool {
        if self
            .switch_motion
            .is_some_and(|(start, _)| start.elapsed().as_millis() >= 205)
        {
            self.switch_motion = None;
        }
        let Some((start, from)) = self.motion else {
            return false;
        };
        let t = (start.elapsed().as_secs_f32() / 0.185).min(1.);
        let end = self.advanced as u8 as f32;
        self.slide = from + (end - from) * (1. - (1. - t).powi(3));
        if t >= 1. {
            self.motion = None;
            self.slide = end
        }
        true
    }
    pub fn change_page(&mut self, advanced: bool, animate: bool) {
        self.advanced = advanced;
        self.menu = None;
        self.scroll = 0;
        self.focus = if advanced { Back } else { More };
        if animate {
            self.motion = Some((Instant::now(), self.slide))
        } else {
            self.motion = None;
            self.slide = advanced as u8 as f32;
        }
    }
    pub fn travel(&mut self, backwards: bool) {
        let mut list: Vec<_> = self
            .controls
            .iter()
            .map(|q| q.0)
            .filter(|k| !matches!(k, Overlay | Blank | Scroll | Track))
            .collect();
        if backwards {
            list.reverse()
        }

        if !list.is_empty() {
            let i = list
                .iter()
                .position(|&q| q == self.focus)
                .map(|i| (i + 1) % list.len())
                .unwrap_or(0);
            self.focus = list[i];
            self.keyboard = true;
        }
    }
}

struct Scene<'a> {
    c: &'a mut Canvas,
    u: &'a mut Ui,
    a: &'a App,
    p: Palette,
    limit: Option<Rect>,
}
impl Scene<'_> {
    fn hot(&self, id: Hit) -> bool {
        self.u.hover == id || self.u.down == id
    }
    fn control(&mut self, id: Hit, b: Rect) {
        let b = self.limit.map_or(b, |v| v.intersect(b));
        if b.h < 3 || b.w < 3 {
            return;
        }
        self.u.controls.push((id, b));
        if self.u.keyboard && self.u.focus == id {
            let ring = b.inset(-2, -2);
            self.c.panel(ring, 10, self.p.accent, self.p.card);
        }
    }
    fn text(&mut self, b: Rect, s: &str) {
        self.c.text(b, s, 14, false, self.p.fg, LEFT)
    }
    fn label(&mut self, b: Rect, s: &'static str) {
        self.c.heading(b, s, 14, self.p.fg)
    }
    fn small(&mut self, b: Rect, s: &str) {
        self.c.text(b, s, 13, false, self.p.sub, LEFT)
    }
    fn button(
        &mut self,
        id: Hit,
        b: Rect,
        title: &'static str,
        icon: &'static str,
        enabled: bool,
        primary: bool,
    ) {
        let p = self.p;
        if enabled {
            self.control(id, b)
        }
        let hot = enabled && self.hot(id);
        let (bg, border, fg) = if primary && enabled {
            (if hot { p.fg } else { p.accent }, p.accent, p.on)
        } else if primary {
            (p.line, p.rim, p.muted)
        } else {
            (
                if hot { p.over } else { p.input },
                p.rim,
                if enabled { p.fg } else { p.muted },
            )
        };
        self.c.panel(b, 9, border, bg);
        self.c.button_content(b, icon, title, 15, fg);
    }
    fn tool(&mut self, id: Hit, b: Rect, icon: &'static str) {
        self.control(id, b);
        let hot = self.hot(id);
        if hot {
            self.c
                .fill(b, 7, if id == Close { 0xd62d43 } else { self.p.over })
        }
        self.c.icon(
            b,
            icon,
            15,
            if hot && id == Close {
                0xffffff
            } else {
                self.p.fg
            },
        );
    }
    fn header(&mut self, w: i32) {
        let p = self.p;
        let m = 28;
        self.c.logo(m - 1, 16, 32, self.a.settings.theme);
        self.c.heading(r(m + 42, 12, 132, 40), "Kitclip", 21, p.fg);
        self.button(
            Folder,
            r(w - 413, 15, 120, 34),
            "Open folder",
            "\u{e8b7}",
            true,
            false,
        );
        let track = r(w - 285, 15, 70, 34);
        self.control(ThemeSwitch, track);
        let color = self.a.settings.theme;
        let t = self.u.switch_position(color);
        self.c.panel(
            track,
            17,
            if self.hot(ThemeSwitch) { p.sub } else { p.rim },
            p.input,
        );
        let x = track.cx();
        let y = track.cy();
        let cx = x as f32 + (t - 0.5) * 34.;
        let hint = if t < 0.5 { x + 17 } else { x - 17 };
        let fade = (((hint as f32 - cx).abs() - 22.) / 12.).clamp(0., 1.);
        if fade > 0. {
            let component = |n: u32| {
                let a = ((p.input >> n) & 255) as f32;
                let b = ((p.sub >> n) & 255) as f32;
                (a + (b - a) * fade * 0.82).round() as u32
            };
            self.c.theme_symbol(
                hint as f32,
                y as f32,
                if t < 0.5 { 1. } else { 0. },
                component(16) << 16 | component(8) << 8 | component(0),
                true,
            );
        }
        self.c
            .fill(r(cx.round() as i32 - 14, y - 14, 28, 28), 14, p.accent);
        self.c.theme_symbol(cx.round(), y as f32, t, p.on, false);
        self.button(
            Settings,
            r(w - 207, 15, 34, 34),
            "",
            "\u{e713}",
            true,
            false,
        );
        self.c.fill(r(w - 157, 22, 1, 20), 0, p.line);
        for (i, id) in [Minimize, Maximize, Close].iter().enumerate() {
            let b = r(w - 145 + i as i32 * 44, 12, 42, 40);
            self.control(*id, b);
            let hot = self.hot(*id);
            let x = b.cx();
            let y = b.cy();
            if hot {
                self.c
                    .fill(b, 8, if *id == Close { p.danger } else { p.over })
            }
            let fg = if *id == Close && hot { p.on } else { p.fg };
            match id {
                Minimize => self.c.line(x - 5, y, x + 5, y, 1.25, fg),
                Maximize => {
                    let bg = if hot { p.over } else { p.bg };
                    if self.u.zoom {
                        self.c.panel(r(x - 3, y - 6, 10, 10), 2, fg, bg);
                        self.c.fill(r(x - 7, y - 4, 12, 12), 2, bg);
                        self.c.panel(r(x - 6, y - 3, 10, 10), 2, fg, bg);
                    } else {
                        self.c.panel(r(x - 6, y - 6, 12, 12), 2, fg, bg)
                    }
                }
                _ => {
                    self.c.line(x - 5, y - 5, x + 5, y + 5, 1.25, fg);
                    self.c.line(x + 5, y - 5, x - 5, y + 5, 1.25, fg);
                }
            }
        }
    }
    fn field(&mut self, k: Field, b: Rect, text: &str, hint: &str, enabled: bool) {
        let p = self.p;
        let active = self.u.active == Some(k);
        if enabled {
            self.control(Edit(k), b)
        }
        self.c.panel(
            b,
            9,
            if active {
                p.accent
            } else if self.hot(Edit(k)) && enabled {
                p.sub
            } else {
                p.rim
            },
            p.input,
        );
        let mut t = b.inset(10, 0);
        if k == Link {
            self.c.icon(
                r(b.x + 9, b.y, 18, b.h),
                if self.a.local.is_some() && !active {
                    "\u{e714}"
                } else {
                    "\u{e71b}"
                },
                14,
                p.sub,
            );
            t.x += 23;
            t.w -= 23;
            if !text.is_empty() && enabled {
                t.w -= 29;
                self.tool(Clear, r(b.right() - 30, b.y + 3, 26, b.h - 6), "\u{e711}");
            } else if !active && b.w >= 300 {
                t.w -= 57;
                self.c.text(
                    r(b.right() - 69, b.y, 58, b.h),
                    "Ctrl + V",
                    12,
                    false,
                    p.sub,
                    RIGHT,
                );
            }
        }
        if active {
            self.u.editor = t
        } else {
            self.c.text(
                t,
                if text.is_empty() { hint } else { text },
                14,
                false,
                if text.is_empty() || !enabled {
                    p.sub
                } else {
                    p.fg
                },
                if matches!(k, Start | End) {
                    CENTER
                } else {
                    LEFT
                },
            );
        }
    }
    fn preview(&mut self, b: Rect) {
        let a = self.a;
        let p = self.p;
        self.c.panel(b, 15, p.line, p.card);
        let top = b.inset(17, 0);
        let name = a
            .local
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy());
        let width = top.w - 232;
        self.field(
            Link,
            r(top.x, b.y + 17, width, 34),
            name.as_deref().unwrap_or(&a.url),
            if width < 240 {
                "Paste a link"
            } else {
                "Paste links or a playlist"
            },
            !a.busy,
        );
        self.button(
            OpenFile,
            r(top.right() - 222, b.y + 17, 102, 34),
            "Open file",
            "\u{e8e5}",
            !a.busy,
            false,
        );
        self.button(
            Paste,
            r(top.right() - 112, b.y + 17, 112, 34),
            "Paste link",
            "\u{e77f}",
            !a.busy,
            true,
        );
        self.c.fill(r(b.x + 1, b.y + 67, b.w - 2, 1), 0, p.line);
        let v = r(b.x + 1, b.y + 68, b.w - 2, b.h - 69);
        self.c.clip(b.inset(1, 1), 14);
        if !a.queue.is_empty() {
            self.queue(v);
            self.c.reset_clip();
            return;
        }
        self.u.row = 0;
        if let Some(m) = &a.media {
            if let Some(f) = &a.frame {
                self.c.fill(v, 0, 0x0b0b0e);
                self.c.frame(v, f, a.h3_rotation().unwrap_or_default());
            }
            if !a.playing || a.frame.is_none() || self.hot(Play) {
                let (fg, muted) = if a.frame.is_some() {
                    self.c.shade(r(v.x, v.bottom() - 70, v.w, 70), 178);
                    (0xffffff, 0xd9d9df)
                } else {
                    (p.fg, p.sub)
                };
                self.c.text(
                    r(v.x + 18, v.bottom() - 63, v.w - 36, 22),
                    format!("{}  ·  {}", m.source, m.creator).trim_end_matches([' ', '·']),
                    13,
                    false,
                    muted,
                    LEFT,
                );
                self.c.text(
                    r(v.x + 18, v.bottom() - 41, v.w - 36, 26),
                    &m.title,
                    16,
                    true,
                    fg,
                    LEFT,
                );
            }
            if (a.local.is_some() || m.preview.is_some()) && !a.busy {
                self.control(Play, v);
                if !a.playing || self.hot(Play) {
                    let knob = r(v.cx() - 21, v.cy() - 21, 42, 42);
                    self.c
                        .fill(knob, 21, if self.hot(Play) { p.fg } else { p.accent });
                    self.c.icon(
                        knob,
                        if a.playing { "\u{e769}" } else { "\u{e768}" },
                        18,
                        p.on,
                    );
                }
            } else if a.frame.is_none() {
                self.c.icon(
                    r(v.x, v.cy() - 20, v.w, 40),
                    if m.audio_only { "\u{e8d6}" } else { "\u{e714}" },
                    26,
                    p.sub,
                );
            }
        } else {
            let y = v.cy() - 49;
            let icon = r(v.cx() - 19, y, 38, 38);
            self.c.fill(icon, 10, p.over);
            self.c.icon(
                icon,
                if a.loading {
                    "\u{e917}"
                } else if a.error {
                    "\u{e7ba}"
                } else {
                    "\u{e714}"
                },
                18,
                p.fg,
            );
            self.c.text(
                r(v.x, y + 47, v.w, 24),
                if a.loading {
                    if a.local.is_some() {
                        "Reading video…"
                    } else {
                        "Reading link…"
                    }
                } else if a.error {
                    "Couldn’t load media"
                } else {
                    "Media preview"
                },
                15,
                true,
                p.fg,
                CENTER,
            );
            if a.error && (!a.url.is_empty() || a.local.is_some()) {
                self.button(
                    Retry,
                    r(v.cx() - 46, y + 78, 92, 30),
                    "Try again",
                    "",
                    true,
                    false,
                )
            } else {
                self.c.text(
                    r(v.x + 8, y + 73, v.w - 16, 23),
                    if a.loading {
                        "Checking formats and duration"
                    } else {
                        "Paste a link or drop a video here  ·  Ctrl + O"
                    },
                    13,
                    false,
                    p.sub,
                    CENTER,
                );
            }
        }
        self.c.reset_clip();
    }
    fn select(&mut self, kind: Choice, b: Rect, enabled: bool) {
        let (labels, index) = self.a.choices(kind);
        let p = self.p;
        let id = Select(kind);
        if enabled {
            self.control(id, b)
        }
        self.c.panel(
            b,
            9,
            if self.hot(id) && enabled {
                p.sub
            } else {
                p.rim
            },
            p.input,
        );
        self.c.text(
            r(b.x + 10, b.y, b.w - 35, b.h),
            &labels[index],
            14,
            false,
            if enabled { p.fg } else { p.muted },
            LEFT,
        );
        self.c
            .icon(r(b.right() - 27, b.y, 23, b.h), "\u{e70d}", 11, p.sub);
    }
    fn h3_profile(&mut self, b: Rect) {
        let a = self.a;
        let p = self.p;
        let compact = b.h < 244;
        let row = ((b.h - if compact { 151 } else { 178 }) / 3).clamp(22, 42);
        let y = b.y + 34;
        let audio = if a.media.as_ref().is_some_and(|m| m.silent) {
            "No audio"
        } else {
            "AAC · 32 kHz stereo"
        };
        for (i, (name, value)) in [
            ("Video", "H.264 · MP4"),
            ("Output", "24 fps · 720p max"),
            ("Audio", audio),
        ]
        .into_iter()
        .enumerate()
        {
            let top = y + i as i32 * row;
            self.small(r(b.x, top, 78, row), name);
            self.c.text(
                r(b.x + 80, top, b.w - 80, row),
                value,
                14,
                false,
                p.fg,
                RIGHT,
            );
            self.c.fill(r(b.x, top + row - 1, b.w, 1), 0, p.line);
        }
        let top = y + 3 * row + 8;
        self.small(r(b.x, top, 74, 30), "Rotate ↻");
        let left = b.x + 76;
        let stride = (b.w - 76 + 5) / 4;
        let slot = |i: usize, top: i32| {
            let x = left + i as i32 * stride;
            r(x, top, if i == 3 { b.right() - x } else { stride - 5 }, 30)
        };
        for (i, (angle, label)) in [
            (Rotation::Deg0, "0°"),
            (Rotation::Deg90, "90°"),
            (Rotation::Deg180, "180°"),
            (Rotation::Deg270, "270°"),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                Rotate(angle),
                slot(i, top),
                label,
                "",
                !a.busy,
                a.h3_rotation() == Some(angle),
            );
        }
        let duration_y = top + 36;
        self.small(r(b.x, duration_y, 74, 30), "Length");
        for (i, length) in crate::media::h3::Length::ALL.into_iter().enumerate() {
            self.button(
                Length(length),
                slot(i, duration_y),
                length.label(),
                "",
                !a.busy && length.fits(a.duration()),
                a.locked_length() == Some(length),
            );
        }
        let name_y = duration_y + 37;
        let name = if compact {
            self.small(r(b.x, name_y, 74, 32), "File name");
            r(left, name_y, b.right() - left, 32)
        } else {
            self.label(r(b.x, name_y, b.w, 20), "File name");
            r(b.x, name_y + 24, b.w, 32)
        };
        self.field(
            Name,
            name,
            &a.advanced.name,
            if compact {
                "Auto · _H3.mp4"
            } else {
                "Media title + range + _H3.mp4"
            },
            !a.busy,
        );
    }
    fn basic(&mut self, b: Rect) {
        let a = self.a;
        let p = self.p;
        let g = ((b.h - 197) / 3).clamp(4, 26);
        self.c.heading(
            r(b.x, b.y, b.w - 70, 24),
            if a.h3() {
                "Character swap"
            } else if a.local.is_some() {
                "Save options"
            } else {
                "Download options"
            },
            16,
            p.fg,
        );
        self.button(
            H3,
            r(b.right() - 62, b.y - 2, 62, 28),
            "H3",
            if a.h3() { "\u{e73e}" } else { "" },
            !a.busy
                && !a.loading
                && a.media.is_some()
                && a.queue.is_empty()
                && !a.media.as_ref().is_some_and(|m| m.audio_only),
            a.h3(),
        );
        if a.h3() {
            self.h3_profile(b);
            return;
        }
        let y = b.y + 24 + g;
        self.label(r(b.x, y, b.w, 20), "Format");
        use crate::media::tools::Extra;
        let text = a.extra == Extra::Transcript;
        let vocal = a.extra == Extra::Instrumental;
        let w = (b.w - 12) / 3;
        for (i, id) in [Video, Audio, Transcript].into_iter().enumerate() {
            let active = if text {
                id == Transcript
            } else if a.audio {
                id == Audio
            } else {
                id == Video
            };
            let enabled = !a.busy
                && !(a.queue.is_empty()
                    && a.media
                        .as_ref()
                        .is_some_and(|m| if id == Video { m.audio_only } else { m.silent }));
            let t = r(
                b.x + i as i32 * (w + 6),
                y + 25,
                if i == 2 { b.w - 2 * (w + 6) } else { w },
                54,
            );
            if enabled {
                self.control(id, t)
            }
            self.c.panel(
                t,
                9,
                if active || self.hot(id) && enabled {
                    p.sub
                } else {
                    p.line
                },
                if active { p.selected } else { p.card },
            );
            let extra = match id {
                Video => match a.video_container {
                    Container::Mkv => "MKV",
                    Container::Mp4 => "MP4",
                    _ if a.local.is_some() && !a.advanced.fast_cut => "MP4",
                    _ => "Auto",
                },
                Audio if vocal => "Music",
                Audio => match a.audio_container {
                    Container::Flac => "FLAC",
                    Container::Wav => "WAV",
                    _ => "MP3",
                },
                _ => "TXT",
            };
            let fg = if enabled { p.fg } else { p.muted };
            self.c.text(
                r(t.x, t.y + 7, t.w, 20),
                ["Video", "Audio", "Transcript"][i],
                14,
                true,
                fg,
                CENTER,
            );
            self.c.text(
                r(t.x, t.y + 27, t.w, 19),
                extra,
                12,
                false,
                if enabled { p.sub } else { p.muted },
                CENTER,
            )
        }
        let y = y + 84 + g;
        let local_video = a.local.is_some() && !a.audio;
        let q = r(b.x, y + 25, b.w, 32);
        if text {
            self.label(r(b.x, y, b.w, 20), "Offline transcription");
            self.small(q, "Whisper  ·  Automatic language detection");
        } else {
            self.label(
                r(b.x, y, b.w, 20),
                if local_video { "Clip mode" } else { "Quality" },
            );
            if a.audio {
                let t = r(b.right() - 142, y - 2, 142, 23);
                self.button(
                    Instrumental,
                    t,
                    "Remove vocals",
                    if vocal { "\u{e73e}" } else { "" },
                    !a.busy,
                    vocal,
                )
            }
            if local_video {
                self.select(Choice::Cut, q, !a.busy)
            } else if vocal {
                self.small(q, "Instrumental MP3  ·  192 kbps")
            } else if a.audio && a.audio_container != Container::Auto {
                self.small(q, "Lossless · source quality")
            } else {
                self.select(Choice::Quality, q, !a.busy)
            }
        }
        let t = r(b.x, q.bottom() + g, b.w, 32);
        if text || vocal {
            self.small(
                t,
                if text {
                    "Plain text  ·  Saved beside your downloads"
                } else {
                    "Spleeter  ·  Processed on this PC"
                },
            );
            return;
        }
        self.control(More, t);
        self.c
            .panel(t, 9, p.rim, if self.hot(More) { p.over } else { p.input });
        self.c.icon(r(t.x + 8, t.y, 20, t.h), "\u{e9e9}", 15, p.fg);
        self.label(r(t.x + 34, t.y, t.w - 74, t.h), "Advanced options");
        self.c
            .icon(r(t.right() - 27, t.y, 22, t.h), "\u{e76c}", 12, p.sub);
    }
    fn advanced(&mut self, b: Rect) {
        let p = self.p;
        let a = self.a;
        self.tool(Back, r(b.x - 3, b.y - 3, 30, 30), "\u{e72b}");
        self.c
            .heading(r(b.x + 33, b.y, b.w - 91, 24), "Advanced options", 15, p.fg);
        self.button(
            ResetAdvanced,
            r(b.right() - 55, b.y - 2, 55, 28),
            "Reset",
            "",
            !a.busy,
            false,
        );
        let v = r(b.x, b.y + 36, b.w, b.h - 36);
        self.u.scroll_area = v;
        let content = if a.local.is_some() {
            178
        } else if a.audio {
            341
        } else {
            421
        };
        self.u.max_scroll = (content - v.h).max(0);
        self.u.scroll = self.u.scroll.min(self.u.max_scroll);
        let off = self.u.scroll;
        self.c.clip(v, 0);
        self.limit = Some(v);
        let x = v.x + 2;
        let w = v.w - 14;
        let mut y = v.y + 2 - off;
        self.label(r(x, y, w, 20), "File name");
        self.field(
            Name,
            r(x, y + 25, w, 32),
            &a.advanced.name,
            "Use media title",
            !a.busy,
        );
        y += 66;
        self.label(
            r(x, y, w, 20),
            if a.audio {
                "Audio format"
            } else {
                "Video container"
            },
        );
        self.select(Choice::Container, r(x, y + 25, w, 32), !a.busy);
        y += 66;
        if !a.audio && a.local.is_none() {
            self.label(r(x, y, w, 20), "Clip mode");
            self.select(Choice::Cut, r(x, y + 24, w, 32), !a.busy);
            self.small(
                r(x, y + 59, w, 20),
                if a.advanced.fast_cut {
                    "May start at an earlier keyframe."
                } else {
                    "Re-encode for accurate cuts."
                },
            );
            y += 80;
        }
        let switch = r(x, y, w, 32);
        if !a.busy {
            self.control(Metadata, switch)
        }
        self.label(
            switch,
            if a.local.is_some() {
                "Keep metadata"
            } else {
                "Embed metadata"
            },
        );
        let on = a.advanced.metadata;
        self.c.fill(
            r(switch.right() - 38, y + 5, 38, 22),
            11,
            if on { p.accent } else { p.rim },
        );
        self.c.fill(
            r(switch.right() - if on { 19 } else { 35 }, y + 8, 16, 16),
            8,
            if on { p.on } else { 0xffffff },
        );
        if a.local.is_none() {
            y += 46;
            self.label(r(x, y, w, 21), "Speed limit");
            self.select(Choice::Rate, r(x, y + 25, w, 32), !a.busy && !a.clipped());
            y += 70;
            self.label(r(x, y, w, 21), "Retries");
            self.select(
                Choice::Retries,
                r(x, y + 25, w, 32),
                !a.busy && !a.clipped(),
            );
            self.small(
                r(x, y + 61, w, 22),
                "Speed and retries apply to full downloads.",
            );
        }
        self.limit = None;
        self.c.reset_clip();
        if self.u.max_scroll > 0 {
            let h = v.h * v.h / content;
            let knob = r(
                v.right() - 5,
                v.y + (v.h - h) * off / self.u.max_scroll,
                5,
                h,
            );
            self.control(Scroll, r(v.right() - 11, v.y, 12, v.h));
            self.c.fill(r(knob.x, v.y, 5, v.h), 3, p.line);
            self.c.fill(knob, 3, p.sub);
        }
    }
    fn options(&mut self, b: Rect) {
        let p = self.p;
        let a = self.a;
        self.c.panel(b, 15, p.line, p.card);
        let footer = if b.h < 351 { 67 } else { 81 };
        let area = r(b.x + 17, b.y + 16, b.w - 34, b.h - footer - 27);
        if self.u.slide < 1. {
            self.c.clip(b.inset(2, 2), 12);
            let mut basic = area;
            basic.x -= (b.w as f32 * self.u.slide).round() as i32;
            if self.u.motion.is_some() {
                self.limit = Some(Rect::default());
            }
            self.basic(basic);
            self.c.reset_clip();
            self.limit = None;
        }
        if self.u.slide > 0. {
            let mut panel = area;
            panel.x += ((1. - self.u.slide) * b.w as f32).round() as i32;
            // Clip the incoming pane so it cannot paint over the window edge.
            let state = self.c.save_state();
            self.c.clip(b.inset(2, 2), 12);
            let n = self.u.controls.len();
            self.advanced(panel);
            if self.u.motion.is_some() {
                self.u.controls.truncate(n)
            }
            self.c.restore(state);
        }
        let y = b.bottom() - footer;
        self.c.clip(b.inset(1, 1), 14);
        self.c.fill(r(b.x, y, b.w, footer), 0, p.foot);
        self.c.reset_clip();
        self.c.fill(r(b.x + 1, y, b.w - 2, 1), 0, p.line);
        let t = r(area.x, y + (footer - 54) / 2, area.w, 20);
        self.label(t, "Save to");
        let dir = r(t.x, t.y + 23, t.w, 32);
        if !a.busy {
            self.control(Choose, dir)
        }
        self.c.panel(
            dir,
            9,
            p.rim,
            if self.hot(Choose) && !a.busy {
                p.over
            } else {
                p.input
            },
        );
        self.c
            .icon(r(dir.x + 8, dir.y, 18, dir.h), "\u{e8b7}", 14, p.sub);
        self.c.text(
            r(dir.x + 32, dir.y, dir.w - 60, dir.h),
            &a.settings.folder.to_string_lossy(),
            13,
            false,
            p.fg,
            LEFT,
        );
        self.c
            .icon(r(dir.right() - 28, dir.y, 24, dir.h), "\u{e712}", 14, p.sub);
    }
    fn queue(&mut self, v: Rect) {
        let p = self.p;
        let a = self.a;
        let count = a.queue.len();
        let page = ((v.h - 52) / 46).max(1) as usize;
        self.u.page = page;
        let row = self.u.row.min(count.saturating_sub(page));
        self.u.row = row;
        let opts = a.options();
        self.label(r(v.x + 16, v.y + 10, 82, 26), "Queue");
        self.small(
            r(v.x + 84, v.y + 10, v.w - 180, 26),
            &format!("{}–{} of {count}", row + 1, (row + page).min(count)),
        );
        if count > page {
            for (i, forward) in [false, true].into_iter().enumerate() {
                self.button(
                    Page(forward),
                    r(v.right() - 86 + i as i32 * 37, v.y + 9, 31, 27),
                    "",
                    if forward { "\u{e70d}" } else { "\u{e70e}" },
                    if forward { row + page < count } else { row > 0 },
                    false,
                );
            }
        }
        for (i, item) in a.queue.iter().enumerate().skip(row).take(page) {
            let y = v.y + 45 + 46 * (i - row) as i32;
            let live = Some(i) == a.current;
            if live {
                self.c.fill(r(v.x + 7, y, v.w - 14, 44), 7, p.selected)
            }
            self.c.text(
                r(v.x + 10, y, 34, 43),
                &if item.saved.is_some() {
                    "✓".into()
                } else {
                    (i + 1).to_string()
                },
                14,
                true,
                p.sub,
                CENTER,
            );
            self.text(
                r(v.x + 49, y + 2, v.w - 155, 20),
                item.media.as_ref().map_or(item.link.as_str(), |m| &m.title),
            );
            let line = if live {
                a.status.as_str()
            } else if item.saved.is_some() {
                "Saved"
            } else if let Some(e) = &item.error {
                e
            } else {
                item.media.as_ref().map_or("Checking…", |m| &m.source)
            };
            self.c.text(
                r(v.x + 49, y + 21, v.w - 66, 19),
                line,
                12,
                false,
                if item.error.is_some() {
                    p.danger
                } else {
                    p.sub
                },
                LEFT,
            );
            let bytes = item
                .saved
                .as_ref()
                .map(|_| crate::media::source::size(item.bytes))
                .or_else(|| {
                    let m = item.media.as_ref()?;
                    a.estimate(m, &crate::batch::options(m, &opts))
                        .map(|n| format!("≈ {}", crate::media::source::size(n)))
                })
                .unwrap_or_else(|| "—".into());
            self.c.text(
                r(v.right() - 105, y + 2, 88, 20),
                &bytes,
                13,
                false,
                p.sub,
                RIGHT,
            );
        }
    }
    fn summary(&mut self, b: Rect) {
        let p = self.p;
        let a = self.a;
        let opts = a.options();
        let mut bytes = 0_u64;
        let mut unknown = 0;
        let mut done = 0;
        let mut failed = 0;
        for row in &a.queue {
            if row.saved.is_some() {
                done += 1;
                bytes = bytes.saturating_add(row.bytes);
            } else if let Some(m) = &row.media {
                if let Some(n) = a.estimate(m, &crate::batch::options(m, &opts)) {
                    bytes = bytes.saturating_add(n)
                } else {
                    unknown += 1
                }
            } else if row.error.is_some() {
                failed += 1
            } else {
                unknown += 1
            }
        }
        let total = a.queue.len();
        self.c
            .heading(r(b.x + 20, b.y + 13, 180, 25), "Batch download", 16, p.fg);
        self.c.text(
            r(b.cx(), b.y + 13, b.w / 2 - 20, 25),
            &format!("{done} of {total} saved"),
            14,
            true,
            p.fg,
            RIGHT,
        );
        self.small(
            r(b.x + 20, b.y + 42, b.w - 40, 23),
            &format!(
                "{}  ·  {unknown} sizes unknown  ·  {failed} unavailable",
                if bytes > 0 {
                    format!("≈ {} total", crate::media::source::size(bytes))
                } else {
                    "Size unavailable".into()
                }
            ),
        );
        let track = r(b.x + 20, b.cy() + 4, b.w - 40, 5);
        self.c.fill(track, 3, p.line);
        self.c.fill(
            r(
                track.x,
                track.y,
                (track.w as f64 * done as f64 / total as f64) as i32,
                5,
            ),
            3,
            p.accent,
        );
        self.small(
            r(b.x + 20, b.bottom() - 45, b.w - 40, 26),
            "Full files  ·  One at a time  ·  Cancel keeps finished files",
        );
    }
    fn timeline(&mut self, b: Rect) {
        let p = self.p;
        let a = self.a;
        let d = a.duration();
        let active = d > 0. && !a.busy;
        let locked = a.locked_length();
        self.c.panel(b, 15, p.line, p.card);
        if !a.queue.is_empty() {
            self.summary(b);
            return;
        }
        self.c
            .icon(r(b.x + 15, b.y + 11, 22, 27), "\u{e8c6}", 16, p.fg);
        self.c
            .heading(r(b.x + 43, b.y + 10, 130, 28), "Clip range", 16, p.fg);
        self.button(
            Reset,
            r(b.right() - 88, b.y + 10, 72, 28),
            "Reset",
            "\u{e7a7}",
            active && (a.clipped() || locked.is_some()),
            false,
        );
        let media = a.media.as_ref();
        let has_heat = media.and_then(|m| m.peak()).is_some();
        if has_heat {
            self.button(
                Replay,
                r(b.right() - 246, b.y + 10, 149, 28),
                "Most replayed",
                "\u{e734}",
                active,
                false,
            )
        }
        if let Some(size) = media.and_then(|m| a.estimate(m, &a.options())) {
            self.small(
                r(b.x + 143, b.y + 10, 165, 28),
                &format!("≈ {}", crate::media::source::size(size)),
            );
        }
        let top = b.y
            + if locked.is_some() {
                62
            } else if has_heat {
                56
            } else {
                46
            };
        let track = r(b.x + 26, top, b.w - 52, (b.bottom() - top - 56).max(26));
        self.u.track = track;
        if active {
            self.control(Track, track.inset(-8, -3))
        }
        let pos = |s: f64| track.x + (s / d * track.w as f64).round() as i32;
        let start = if d > 0. { pos(a.from) } else { track.x };
        let end = if d > 0. { pos(a.to) } else { track.right() };
        if has_heat
            && locked.is_none()
            && let Some(m) = media
        {
            for &(s, e, value) in &m.details.heat {
                let h = (12. * value) as i32 + 1;
                self.c.fill(
                    r(pos(s), track.y - h - 3, (pos(e) - pos(s) - 1).max(1), h),
                    1,
                    p.sub,
                )
            }
        }
        self.c.fill(track, 6, p.input);
        let state = self.c.save_state();
        self.c.clip(track, 6);
        let count = a.tiles.len() as i32;
        for (i, tile) in a.tiles.iter().enumerate() {
            let x = track.x + track.w * i as i32 / count;
            let w = track.x + track.w * (i as i32 + 1) / count - x;
            let cell = r(x, track.y, w, track.h);
            if let Some(frame) = tile {
                let saved = self.c.save_state();
                self.c.clip(cell, 0);
                let rot = a.h3_rotation().unwrap_or_default();
                let (_, _, sw, sh) = frame.picture_rect();
                let ratio = if rot.swaps_axes() {
                    sh as f64 / sw as f64
                } else {
                    sw as f64 / sh as f64
                };
                let width = (cell.h as f64 * ratio).ceil() as i32;
                let height = (cell.w as f64 / ratio).ceil() as i32;
                self.c.frame(
                    r(
                        cell.cx() - width.max(w) / 2,
                        cell.cy() - height.max(cell.h) / 2,
                        width.max(w),
                        height.max(cell.h),
                    ),
                    frame,
                    rot,
                );
                self.c.restore(saved);
            } else {
                if i % 2 == 1 {
                    self.c.fill(cell, 0, p.line)
                }
                for j in 1..=4 {
                    self.c.fill(r(x + w * j / 5, cell.cy() - 3, 1, 6), 0, p.rim)
                }
            }
        }
        if d > 0. {
            if start > track.x {
                self.c
                    .shade(r(track.x, track.y, start - track.x, track.h), 164)
            }
            if end < track.right() {
                self.c
                    .shade(r(end, track.y, track.right() - end, track.h), 164)
            }
        }
        self.c.restore(state);
        if d > 0. {
            for y in [track.y, track.bottom() - 2] {
                self.c
                    .fill(r(start, y, (end - start).max(1), 2), 0, p.accent)
            }
            for (first, x) in [(true, start), (false, end)] {
                let id = Handle(first);
                let knob = r(if first { x - 8 } else { x - 2 }, track.y, 10, track.h);
                if active && locked.is_none() {
                    self.control(id, knob.inset(-5, -3))
                }
                self.c
                    .fill(knob, 4, if self.hot(id) { p.fg } else { p.accent });
                self.c.fill(r(knob.cx() - 1, knob.cy() - 7, 2, 14), 1, p.on);
            }
        }
        if let Some(length) = locked {
            let center = ((start + end) / 2).clamp(b.x + 44, b.right() - 44);
            let tag = r(center - 24, track.y - 23, 48, 20);
            if active {
                self.control(MoveRange, tag);
            }
            self.c.panel(tag, 7, p.rim, p.selected);
            self.c.text(tag, length.label(), 13, true, p.fg, CENTER);
        }
        if a.playing && d > 0. {
            self.c
                .fill(r(pos(a.position), track.y, 2, track.h), 1, p.accent)
        }
        let y = b.bottom() - 48;
        let stamp = |seconds: f64| {
            if locked.is_some() {
                time(seconds.round()).trim_end_matches(".00").to_owned()
            } else {
                time(seconds)
            }
        };
        self.label(r(b.x + 18, y, 39, 32), "Start");
        self.field(Start, r(b.x + 62, y, 110, 32), &stamp(a.from), "", active);
        self.label(r(b.right() - 167, y, 39, 32), "End");
        self.field(
            End,
            r(b.right() - 128, y, 110, 32),
            &stamp(a.to),
            "",
            active,
        );
        self.c.text(
            r(b.cx() - 110, y, 220, 32),
            &if locked.is_some() {
                format!("{} frames", crate::media::h3::frames(a.to - a.from))
            } else if a.h3() {
                format!(
                    "{:.0}s  ·  {} frames",
                    a.to - a.from,
                    crate::media::h3::frames(a.to - a.from)
                )
            } else if a.clipped() {
                format!("{} selected", time(a.to - a.from))
            } else {
                "Full length".into()
            },
            14,
            false,
            p.sub,
            CENTER,
        );
    }
    fn popup(&mut self) {
        let a = self.a;
        let Some(target) = a.target else { return };
        if a.busy || a.duration() <= 0. {
            return;
        }
        let t = self.u.track;
        let x = t.x + (t.w as f64 * target.at / a.duration()).round() as i32;
        let y = t.y - 149 - if a.locked_length().is_some() { 24 } else { 0 };
        let bounds = r((x - 95).clamp(t.x - 9, t.right() - 181), y, 190, 139);
        let p = self.p;
        self.c.fill(r(x - 1, t.y, 2, t.h), 1, p.fg);
        self.c.panel(bounds, 10, p.rim, p.card);
        let picture = r(bounds.x + 5, bounds.y + 5, 180, 101);
        self.c.fill(picture, 6, 0x09090b);
        if let Some(Some(f)) = &a.still {
            self.c
                .frame(picture, f, a.h3_rotation().unwrap_or_default());
        } else {
            self.c.text(
                picture,
                if a.still.is_none() {
                    "Seeking…"
                } else {
                    "Frame unavailable"
                },
                13,
                false,
                0xd4d4d8,
                CENTER,
            );
        }
        let stamp = if a.locked_length().is_some() {
            time(target.at.round()).trim_end_matches(".00").to_string()
        } else {
            time(target.at)
        };
        self.c.text(
            r(bounds.x, bounds.bottom() - 31, bounds.w, 29),
            &stamp,
            14,
            true,
            p.fg,
            CENTER,
        )
    }
    fn footer(&mut self, b: Rect) {
        let p = self.p;
        let a = self.a;
        self.c.fill(r(b.x, b.y, b.w, 1), 0, p.line);
        if a.busy || a.loading {
            let track = if a.progress > 0. && a.busy {
                r(b.x, b.y, (a.progress * b.w as f64 / 100.) as i32, 3)
            } else {
                let t = a.started.elapsed().as_secs_f64();
                r(
                    b.x + ((t.sin() + 1.) * 0.4 * b.w as f64) as i32,
                    b.y,
                    b.w / 5,
                    3,
                )
            };
            self.c.fill(track, 1, p.accent);
        }
        let y = b.cy() - 17;
        let elapsed = format!("{}  ·  {}s", a.status, a.started.elapsed().as_secs());
        self.c.text(
            r(
                b.x,
                y,
                b.w - if a.offer && a.media.is_some() {
                    340
                } else if a.saved.is_some() {
                    311
                } else {
                    174
                },
                34,
            ),
            if a.busy || a.loading {
                &elapsed
            } else if !a.h3()
                && a.local.is_some()
                && !a.audio
                && a.media.is_some()
                && a.advanced.fast_cut
                && a.clipped()
                && !a.error
                && !a.busy
                && a.saved.is_none()
            {
                "Lossless cuts may start at an earlier keyframe."
            } else {
                &a.status
            },
            14,
            false,
            if a.error { p.danger } else { p.sub },
            LEFT,
        );
        if a.saved.is_some() {
            self.button(
                Reveal,
                r(b.right() - 295, y, 127, 34),
                "Show in folder",
                "\u{e8b7}",
                true,
                false,
            )
        }
        if a.offer {
            self.button(
                UpdateRetry,
                r(b.right() - 157, y, 157, 34),
                if a.updating.is_some() {
                    "Checking…"
                } else {
                    "Update and Retry"
                },
                "\u{e895}",
                a.updating.is_none(),
                true,
            );
            if a.media.is_some() {
                self.button(
                    Download,
                    r(b.right() - 324, y, 157, 34),
                    "Retry download",
                    "",
                    true,
                    false,
                );
            }
            return;
        }
        let label = if a.busy {
            "Cancel"
        } else if !a.queue.is_empty() {
            if a.queue
                .iter()
                .all(|r| r.media.is_none() || r.saved.is_some())
            {
                "Finished"
            } else if a.saved.is_some() {
                "Resume queue"
            } else {
                "Download all"
            }
        } else if !a.h3() && a.extra == crate::media::tools::Extra::Transcript {
            "Save transcript"
        } else if !a.h3() && a.extra == crate::media::tools::Extra::Instrumental {
            "Save instrumental"
        } else if a.h3() {
            "Save H3 clip"
        } else if a.local.is_some() {
            if a.clipped() {
                "Save clip"
            } else if a.audio {
                "Save audio"
            } else {
                "Save video"
            }
        } else if a.clipped() {
            "Download clip"
        } else if !a.audio {
            "Download video"
        } else {
            match a.audio_container {
                Container::Flac => "Download FLAC",
                Container::Wav => "Download WAV",
                _ => "Download MP3",
            }
        };
        self.button(
            Download,
            r(b.right() - 157, y, 157, 34),
            label,
            if a.busy {
                "\u{e711}"
            } else if a.local.is_some() {
                "\u{e74e}"
            } else {
                "\u{e896}"
            },
            a.busy
                || (!a.loading
                    && a.media.is_some()
                    && (a.queue.is_empty()
                        || a.queue
                            .iter()
                            .any(|r| r.media.is_some() && r.saved.is_none()))),
            true,
        );
    }
    fn preference(&mut self, id: Hit, b: Rect, name: &str, on: bool, enabled: bool) {
        let p = self.p;
        if enabled {
            self.control(id, b)
        }
        self.c.text(
            r(b.x + 2, b.y, b.w - 60, b.h),
            name,
            14,
            false,
            if enabled { p.fg } else { p.muted },
            LEFT,
        );
        let track = r(b.right() - 40, b.cy() - 10, 38, 20);
        self.c.fill(
            track,
            10,
            if !enabled {
                p.line
            } else if on {
                p.accent
            } else if self.hot(id) {
                p.sub
            } else {
                p.rim
            },
        );
        self.c.fill(
            r(track.x + if on { 21 } else { 3 }, track.y + 3, 14, 14),
            7,
            if !enabled {
                p.muted
            } else if on {
                p.on
            } else {
                0xffffff
            },
        );
    }
    fn modal(&mut self, w: i32, h: i32) {
        let p = self.p;
        self.c.shade(r(0, 63, w, h - 63), 106);
        self.u
            .controls
            .retain(|(k, _)| matches!(k, Close | Minimize | Maximize | Settings | ThemeSwitch));
        self.u.controls.insert(0, (Overlay, r(0, 0, w, h)));
        let b = r(w / 2 - 226, ((h - 488) / 2).max(66), 452, 488);
        self.c.panel(b, 16, p.rim, p.card);
        self.control(Blank, b);
        let content = b.inset(20, 0);
        let (x, y, width) = (content.x, content.y, content.w);
        self.c.heading(r(x, y + 14, 235, 32), "Settings", 19, p.fg);
        self.tool(Dismiss, r(b.right() - 48, y + 13, 34, 34), "\u{e711}");
        self.label(r(x, y + 53, 200, 22), "Appearance");
        for (i, (theme, name)) in [
            (Color::Light, "Light"),
            (Color::Dark, "Dark"),
            (Color::Mocha, "Mocha"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = r(x + i as i32 * 140, y + 82, 132, 41);
            let id = Theme(theme);
            let chosen = self.a.settings.theme == theme;
            self.control(id, row);
            self.c.panel(
                row,
                10,
                if chosen { p.accent } else { p.line },
                if chosen || self.hot(id) {
                    p.selected
                } else {
                    p.card
                },
            );
            self.c.logo(row.x + 10, row.y + 10, 21, theme);
            self.label(r(row.x + 39, row.y, 62, row.h), name);
            if chosen {
                self.c.icon(
                    r(row.right() - 28, row.y, 20, row.h),
                    "\u{e73e}",
                    14,
                    p.accent,
                );
            }
        }
        self.c.fill(r(x, y + 141, width, 1), 0, p.line);
        let a = self.a;
        let prefs = &a.settings.updates;
        let idle = a.updating.is_none();
        let ready = idle && !a.busy && !a.loading;
        self.c
            .heading(r(x, y + 155, 180, 25), "yt-dlp updates", 16, p.fg);
        self.c.text(
            r(x + 178, y + 155, width - 178, 25),
            &prefs.version,
            13,
            false,
            p.sub,
            RIGHT,
        );
        self.small(
            r(x, y + 182, width, 24),
            if a.update_note.is_empty() {
                "Updates only the downloader included with Kitclip."
            } else {
                &a.update_note
            },
        );
        self.preference(
            Daily,
            r(x, y + 213, width, 34),
            "Check daily",
            prefs.daily,
            idle,
        );
        self.preference(
            AutoInstall,
            r(x, y + 248, width, 34),
            "Install verified updates when idle",
            prefs.install,
            idle,
        );
        self.preference(
            KeepPrevious,
            r(x, y + 283, width, 34),
            "Keep the previous version",
            prefs.backup,
            idle,
        );
        self.text(r(x + 2, y + 326, 140, 34), "Release channel");
        for (i, name) in ["Stable", "Nightly"].into_iter().enumerate() {
            self.button(
                Channel(i == 1),
                r(x + 205 + (i as i32) * 107, y + 326, 100, 34),
                name,
                "",
                idle,
                prefs.nightly == (i == 1),
            );
        }
        self.c.fill(r(x, y + 382, width, 1), 0, p.line);
        self.button(
            RollBack,
            r(x, y + 400, 145, 34),
            "Roll back",
            "\u{e7a7}",
            ready && a.backup,
            false,
        );
        let label = if !idle {
            "Working…"
        } else if a.available.is_some() {
            "Install update"
        } else {
            "Check for updates"
        };
        self.button(
            CheckUpdate,
            r(x + 157, y + 400, width - 157, 34),
            label,
            "\u{e895}",
            ready,
            true,
        );
        self.small(
            r(x, y + 442, 172, 30),
            concat!("Kitclip ", env!("CARGO_PKG_VERSION")),
        );
        self.c.text(
            r(x + 174, y + 442, width - 174, 30),
            if !ready && idle {
                "Waiting for media to finish"
            } else {
                "yt-dlp + FFmpeg"
            },
            13,
            false,
            p.sub,
            RIGHT,
        );
    }
    fn menu(&mut self, w: i32, h: i32, kind: Choice, index: usize) {
        let Some(anchor) = self.u.bounds(Select(kind)) else {
            self.u.menu = None;
            return;
        };
        let p = self.p;
        let (labels, _) = self.a.choices(kind);
        let count = labels.len().min(9);
        let height = count as i32 * 32 + 10;
        let first = (index + 1).saturating_sub(count).min(labels.len() - count);
        let y = if anchor.bottom() + height + 9 < h {
            anchor.bottom() + 4
        } else {
            (anchor.y - height - 4).max(5)
        };
        let area = r(anchor.x, y, anchor.w, height);
        self.c.panel(area, 11, p.rim, p.input);
        self.u.controls.push((Overlay, r(0, 62, w, h - 62)));
        for (i, s) in labels.iter().enumerate().skip(first).take(count) {
            let row = r(area.x + 5, y + 5 + (i - first) as i32 * 32, area.w - 10, 32);
            self.control(Item(i), row);
            if self.hot(Item(i)) || i == index {
                self.c.fill(row, 7, p.over)
            }
            self.text(row.inset(9, 0), s);
            if i == index {
                self.c
                    .icon(r(row.right() - 31, row.y, 24, 32), "\u{e73e}", 14, p.accent);
            }
        }
    }
}

pub fn render(c: &mut Canvas, u: &mut Ui, a: &App) {
    let (w, h) = (c.width * 96 / c.dpi as i32, c.height * 96 / c.dpi as i32);
    let p = a.settings.theme.colors();
    c.clear(p.bg);
    u.controls.clear();
    let mut scene = Scene {
        c,
        u,
        a,
        p,
        limit: None,
    };
    scene.header(w);
    let body = (w - 56).min(1260);
    let left = (w - body) / 2;
    let gap = if h < 690 { 12 } else { 20 };
    let timeline = (h / 5 + 16).clamp(146, 182);
    let footer = if h < 690 { 56 } else { 72 };
    let top = (h - 68 - 2 * gap - timeline - footer).clamp(314, 670);
    let y = 68 + (h - 68 - 2 * gap - timeline - footer - top).max(0) / 2;
    let side = (body * 38 / 100).clamp(306, 425);
    scene.preview(r(left, y, body - side - gap, top));
    scene.options(r(left + body - side, y, side, top));
    scene.timeline(r(left, y + top + gap, body, timeline));
    scene.footer(r(left, y + top + 2 * gap + timeline, body, footer));
    if scene.u.modal {
        scene.modal(w, h)
    } else if let Some((kind, index)) = scene.u.menu {
        scene.menu(w, h, kind, index)
    } else {
        scene.popup()
    }
}
