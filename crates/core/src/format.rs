//! Number formatting for the overlay. A missing value becomes `—` so the
//! screen never shows an invented number.

pub const MISSING: &str = "—";

/// Rounded to a whole number, e.g. fps, percent and °C.
pub fn whole(value: Option<f32>) -> String {
    value.map_or_else(|| MISSING.to_string(), |v| format!("{v:.0}"))
}

/// One decimal place, e.g. milliseconds and gigabytes.
pub fn one_decimal(value: Option<f32>) -> String {
    value.map_or_else(|| MISSING.to_string(), |v| format!("{v:.1}"))
}

/// `used / total` with one decimal each.
pub fn pair(used: Option<f32>, total: Option<f32>) -> String {
    format!("{} / {}", one_decimal(used), one_decimal(total))
}

/// Frame time in milliseconds that corresponds to a frame rate.
pub fn frame_time_of_fps(fps: Option<f32>) -> Option<f32> {
    fps.filter(|f| *f > 0.0).map(|f| 1000.0 / f)
}

/// `part / whole` clamped to `0.0..=1.0`, for bars.
pub fn fraction(part: Option<f32>, whole: Option<f32>) -> Option<f32> {
    let whole = whole.filter(|w| *w > 0.0)?;
    Some((part? / whole).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_show_a_dash() {
        assert_eq!(whole(None), "—");
        assert_eq!(one_decimal(None), "—");
        assert_eq!(pair(Some(1.0), None), "1.0 / —");
    }

    #[test]
    fn numbers_are_rounded() {
        assert_eq!(whole(Some(47.6)), "48");
        assert_eq!(one_decimal(Some(16.66)), "16.7");
        assert_eq!(pair(Some(14.24), Some(31.9)), "14.2 / 31.9");
    }

    #[test]
    fn frame_time_is_the_inverse_of_fps() {
        assert_eq!(frame_time_of_fps(Some(50.0)), Some(20.0));
        assert_eq!(frame_time_of_fps(Some(0.0)), None);
        assert_eq!(frame_time_of_fps(None), None);
    }

    #[test]
    fn fraction_is_clamped_and_needs_a_positive_whole() {
        assert_eq!(fraction(Some(37.0), Some(100.0)), Some(0.37));
        assert_eq!(fraction(Some(120.0), Some(100.0)), Some(1.0));
        assert_eq!(fraction(Some(-1.0), Some(100.0)), Some(0.0));
        assert_eq!(fraction(Some(1.0), Some(0.0)), None);
        assert_eq!(fraction(None, Some(1.0)), None);
    }
}
