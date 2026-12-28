//! A retained, double-buffered Win32 surface. All geometry is in 96-DPI units.
//! The only pixel copy to the window happens after drawing the entire frame.
use super::Color;
use std::{
    collections::HashMap,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::HICON,
};

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub fn cx(self) -> i32 {
        self.x + self.w / 2
    }
    pub fn cy(self) -> i32 {
        self.y + self.h / 2
    }
    pub fn inset(self, x: i32, y: i32) -> Self {
        r(self.x + x, self.y + y, self.w - x * 2, self.h - y * 2)
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn intersect(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            self.right().min(b.right()) - x,
            self.bottom().min(b.bottom()) - y,
        )
    }
    fn layout(self) -> RectF {
        RectF {
            X: self.x as f32,
            Y: self.y as f32,
            Width: self.w as f32,
            Height: self.h as f32,
        }
    }
}

pub struct Engine(usize);
impl Engine {
    pub fn start() -> Result<Self, &'static str> {
        let mut id = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        if unsafe { GdiplusStartup(&mut id, &input, null_mut()) } != 0 {
            return Err("Windows graphics unavailable.");
        }
        Result::Ok(Self(id))
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
const ARGB: i32 = 0x26200a;
const OPAQUE: u32 = 0xff000000;
pub const CENTER: i32 = 1;
pub const RIGHT: i32 = 2;
pub const LEFT: i32 = 0;

struct Shape(*mut GpPath);
impl Shape {
    fn new() -> Self {
        let mut p = null_mut();
        unsafe { GdipCreatePath(FillModeAlternate, &mut p) };
        Self(p)
    }
    fn round(b: Rect, radius: i32) -> Self {
        let path = Self::new();
        let d = (2 * radius).min(b.w).min(b.h);
        unsafe {
            for (x, y, start) in [
                (b.x, b.y, 180.),
                (b.right() - d, b.y, 270.),
                (b.right() - d, b.bottom() - d, 0.),
                (b.x, b.bottom() - d, 90.),
            ] {
                GdipAddPathArcI(path.0, x, y, d, d, start, 90.);
            }
            GdipClosePathFigure(path.0);
        }
        path
    }
    // The six paths in our embedded fox use absolute M, L, C, Q and Z commands.
    // Convert quadratics to cubic segments once, independent of DPI or palette.
    fn logo() -> Vec<Self> {
        include_str!("../ui/kitclip.svg")
            .lines()
            .filter_map(|line| line.split_once(" d=\""))
            .map(|(_, d)| {
                let path = Self::new();
                let (mut x, mut y) = (0., 0.);

                let mut data = d.split('"').next().unwrap().trim();
                while !data.is_empty() {
                    let op = data.as_bytes()[0];
                    data = &data[1..];
                    let end = data
                        .find(|c: char| c.is_ascii_alphabetic())
                        .unwrap_or(data.len());
                    let mut a = data[..end]
                        .split_whitespace()
                        .map(|v| v.parse::<f32>().unwrap());
                    let mut point = || (a.next().unwrap(), a.next().unwrap());
                    unsafe {
                        match op {
                            b'M' => {
                                GdipStartPathFigure(path.0);
                                (x, y) = point();
                            }
                            b'L' => {
                                let (u, v) = point();
                                GdipAddPathLine(path.0, x, y, u, v);
                                (x, y) = (u, v);
                            }
                            b'Q' | b'C' => {
                                let (mut a, mut b) = point();
                                let (mut c, mut d) = point();
                                let (u, v) = if op == b'C' {
                                    point()
                                } else {
                                    let (u, v) = (c, d);
                                    c = (2. * a + u) / 3.;
                                    d = (2. * b + v) / 3.;
                                    a = (2. * a + x) / 3.;
                                    b = (2. * b + y) / 3.;
                                    (u, v)
                                };
                                GdipAddPathBezier(path.0, x, y, a, b, c, d, u, v);
                                (x, y) = (u, v);
                            }
                            b'Z' => {
                                GdipClosePathFigure(path.0);
                            }
                            _ => panic!("Invalid fox artwork"),
                        }
                    }
                    data = &data[end..];
                }
                path
            })
            .collect()
    }
}
impl Drop for Shape {
    fn drop(&mut self) {
        unsafe {
            GdipDeletePath(self.0);
        }
    }
}

mod playback;

// Ink measurements are in physical pixels. Both layout and painting use
// this same measurement so the vector icon's blank edges don't count as ink.
pub struct FormatTitle {
    label: &'static str,
    icon: i32,
    glyph: Rect,
    gap: i32,
    size: i32,
    text: Rect,
}
impl FormatTitle {
    fn width(&self) -> i32 {
        self.glyph.w + self.gap + self.text.w
    }
}

pub struct Canvas {
    surface: Option<playback::Surface>,
    bitmap: *mut GpBitmap,
    g: *mut GpGraphics,
    brush: *mut GpSolidFill,
    pen: *mut GpPen,
    fmt: *mut GpStringFormat,
    fonts: HashMap<(u8, i32), *mut GpFont>,
    ink: HashMap<(&'static str, u8, i32), Rect>,
    fox: Vec<Shape>,
    audio_samples: Vec<f32>,
    audio_bars: Vec<f32>,
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
}
impl Canvas {
    pub fn new(width: i32, height: i32, dpi: u32) -> Self {
        let mut bitmap = null_mut();
        unsafe {
            GdipCreateBitmapFromScan0(width, height, 0, ARGB, null(), &mut bitmap);
        }
        Self::from_bitmap(width, height, dpi, bitmap)
    }
    fn from_bitmap(width: i32, height: i32, dpi: u32, bitmap: *mut GpBitmap) -> Self {
        let (mut g, mut brush, mut pen, mut fmt) = (null_mut(), null_mut(), null_mut(), null_mut());
        unsafe {
            GdipGetImageGraphicsContext(bitmap.cast(), &mut g);
            GdipSetPageUnit(g, UnitPixel);
            let scale = dpi as f32 / 96.;
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderAppend);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
            GdipCreateSolidFill(OPAQUE, &mut brush);
            GdipCreatePen1(OPAQUE, 1., UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipStringFormatGetGenericTypographic(&mut fmt);
            GdipSetStringFormatFlags(fmt, StringFormatFlagsNoWrap);
            GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
            GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
        }
        Self {
            bitmap,
            surface: None,
            g,
            brush,
            pen,
            fmt,
            fonts: HashMap::new(),
            ink: HashMap::new(),
            fox: Shape::logo(),
            audio_samples: Vec::new(),
            audio_bars: Vec::new(),
            width,
            height,
            dpi,
        }
    }
    pub fn clear(&self, color: u32) {
        unsafe {
            GdipGraphicsClear(self.g, OPAQUE | color);
        }
    }
    pub fn resize(&mut self, width: i32, height: i32, dpi: u32) {
        if (width, height, dpi) == (self.width, self.height, self.dpi) {
            return;
        }
        let mut next = if self.surface.is_some() {
            Self::screen(width, height, dpi)
        } else {
            Self::new(width, height, dpi)
        };
        // Only the pixel buffer needs replacing during a same-monitor resize.
        if dpi == self.dpi {
            std::mem::swap(&mut self.fonts, &mut next.fonts);
            std::mem::swap(&mut self.ink, &mut next.ink);
        }
        *self = next;
    }
    pub fn present(&self, dc: HDC) {
        if self.blit(dc) {
            return;
        }
        unsafe {
            let mut dest = null_mut();
            GdipCreateFromHDC(dc, &mut dest);
            GdipSetPageUnit(dest, UnitPixel);
            GdipDrawImageRectI(dest, self.bitmap.cast(), 0, 0, self.width, self.height);
            GdipDeleteGraphics(dest);
        }
    }
    #[cfg(test)]
    pub fn save(&self, path: &str) {
        let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        assert_eq!(
            unsafe { GdipSaveImageToFile(self.bitmap.cast(), wide(path).as_ptr(), &png, null()) },
            0
        );
    }
    #[cfg(test)]
    pub fn pixel(&self, x: i32, y: i32) -> u32 {
        let mut c = 0;
        unsafe { GdipBitmapGetPixel(self.bitmap, x, y, &mut c) };
        c
    }
    fn brush(&self, color: u32) -> *mut GpBrush {
        unsafe { GdipSetSolidFillColor(self.brush, OPAQUE | color) };
        self.brush.cast()
    }
    pub fn fill(&self, b: Rect, radius: i32, color: u32) {
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        unsafe {
            if radius <= 0 {
                GdipFillRectangleI(self.g, self.brush(color), b.x, b.y, b.w, b.h);
            } else {
                let path = Shape::round(b, radius);
                GdipFillPath(self.g, self.brush(color), path.0);
            }
        }
    }
    pub fn panel(&self, b: Rect, radius: i32, border: u32, bg: u32) {
        if border != bg {
            self.fill(b, radius, border);
            self.fill(b.inset(1, 1), radius - 1, bg)
        } else {
            self.fill(b, radius, bg)
        }
    }
    pub fn line(&self, x: i32, y: i32, a: i32, b: i32, width: f32, color: u32) {
        unsafe {
            GdipSetPenWidth(self.pen, width);
            GdipSetPenColor(self.pen, OPAQUE | color);
            GdipDrawLineI(self.g, self.pen, x, y, a, b);
        }
    }
    // The crescent and the sun share a disc. Slide the cutout clear of the
    // disc before the rays grow, keeping a single icon on the moving thumb.
    pub fn theme_symbol(&self, x: f32, y: f32, t: f32, color: u32, small: bool) {
        let state = self.save_state();
        let r = 7.2 - 3.6 * t;
        let offset = 3.25 + 7. * t;
        let d = offset * 2f32.sqrt();
        let path = Shape::new();
        unsafe {
            GdipTranslateWorldTransform(self.g, x, y, MatrixOrderPrepend);
            let scale = if small { 0.81 } else { 0.96 };
            GdipScaleWorldTransform(self.g, scale, scale, MatrixOrderPrepend);
            if d < 2. * r {
                let angle = (d / (2. * r)).acos().to_degrees();
                GdipAddPathArc(
                    path.0,
                    -r,
                    -r,
                    2. * r,
                    2. * r,
                    angle - 45.,
                    360. - angle * 2.,
                );
                GdipAddPathArc(
                    path.0,
                    offset - r,
                    -offset - r,
                    2. * r,
                    2. * r,
                    135. + angle,
                    -2. * angle,
                );
                GdipClosePathFigure(path.0);
            } else {
                GdipAddPathEllipse(path.0, -r, -r, r * 2., r * 2.);
            }
            GdipSetPenColor(self.pen, OPAQUE | color);
            if small {
                GdipSetPenWidth(self.pen, 1.55);
                GdipDrawPath(self.g, self.pen, path.0);
            } else {
                GdipFillPath(self.g, self.brush(color), path.0);
            }
            if t > 0.55 {
                let rays = (t - 0.55) / 0.45;
                GdipSetPenWidth(self.pen, 1.65 * rays);
                for i in 0..8 {
                    let (sin, cos) =
                        (i as f32 * std::f32::consts::FRAC_PI_4 + (rays - 1.) * 0.56).sin_cos();
                    let outer = 6. + 2.1 * rays;
                    GdipDrawLine(
                        self.g,
                        self.pen,
                        cos * 6.,
                        sin * 6.,
                        cos * outer,
                        sin * outer,
                    );
                }
            }
        }
        self.restore(state)
    }
    pub fn save_state(&self) -> u32 {
        let mut id = 0;
        unsafe {
            GdipSaveGraphics(self.g, &mut id);
        }
        id
    }
    pub fn restore(&self, state: u32) {
        unsafe {
            GdipRestoreGraphics(self.g, state);
        }
    }
    pub fn clip(&self, b: Rect, radius: i32) {
        unsafe {
            if radius == 0 {
                GdipSetClipRectI(self.g, b.x, b.y, b.w, b.h, CombineModeIntersect);
            } else {
                let p = Shape::round(b, radius);
                GdipSetClipPath(self.g, p.0, CombineModeReplace);
            }
        }
    }
    pub fn reset_clip(&self) {
        unsafe {
            GdipResetClip(self.g);
        }
    }
    pub fn tint(&self, b: Rect, radius: i32, color: u32, opacity: f32) {
        let alpha = (opacity.clamp(0., 1.) * 255.).round() as u32;
        if alpha == 0 {
            return;
        }
        unsafe {
            GdipSetSolidFillColor(self.brush, alpha << 24 | color);
            if radius > 0 {
                let path = Shape::round(b, radius);
                GdipFillPath(self.g, self.brush.cast(), path.0);
            } else {
                GdipFillRectangleI(self.g, self.brush.cast(), b.x, b.y, b.w, b.h);
            }
        }
    }
    pub fn shade(&self, b: Rect, alpha: u32) {
        unsafe {
            GdipSetSolidFillColor(self.brush, alpha << 24);
            GdipFillRectangleI(self.g, self.brush.cast(), b.x, b.y, b.w, b.h);
        }
    }
    // All timeline paths use logical coordinates, just like the hit rectangles.
    pub fn timestamp(&mut self, b: Rect, text: &str, size: i32, color: u32) {
        // Center the UI font's digits in equal cells so scrubbing never
        // shifts the separators. Punctuation uses a narrower advance.
        let advance = |ch: u8| {
            if ch == b':' || ch == b'.' {
                size as f32 * 0.28
            } else {
                size as f32 * 0.58
            }
        };
        let width: f32 = text.bytes().map(advance).sum();
        if width > b.w as f32 {
            self.text(b, text, size, false, color, CENTER);
            return;
        }
        let mut layout = b.layout();
        layout.Width = (size * 2) as f32;
        let mut x = b.cx() as f32 - width / 2.;
        let font = self.font((size >= 16) as u8, size);
        unsafe {
            GdipSetStringFormatAlign(self.fmt, CENTER);
            for ch in text.bytes() {
                let step = advance(ch);
                layout.X = x + (step - layout.Width) * 0.5;
                let digit = u16::from(ch);
                GdipDrawString(
                    self.g,
                    &digit,
                    1,
                    font,
                    &layout,
                    self.fmt,
                    self.brush(color),
                );
                x += step;
            }
        }
    }

