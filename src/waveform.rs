//! Shared display scale for the timeline. Samples are linear RMS amplitudes.
//! Nothing in this module changes playback levels or encoded audio.

/// Combine a column's entire time span before choosing the display scale.
/// Fractional edges keep a sample that straddles a boundary in both bars.
pub fn bars(samples: &[f32], columns: usize) -> Vec<f32> {
    if columns == 0 || samples.is_empty() {
        return Vec::new();
    }
    let n = samples.len();
    let mut db = Vec::with_capacity(columns);
    let mut audible = Vec::with_capacity(columns);
    for x in 0..columns {
        let start = x * n;
        let end = start + n;
        let first = start / columns;
        let last = (end - 1) / columns;
        let mut sum = 0.;
        for (offset, amplitude) in samples[first..=last].iter().enumerate() {
            let left = (first + offset) * columns;
            let span = end.min(left + columns) - start.max(left);
            sum += amplitude * span as f32;
        }
        let level = 20. * (sum / n as f32).clamp(1e-6, 1.).log10();
        db.push(level);
        if level > -60. {
            audible.push(level);
        }
    }
    if audible.is_empty() {
        return vec![0.; columns];
    }
    // Use the whole recording, never just the selection. A single spike or
    // long silence should not flatten the rest of a spoken-word recording.
    audible.sort_unstable_by(f32::total_cmp);
    let percentile = |pct: usize| audible[(audible.len() - 1) * pct / 100];
    let (lo, mid, hi) = (percentile(10), percentile(50), percentile(90));
    // Don't turn tiny variations in a steady tone into artificial peaks.
    let adapt = ((hi - lo - 0.75) / 2.25).clamp(0., 1.);
    for level in &mut db {
        let fixed = ((*level + 60.) / 60.).clamp(0., 1.).powi(2);
        let spread = if *level < mid { mid - lo } else { hi - mid };
        let x = (*level - mid) / spread.max(1.7);
        let gate = ((*level + 60.) / 24.).clamp(0., 1.);
        let relative = (0.5 + 0.46 * x / (1. + x * x).sqrt()) * gate;
        *level = fixed + (relative - fixed) * adapt;
    }
    db
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_highlights_do_not_mask_quiet_passages() {
        // Each group has the same loudest sample. Its sustained level differs.
        let mut samples = Vec::new();
        for amp in [0.015, 0.055, 0.085, 0.11, 0.16] {
            samples.extend([amp; 17]);
            samples.push(0.18);
        }
        let v = bars(&samples, 5);
        assert!(v.windows(2).all(|v| v[0] < v[1]));
        assert!(v[4] - v[0] > 0.55);
    }

    #[test]
    fn silence_and_constant_tones_are_stable_across_widths() {
        assert!(bars(&[], 12).is_empty());
        assert!(bars(&[0.2], 0).is_empty());
        assert_eq!(bars(&[0.; 128], 5), [0.; 5]);
        assert_eq!(bars(&[1., 0.], 4), [1., 1., 0., 0.]);
        for w in [1, 2, 453, 1219] {
            let tone = bars(&[0.1; 128], w);
            assert!(tone.iter().all(|v| (*v - 4. / 9.).abs() < 0.001));
        }
        let v = bars(&[1., 0.], 3);
        assert!(v[1] > 0. && v[1] < v[0] && v[2] == 0.);
    }
}
