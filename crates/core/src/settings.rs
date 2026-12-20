//! Applying a profile to a wheel, in the order `model.py::flush_device`
//! uses.

use serde::Serialize;

use crate::device::Control;
use crate::profile::Profile;

/// What happened to each setting a profile carried.
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct ApplyReport {
    pub applied: Vec<&'static str>,
    /// Settings this wheel (or this version) cannot change.
    pub unsupported: Vec<&'static str>,
    /// `(setting, error)` for writes that failed.
    pub failed: Vec<(&'static str, String)>,
}

impl ApplyReport {
    fn result(&mut self, key: &'static str, r: std::io::Result<()>) {
        match r {
            Ok(()) => self.applied.push(key),
            Err(e) => self.failed.push((key, e.to_string())),
        }
    }
}

/// Applies every setting `profile` has. Settings that need the sysfs
/// backend (Logitech/Thrustmaster/Fanatec) are reported as unsupported
/// until it lands.
pub fn apply(profile: &Profile, ctl: &mut Control) -> ApplyReport {
    let mut r = ApplyReport::default();
    let caps = ctl.caps();

    let sysfs_only: [(&'static str, bool); 7] = [
        ("mode", profile.mode.is_some()),
        ("range", profile.range.is_some()),
        ("combine_pedals", profile.combine_pedals.is_some()),
        ("spring_level", profile.spring_level.is_some()),
        ("damper_level", profile.damper_level.is_some()),
        ("friction_level", profile.friction_level.is_some()),
        ("ffb_leds", profile.ffb_leds.is_some()),
    ];
    for (key, set) in sysfs_only {
        if set {
            r.unsupported.push(key);
        }
    }

    if profile.center_wheel == Some(true) {
        if caps.autocenter {
            let res = ctl.center_wheel();
            r.result("center_wheel", res);
        } else {
            r.unsupported.push("center_wheel");
        }
    }
    if let Some(v) = profile.autocenter {
        if caps.autocenter {
            let res = ctl.set_autocenter(v);
            r.result("autocenter", res);
        } else {
            r.unsupported.push("autocenter");
        }
    }
    if let Some(v) = profile.ff_gain {
        if caps.gain {
            let res = ctl.set_gain(v);
            r.result("ff_gain", res);
        } else {
            r.unsupported.push("ff_gain");
        }
    }
    r
}