    pub fn outline(&self, b: Rect, radius: i32, width: f32, color: u32) {
        let path = Shape::round(b, radius);
        unsafe {
            GdipSetPenColor(self.pen, OPAQUE | color);
            GdipSetPenWidth(self.pen, width);
            GdipDrawPath(self.g, self.pen, path.0);
        }
    }

    pub fn shadow(&self, b: Rect, radius: i32) {
        // Only paint outside the subject. In particular, selection shadows
        // must never darken the footage inside the two handles.
        let state = self.save_state();
        let inside = Shape::round(b, radius);
        unsafe {
            GdipSetClipPath(self.g, inside.0, CombineModeExclude);
            for (spread, alpha) in [(6, 9), (4, 14), (2, 25), (1, 34)] {
                let mut layer = b.inset(-spread, -spread);
                layer.y += 1;
                let path = Shape::round(layer, radius + spread);
                GdipSetSolidFillColor(self.brush, alpha << 24);
                GdipFillPath(self.g, self.brush.cast(), path.0);
            }
        }
        self.restore(state);
    }

    // Draw the silhouette directly. The visual center of a triangle is a
    // third of its width from the straight edge, not its bounding-box center.
    pub fn playback(&self, area: Rect, radius: f32, playing: bool, bg: u32, fg: u32) {
        let (x, y) = (area.cx(), area.cy());
        let state = self.save_state();
        unsafe {
            GdipSetSmoothingMode(self.g, SmoothingModeAntiAlias8x8);
            GdipFillEllipse(
                self.g,
                self.brush(bg),
                x as f32 - radius,
                y as f32 - radius,
                2. * radius,
                2. * radius,
            );
        }
        if playing {
            for offset in [-6, 2] {
                self.fill(r(x + offset, y - 8, 4, 16), 2, fg);
            }
            self.restore(state);
            return;
        }
        let path = Shape::new();
        unsafe {
            GdipTranslateWorldTransform(self.g, x as f32, y as f32, MatrixOrderPrepend);
            GdipAddPathLine(path.0, -5., -7.2, -5., 7.2);
            GdipAddPathBezier(path.0, -5., 7.2, -5., 8.5, -4., 9., -2.9, 8.35);
            GdipAddPathLine(path.0, -2.9, 8.35, 9.1, 1.2);
            GdipAddPathBezier(path.0, 9.1, 1.2, 10.2, 0.6, 10.2, -0.6, 9.1, -1.2);
            GdipAddPathLine(path.0, 9.1, -1.2, -2.9, -8.35);
            GdipAddPathBezier(path.0, -2.9, -8.35, -4., -9., -5., -8.5, -5., -7.2);
            GdipClosePathFigure(path.0);
            GdipFillPath(self.g, self.brush(fg), path.0);
        }
        self.restore(state);
    }

