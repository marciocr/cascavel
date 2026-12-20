//! Applying a profile to a wheel, in the order `model.py::flush_device`
//! uses.

use serde::Serialize;

use crate::device::Control;
use crate::profile::Profile;

/// What happened to each setting a profile carried.
#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct ApplyReport {
    pub applied: Vec<&'static str>,
    /// Settings this wheel cannot change.
    pub unsupported: Vec<&'static str>,
    /// `(setting, error)` for writes that failed.
    pub failed: Vec<(&'static str, String)>,
    /// The mode changed, so the wheel came back as another device
    /// (`Control::wheel` has it).
    pub reconnected: bool,
}

impl ApplyReport {
    fn result(&mut self, key: &'static str, r: std::io::Result<()>) {
        match r {
            Ok(()) => self.applied.push(key),
            Err(e) => self.failed.push((key, e.to_string())),
        }
    }

    fn set<T>(
        &mut self,
        key: &'static str,
        value: Option<T>,
        supported: bool,
        write: impl FnOnce(T) -> std::io::Result<()>,
    ) {
        if let Some(v) = value {
            if supported {
                let res = write(v);
                self.result(key, res);
            } else {
                self.unsupported.push(key);
            }
        }
    }
}

/// Applies every setting `profile` has. Overlay and button settings are
/// the app's business and aren't touched here.
pub fn apply(profile: &Profile, ctl: &mut Control) -> ApplyReport {
    let mut r = ApplyReport::default();

    if let Some(mode) = &profile.mode {
        let available = ctl
            .sysfs()
            .and_then(|s| s.modes())
            .is_some_and(|m| m.iter().any(|m| &m.id == mode));
        if !available {
            r.unsupported.push("mode");
        } else if ctl.sysfs().and_then(|s| s.mode()).as_ref() == Some(mode) {
            r.applied.push("mode");
        } else {
            let before = ctl.wheel().map(|w| w.devnode.clone());
            let res = ctl.set_mode(mode).map(|w| {
                r.reconnected = Some(&w.devnode) != before.as_ref();
            });
            r.result("mode", res);
        }
    }

    let caps = ctl.caps();
    let sysfs = ctl.sysfs().cloned();
    let sf = sysfs.as_ref();

    r.set("range", profile.range, caps.sysfs.range, |v| {
        sf.unwrap().set_range(v)
    });
    r.set(
        "combine_pedals",
        profile.combine_pedals,
        caps.sysfs.combine_pedals,
        |v| sf.unwrap().set_combine_pedals(v),
    );
    if profile.center_wheel == Some(true) {
        if caps.autocenter {
            let res = ctl.center_wheel();
            r.result("center_wheel", res);
        } else {
            r.unsupported.push("center_wheel");
        }
    }
    r.set("autocenter", profile.autocenter, caps.autocenter, |v| {
        ctl.set_autocenter(v)
    });
    r.set("ff_gain", profile.ff_gain, caps.gain, |v| ctl.set_gain(v));
    for (key, value, supported) in [
        (
            "spring_level",
            profile.spring_level,
            caps.sysfs.spring_level,
        ),
        (
            "damper_level",
            profile.damper_level,
            caps.sysfs.damper_level,
        ),
        (
            "friction_level",
            profile.friction_level,
            caps.sysfs.friction_level,
        ),
    ] {
        r.set(key, value, supported, |v| sf.unwrap().set_level(key, v));
    }
    r.set("ffb_leds", profile.ffb_leds, caps.sysfs.ffb_leds, |v| {
        sf.unwrap().set_ffb_leds(v != 0)
    });
    r
}
