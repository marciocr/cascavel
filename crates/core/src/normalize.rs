//! Axis normalization.
//!
//! Oversteer expects:
//! - steering: `ABS_X` in 0..=65535
//! - throttle: `ABS_Z`, brake: `ABS_RZ`, clutch: `ABS_Y`, each 0..=255
//!   with **255 = released** (the Logitech convention the UI assumes)
//!
//! Phase 0 ports the SideWinder rule; the other per-model rules from
//! `device.py::normalize_event` move here in phase 1.

/// Linux input axis codes used here (from `linux/input-event-codes.h`).
pub mod abs {
    pub const X: u16 = 0x00;
    pub const Y: u16 = 0x01;
    pub const Z: u16 = 0x02;
    pub const RZ: u16 = 0x05;
}

/// Range of an axis, as reported by the device (`EVIOCGABS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AbsRange {
    pub min: i32,
    pub max: i32,
}

/// Scales `value` from `range` to `0..=out_max`, rounding to nearest.
pub fn scale(value: i32, range: AbsRange, out_max: i32) -> i32 {
    if range.max <= range.min {
        return value;
    }
    let span = (range.max - range.min) as i64;
    let v = (value - range.min) as i64 * out_max as i64;
    ((v * 2 + span) / (span * 2)) as i32
}

/// Maps a raw SideWinder FF Wheel event to Oversteer's layout.
/// Returns the new `(code, value)`, or `None` for axes it does not use.
pub fn sidewinder(code: u16, value: i32, range: AbsRange) -> Option<(u16, i32)> {
    match code {
        abs::X => Some((abs::X, scale(value, range, 65535))),
        // Pedals report max when released, which is already the convention.
        abs::Y => Some((abs::Z, scale(value, range, 255))),
        abs::RZ => Some((abs::RZ, scale(value, range, 255))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEEL: AbsRange = AbsRange {
        min: -512,
        max: 511,
    };
    const PEDAL: AbsRange = AbsRange { min: 0, max: 63 };

    #[test]
    fn sidewinder_steering_spans_full_range() {
        assert_eq!(sidewinder(abs::X, -512, WHEEL), Some((abs::X, 0)));
        assert_eq!(sidewinder(abs::X, 511, WHEEL), Some((abs::X, 65535)));
        let (_, mid) = sidewinder(abs::X, 0, WHEEL).unwrap();
        assert!((32700..=32900).contains(&mid));
    }

    #[test]
    fn sidewinder_pedals_released_is_255() {
        // Measured on real hardware: 63 released, 0 fully pressed.
        assert_eq!(sidewinder(abs::Y, 63, PEDAL), Some((abs::Z, 255)));
        assert_eq!(sidewinder(abs::Y, 0, PEDAL), Some((abs::Z, 0)));
        assert_eq!(sidewinder(abs::RZ, 63, PEDAL), Some((abs::RZ, 255)));
    }

    #[test]
    fn scale_ignores_empty_range() {
        assert_eq!(scale(7, AbsRange { min: 0, max: 0 }, 255), 7);
    }
}