    pub fn flame(&self, b: Rect, color: u32) {
        let path = Shape::new();
        let state = self.save_state();
        unsafe {
            GdipTranslateWorldTransform(self.g, b.cx() as f32, b.cy() as f32, MatrixOrderPrepend);
            GdipAddPathBezier(path.0, -1., -8., 0., -4., -4., -3., -3., 0.);
            GdipAddPathBezier(path.0, -3., 0., -4., 0., -4.5, -1., -5., -2.);
            GdipAddPathBezier(path.0, -5., -2., -8., 2., -5., 7., 0., 7.);
            GdipAddPathBezier(path.0, 0., 7., 7., 7., 9., -2., -1., -8.);
            GdipClosePathFigure(path.0);
            GdipAddPathBezier(path.0, 0., 0., -3., 3., -3., 5.5, 0., 5.5);
            GdipAddPathBezier(path.0, 0., 5.5, 3., 5.5, 3., 3., 0., 0.);
            GdipClosePathFigure(path.0);
            GdipFillPath(self.g, self.brush(color), path.0);
        }
        self.restore(state);
    }

    pub fn reset_arrow(&self, b: Rect, color: u32) {
        let (x, y) = (b.cx() as f32, b.cy() as f32);
        unsafe {
            GdipSetPenWidth(self.pen, 1.5);
            GdipSetPenColor(self.pen, OPAQUE | color);
            GdipDrawArc(self.g, self.pen, x - 6.4, y - 6.4, 12.8, 12.8, 200., 299.);
            GdipDrawLine(self.g, self.pen, x - 6., y - 2., x - 6., y - 6.5);
            GdipDrawLine(self.g, self.pen, x - 6., y - 2., x - 1.5, y - 2.);
        }
    }

