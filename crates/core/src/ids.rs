//! Supported wheels, ported from `oversteer/wheel_ids.py` and
//! `oversteer/device_manager.py`.

use std::fmt;

/// USB vendor/product pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UsbId {
    pub vendor: u16,
    pub product: u16,
}

impl UsbId {
    pub const fn new(vendor: u16, product: u16) -> Self {
        Self { vendor, product }
    }

    /// Parses the `vvvv:pppp` form used by udev and lsusb.
    pub fn parse(s: &str) -> Option<Self> {
        let (v, p) = s.split_once(':')?;
        Some(Self::new(
            u16::from_str_radix(v, 16).ok()?,
            u16::from_str_radix(p, 16).ok()?,
        ))
    }
}

impl fmt::Display for UsbId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04x}:{:04x}", self.vendor, self.product)
    }
}

pub const VENDOR_LOGITECH: u16 = 0x046d;
pub const VENDOR_THRUSTMASTER: u16 = 0x044f;
pub const VENDOR_FANATEC: u16 = 0x0eb7;
pub const VENDOR_CAMMUS: u16 = 0x3416;
pub const VENDOR_MICROSOFT: u16 = 0x045e;

/// A supported wheel: its id, a short key, display name and maximum
/// rotation in degrees.
#[derive(Debug, Clone, Copy)]
pub struct Wheel {
    pub id: UsbId,
    pub key: &'static str,
    pub name: &'static str,
    pub max_range: u16,
}

macro_rules! wheels {
    ($( $key:ident = ($v:expr, $p:expr), $name:expr, $range:expr; )*) => {
        pub const WHEELS: &[Wheel] = &[
            $( Wheel { id: UsbId::new($v, $p), key: stringify!($key), name: $name, max_range: $range }, )*
        ];
    };
}

wheels! {
    CM_C5 = (0x3416, 0x0301), "Cammus C5", 1080;
    FT_CSL_DD = (0x0eb7, 0x0020), "Fanatec CSL DD / GT DD Pro", 1080;
    FT_CSL_ELITE = (0x0eb7, 0x0e03), "Fanatec CSL Elite", 1080;
    FT_CSL_ELITE_PS4 = (0x0eb7, 0x0005), "Fanatec CSL Elite PS4", 1080;
    FT_CSV25 = (0x0eb7, 0x0004), "Fanatec ClubSport V2.5", 900;
    FT_CSV2 = (0x0eb7, 0x0001), "Fanatec ClubSport V2", 900;
    FT_PDD1 = (0x0eb7, 0x0006), "Fanatec Podium DD1", 1080;
    FT_PDD2 = (0x0eb7, 0x0007), "Fanatec Podium DD2", 1080;
    LG_DF = (0x046d, 0xc294), "Logitech Driving Force", 270;
    LG_DFGT = (0x046d, 0xc29a), "Logitech Driving Force GT", 900;
    LG_DFP = (0x046d, 0xc298), "Logitech Driving Force Pro", 900;
    LG_G25 = (0x046d, 0xc299), "Logitech G25", 900;
    LG_G27 = (0x046d, 0xc29b), "Logitech G27", 900;
    LG_G29 = (0x046d, 0xc24f), "Logitech G29", 900;
    LG_G920 = (0x046d, 0xc262), "Logitech G920", 900;
    LG_G923P = (0x046d, 0xc266), "Logitech G923 PS/PC", 900;
    LG_G923X = (0x046d, 0xc26e), "Logitech G923 Xbox", 900;
    LG_GPRO_PS = (0x046d, 0xc268), "Logitech G PRO PS", 1080;
    LG_GPRO_XBOX = (0x046d, 0xc272), "Logitech G PRO Xbox", 1080;
    LG_MOMO2 = (0x046d, 0xca03), "Logitech MOMO Racing", 270;
    LG_MOMO = (0x046d, 0xc295), "Logitech MOMO Force", 270;
    LG_SFW = (0x046d, 0xc29c), "Logitech Speed Force Wireless", 270;
    LG_WFF = (0x046d, 0xc291), "Logitech WingMan Formula Force", 180;
    LG_WFFG = (0x046d, 0xc293), "Logitech WingMan Formula Force GP", 180;
    LG_WFG = (0x046d, 0xc20e), "Logitech WingMan Formula GP", 180;
    MS_SWFFW = (0x045e, 0x0034), "Microsoft SideWinder Force Feedback Wheel", 240;
    TM_F458 = (0x24c6, 0x5b00), "Thrustmaster Ferrari 458", 240;
    TM_FFRW = (0x06f8, 0x0004), "Thrustmaster Force Feedback Racing Wheel", 180;
    TM_T150 = (0x044f, 0xb677), "Thrustmaster T150", 1080;
    TM_T248 = (0x044f, 0xb696), "Thrustmaster T248", 900;
    TM_T300RS = (0x044f, 0xb66e), "Thrustmaster T300 RS", 1080;
    TM_T300RS_FF1 = (0x044f, 0xb66f), "Thrustmaster T300 Ferrari F1", 1080;
    TM_T300RS_GT = (0x044f, 0xb66d), "Thrustmaster T300 RS GT", 1080;
    TM_T500RS = (0x044f, 0xb65e), "Thrustmaster T500 RS", 1080;
    TM_T80 = (0x044f, 0xb668), "Thrustmaster T80", 240;
    TM_T80H = (0x044f, 0xb66a), "Thrustmaster T80 Ferrari 488 GTB", 240;
    TM_TMX = (0x044f, 0xb67f), "Thrustmaster TMX", 900;
    TM_TSXW = (0x044f, 0xb692), "Thrustmaster TS-XW", 1080;
    TM_TX458 = (0x044f, 0xb669), "Thrustmaster TX 458 Italia", 900;
    TS_PC = (0x044f, 0xb689), "Thrustmaster TS-PC", 1080;
    TM_TX = (0x044f, 0xb664), "Thrustmaster TX", 900;
    XX_FFBOARD = (0x1209, 0xffb0), "OpenFFBoard", 1080;
    FF_FLASHFIRE_900R = (0x2f24, 0x010d), "FlashFire 900R", 900;
}

/// Looks up a supported wheel by USB id.
pub fn find_wheel(id: UsbId) -> Option<&'static Wheel> {
    WHEELS.iter().find(|w| w.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_ids() {
        let id = UsbId::parse("045e:0034").unwrap();
        assert_eq!(id, UsbId::new(VENDOR_MICROSOFT, 0x0034));
        assert_eq!(id.to_string(), "045e:0034");
        assert!(UsbId::parse("nope").is_none());
    }

    #[test]
    fn finds_sidewinder() {
        let w = find_wheel(UsbId::new(0x045e, 0x0034)).unwrap();
        assert_eq!(w.max_range, 240);
    }

    #[test]
    fn ids_are_unique() {
        for (i, a) in WHEELS.iter().enumerate() {
            assert!(
                WHEELS[i + 1..].iter().all(|b| b.id != a.id),
                "duplicate {}",
                a.id
            );
        }
    }
}
