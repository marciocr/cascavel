//! Settings the Logitech, Thrustmaster and Fanatec kernel drivers expose
//! as files in the wheel's HID device directory (`new-lg4ff`, `hid-tmff2`,
//! `hid-fanatecff`), ported from `device.py`.
//!
//! Every getter returns `None` when the file isn't there or can't be read
//! and written; that's how a wheel says it doesn't have the setting.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// One entry of `alternate_modes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mode {
    pub id: String,
    pub name: String,
    pub selected: bool,
}

/// Settings found in the wheel's sysfs directory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct SysfsCaps {
    pub mode: bool,
    pub range: bool,
    pub combine_pedals: bool,
    pub gain: bool,
    pub autocenter: bool,
    pub spring_level: bool,
    pub damper_level: bool,
    pub friction_level: bool,
    pub ffb_leds: bool,
    pub peak_ffb_level: bool,
}

pub const FILES: [&str; 10] = [
    "alternate_modes",
    "range",
    "combine_pedals",
    "gain",
    "autocenter",
    "spring_level",
    "damper_level",
    "friction_level",
    "ffb_leds",
    "peak_ffb_level",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sysfs {
    dir: PathBuf,
}

fn rw_ok(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(c.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
}

/// 0..=65535 (kernel) to 0..=100 %, rounded like the Python code.
fn to_percent(raw: i64) -> u8 {
    ((raw.clamp(0, 65535) as f64 * 100.0 / 65535.0).round()) as u8
}

fn from_percent(p: u8) -> u32 {
    (p.min(100) as f64 / 100.0 * 65535.0) as u32
}

impl Sysfs {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        let p = self.dir.join(name);
        rw_ok(&p).then_some(p)
    }

    pub fn has(&self, name: &str) -> bool {
        self.file(name).is_some()
    }

    fn read_int(&self, name: &str) -> Option<i64> {
        fs::read_to_string(self.file(name)?)
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn write(&self, name: &str, value: impl ToString) -> io::Result<()> {
        let path = self.file(name).ok_or_else(|| {
            io::Error::new(io::ErrorKind::Unsupported, format!("{name}: not available"))
        })?;
        fs::write(path, value.to_string())
    }

    pub fn caps(&self) -> SysfsCaps {
        SysfsCaps {
            mode: self.has("alternate_modes"),
            range: self.has("range"),
            combine_pedals: self.has("combine_pedals"),
            gain: self.has("gain"),
            autocenter: self.has("autocenter"),
            spring_level: self.has("spring_level"),
            damper_level: self.has("damper_level"),
            friction_level: self.has("friction_level"),
            ffb_leds: self.has("ffb_leds"),
            peak_ffb_level: self.has("peak_ffb_level"),
        }
    }

    /// Files that exist but this user can't read and write: the udev
    /// rules aren't installed.
    pub fn permission_problems(&self) -> Vec<&'static str> {
        FILES
            .iter()
            .copied()
            .filter(|f| {
                let p = self.dir.join(f);
                p.exists() && !rw_ok(&p)
            })
            .collect()
    }

    /// Compatibility modes, without the `native` entry.
    pub fn modes(&self) -> Option<Vec<Mode>> {
        let text = fs::read_to_string(self.file("alternate_modes")?).ok()?;
        Some(parse_modes(&text))
    }

    pub fn mode(&self) -> Option<String> {
        let modes = self.modes()?;
        modes
            .iter()
            .find(|m| m.selected)
            .or(modes.last())
            .map(|m| m.id.clone())
    }

    /// Switches mode. The wheel disconnects and comes back with another
    /// USB id, so the caller has to find it again.
    pub fn set_mode(&self, id: &str) -> io::Result<()> {
        self.write("alternate_modes", id)
    }

    pub fn range(&self) -> Option<u16> {
        self.read_int("range").map(|v| v as u16)
    }

    pub fn set_range(&self, degrees: u16) -> io::Result<()> {
        self.write("range", degrees)
    }

    pub fn combine_pedals(&self) -> Option<u8> {
        self.read_int("combine_pedals").map(|v| v as u8)
    }

    pub fn set_combine_pedals(&self, v: u8) -> io::Result<()> {
        self.write("combine_pedals", v)
    }

    pub fn gain(&self) -> Option<u8> {
        self.read_int("gain").map(to_percent)
    }

    pub fn set_gain(&self, percent: u8) -> io::Result<()> {
        self.write("gain", from_percent(percent))
    }

    pub fn autocenter(&self) -> Option<u8> {
        self.read_int("autocenter").map(to_percent)
    }

    pub fn set_autocenter(&self, percent: u8) -> io::Result<()> {
        self.write("autocenter", from_percent(percent))
    }

    /// `spring_level`, `damper_level` or `friction_level`, 0..=100.
    pub fn level(&self, name: &str) -> Option<u8> {
        self.read_int(name).map(|v| v.clamp(0, 100) as u8)
    }

    pub fn set_level(&self, name: &str, v: u8) -> io::Result<()> {
        self.write(name, v.min(100))
    }

    pub fn ffb_leds(&self) -> Option<bool> {
        self.read_int("ffb_leds").map(|v| v != 0)
    }

    pub fn set_ffb_leds(&self, on: bool) -> io::Result<()> {
        self.write("ffb_leds", u8::from(on))
    }

    /// Highest force since the last call, 0..=65535 (32768 = 100 %, more
    /// means clipping), reset after reading as the Python app did.
    pub fn take_peak_ffb_level(&self) -> Option<i64> {
        let level = self.read_int("peak_ffb_level")?;
        if level > 0 {
            let _ = self.write("peak_ffb_level", 0);
        }
        Some(level)
    }
}

/// Turns on simulation: `OVERSTEER_SIMULATE=1`.
pub const SIMULATE_ENV: &str = "OVERSTEER_SIMULATE";

pub fn simulating() -> bool {
    std::env::var_os(SIMULATE_ENV).is_some_and(|v| !v.is_empty() && v != "0")
}

/// Modes a simulated wheel offers, like `new-lg4ff` on a G29.
const SIM_MODES: [(&str, &str); 6] = [
    ("DF-EX", "Driving Force / Formula EX"),
    ("DFP", "Driving Force Pro"),
    ("G25", "G25 Racing Wheel"),
    ("DFGT", "Driving Force GT"),
    ("G27", "G27 Racing Wheel"),
    ("G29", "G29 Racing Wheel"),
];

fn sim_modes_text(selected: &str) -> String {
    let mut t = String::from("native: G29 Racing Wheel\n");
    for (id, name) in SIM_MODES {
        let star = if id == selected { " *" } else { "" };
        t.push_str(&format!("{id}: {name}{star}\n"));
    }
    t
}

/// A directory of fake driver files standing in for a Logitech wheel's,
/// so the driver settings, overlays and button actions can be tried on
/// any wheel. Gain and autocenter stay real (through evdev). Writes go to
/// the files only; the wheel itself doesn't change.
pub fn simulated_dir(id: crate::ids::UsbId, max_range: u16) -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base
        .join("oversteer-sim")
        .join(format!("{:04x}-{:04x}", id.vendor, id.product));
    fs::create_dir_all(&dir)?;
    let range = max_range.to_string();
    let modes = sim_modes_text("G29");
    for (name, content) in [
        ("alternate_modes", modes.as_str()),
        ("range", range.as_str()),
        ("combine_pedals", "0"),
        ("spring_level", "100"),
        ("damper_level", "100"),
        ("friction_level", "100"),
        ("ffb_leds", "0"),
        ("peak_ffb_level", "0"),
    ] {
        let p = dir.join(name);
        if !p.exists() {
            fs::write(p, content)?;
        }
    }
    Ok(dir)
}

