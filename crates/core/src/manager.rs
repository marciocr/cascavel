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

        out.push(WheelInfo {
            devnode: devnode.to_path_buf(),
            id,
            name,
            model: wheel.name,
            max_range: wheel.max_range,
        });
    }
    out.sort_by(|a, b| a.devnode.cmp(&b.devnode));
    Ok(out)
}