    // Draw at device resolution: exactly one lit pixel followed by a one-pixel
    // gap even at fractional Windows scaling. Re-bin on resize, never re-decode.
    pub fn waveform(
        &mut self,
        b: Rect,
        levels: &[f32],
        selection: (i32, i32),
        colors: (u32, u32),
        reveal: f32,
    ) {
        if b.w <= 0 || b.h <= 0 {
            return;
        }
        let px = |n: i32| (n * self.dpi as i32 + 48) / 96;
        let (left, right, top, bottom) = (px(b.x), px(b.right()), px(b.y), px(b.bottom()));
        let center = (top + bottom) / 2;
        let extent = ((bottom - top - 1) / 2) as f32 * reveal.clamp(0., 1.);
        let count = ((right - left + 1) / 2) as usize;
        let mut dim = Vec::with_capacity(count);
        let mut bright = Vec::with_capacity(count);
        let selected = px(selection.0)..px(selection.1);
        if !levels.is_empty() && extent > 0. {
            // Reuse the same whole-track scale while scrubbing or animating.
            if self.audio_bars.len() != count || self.audio_samples != levels {
                self.audio_samples.clear();
                self.audio_samples.extend_from_slice(levels);
                self.audio_bars = crate::waveform::bars(levels, count);
            }
            for (i, value) in self.audio_bars.iter().enumerate() {
                let half = (value * extent).round() as i32;
                if half < 1 {
                    continue;
                }
                let x = left + 2 * i as i32;
                let bars = if selected.contains(&x) {
                    &mut bright
                } else {
                    &mut dim
                };
                bars.push(RectF {
                    X: x as f32,
                    Y: (center - half) as f32,
                    Width: 1.,
                    Height: (half * 2 + 1) as f32,
                });
            }
        }
        let state = self.save_state();
        unsafe {
            GdipResetWorldTransform(self.g);
            GdipSetSmoothingMode(self.g, SmoothingModeNone);
            GdipSetSolidFillColor(self.brush, 0x65000000 | colors.0);
            GdipFillRectangleI(self.g, self.brush.cast(), left, center, right - left, 1);
            for (bars, color) in [
                (&dim, 0xad000000 | colors.0),
                (&bright, 0xf4000000 | colors.1),
            ] {
                if !bars.is_empty() {
                    GdipSetSolidFillColor(self.brush, color);
                    GdipFillRectangles(self.g, self.brush.cast(), bars.as_ptr(), bars.len() as i32);
                }
            }
        }
        self.restore(state);
    }

