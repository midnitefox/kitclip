//! H3 timing and picture geometry shared by Windows and Android.
use super::Range;
pub const FPS: f64 = 24.0;
pub const STEP: f64 = 17.0 / FPS;
// Intersection of the 2–15 s reference window with the 17k+5 frame grid.
pub const MIN: u32 = 56;
pub const MAX: u32 = 345;
// ffprobe reports decimal seconds with six fractional digits. Allow that
// rounding when a previously exported H3 clip is loaded again.
pub(super) const TIME_EPS: f64 = 1e-6;

/// The labels are rounded. The actual window always spans whole H3 frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Length {
    Five,
    Six,
    Seven,
    Eight,
}

impl Length {
    pub const ALL: [Self; 4] = [Self::Five, Self::Six, Self::Seven, Self::Eight];

    pub fn label(self) -> &'static str {
        match self {
            Self::Five => "5s",
            Self::Six => "6s",
            Self::Seven => "7s",
            Self::Eight => "8s",
        }
    }

    pub fn seconds(self) -> f64 {
        // Nearest 17k + 5 counts at 24 fps.
        let count = match self {
            Self::Five => 124,
            Self::Six => 141,
            Self::Seven => 175,
            Self::Eight => 192,
        };
        count as f64 / FPS
    }

    pub fn fits(self, total: f64) -> bool {
        total.is_finite() && total + TIME_EPS >= self.seconds()
    }

    pub fn positioned(self, total: f64, start: f64) -> Range {
        let length = self.seconds();
        let start = start.clamp(0., (total - length).max(0.));
        Range {
            start,
            end: (start + length).min(total),
        }
    }
}

pub fn frames(seconds: f64) -> u32 {
    (seconds * FPS).round() as u32
}

pub fn snap(total: f64, first: bool, at: f64, other: f64) -> Option<Range> {
    if !total.is_finite()
        || total + TIME_EPS < MIN as f64 / FPS
        || !at.is_finite()
        || !other.is_finite()
    {
        return None;
    }
    let last = ((((total + TIME_EPS) * FPS).floor() as u32).min(MAX) - 5) / 17;
    let at = at.clamp(0., total);
    let requested = if first { other - at } else { at - other };
    let steps = ((requested * FPS - 5.) / 17.)
        .round()
        .clamp(3., last as f64) as u32;
    let length = (5 + 17 * steps) as f64 / FPS;
    // Hold the opposite marker while resizing. At the limits slide the
    // selection with the dragged marker so a long recording stays navigable.
    let slide = requested < MIN as f64 / FPS || requested > MAX as f64 / FPS;
    let start = if first {
        if slide { at } else { other - length }
    } else if slide {
        at - length
    } else {
        other
    };
    let start = start.clamp(0., (total - length).max(0.));
    Some(Range {
        start,
        end: (start + length).min(total),
    })
}

pub fn fit(w: f64, h: f64) -> [u32; 4] {
    // 704 is the largest multiple of 32 below the requested 720p ceiling.
    let scale = (704. / w.min(h)).min(1280. / w.max(h)).min(1.);
    let axis = |x: f64| ((x * scale / 32.).round().max(1.) as u32) * 32;
    let (width, height) = (axis(w), axis(h));
    let fit = (width as f64 / w).min(height as f64 / h).min(1.);
    let even = |x: f64| ((x * fit / 2.).round().max(1.) as u32) * 2;
    [width, height, even(w), even(h)]
}
