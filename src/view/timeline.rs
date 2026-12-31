//! The time ruler, audio levels and filmstrip share one horizontal time scale.
use super::*;

impl Scene<'_> {
    fn filmstrip(&mut self, track: Rect, start: i32, end: i32) {
        let (a, p) = (self.a, self.p);
        let d = a.duration();
        self.c.fill(track, 8, p.input);
        let state = self.c.save_state();
        self.c.clip(track, 8);
        let count = a.tiles.len() as i32;
        for (i, tile) in a.tiles.iter().enumerate() {
            let x = track.x + track.w * i as i32 / count;
            let w = track.x + track.w * (i as i32 + 1) / count - x;
            let cell = r(x, track.y, w, track.h);
            if let Some(frame) = tile {
                let saved = self.c.save_state();
                self.c.clip(cell, 0);
                let (_, _, sw, sh) = frame.picture_rect();
                let ratio = sw as f64 / sh as f64;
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
                );
                if let Some(start) = self.u.tile_motion[i] {
                    self.c
                        .tint(cell, 0, p.input, 1. - ease(start, TILE_SECONDS));
                }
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
                    .shade(r(track.x, track.y, start - track.x, track.h), 113)
            }
            if end < track.right() {
                self.c
                    .shade(r(end, track.y, track.right() - end, track.h), 113)
            }
        }

        self.c.restore(state);
    }
}

const RANGE_SECONDS: f64 = 0.22;

// Only the drawing moves. Download, keyboard editing and playback always
// use the final snapped endpoints, including during a transition.
pub(super) struct RangeMotion {
    began: Instant,
    media_id: u64,
    from: (f64, f64),
    to: (f64, f64),
}
impl Ui {
    pub fn displayed_range(&self, a: &App) -> (f64, f64) {
        let to = (a.from, a.to);
        let Some(m) = &self.range_motion else {
            return to;
        };
        if m.media_id != a.sink.id || m.to != to || a.busy {
            return to;
        }
        let t = (m.began.elapsed().as_secs_f64() / RANGE_SECONDS).min(1.);
        let ease = t * t * (3. - 2. * t);
        let mix = |x: f64, y: f64| x + (y - x) * ease;
        (mix(m.from.0, to.0), mix(m.from.1, to.1))
    }
    pub fn animate_range(&mut self, a: &App, from: (f64, f64)) {
        self.range_motion = Some(RangeMotion {
            began: Instant::now(),
            media_id: a.sink.id,
            from,
            to: (a.from, a.to),
        });
    }
    pub(super) fn tick_range(&mut self) {
        if self
            .range_motion
            .as_ref()
            .is_some_and(|m| m.began.elapsed().as_secs_f64() >= RANGE_SECONDS)
        {
            self.range_motion = None;
        }
    }
    pub fn cancel_range(&mut self) {
        self.range_motion = None;
    }
    pub fn range_moving(&self) -> bool {
        self.range_motion.is_some()
    }
}

fn stamp(seconds: f64, rounded: bool) -> String {
    if rounded {
        time(seconds.round()).trim_end_matches(".00").to_owned()
    } else {
        time(seconds)
    }
}

fn ruler_step(duration: f64, width: i32) -> f64 {
    let spacing = if duration >= 3600. { 102. } else { 82. };
    let min = duration * spacing / (width.max(1) as f64);
    [
        0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1., 2., 5., 10., 15., 20., 30., 60., 120., 180., 300.,
        600., 900., 1200., 1800., 3600., 7200., 10800., 21600., 43200., 86400.,
    ]
    .into_iter()
    .find(|&s| s >= min)
    .unwrap_or_else(|| (min / 86400.).ceil() * 86400.)
}