    pub fn text(&mut self, b: Rect, s: &str, size: i32, bold: bool, color: u32, align: i32) {
        self.glyphs(b, s, size, bold as u8, color, align);
    }
    fn font(&mut self, face: u8, size: i32) -> *mut GpFont {
        unsafe {
            *self.fonts.entry((face, size)).or_insert_with(|| {
                let mut fam = null_mut();
                let mut font = null_mut();
                let name = ["Segoe UI", "Segoe UI Semibold", "Segoe Fluent Icons"][face as usize];
                if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut fam) != 0 {
                    GdipCreateFontFamilyFromName(
                        wide(if face == 2 {
                            "Segoe MDL2 Assets"
                        } else {
                            "Segoe UI"
                        })
                        .as_ptr(),
                        null_mut(),
                        &mut fam,
                    );
                }
                GdipCreateFont(fam, size as f32, FontStyleRegular, UnitPixel, &mut font);
                GdipDeleteFontFamily(fam);
                font
            })
        }
    }

    // Fluent icons have different side bearings and baselines from Segoe UI.
    // Measure the visible pixels once per fixed label and DPI, then place both
    // halves of a button in physical pixels. Dynamic strings aren't cached.
    fn ink(&mut self, s: &'static str, face: u8, size: i32) -> Rect {
        if s.is_empty() {
            return Rect::default();
        }
        self.measured_ink((s, face, size), |canvas, g| unsafe {
            let font = canvas.font(face, size);
            GdipSetStringFormatAlign(canvas.fmt, LEFT);
            GdipDrawString(
                g,
                wide(s).as_ptr(),
                -1,
                font,
                &r(0, 0, 176, 48).layout(),
                canvas.fmt,
                canvas.brush(0xffffff),
            );
        })
    }
    fn measured_ink(
        &mut self,
        key: (&'static str, u8, i32),
        draw: impl FnOnce(&mut Self, *mut GpGraphics),
    ) -> Rect {
        if let Some(rect) = self.ink.get(&key) {
            return *rect;
        }
        let scale = self.dpi as f32 / 96.;
        let w = (176. * scale).ceil() as i32;
        let h = (48. * scale).ceil() as i32;
        let mut pixels = vec![0u32; (w * h) as usize];
        unsafe {
            let mut image = null_mut();
            let mut g = null_mut();
            GdipCreateBitmapFromScan0(w, h, w * 4, ARGB, pixels.as_mut_ptr().cast(), &mut image);
            GdipGetImageGraphicsContext(image.cast(), &mut g);
            GdipSetPageUnit(g, UnitPixel);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderAppend);
            GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
            GdipGraphicsClear(g, OPAQUE);
            draw(self, g);
            GdipDeleteGraphics(g);
            GdipDisposeImage(image.cast());
        }
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        for (i, px) in pixels.iter().enumerate() {
            if (px >> 8) & 255 < 80 {
                continue;
            }
            let (x, y) = (i as i32 % w, i as i32 / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        let ink = if right > left && bottom > top {
            r(left, top, right - left, bottom - top)
        } else {
            Rect::default()
        };
        self.ink.insert(key, ink);
        ink
    }
    pub fn icon(&mut self, b: Rect, s: &'static str, size: i32, color: u32) {
        self.button_content(b, s, "", size, color);
    }
    // Keep the inter-button gaps fixed. Divide the space left after the
    // three icon/title groups evenly among their six side margins.
    pub fn format_row(&mut self, row: Rect) -> [(Rect, FormatTitle); 3] {
        const GUTTER: i32 = 6;
        const FORMAT_SYMBOL: u8 = 3;
        let scale = self.dpi as f32 / 96.;
        let available = row.w - 2 * GUTTER;
        let compact = available / 3 < 96;
        let icon = ((if compact { 14. } else { 16. }) * scale).round() as i32;
        let gap = ((if compact { 4. } else { 6. }) * scale).round() as i32;
        let size = if compact { 13 } else { 14 };
        let titles = ["Video", "Audio", "Transcript"].map(|label| {
            let glyph = self.measured_ink((label, FORMAT_SYMBOL, icon), |canvas, g| {
                canvas.format_symbol(g, label, icon, 0, 0, 0xffffff);
            });
            FormatTitle {
                label,
                icon,
                glyph,
                gap,
                size,
                text: self.ink(label, 1, size),
            }
        });
        let ink = titles.iter().map(FormatTitle::width).sum::<i32>() as f32 / scale;
        let padding = (available as f32 - ink) / 3.;
        // Round cumulative edges so the row ends exactly at the panel inset.
        let mut offset = 0.;
        let mut left = row.x;
        titles.map(|title| {
            offset += title.width() as f32 / scale + padding;
            let right = row.x + offset.round() as i32;
            let rect = r(left, row.y, right - left, row.h);
            offset += GUTTER as f32;
            left = right + GUTTER;
            (rect, title)
        })
    }

    // Put any one-pixel vertical remainder in the middle.
    pub fn format_content(
        &mut self,
        b: Rect,
        title: FormatTitle,
        detail: &'static str,
        fg: u32,
        sub: u32,
    ) {
        let FormatTitle {
            label,
            icon,
            glyph,
            gap,
            size,
            text,
        } = title;
        let scale = self.dpi as f32 / 96.;
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let caption = self.ink(detail, 0, 12);
        let title_h = text.h.max(glyph.h);
        let top = px(b.y + 1);
        let bottom = px(b.bottom() - 1);
        let pad = (bottom - top - title_h - caption.h + 1) / 3;
        let title_y = top + pad;
        let centered = |w| (px(b.x) + px(b.right()) - w + 1) / 2;
        let left = centered(glyph.w + gap + text.w);
        self.format_symbol(
            self.g,
            label,
            icon,
            left - glyph.x,
            title_y + (title_h - glyph.h + 1) / 2 - glyph.y,
            fg,
        );
        self.fixed_at(
            left + glyph.w + gap,
            title_y + (title_h - text.h + 1) / 2,
            (label, 1, size),
            text,
            fg,
        );
        self.fixed_at(
            centered(caption.w),
            bottom - pad - caption.h,
            (detail, 0, 12),
            caption,
            sub,
        );
    }
    fn format_symbol(
        &self,
        g: *mut GpGraphics,
        label: &str,
        icon: i32,
        x: i32,
        y: i32,
        color: u32,
    ) {
        let mut state = 0;
        unsafe {
            GdipSaveGraphics(g, &mut state);
            GdipResetWorldTransform(g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8);
            GdipTranslateWorldTransform(g, x as f32 - 0.5, y as f32 - 0.5, MatrixOrderPrepend);
            let unit = icon as f32 / 16.;
            GdipScaleWorldTransform(g, unit, unit, MatrixOrderPrepend);
            GdipSetPenWidth(self.pen, 1.35);
            GdipSetPenColor(self.pen, OPAQUE | color);
            let line = |x, y, right, bottom| {
                GdipDrawLine(g, self.pen, x, y, right, bottom);
            };
            let outline = |rect| {
                let path = Shape::round(rect, 2);
                GdipDrawPath(g, self.pen, path.0);
            };
            match label {
                "Video" => {
                    outline(r(1, 2, 14, 12));
                    for x in [4.5, 11.5] {
                        line(x, 2., x, 14.);
                    }
                    for y in [6., 10.] {
                        line(1., y, 4.5, y);
                        line(11.5, y, 15., y);
                    }
                }
                "Audio" => {
                    GdipDrawArc(g, self.pen, 1.5, 1.5, 13., 13., 180., 180.);
                    outline(r(2, 8, 4, 6));
                    outline(r(10, 8, 4, 6));
                }
                "Transcript" => {
                    let path = Shape::new();
                    GdipAddPathLine(path.0, 3., 1.25, 9., 1.25);
                    GdipAddPathLine(path.0, 13., 5.25, 13., 14.75);
                    GdipAddPathLine(path.0, 13., 14.75, 3., 14.75);
                    GdipClosePathFigure(path.0);
                    GdipDrawPath(g, self.pen, path.0);
                    line(9., 1.5, 9., 5.25);
                    line(9., 5.25, 12.5, 5.25);
                    line(5.75, 8.25, 10.25, 8.25);
                    line(5.75, 11., 9.25, 11.);
                }
                _ => unreachable!(),
            }
            GdipRestoreGraphics(g, state);
        }
    }
    pub fn button_content(
        &mut self,
        b: Rect,
        icon: &'static str,
        label: &'static str,
        size: i32,
        color: u32,
    ) {
        let glyph = self.ink(icon, 2, size);
        let text = self.ink(label, 1, 14);
        let scale = self.dpi as f32 / 96.;
        let gap = if icon.is_empty() || label.is_empty() {
            0
        } else {
            (7. * scale).round() as i32
        };
        let group = glyph.w + gap + text.w;
        let x = ((b.x + b.right()) as f32 * scale - group as f32) * 0.5;
        for (s, ink, face, sz, dx) in [
            (icon, glyph, 2, size, 0),
            (label, text, 1, 14, glyph.w + gap),
        ] {
            if s.is_empty() {
                continue;
            }
            self.fixed_run(b, x.round() as i32 + dx, (s, face, sz), ink, color);
        }
    }
    pub fn heading(&mut self, b: Rect, s: &'static str, size: i32, color: u32) {
        let ink = self.ink(s, 1, size);
        let x = (b.x as f32 * self.dpi as f32 / 96.).round() as i32;
        self.fixed_run(b, x, (s, 1, size), ink, color);
    }
    fn fixed_run(
        &mut self,
        b: Rect,
        x: i32,
        (s, face, size): (&str, u8, i32),
        ink: Rect,
        color: u32,
    ) {
        let scale = self.dpi as f32 / 96.;
        let y = ((b.y + b.bottom()) as f32 * scale - ink.h as f32) * 0.5;
        self.fixed_at(x, y.round() as i32, (s, face, size), ink, color);
    }
    fn fixed_at(
        &mut self,
        x: i32,
        y: i32,
        (s, face, size): (&str, u8, i32),
        ink: Rect,
        color: u32,
    ) {
        let scale = self.dpi as f32 / 96.;
        let layout = RectF {
            X: (x - ink.x) as f32 / scale,
            Y: (y - ink.y) as f32 / scale,
            Width: 176.,
            Height: 48.,
        };
        let font = self.font(face, size);
        unsafe {
            GdipSetStringFormatAlign(self.fmt, LEFT);
            GdipDrawString(
                self.g,
                wide(s).as_ptr(),
                -1,
                font,
                &layout,
                self.fmt,
                self.brush(color),
            );
        }
    }
    fn glyphs(&mut self, b: Rect, s: &str, size: i32, face: u8, color: u32, align: i32) {
        if s.is_empty() || b.w <= 0 || b.h <= 0 {
            return;
        }
        let font = self.font(face, size);
        unsafe {
            let text = wide(s);
            GdipSetStringFormatAlign(self.fmt, align);
            GdipDrawString(
                self.g,
                text.as_ptr(),
                -1,
                font,
                &b.layout(),
                self.fmt,
                self.brush(color),
            );
        }
    }
    pub fn frame(&self, area: Rect, frame: &crate::preview::Frame) {
        let (sx, sy, sw, sh) = frame.picture_rect();
        let (width, height) = (sw, sh);
        let scale = (area.w as f32 / width as f32).min(area.h as f32 / height as f32);
        let w = (width as f32 * scale).round() as i32;
        let h = (height as f32 * scale).round() as i32;
        let b = r(area.cx() - w / 2, area.cy() - h / 2, w, h);
        let points = [
            Point { X: b.x, Y: b.y },
            Point {
                X: b.right(),
                Y: b.y,
            },
            Point {
                X: b.x,
                Y: b.bottom(),
            },
        ];
        let mut img = null_mut();
        unsafe {
            GdipCreateBitmapFromScan0(
                frame.w,
                frame.h,
                frame.w * 4,
                ARGB,
                frame.pixels.as_ptr(),
                &mut img,
            );
            if img.is_null() {
                return;
            }
            GdipDrawImagePointsRectI(
                self.g,
                img.cast(),
                points.as_ptr(),
                3,
                sx,
                sy,
                sw,
                sh,
                UnitPixel,
                null(),
                0,
                null_mut(),
            );
            GdipDisposeImage(img.cast());
        }
    }
    pub fn logo(&self, x: i32, y: i32, size: i32, theme: Color) {
        let (fur, ear, side, cheeks, eyes) = match theme {
            Color::Dark => (0xd4d4d4, 0x292929, 0x929292, 0xffffff, 0x09090b),
            Color::Light => (0x3f3f46, 0xe4e4e7, 0x18181b, 0xa1a1aa, 0x09090b),
            Color::Mocha => (0xb4befe, 0x45475a, 0x8874bd, 0xcdd6f4, 0x11111b),
        };
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.g, &mut state);
            GdipTranslateWorldTransform(self.g, x as f32, y as f32, MatrixOrderPrepend);
            let s = size as f32 / 96.;
            GdipScaleWorldTransform(self.g, s, s, MatrixOrderPrepend);
            for (path, c) in self.fox.iter().zip([fur, ear, side, fur, cheeks, eyes]) {
                GdipFillPath(self.g, self.brush(c), path.0);
            }
            GdipRestoreGraphics(self.g, state);
        }
    }
    pub fn window_icon(size: i32, theme: Color) -> HICON {
        let c = Self::new(size, size, 96);
        c.logo(0, 0, size, theme);
        let mut icon = null_mut();
        unsafe {
            GdipCreateHICONFromBitmap(c.bitmap, &mut icon);
        }
        icon
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts.values() {
                GdipDeleteFont(*f);
            }
            GdipDeleteStringFormat(self.fmt);
            GdipDeletePen(self.pen);
            GdipDeleteBrush(self.brush.cast());
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.bitmap.cast());
        }
    }
}