/// Mode switch on a simulated wheel: no reconnect, just the marker moves.
pub fn simulate_mode_switch(dir: &Path, id: &str) -> io::Result<()> {
    if !SIM_MODES.iter().any(|(m, _)| *m == id) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unknown mode {id}"),
        ));
    }
    fs::write(dir.join("alternate_modes"), sim_modes_text(id))
}

fn parse_modes(text: &str) -> Vec<Mode> {
    text.lines()
        .filter_map(|line| {
            let (id, name) = line.split_once(": ")?;
            if id == "native" {
                return None;
            }
            let (name, selected) = match name.strip_suffix('*') {
                Some(n) => (n.trim_end().to_owned(), true),
                None => (name.to_owned(), false),
            };
            Some(Mode {
                id: id.to_owned(),
                name,
                selected,
            })
        })
        .collect()
}

/// The five LEDs of the Python app's FFB meter, as a bitmask (bit 0 =
/// left). They fill up to 100 % and then empty from the left as the force
/// clips.
pub fn ffb_meter_leds(level: i64) -> u8 {
    match level {
        l if l < 2458 => 0,
        l if l < 8192 => 1,
        l if l < 16384 => 3,
        l if l < 24576 => 7,
        l if l < 29491 => 15,
        l if l <= 32768 => 31,
        l if l < 36045 => 30,
        l if l < 40960 => 28,
        l if l < 49152 => 24,
        _ => 16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(files: &[(&str, &str)]) -> (Sysfs, PathBuf) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "oversteer-sysfs-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        for (name, content) in files {
            fs::write(dir.join(name), content).unwrap();
        }
        (Sysfs::new(&dir), dir)
    }

    #[test]
    fn reads_modes_like_lg4ff() {
        let text = "native: Driving Force Pro\nDF-EX: Driving Force / Formula EX\nDFP: Driving Force Pro *\nG25: G25 Racing Wheel\n";
        let modes = parse_modes(text);
        assert_eq!(modes.len(), 3);
        assert_eq!(
            modes[1],
            Mode {
                id: "DFP".into(),
                name: "Driving Force Pro".into(),
                selected: true
            }
        );
        let (s, dir) = fake(&[("alternate_modes", text)]);
        assert_eq!(s.mode().as_deref(), Some("DFP"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn scales_and_writes() {
        let (s, dir) = fake(&[
            ("range", "900\n"),
            ("gain", "65535\n"),
            ("autocenter", "0\n"),
            ("spring_level", "30\n"),
        ]);
        assert_eq!(s.range(), Some(900));
        assert_eq!(s.gain(), Some(100));
        assert_eq!(s.level("spring_level"), Some(30));
        assert_eq!(s.combine_pedals(), None);
        s.set_range(540).unwrap();
        s.set_autocenter(50).unwrap();
        assert_eq!(fs::read_to_string(dir.join("range")).unwrap(), "540");
        assert_eq!(fs::read_to_string(dir.join("autocenter")).unwrap(), "32767");
        assert!(s.set_combine_pedals(1).is_err());
        let caps = s.caps();
        assert!(caps.range && caps.gain && !caps.mode && !caps.peak_ffb_level);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn peak_level_resets() {
        let (s, dir) = fake(&[("peak_ffb_level", "30000")]);
        assert_eq!(s.take_peak_ffb_level(), Some(30000));
        assert_eq!(s.take_peak_ffb_level(), Some(0));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn simulated_modes_switch() {
        let (s, dir) = fake(&[("alternate_modes", &sim_modes_text("G29"))]);
        assert_eq!(s.modes().unwrap().len(), 6);
        assert_eq!(s.mode().as_deref(), Some("G29"));
        simulate_mode_switch(&dir, "DFP").unwrap();
        assert_eq!(s.mode().as_deref(), Some("DFP"));
        assert!(simulate_mode_switch(&dir, "XX").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn meter_matches_python_thresholds() {
        assert_eq!(ffb_meter_leds(0), 0);
        assert_eq!(ffb_meter_leds(5000), 1);
        assert_eq!(ffb_meter_leds(32768), 31);
        assert_eq!(ffb_meter_leds(38000), 28);
        assert_eq!(ffb_meter_leds(60000), 16);
    }
}