impl Scene<'_> {
    fn ruler(&mut self, track: Rect, duration: f64) {
        let p = self.p;
        let step = ruler_step(duration, track.w);
        let minor = step / 5.;
        let bottom = track.y - 4;
        // Keep end labels clear even when the file is not an exact multiple of the grid.
        let label = |at: f64| stamp(at, step >= 1. && at.fract() < 0.005);
        let width = if duration >= 3600. {
            78
        } else if step < 1. {
            58
        } else {
            42
        };
        let last = label(duration);
        let last_width = width.max(last.len() as i32 * 7 + 4);
        let count = (duration / minor).floor() as i32;
        for i in 0..=count {
            let t = i as f64 * minor;
            let x = track.x + (t / duration * track.w as f64).round() as i32;
            let major = i % 5 == 0;
            if x >= track.right() - 3 {
                break;
            }
            let len = if major { 6 } else { 3 };
            self.c.fill(
                r(x, bottom - len, 1, len),
                0,
                if major { p.muted } else { p.rim },
            );
            if !major
                || x > track.right() - last_width - width / 2
                || (i > 0 && x < track.x + width + width / 2 - 12)
            {
                continue;
            }
            let b = r(
                if i == 0 { x } else { x - width / 2 },
                bottom - 23,
                width,
                16,
            );
            {
                self.c.text(
                    b,
                    &label(t),
                    12,
                    false,
                    p.sub,
                    if i == 0 { LEFT } else { CENTER },
                );
            }
        }
        {
            self.c.text(
                r(track.right() - last_width, bottom - 23, last_width, 16),
                &last,
                12,
                false,
                p.sub,
                RIGHT,
            );
            self.c
                .fill(r(track.right() - 1, bottom - 6, 1, 6), 0, p.muted);
        }
    }

    fn timeline_header(&mut self, b: Rect, has_heat: bool, active: bool) {
        let (p, a) = (self.p, self.a);
        let y = b.y + if b.h < 212 { 4 } else { 9 };
        self.c.icon(r(b.x + 16, y, 22, 28), "\u{e8c6}", 16, p.fg);
        self.c
            .heading(r(b.x + 44, y, 130, 28), "Clip range", 16, p.fg);
        let reset = r(b.x + 128, y - 1, 30, 30);
        let enabled = active && a.clipped();
        if enabled {
            self.control(Reset, reset);
            if self.hot(Reset) {
                self.c.fill(reset, 8, p.over);
            }
        }
        self.c.reset_arrow(
            reset,
            if !enabled {
                p.muted
            } else if self.hot(Reset) {
                p.fg
            } else {
                p.sub
            },
        );
        if has_heat {
            let btn = r(reset.right() + 10, y, 138, 28);
            if active {
                self.control(Replay, btn)
            }
            self.c.fill(
                btn,
                8,
                if active {
                    mix(p.input, p.over, self.u.highlight(Replay))
                } else {
                    p.input
                },
            );
            let color = if active { p.fg } else { p.muted };
            self.c.flame(
                r(btn.x + 9, y, 18, 28),
                if active { p.accent } else { p.muted },
            );
            self.c
                .heading(r(btn.x + 33, y, 103, 28), "Most replayed", 13, color);
        }
    }

    fn selection(&mut self, track: Rect, start: i32, end: i32, active: bool) {
        let p = self.p;
        let span = r(start - 12, track.y - 1, end - start + 24, track.h + 2);
        let accent = if self.a.settings.theme == Color::Mocha {
            0xb4befe
        } else {
            p.accent
        };
        let edge = if self.hot(Handle(true)) || self.hot(Handle(false)) {
            p.fg
        } else {
            accent
        };
        self.c.shadow(span, 8);
        // A contrasting hairline keeps a dark (light theme) outline visible on black footage.
        self.c.outline(span, 8, 3.5, p.on);
        self.c.outline(span, 8, 2., edge);
        for (first, x) in [(true, start - 12), (false, end)] {
            let id = Handle(first);
            let knob = r(x, span.y, 12, span.h);
            let hot = self.hot(id);
            let extra = ((end - start) / 2).min(5);
            let hit = r(
                if first { x - 5 } else { x - extra },
                knob.y - 3,
                knob.w + 5 + extra,
                knob.h + 6,
            );
            if active {
                // Keep both hit zones distinct even for subpixel selections.
                self.u.controls.push((id, hit));
            }
            let focus = self.u.keyboard && self.u.focus == id;
            let saved = self.c.save_state();
            self.c.clip(span, 8);
            let fill = if hot || focus { p.fg } else { accent };
            self.c.fill(knob, 0, fill);
            let h = if hot || focus { 20 } else { 14 };
            for dx in [-2, 1] {
                self.c
                    .fill(r(knob.cx() + dx, knob.cy() - h / 2, 1, h), 0, p.on);
            }
            self.c.restore(saved);
            if focus {
                self.c.outline(knob.inset(-3, -3), 7, 1.5, p.fg);
            }
        }
    }

    pub(super) fn playhead(&mut self, track: Rect, x: i32) {
        if self.a.playing {
            self.c
                .remember_head(r(x - 8, track.y - 10, 16, track.h + 15));
        }
        let (ink, border) = match self.a.settings.theme {
            Color::Dark => (0xffffff, 0x151517),
            Color::Light => (0x111113, 0xffffff),
            Color::Mocha => (0xfab387, 0x181825),
        };
        self.c
            .fill(r(x - 2, track.y - 3, 4, track.h + 4), 1, border);
        self.c.fill(r(x - 1, track.y - 3, 2, track.h + 4), 1, ink);
        self.c.panel(r(x - 5, track.y - 7, 10, 9), 4, border, ink);
    }

    fn timeline_times(&mut self, b: Rect, active: bool, compact: bool) {
        let (a, p) = (self.a, self.p);
        let detail = a
            .media
            .as_ref()
            .and_then(|m| a.estimate(m, &a.options()))
            .map(|v| ("Estimated file size", crate::media::source::size(v)));
        let y = b.bottom() - if compact { 41 } else { 40 };
        let long = a.duration() >= 3600.;
        let w = if long { 132 } else { 112 };
        for (field, caption, t) in [(Start, "Start", a.from), (End, "End", a.to)] {
            let first = field == Start;
            let left = if first {
                b.x + 17 + if compact { 43 } else { 0 }
            } else {
                b.right() - 17 - w
            };
            let input = r(left, y, w, 32);
            if compact {
                self.c
                    .text(r(left - 43, y, 38, 32), caption, 13, true, p.sub, LEFT);
            } else {
                self.c
                    .text(r(left, y - 22, w, 19), caption, 13, true, p.sub, CENTER);
            }
            self.field(field, input, &time(t), "", active);
        }
        let length = time(a.to - a.from);
        let fg = if a.settings.theme == Color::Mocha {
            0xb4befe
        } else {
            p.fg
        };
        // Each caption sits over its own value. Keep the central pair together
        // even when the start and end fields are far apart on a large display.
        let offset = if detail.is_some() {
            if compact { 76 } else { 88 }
        } else {
            0
        };
        let label = if a.clipped() {
            "Clip duration"
        } else {
            "Duration"
        };
        let label_y = if compact { y - 4 } else { y - 22 };
        let value_y = if compact { y + 12 } else { y };
        let label_h = if compact { 16 } else { 19 };
        let value_h = if compact { 24 } else { 32 };
        let caption_size = if compact { 12 } else { 13 };
        let caption = |x| r(x - 74, label_y, 148, label_h);
        let value = |x| r(x - 74, value_y, 148, value_h);
        let duration_x = b.cx() - offset;
        self.c.text(
            caption(duration_x),
            label,
            caption_size,
            false,
            p.sub,
            CENTER,
        );
        self.c.timestamp(
            value(duration_x),
            &length,
            if compact { 17 } else { 20 },
            fg,
        );
        if let Some((key, text)) = detail {
            let other_x = b.cx() + offset;
            self.c.fill(
                r(b.cx(), label_y + 4, 1, if compact { 30 } else { 41 }),
                0,
                p.rim,
            );
            self.c
                .text(caption(other_x), key, caption_size, false, p.sub, CENTER);
            self.c.text(
                value(other_x),
                &text,
                if compact { 16 } else { 18 },
                true,
                p.fg,
                CENTER,
            );
        }
    }

    pub(super) fn timeline(&mut self, b: Rect) {
        let (p, a) = (self.p, self.a);
        self.c.panel(b, 15, p.line, p.card);
        if !a.queue.is_empty() {
            self.summary(b);
            return;
        }
        let d = a.duration();
        let active = d > 0. && !a.busy;
        let compact = b.h < 212;
        let header = if compact { 34 } else { 44 };
        let bottom = if compact { 48 } else { 66 };
        let show_audio = a.media.as_ref().is_some_and(|m| !m.silent) && d > 0.;
        let graph = if show_audio {
            (44 + (b.h - 259) / 2)
                .clamp(20, 70)
                .min(b.h - header - bottom - 29 - 40)
                .max(0)
        } else {
            0
        };
        self.timeline_header(b, a.media.as_ref().and_then(|m| m.peak()).is_some(), active);
        if graph > 0 {
            let y = b.y + if compact { 4 } else { 9 };
            let right = b.right() - 31;
            if a.waveform_failed() {
                self.button(
                    RetryWaveform,
                    r(right - 182, y, 78, 28),
                    "Retry",
                    "\u{e72c}",
                    active,
                    false,
                );
            }
            self.c.text(
                r(right - 71, y, 71, 28),
                "Audio level",
                13,
                true,
                p.sub,
                RIGHT,
            );
            for (i, h) in [4, 9, 15, 7, 11, 5].into_iter().enumerate() {
                self.c
                    .fill(r(right - 91 + i as i32 * 3, y + 14 - h / 2, 2, h), 1, p.sub);
            }
        }
        let top = header + graph + if d > 0. { 29 } else { 5 };
        let track = r(b.x + 31, b.y + top, b.w - 62, (b.h - top - bottom).max(20));
        self.u.track = track;
        if active {
            self.control(Track, track.inset(-12, -3));
        }
        let (from, to) = self.u.displayed_range(a);
        let x = |s: f64| track.x + ((s / d).clamp(0., 1.) * track.w as f64).round() as i32;
        let start = if d > 0. { x(from) } else { track.x };
        let end = if d > 0. { x(to) } else { track.right() };
        if graph > 0 {
            let band = r(track.x, b.y + header, track.w, graph);
            let colors = match a.settings.theme {
                Color::Dark => (0xb0b0bb, 0xffffff),
                Color::Light => (0x626878, 0x18181b),
                Color::Mocha => (0xb596d8, 0xe0beff),
            };
            self.c.waveform(
                band,
                a.waveform.as_deref().unwrap_or_default(),
                (start, end),
                colors,
                self.u.wave_progress(),
            );
            if a.waveform.is_none() || a.waveform_failed() {
                let center = band.x + band.w / 2;
                let label = if a.waveform_failed() {
                    "Audio level unavailable"
                } else if a.busy {
                    "Audio analysis paused"
                } else {
                    "Reading audio"
                };
                let text = r(center - 88, band.y, 176, band.h);
                self.c.fill(text, 0, p.card);
                self.c.text(text, label, 13, false, p.sub, CENTER);
                if a.waveform_loading() {
                    let dot = ((a.started.elapsed().as_millis() / 350) % 3) as i32;
                    for i in 0..3 {
                        self.c.fill(
                            r(center + 48 + i * 7, band.y + band.h / 2 - 2, 4, 4),
                            2,
                            if dot == i { p.fg } else { p.rim },
                        );
                    }
                }
            }
        }
        if d > 0. {
            self.ruler(track, d);
        }
        self.filmstrip(track, start, end);
        if d > 0. {
            self.selection(track, start, end, active);
            if a.playing {
                self.playhead(track, x(a.position));
            }
        }
        self.timeline_times(b, active, compact);
    }

    pub(super) fn popup(&mut self) {
        let (a, p) = (self.a, self.p);
        if self.u.hover == Reset
            && self.u.down == Blank
            && let Some(btn) = self.u.bounds(Reset)
        {
            let tip = r(btn.right() - 102, btn.y - 35, 102, 28);
            self.c.shadow(tip, 8);
            self.c.panel(tip, 8, p.rim, p.input);
            self.c.text(tip, "Reset range", 13, false, p.fg, CENTER);
            return;
        }
        if a.busy || a.duration() <= 0. || !a.queue.is_empty() {
            return;
        }
        let t = self.u.track;
        let at = match self.u.down {
            Handle(true) => a.from,
            Handle(false) => a.to,
            _ => {
                if let Some(target) = a.target {
                    target.at
                } else {
                    return;
                }
            }
        };
        let x = t.x + (t.w as f64 * at / a.duration()).round() as i32;
        let frame_w = (t.w / 4).clamp(224, 320);
        let frame_h = frame_w * 9 / 16;
        let w = frame_w + 10;
        let h = if a.target.is_none() { 34 } else { frame_h + 41 };
        let bottom = t.y - 14;
        let bounds = r(
            (x - w / 2).clamp(t.x - 12, t.right() + 12 - w),
            bottom - h,
            w,
            h,
        );
        self.playhead(t, x);
        self.c.shadow(bounds, 12);
        self.c.panel(bounds, 12, p.rim, p.card);
        if a.target.is_some() {
            let picture = r(bounds.x + 5, bounds.y + 5, frame_w, frame_h);
            self.c.fill(picture, 8, 0x09090b);
            if let Some(Some(f)) = &a.still {
                let state = self.c.save_state();
                self.c.clip(picture, 8);
                self.c.frame(picture, f);
                self.c.restore(state);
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
        }
        self.c.timestamp(
            r(bounds.x, bounds.bottom() - 34, bounds.w, 32),
            &time(at),
            16,
            p.fg,
        );
    }
}

