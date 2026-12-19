//! Axis and button normalization, ported from `device.py::normalize_event`
//! and `gui.py::process_events`.
//!
//! Oversteer expects:
//! - steering: `ABS_X` in 0..=65535
//! - throttle: `ABS_Z`, brake: `ABS_RZ`, clutch: `ABS_Y`, each 0..=255
//!   with **255 = released** (the Logitech convention the UI assumes)
//! - hat: `ABS_HAT0X` / `ABS_HAT0Y` in -1..=1

use crate::ids::{UsbId, VENDOR_CAMMUS, VENDOR_FANATEC};

/// Linux input codes used here (from `linux/input-event-codes.h`).
pub mod abs {
    pub const X: u16 = 0x00;
    pub const Y: u16 = 0x01;
    pub const Z: u16 = 0x02;
    pub const RX: u16 = 0x03;
    pub const RY: u16 = 0x04;
    pub const RZ: u16 = 0x05;
    pub const THROTTLE: u16 = 0x06;
    pub const WHEEL: u16 = 0x08;
    pub const GAS: u16 = 0x09;
    pub const BRAKE: u16 = 0x0a;
    pub const HAT0X: u16 = 0x10;
    pub const HAT0Y: u16 = 0x11;
}

pub mod btn {
    pub const TRIGGER: u16 = 0x120;
    pub const GEAR_DOWN: u16 = 0x150;
    pub const GEAR_UP: u16 = 0x151;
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

mod w {
    use crate::ids::UsbId;
    const fn id(v: u16, p: u16) -> UsbId {
        UsbId::new(v, p)
    }
    pub const LG_DF: UsbId = id(0x046d, 0xc294);
    pub const LG_DFGT: UsbId = id(0x046d, 0xc29a);
    pub const LG_DFP: UsbId = id(0x046d, 0xc298);
    pub const LG_G25: UsbId = id(0x046d, 0xc299);
    pub const LG_G27: UsbId = id(0x046d, 0xc29b);
    pub const LG_G920: UsbId = id(0x046d, 0xc262);
    pub const LG_G923X: UsbId = id(0x046d, 0xc26e);
    pub const LG_GPRO_PS: UsbId = id(0x046d, 0xc268);
    pub const LG_GPRO_XBOX: UsbId = id(0x046d, 0xc272);
    pub const LG_MOMO: UsbId = id(0x046d, 0xc295);
    pub const LG_MOMO2: UsbId = id(0x046d, 0xca03);
    pub const LG_SFW: UsbId = id(0x046d, 0xc29c);
    pub const LG_WFF: UsbId = id(0x046d, 0xc291);
    pub const LG_WFFG: UsbId = id(0x046d, 0xc293);
    pub const LG_WFG: UsbId = id(0x046d, 0xc20e);
    pub const MS_SWFFW: UsbId = id(0x045e, 0x0034);
    pub const TM_T150: UsbId = id(0x044f, 0xb677);
    pub const TM_T248: UsbId = id(0x044f, 0xb696);
    pub const TM_T80H: UsbId = id(0x044f, 0xb66a);
    pub const TM_TMX: UsbId = id(0x044f, 0xb67f);
}

/// Maps a key code; only the WingMan Formula Force remaps its gear paddles.
pub fn key(id: UsbId, code: u16) -> u16 {
    if id == w::LG_WFF && (code == btn::GEAR_DOWN || code == btn::GEAR_UP) {
        return code - btn::GEAR_DOWN + btn::TRIGGER;
    }
    code
}

/// Maps a key code to the button index shown in the UI (B0..B29).
pub fn button_index(code: u16) -> Option<u8> {
    match code {
        288..=303 => Some((code - 288) as u8),
        304..=316 => Some((code - 304) as u8),
        704..=715 => Some((code - 688) as u8),
        _ => None,
    }
}

/// Maps an absolute-axis event to Oversteer's layout. `range` gives the
/// device-reported range of an axis, needed by wheels whose range is not
/// hardcoded (the SideWinder).
pub fn axis(
    id: UsbId,
    mut code: u16,
    mut value: i32,
    range: impl Fn(u16) -> Option<AbsRange>,
) -> (u16, i32) {
    use abs::*;

    if id == w::MS_SWFFW {
        let scaled = |c, out| range(c).map_or(value, |r| scale(value, r, out));
        return match code {
            X => (X, scaled(X, 65535)),
            // Pedals report max when released, which is already the convention.
            Y => (Z, scaled(Y, 255)),
            RZ => (RZ, scaled(RZ, 255)),
            _ => (code, value),
        };
    }

    if id == w::LG_WFF {
        match code {
            WHEEL => {
                code = X;
                value = (value + 2048) * 16;
            }
            GAS => code = Z,
            BRAKE => code = RZ,
            _ => {}
        }
    }

    let is = |ids: &[UsbId]| ids.contains(&id);

    if code == X {
        if is(&[w::LG_WFG, w::LG_WFFG]) {
            value *= 64;
        } else if is(&[
            w::LG_SFW,
            w::LG_MOMO,
            w::LG_MOMO2,
            w::LG_DF,
            w::LG_DFP,
            w::LG_DFGT,
            w::LG_G25,
            w::LG_G27,
        ]) {
            value *= 4;
        } else if id.vendor == VENDOR_CAMMUS {
            value += 32768;
        } else if id == w::TM_T80H {
            value *= 257;
        }
    } else if is(&[
        w::LG_WFG,
        w::LG_WFFG,
        w::LG_SFW,
        w::LG_MOMO,
        w::LG_MOMO2,
        w::LG_DF,
        w::LG_DFP,
        w::LG_DFGT,
        w::LG_G920,
    ]) {
        code = match code {
            Y => Z,
            Z => RZ,
            RZ => Y,
            c => c,
        };
    } else if is(&[w::TM_T248, w::TM_T150, w::TM_TMX]) {
        code = match code {
            RZ => Z,
            Y => RZ,
            THROTTLE => Y,
            c => c,
        };
    } else if id == w::TM_T80H {
        code = match code {
            Y => Z,
            Z => RZ,
            c => c,
        };
    } else if id.vendor == VENDOR_FANATEC && matches!(code, Y | Z | RZ) {
        // Same arithmetic as the Python original.
        value = (value as f64 + 32768.0 / 257.0) as i32;
    } else if is(&[w::LG_GPRO_PS, w::LG_GPRO_XBOX]) {
        if matches!(code, RX | RY | RZ) {
            value = (255.0 - value as f64 / 257.0) as i32;
            code = match code {
                RX => Z,
                RY => RZ,
                _ => Y,
            };
        }
    } else if id == w::LG_G923X {
        code = match code {
            Y => Z,
            RZ => Y,
            Z => RZ,
            c => c,
        };
    }

    (code, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEEL: AbsRange = AbsRange {
        min: -512,
        max: 511,
    };
    const PEDAL: AbsRange = AbsRange { min: 0, max: 63 };

    fn sw(code: u16, value: i32) -> (u16, i32) {
        axis(w::MS_SWFFW, code, value, |c| {
            Some(if c == abs::X { WHEEL } else { PEDAL })
        })
    }

    fn none(_: u16) -> Option<AbsRange> {
        None
    }

    #[test]
    fn sidewinder_steering_spans_full_range() {
        assert_eq!(sw(abs::X, -512), (abs::X, 0));
        assert_eq!(sw(abs::X, 511), (abs::X, 65535));
        let (_, mid) = sw(abs::X, 0);
        assert!((32700..=32900).contains(&mid));
    }

    #[test]
    fn sidewinder_pedals_released_is_255() {
        // Measured on real hardware: 63 released, 0 fully pressed.
        assert_eq!(sw(abs::Y, 63), (abs::Z, 255));
        assert_eq!(sw(abs::Y, 0), (abs::Z, 0));
        assert_eq!(sw(abs::RZ, 63), (abs::RZ, 255));
    }

    #[test]
    fn logitech_g27_scales_steering_and_keeps_pedals() {
        assert_eq!(axis(w::LG_G27, abs::X, 16383, none), (abs::X, 65532));
        assert_eq!(axis(w::LG_G27, abs::Z, 10, none), (abs::Z, 10));
    }

    #[test]
    fn logitech_g920_rotates_pedal_axes() {
        assert_eq!(axis(w::LG_G920, abs::Y, 5, none), (abs::Z, 5));
        assert_eq!(axis(w::LG_G920, abs::Z, 5, none), (abs::RZ, 5));
        assert_eq!(axis(w::LG_G920, abs::RZ, 5, none), (abs::Y, 5));
    }

    #[test]
    fn wingman_ff_maps_wheel_axis_and_gear_paddles() {
        assert_eq!(axis(w::LG_WFF, abs::WHEEL, 0, none), (abs::X, 32768));
        assert_eq!(axis(w::LG_WFF, abs::GAS, 7, none), (abs::Z, 7));
        assert_eq!(key(w::LG_WFF, btn::GEAR_UP), btn::TRIGGER + 1);
    }

    #[test]
    fn gpro_inverts_and_remaps_pedals() {
        assert_eq!(axis(w::LG_GPRO_PS, abs::RX, 0, none), (abs::Z, 255));
        assert_eq!(axis(w::LG_GPRO_PS, abs::RZ, 65535, none), (abs::Y, 0));
    }

    #[test]
    fn button_indices_match_python() {
        assert_eq!(button_index(288), Some(0));
        assert_eq!(button_index(296), Some(8));
        assert_eq!(button_index(704), Some(16));
        assert_eq!(button_index(100), None);
    }

    #[test]
    fn scale_ignores_empty_range() {
        assert_eq!(scale(7, AbsRange { min: 0, max: 0 }, 255), 7);
    }
}
