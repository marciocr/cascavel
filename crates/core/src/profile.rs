//! Profiles, compatible with the Python app's
//! `~/.config/oversteer/profiles/<name>.ini` (Python `configparser`,
//! everything under `[DEFAULT]`, booleans as 0/1).
//!
//! Also holds the app's own small preferences file (`app.ini`), kept
//! apart from the Python app's `config.ini` so both can coexist.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Every setting a profile can hold. `None` = not set, left as is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub mode: Option<String>,
    pub range: Option<u16>,
    pub ff_gain: Option<u8>,
    pub autocenter: Option<u8>,
    pub combine_pedals: Option<u8>,
    pub spring_level: Option<u8>,
    pub damper_level: Option<u8>,
    pub friction_level: Option<u8>,
    pub ffb_leds: Option<u8>,
    pub ffb_overlay: Option<bool>,
    pub range_overlay: Option<String>,
    pub use_buttons: Option<bool>,
    pub center_wheel: Option<bool>,
    pub start_app_manually: Option<bool>,
}

/// Parses a Python-`configparser` style INI into `section -> key -> value`.
/// Keys are lowercased, as `configparser` does.
pub fn parse_ini(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut out: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut section = "DEFAULT".to_owned();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_owned();
            continue;
        }
        let Some((k, v)) = line.split_once('=').or_else(|| line.split_once(':')) else {
            continue;
        };
        out.entry(section.clone())
            .or_default()
            .insert(k.trim().to_lowercase(), v.trim().to_owned());
    }
    out
}

/// Writes sections the way `configparser` does (`key = value`, blank line
/// after each section), `DEFAULT` first.
pub fn write_ini(sections: &BTreeMap<String, BTreeMap<String, String>>) -> String {
    let mut names: Vec<&String> = sections.keys().collect();
    names.sort_by_key(|n| (n.as_str() != "DEFAULT", n.as_str()));
    let mut s = String::new();
    for name in names {
        s.push_str(&format!("[{name}]\n"));
        for (k, v) in &sections[name] {
            s.push_str(&format!("{k} = {v}\n"));
        }
        s.push('\n');
    }
    s
}

fn num<T: std::str::FromStr>(m: &BTreeMap<String, String>, k: &str) -> Option<T> {
    m.get(k).and_then(|v| v.parse().ok())
}

fn boolean(m: &BTreeMap<String, String>, k: &str) -> Option<bool> {
    num::<i64>(m, k).map(|v| v != 0)
}

fn text(m: &BTreeMap<String, String>, k: &str) -> Option<String> {
    m.get(k).filter(|v| !v.is_empty()).cloned()
}

impl Profile {
    pub fn from_ini(ini: &str) -> Self {
        let sections = parse_ini(ini);
        let empty = BTreeMap::new();
        let m = sections.get("DEFAULT").unwrap_or(&empty);
        Self {
            mode: text(m, "mode"),
            range: num(m, "range"),
            ff_gain: num(m, "ff_gain"),
            autocenter: num(m, "autocenter"),
            combine_pedals: num(m, "combine_pedals"),
            spring_level: num(m, "spring_level"),
            damper_level: num(m, "damper_level"),
            friction_level: num(m, "friction_level"),
            ffb_leds: num(m, "ffb_leds"),
            ffb_overlay: boolean(m, "ffb_overlay"),
            range_overlay: text(m, "range_overlay"),
            use_buttons: boolean(m, "use_buttons"),
            center_wheel: boolean(m, "center_wheel"),
            start_app_manually: boolean(m, "start_app_manually"),
        }
    }

    pub fn to_ini(&self) -> String {
        let mut m = BTreeMap::new();
        let mut put = |k: &str, v: Option<String>| {
            if let Some(v) = v {
                m.insert(k.to_owned(), v);
            }
        };
        let b = |v: Option<bool>| v.map(|v| (v as u8).to_string());
        let n = |v: Option<u8>| v.map(|v| v.to_string());
        put("mode", self.mode.clone());
        put("range", self.range.map(|v| v.to_string()));
        put("ff_gain", n(self.ff_gain));
        put("autocenter", n(self.autocenter));
        put("combine_pedals", n(self.combine_pedals));
        put("spring_level", n(self.spring_level));
        put("damper_level", n(self.damper_level));
        put("friction_level", n(self.friction_level));
        put("ffb_leds", n(self.ffb_leds));
        put("ffb_overlay", b(self.ffb_overlay));
        put("range_overlay", self.range_overlay.clone());
        put("use_buttons", b(self.use_buttons));
        put("center_wheel", b(self.center_wheel));
        put("start_app_manually", b(self.start_app_manually));
        write_ini(&BTreeMap::from([("DEFAULT".to_owned(), m)]))
    }

    /// Overlays every setting `other` has onto `self`.
    pub fn merge(&mut self, other: &Profile) {
        macro_rules! take {
            ($($f:ident),*) => { $( if other.$f.is_some() { self.$f = other.$f.clone(); } )* };
        }
        take!(
            mode,
            range,
            ff_gain,
            autocenter,
            combine_pedals,
            spring_level,
            damper_level,
            friction_level,
            ffb_leds,
            ffb_overlay,
            range_overlay,
            use_buttons,
            center_wheel,
            start_app_manually
        );
    }
}

