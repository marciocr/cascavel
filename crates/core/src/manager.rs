//! Wheel discovery through udev, ported from `device_manager.py`.

use std::path::PathBuf;

use serde::Serialize;

use crate::ids::{find_wheel, UsbId, Wheel};

/// A connected, supported wheel.
#[derive(Debug, Clone, Serialize)]
pub struct WheelInfo {
    /// Event device, e.g. `/dev/input/event26`. Unique per connected wheel.
    pub devnode: PathBuf,
    #[serde(serialize_with = "ser_id")]
    pub id: UsbId,
    /// Name reported by the device.
    pub name: String,
    /// Model name from the supported-wheel table.
    pub model: &'static str,
    pub max_range: u16,
    /// HID device directory, where the Logitech/Thrustmaster/Fanatec
    /// drivers put their settings files.
    pub sysfs: Option<PathBuf>,
    /// USB device directory; stays the same when a mode switch makes the
    /// wheel come back with another id.
    #[serde(skip)]
    pub usb_port: Option<PathBuf>,
    /// `sysfs` is a simulated driver directory (`OVERSTEER_SIMULATE=1`).
    pub simulated: bool,
}

fn ser_id<S: serde::Serializer>(id: &UsbId, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(id)
}

fn prop(dev: &udev::Device, key: &str) -> Option<String> {
    dev.property_value(key)
        .map(|v| v.to_string_lossy().into_owned())
}

/// Lists connected wheels that Oversteer supports.
pub fn list_wheels() -> std::io::Result<Vec<WheelInfo>> {
    let mut e = udev::Enumerator::new()?;
    e.match_subsystem("input")?;
    e.match_property("ID_INPUT_JOYSTICK", "1")?;

    let mut out = Vec::new();
    for dev in e.scan_devices()? {
        let Some(devnode) = dev.devnode() else {
            continue;
        };
        if !devnode.to_string_lossy().contains("/event") {
            continue;
        }
        let (Some(v), Some(p)) = (prop(&dev, "ID_VENDOR_ID"), prop(&dev, "ID_MODEL_ID")) else {
            continue;
        };
        let Some(id) = UsbId::parse(&format!("{v}:{p}")) else {
            continue;
        };
        let Some(wheel): Option<&Wheel> = find_wheel(id) else {
            continue;
        };

        let name = dev
            .parent()
            .and_then(|p| {
                p.property_value("NAME")
                    .map(|n| n.to_string_lossy().trim_matches('"').to_owned())
            })
            .unwrap_or_else(|| wheel.name.to_owned());

        let mut sysfs = std::fs::canonicalize(dev.syspath().join("device/device")).ok();
        let mut simulated = false;
        let has_driver_files = sysfs.as_ref().is_some_and(|d| d.join("range").exists());
        if crate::sysfs::simulating() && !has_driver_files {
            if let Ok(d) = crate::sysfs::simulated_dir(id, wheel.max_range) {
                sysfs = Some(d);
                simulated = true;
            }
        }
        out.push(WheelInfo {
            devnode: devnode.to_path_buf(),
            id,
            name,
            model: wheel.name,
            max_range: wheel.max_range,
            sysfs,
            simulated,
            usb_port: dev
                .parent_with_subsystem_devtype("usb", "usb_device")
                .ok()
                .flatten()
                .map(|u| u.syspath().to_path_buf()),
        });
    }
    out.sort_by(|a, b| a.devnode.cmp(&b.devnode));
    Ok(out)
}
