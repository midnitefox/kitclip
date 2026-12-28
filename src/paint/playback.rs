//! The player and GDI+ share a top-down 32-bit back buffer. A narrow strip
//! outside the visible surface holds the pixels behind the moving playhead
//! or, while paused, the play button.
use super::*;

fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Saved {
    Playhead,
    Button,
}

pub(super) struct Surface {
    dc: HDC,
    image: HBITMAP,
    previous: HGDIOBJ,
    saved: Option<(Saved, Rect)>,
    extra: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.image);
            DeleteDC(self.dc);
        }
    }
}
impl Canvas {
    // The GDI+ bitmap borrows this allocation until Canvas::drop disposes
    // the graphics and the bitmap, before the Surface field is dropped.
    pub fn screen(w: i32, h: i32, dpi: u32) -> Self {
        // StretchDIBits supplies opaque RGB with an unused high byte. Reading
        // it as alpha makes smooth edges on top of the video turn solid.
        const RGB32: i32 = 0x22009; // PixelFormat32bppRGB
        let extra = (52 * dpi as i32 + 95) / 96;
        let stride = w + extra;
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Self::new(w, h, dpi);
            }
            let mut pixels = null_mut();
            let image = CreateDIBSection(
                dc,
                &info(stride, h),
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if image.is_null() {
                DeleteDC(dc);
                return Self::new(w, h, dpi);
            }
            let previous = SelectObject(dc, image);
            let surface = Surface {
                dc,
                image,
                previous,
                saved: None,
                extra,
            };
            let mut bitmap = null_mut();
            if previous.is_null()
                || GdipCreateBitmapFromScan0(w, h, stride * 4, RGB32, pixels.cast(), &mut bitmap)
                    != 0
            {
                return Self::new(w, h, dpi);
            }
            let mut c = Self::from_bitmap(w, h, dpi, bitmap);
            c.surface = Some(surface);
            c
        }
    }
    fn device(&self, b: Rect) -> Rect {
        let px = |v: i32| (v * self.dpi as i32 + 48) / 96;
        r(
            px(b.x),
            px(b.y),
            px(b.right()) - px(b.x),
            px(b.bottom()) - px(b.y),
        )
    }
    pub fn remember_head(&mut self, b: Rect) {
        self.remember(Saved::Playhead, b);
    }
    pub fn remember_button(&mut self, area: Rect) {
        self.remember(Saved::Button, r(area.cx() - 25, area.cy() - 25, 50, 50));
    }
    fn remember(&mut self, kind: Saved, b: Rect) {
        let area = self.device(b).intersect(r(0, 0, self.width, self.height));
        let Some(s) = &mut self.surface else { return };
        s.saved = None;
        if area.w <= 0 || area.h <= 0 || area.w > s.extra {
            return;
        }
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            if BitBlt(
                s.dc, self.width, area.y, area.w, area.h, s.dc, area.x, area.y, SRCCOPY,
            ) != 0
            {
                s.saved = Some((kind, area));
            }
            GdiFlush();
        }
    }
    pub fn restore_head(&mut self) -> bool {
        self.restore_patch(Saved::Playhead)
    }
    pub fn restore_button(&mut self) -> bool {
        self.restore_patch(Saved::Button)
    }
    fn restore_patch(&mut self, kind: Saved) -> bool {
        let Some(s) = &mut self.surface else {
            return false;
        };
        let Some((which, b)) = s.saved else {
            return false;
        };
        if kind != which {
            return false;
        }
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let ok = BitBlt(s.dc, b.x, b.y, b.w, b.h, s.dc, self.width, b.y, SRCCOPY);
            GdiFlush();
            ok != 0
        }
    }
    pub fn movie(&self, area: Rect, frame: &crate::preview::Frame) -> bool {
        let Some(s) = &self.surface else { return false };
        if frame.w <= 0
            || frame.h <= 0
            || frame.pixels.len() != frame.w as usize * frame.h as usize * 4
        {
            return false;
        }
        let (sx, sy, sw, sh) = frame.picture_rect();
        let v = self.device(area);
        let scale = (v.w as f64 / sw as f64).min(v.h as f64 / sh as f64);
        let w = (sw as f64 * scale).round() as i32;
        let h = (sh as f64 * scale).round() as i32;
        let radius = (14 * self.dpi as i32 + 48) / 96;
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let clip = CreateRoundRectRgn(
                v.x,
                v.y - radius,
                v.right() + 1,
                v.bottom() + 1,
                2 * radius,
                2 * radius,
            );
            if clip.is_null() {
                return false;
            }
            let dc = s.dc;
            let saved = SaveDC(dc);
            if saved == 0 {
                DeleteObject(clip);
                return false;
            }
            SelectClipRgn(dc, clip);
            DeleteObject(clip);
            IntersectClipRect(dc, v.x, v.y, v.right(), v.bottom());
            // Erase only letterboxing, including any previous hover title.
            let x = v.cx() - w / 2;
            let y = v.cy() - h / 2;
            let brush = CreateSolidBrush(0x0e0b0b);
            for (left, top, right, bottom) in [
                (v.x, v.y, v.right(), y),
                (v.x, y + h, v.right(), v.bottom()),
                (v.x, y, x, y + h),
                (x + w, y, v.right(), y + h),
            ] {
                if right > left && bottom > top {
                    FillRect(
                        dc,
                        &windows_sys::Win32::Foundation::RECT {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        brush,
                    );
                }
            }
            DeleteObject(brush);
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            let n = StretchDIBits(
                dc,
                v.cx() - w / 2,
                v.cy() - h / 2,
                w,
                h,
                sx,
                sy,
                sw,
                sh,
                frame.pixels.as_ptr().cast(),
                &info(frame.w, frame.h),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            RestoreDC(dc, saved);
            GdiFlush();
            n != 0 && n != GDI_ERROR
        }
    }
    pub(super) fn blit(&self, dc: HDC) -> bool {
        self.surface.as_ref().is_some_and(|s| unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let ok = BitBlt(dc, 0, 0, self.width, self.height, s.dc, 0, 0, SRCCOPY);
            GdiFlush();
            ok != 0
        })
    }
}