fn config_base() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `$XDG_CONFIG_HOME/cascavel`, or `~/.config/cascavel`.
///
/// The first time, profiles of the Python Oversteer app are copied in
/// (its own folder is left alone).
pub fn config_dir() -> PathBuf {
    let dir = config_base().join("cascavel");
    migrate_from(&legacy_config_dir(), &dir);
    dir
}

/// The Python Oversteer app's folder, `~/.config/oversteer`.
pub fn legacy_config_dir() -> PathBuf {
    config_base().join("oversteer")
}

/// Copies `<old>/profiles/*.ini` and `<old>/app.ini` (written by this app
/// before it was renamed) into `new` when `new` doesn't exist yet. Best
/// effort: a failure just means starting fresh.
fn migrate_from(old: &Path, new: &Path) {
    let old_profiles = old.join("profiles");
    let old_prefs = old.join("app.ini");
    if new.exists() || !(old_profiles.is_dir() || old_prefs.is_file()) {
        return;
    }
    let target = new.join("profiles");
    if ensure_dir(&target).is_err() {
        return;
    }
    if old_prefs.is_file() {
        let _ = fs::copy(&old_prefs, new.join("app.ini"));
    }
    if let Ok(entries) = fs::read_dir(&old_profiles) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "ini") {
                if let Some(name) = p.file_name() {
                    let _ = fs::copy(&p, target.join(name));
                }
            }
        }
    }
}

/// Profile storage, `<config>/profiles` by default.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg.into())
}

/// Profile names become file names: no separators, no hidden files.
pub fn check_name(name: &str) -> io::Result<()> {
    let ok = !name.trim().is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && name.len() <= 120;
    if ok {
        Ok(())
    } else {
        Err(invalid(format!("invalid profile name: {name:?}")))
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new(config_dir().join("profiles"))
    }
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, name: &str) -> io::Result<PathBuf> {
        check_name(name)?;
        Ok(self.dir.join(format!("{name}.ini")))
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).is_ok_and(|p| p.is_file())
    }

    /// Profile names, sorted case-insensitively.
    pub fn list(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        let entries = match fs::read_dir(&self.dir) {
            Ok(e) => e,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(names),
            Err(e) => return Err(e),
        };
        for entry in entries {
            let p = entry?.path();
            if p.extension().is_some_and(|e| e == "ini") {
                if let Some(stem) = p.file_stem() {
                    names.push(stem.to_string_lossy().into_owned());
                }
            }
        }
        names.sort_by_key(|n| n.to_lowercase());
        Ok(names)
    }

    pub fn load(&self, name: &str) -> io::Result<Profile> {
        Ok(Profile::from_ini(&fs::read_to_string(self.path(name)?)?))
    }

    pub fn save(&self, name: &str, profile: &Profile) -> io::Result<()> {
        let path = self.path(name)?;
        ensure_dir(&self.dir)?;
        fs::write(path, profile.to_ini())
    }

    pub fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let (a, b) = (self.path(from)?, self.path(to)?);
        if b.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("profile {to:?} already exists"),
            ));
        }
        fs::rename(a, b)
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        fs::remove_file(self.path(name)?)
    }

    /// Copies an `.ini` file in; the profile takes the file's name.
    pub fn import(&self, file: &Path) -> io::Result<String> {
        if file.extension().is_none_or(|e| e != "ini") {
            return Err(invalid("profiles must be .ini files"));
        }
        let name = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .ok_or_else(|| invalid("no file name"))?;
        let dest = self.path(&name)?;
        if dest.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("profile {name:?} already exists"),
            ));
        }
        // Parse first, so a broken file is refused instead of copied.
        Profile::from_ini(&fs::read_to_string(file)?);
        ensure_dir(&self.dir)?;
        fs::copy(file, dest)?;
        Ok(name)
    }

    pub fn export(&self, name: &str, file: &Path) -> io::Result<()> {
        fs::copy(self.path(name)?, file).map(|_| ())
    }
}