// Run with an explicitly selected local video. No paths, footage, or
// measurements from a developer's recordings are embedded in the build.
#[test]
#[ignore = "set KITCLIP_UI_VIDEO to a local video with audio"]
fn inspect_audio_timeline() {
    use std::time::{Duration, Instant};
    let _engine = crate::paint::Engine::start().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let config = temp.path().join("test.json");
    let mut a = App::new(crate::Settings::read(&config), config);
    let file = std::path::PathBuf::from(std::env::var_os("KITCLIP_UI_VIDEO").unwrap());
    let stop = std::sync::atomic::AtomicBool::new(false);
    let m = crate::media::local::inspect(&file, &stop).unwrap();
    let d = m.duration.unwrap();
    let started = Instant::now();
    let values = m
        .details
        .plan
        .levels(Some(&file), None, d, &stop)
        .expect("audio measurements");
    let bars = crate::waveform::bars(&values, 453);
    let mut pixels: Vec<_> = bars
        .iter()
        .map(|a| 1 + 2 * (21. * a).round() as u32)
        .collect();
    pixels.sort_unstable();
    eprintln!(
        "Audio scan {:.2?}, {} samples, displayed bar heights p10/25/50/75/90 {:?}",
        started.elapsed(),
        values.len(),
        [10, 25, 50, 75, 90].map(|p| pixels[p * pixels.len() / 100])
    );
    a.local = Some(file);
    a.media = Some(m);
    a.to = d;
    a.from = std::env::var("KITCLIP_UI_FROM")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(d / 6.)
        .clamp(0., d);
    a.waveform = Some(values);
    a.start_film();
    let started = Instant::now();
    while a.tiles.iter().any(Option::is_none) && started.elapsed() < Duration::from_secs(26) {
        a.pump();
        std::thread::sleep(Duration::from_millis(40));
    }
    eprintln!(
        "Decoded {} timeline pictures",
        a.tiles.iter().flatten().count()
    );
    let mut ui = Ui::default();
    for (width, height, dpi, theme, name) in [
        (968, 259, 96, Color::Dark, "clip"),
        (718, 170, 96, Color::Mocha, "compact"),
        (968, 259, 120, Color::Light, "light"),
        (2504, 308, 96, Color::Dark, "wide"),
    ] {
        let mut c = Canvas::new(width * dpi / 96, height * dpi / 96, dpi as u32);
        a.settings.theme = theme;
        let p = theme.colors();
        c.clear(p.bg);
        let mut scene = Scene {
            c: &mut c,
            u: &mut ui,
            a: &a,
            p,
            limit: None,
        };
        scene.timeline(r(0, 0, width, height));
        c.save(&format!("target/levels-{name}.png"));
    }
}