fn ensure_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    if dir.is_dir() {
        return Ok(());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

/// The Rust app's own preferences (`<config>/app.ini`): which profile
/// each wheel model used last, so it can be applied on connect, and the
/// wheel buttons that change the range.
#[derive(Debug, Clone, Default)]
pub struct AppPrefs {
    path: PathBuf,
    /// usb id (`vvvv:pppp`) -> profile name
    pub last_profile: BTreeMap<String, String>,
    pub buttons: crate::buttons::ButtonConfig,
}

impl AppPrefs {
    pub fn load_default() -> Self {
        Self::load(config_dir().join("app.ini"))
    }

    pub fn load(path: PathBuf) -> Self {
        let sections = fs::read_to_string(&path)
            .map(|t| parse_ini(&t))
            .unwrap_or_default();
        let last_profile = sections.get("last_profile").cloned().unwrap_or_default();
        // Buttons from app.ini, else from the Python app's config.ini.
        let python = fs::read_to_string(legacy_config_dir().join("config.ini"))
            .ok()
            .map(|t| parse_ini(&t))
            .and_then(|s| s.get("DEFAULT").cloned());
        let buttons = sections
            .get("buttons")
            .map(|b| (b.get("toggle").cloned(), b.get("config").cloned()))
            .or_else(|| {
                python.map(|d| {
                    (
                        d.get("button_toggle").cloned(),
                        d.get("button_config").cloned(),
                    )
                })
            })
            .map(|(t, c)| {
                crate::buttons::ButtonConfig::from_python(
                    &t.unwrap_or_default(),
                    &c.unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        Self {
            path,
            last_profile,
            buttons,
        }
    }

    pub fn save(&self) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            ensure_dir(dir)?;
        }
        let mut sections = BTreeMap::new();
        if !self.last_profile.is_empty() {
            sections.insert("last_profile".to_owned(), self.last_profile.clone());
        }
        if self.buttons.is_set() {
            let (toggle, config) = self.buttons.to_python();
            sections.insert(
                "buttons".to_owned(),
                BTreeMap::from([("toggle".to_owned(), toggle), ("config".to_owned(), config)]),
            );
        }
        fs::write(&self.path, write_ini(&sections))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A profile as the Python app writes it.
    const PYTHON_INI: &str = "[DEFAULT]\nmode = G29\nrange = 540\nff_gain = 80\nautocenter = 0\n\
        combine_pedals = 0\nffb_overlay = 0\nrange_overlay = never\nuse_buttons = 1\n\
        center_wheel = 1\nstart_app_manually = 0\n\n";

    #[test]
    fn copies_oversteer_profiles_once() {
        let base = std::env::temp_dir().join(format!("cascavel-migrate-{}", std::process::id()));
        let (old, new) = (base.join("oversteer"), base.join("cascavel"));
        fs::create_dir_all(old.join("profiles")).unwrap();
        fs::write(old.join("profiles/WRC 8.ini"), PYTHON_INI).unwrap();
        fs::write(old.join("profiles/notes.txt"), "x").unwrap();
        fs::write(old.join("app.ini"), "[last_profile]\n045e:0034 = WRC 8\n").unwrap();
        migrate_from(&old, &new);
        assert!(new.join("app.ini").exists());
        assert!(new.join("profiles/WRC 8.ini").exists());
        assert!(!new.join("profiles/notes.txt").exists());
        assert!(old.join("profiles/WRC 8.ini").exists());
        // Not again once the new folder exists.
        fs::write(old.join("profiles/Novo.ini"), PYTHON_INI).unwrap();
        migrate_from(&old, &new);
        assert!(!new.join("profiles/Novo.ini").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn reads_python_profiles() {
        let p = Profile::from_ini(PYTHON_INI);
        assert_eq!(p.mode.as_deref(), Some("G29"));
        assert_eq!(p.range, Some(540));
        assert_eq!(p.ff_gain, Some(80));
        assert_eq!(p.use_buttons, Some(true));
        assert_eq!(p.ffb_overlay, Some(false));
        assert_eq!(p.spring_level, None);
    }

    #[test]
    fn round_trips() {
        let p = Profile::from_ini(PYTHON_INI);
        assert_eq!(Profile::from_ini(&p.to_ini()), p);
    }

    #[test]
    fn merge_keeps_unset_keys() {
        let mut p = Profile::from_ini(PYTHON_INI);
        p.merge(&Profile {
            ff_gain: Some(30),
            ..Default::default()
        });
        assert_eq!(p.ff_gain, Some(30));
        assert_eq!(p.range, Some(540));
    }

    #[test]
    fn store_crud() {
        let dir = std::env::temp_dir().join(format!("cascavel-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let s = Store::new(&dir);
        assert!(s.list().unwrap().is_empty());

        let p = Profile {
            ff_gain: Some(70),
            ..Default::default()
        };
        s.save("Rally", &p).unwrap();
        s.save("asphalt", &p).unwrap();
        assert_eq!(s.list().unwrap(), ["asphalt", "Rally"]);
        assert_eq!(s.load("Rally").unwrap(), p);

        s.rename("Rally", "Dirt").unwrap();
        assert!(s.rename("Dirt", "asphalt").is_err());
        s.delete("asphalt").unwrap();
        assert_eq!(s.list().unwrap(), ["Dirt"]);

        let out = dir.join("shared.ini");
        s.export("Dirt", &out).unwrap();
        assert!(
            s.import(&out).is_err(),
            "shared.ini is inside the store already"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_bad_names() {
        for bad in ["", " ", "../x", "a/b", ".hidden"] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        assert!(check_name("Assetto Corsa 240°").is_ok());
    }

    #[test]
    fn app_prefs_round_trip() {
        let path = std::env::temp_dir().join(format!("cascavel-prefs-{}.ini", std::process::id()));
        let mut p = AppPrefs::load(path.clone());
        p.last_profile.insert("045e:0034".into(), "Rally".into());
        p.save().unwrap();
        assert_eq!(
            AppPrefs::load(path.clone()).last_profile["045e:0034"],
            "Rally"
        );
        fs::remove_file(path).unwrap();
    }
}
