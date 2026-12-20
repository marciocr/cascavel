//! Tauri side of Oversteer: commands the UI calls and events it listens to.
//!
//! Events:
//! - `wheels`: `WheelInfo[]` whenever the connected wheels change
//! - `status`: `Status` whenever the selection, settings or profiles change
//! - `input`:  `InputState` live, at most ~60 per second

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use oversteer_core::bench::{
    self,
    run::{run_all, Progress, Signals},
    RawData, Report,
};
use oversteer_core::{
    apply, list_wheels, spawn_reader, AppPrefs, Control, FfCaps, Profile, Reader, Store, WheelInfo,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const INPUT_INTERVAL: Duration = Duration::from_millis(16);
const SCAN_INTERVAL: Duration = Duration::from_secs(1);

/// Settings a wheel gets when no profile says otherwise.
fn defaults() -> Profile {
    Profile {
        ff_gain: Some(100),
        autocenter: Some(0),
        center_wheel: Some(false),
        ..Default::default()
    }
}

struct Inner {
    wheels: Vec<WheelInfo>,
    selected: Option<WheelInfo>,
    reader: Option<Reader>,
    control: Option<Control>,
    store: Store,
    prefs: AppPrefs,
    /// Loaded profile name, if any.
    profile: Option<String>,
    /// What the loaded profile holds, to tell unsaved changes apart.
    saved: Profile,
    /// Current settings.
    settings: Profile,
    /// Settings the last applied profile had that this wheel can't change.
    unsupported: Vec<&'static str>,
    error: Option<String>,
    /// The FFB test in progress, if any.
    bench: Option<Signals>,
    /// Last test data and its analysis (from a run or an imported CSV).
    bench_raw: Option<RawData>,
    bench_report: Option<Report>,
}

struct AppState(Mutex<Inner>);

#[derive(Clone, Serialize)]
struct Status {
    selected: Option<WheelInfo>,
    caps: Option<FfCaps>,
    gain: u8,
    autocenter: u8,
    center_wheel: bool,
    profiles: Vec<String>,
    profile: Option<String>,
    dirty: bool,
    unsupported: Vec<&'static str>,
    error: Option<String>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Inner {
    fn status(&self) -> Status {
        Status {
            selected: self.selected.clone(),
            caps: self.control.as_ref().map(Control::caps),
            gain: self.settings.ff_gain.unwrap_or(100),
            autocenter: self.settings.autocenter.unwrap_or(0),
            center_wheel: self.settings.center_wheel.unwrap_or(false),
            profiles: self.store.list().unwrap_or_default(),
            profile: self.profile.clone(),
            dirty: self.profile.is_some() && self.settings != self.saved,
            unsupported: self.unsupported.clone(),
            error: self.error.clone(),
        }
    }

    fn deselect(&mut self) {
        self.reader = None;
        self.control = None;
        self.selected = None;
    }

    /// Writes the current settings to the wheel.
    fn flush(&mut self) {
        let Some(ctl) = self.control.as_mut() else {
            return;
        };
        let report = apply(&self.settings, ctl);
        self.unsupported = report.unsupported;
        if let Some((key, e)) = report.failed.first() {
            self.error = Some(format!("{key}: {e}"));
        }
    }

    /// Makes `name` the current profile and applies it.
    fn load_profile(&mut self, name: &str) -> Result<(), String> {
        let p = self.store.load(name).map_err(|e| format!("{name}: {e}"))?;
        let mut settings = defaults();
        settings.merge(&p);
        self.saved = settings.clone();
        self.settings = settings;
        self.profile = Some(name.to_owned());
        self.remember_profile();
        self.flush();
        Ok(())
    }

    /// Remembers the profile for the selected wheel model, so it comes back
    /// on the next connect.
    fn remember_profile(&mut self) {
        let Some(w) = &self.selected else { return };
        let key = w.id.to_string();
        match &self.profile {
            Some(p) => self.prefs.last_profile.insert(key, p.clone()),
            None => self.prefs.last_profile.remove(&key),
        };
        if let Err(e) = self.prefs.save() {
            self.error = Some(format!("app.ini: {e}"));
        }
    }

    /// Opens `wheel`, streams its input and applies its last profile (or
    /// the current settings), so what the UI shows is what the wheel has.
    fn select(&mut self, app: &AppHandle, wheel: WheelInfo) {
        self.deselect();
        self.error = None;

        let emitter = app.clone();
        match spawn_reader(&wheel, INPUT_INTERVAL, move |s| {
            let _ = emitter.emit("input", s);
        }) {
            Ok(r) => self.reader = Some(r),
            Err(e) => {
                self.error = Some(format!("{}: {e}", wheel.devnode.display()));
                return;
            }
        }
        match Control::open(&wheel.devnode) {
            Ok(c) => self.control = Some(c),
            Err(e) => self.error = Some(format!("{}: {e}", wheel.devnode.display())),
        }
        let last = self.prefs.last_profile.get(&wheel.id.to_string()).cloned();
        self.selected = Some(wheel);

        match last.filter(|p| self.store.exists(p)) {
            Some(p) => {
                if let Err(e) = self.load_profile(&p) {
                    self.error = Some(e);
                }
            }
            None => self.flush(),
        }
    }
}

fn emit_status(app: &AppHandle, inner: &Inner) -> Status {
    let s = inner.status();
    let _ = app.emit("status", &s);
    s
}

/// Polls udev for wheels coming and going, and keeps a wheel selected
/// while one is connected.
fn watch_wheels(app: AppHandle) {
    loop {
        let found = list_wheels().unwrap_or_default();
        {
            let state = app.state::<AppState>();
            let mut inner = state.0.lock().unwrap();
            let same = found.len() == inner.wheels.len()
                && found
                    .iter()
                    .zip(&inner.wheels)
                    .all(|(a, b)| a.devnode == b.devnode);
            if !same {
                inner.wheels = found.clone();
                let _ = app.emit("wheels", &found);

                let still_there = inner
                    .selected
                    .as_ref()
                    .is_some_and(|s| found.iter().any(|w| w.devnode == s.devnode));
                if !still_there {
                    inner.deselect();
                    if let Some(first) = found.first().cloned() {
                        // Give udev rules a moment to set permissions on hotplug.
                        std::thread::sleep(Duration::from_millis(500));
                        inner.select(&app, first);
                    }
                    emit_status(&app, &inner);
                }
            }
        }
        std::thread::sleep(SCAN_INTERVAL);
    }
}

type Cmd<'a> = State<'a, AppState>;

/// Runs `f` on the state, then emits and returns the new status.
fn with<T>(
    app: &AppHandle,
    state: Cmd,
    f: impl FnOnce(&mut Inner) -> Result<T, String>,
) -> Result<Status, String> {
    let mut inner = state.0.lock().unwrap();
    inner.error = None;
    let r = f(&mut inner);
    let s = emit_status(app, &inner);
    r.map(|_| s)
}

#[tauri::command]
fn get_wheels(state: Cmd) -> Vec<WheelInfo> {
    state.0.lock().unwrap().wheels.clone()
}

#[tauri::command]
fn get_status(state: Cmd) -> Status {
    state.0.lock().unwrap().status()
}

#[tauri::command]
fn select_wheel(app: AppHandle, state: Cmd, devnode: PathBuf) -> Result<Status, String> {
    with(&app, state, |inner| {
        let wheel = inner
            .wheels
            .iter()
            .find(|w| w.devnode == devnode)
            .cloned()
            .ok_or_else(|| format!("{} is not connected", devnode.display()))?;
        inner.select(&app, wheel);
        Ok(())
    })
}

fn control(inner: &mut Inner) -> Result<&mut Control, String> {
    inner
        .control
        .as_mut()
        .ok_or_else(|| "no wheel selected".to_owned())
}

#[tauri::command]
fn set_ff_gain(app: AppHandle, state: Cmd, value: u8) -> Result<Status, String> {
    with(&app, state, |inner| {
        let v = value.min(100);
        inner.settings.ff_gain = Some(v);
        control(inner)?.set_gain(v).map_err(err)
    })
}

#[tauri::command]
fn set_autocenter(app: AppHandle, state: Cmd, value: u8) -> Result<Status, String> {
    with(&app, state, |inner| {
        let v = value.min(100);
        inner.settings.autocenter = Some(v);
        control(inner)?.set_autocenter(v).map_err(err)
    })
}

/// "Center wheel" is saved in profiles; turning it on also centers now,
/// like the Python app.
#[tauri::command]
fn set_center_wheel(app: AppHandle, state: Cmd, value: bool) -> Result<Status, String> {
    with(&app, state, |inner| {
        let was = inner.settings.center_wheel.unwrap_or(false);
        inner.settings.center_wheel = Some(value);
        if value && !was {
            let autocenter = inner.settings.autocenter.unwrap_or(0);
            let ctl = control(inner)?;
            ctl.center_wheel().map_err(err)?;
            ctl.set_autocenter(autocenter).map_err(err)?;
        }
        Ok(())
    })
}

#[tauri::command]
fn load_profile(app: AppHandle, state: Cmd, name: String) -> Result<Status, String> {
    with(&app, state, |inner| inner.load_profile(&name))
}

/// Leaves the profile; the wheel keeps its current settings.
#[tauri::command]
fn clear_profile(app: AppHandle, state: Cmd) -> Result<Status, String> {
    with(&app, state, |inner| {
        inner.profile = None;
        inner.unsupported.clear();
        inner.remember_profile();
        Ok(())
    })
}

/// Saves the current settings as `name` (the current profile when
/// `None`). A new name must not exist unless `overwrite`.
#[tauri::command]
fn save_profile(
    app: AppHandle,
    state: Cmd,
    name: Option<String>,
    overwrite: bool,
) -> Result<Status, String> {
    with(&app, state, |inner| {
        let name = name
            .or_else(|| inner.profile.clone())
            .ok_or("no profile name")?;
        let is_current = inner.profile.as_deref() == Some(name.as_str());
        if !is_current && !overwrite && inner.store.exists(&name) {
            return Err(format!("o perfil \"{name}\" já existe"));
        }
        inner.store.save(&name, &inner.settings).map_err(err)?;
        inner.saved = inner.settings.clone();
        inner.profile = Some(name);
        inner.remember_profile();
        Ok(())
    })
}

#[tauri::command]
fn rename_profile(app: AppHandle, state: Cmd, from: String, to: String) -> Result<Status, String> {
    with(&app, state, |inner| {
        inner.store.rename(&from, &to).map_err(err)?;
        for p in inner.prefs.last_profile.values_mut() {
            if *p == from {
                *p = to.clone();
            }
        }
        if inner.profile.as_deref() == Some(from.as_str()) {
            inner.profile = Some(to);
        }
        inner.prefs.save().map_err(err)
    })
}

#[tauri::command]
fn delete_profile(app: AppHandle, state: Cmd, name: String) -> Result<Status, String> {
    with(&app, state, |inner| {
        inner.store.delete(&name).map_err(err)?;
        inner.prefs.last_profile.retain(|_, p| *p != name);
        if inner.profile.as_deref() == Some(name.as_str()) {
            inner.profile = None;
            inner.unsupported.clear();
        }
        inner.prefs.save().map_err(err)
    })
}

#[tauri::command]
fn import_profile(app: AppHandle, state: Cmd, path: PathBuf) -> Result<Status, String> {
    with(&app, state, |inner| {
        let name = inner.store.import(&path).map_err(err)?;
        inner.load_profile(&name)
    })
}

#[tauri::command]
fn export_profile(state: Cmd, name: String, path: PathBuf) -> Result<(), String> {
    let inner = state.0.lock().unwrap();
    inner.store.export(&name, &path).map_err(err)
}

/// Progress of the FFB tests, sent as the `bench` event.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BenchEvent {
    Progress(Progress),
    Done { report: Box<Report> },
    Failed { message: String },
    Cancelled,
}

/// Starts the three tests on the selected wheel in the background.
/// Progress and the result arrive as `bench` events.
#[tauri::command]
fn bench_start(app: AppHandle, state: Cmd) -> Result<(), String> {
    let mut inner = state.0.lock().unwrap();
    if inner.bench.is_some() {
        return Err("os testes já estão rodando".into());
    }
    let wheel = inner.selected.clone().ok_or("nenhum volante selecionado")?;
    let signals = Signals::default();
    inner.bench = Some(signals.clone());
    drop(inner);

    std::thread::Builder::new()
        .name("oversteer-bench-run".into())
        .spawn(move || {
            let emitter = app.clone();
            let result = run_all(&wheel, &signals, move |p| {
                let _ = emitter.emit("bench", BenchEvent::Progress(p));
            });

            let state = app.state::<AppState>();
            let mut inner = state.0.lock().unwrap();
            inner.bench = None;
            // Back to the user's FF settings (the run forced 100 % / 0).
            let (gain, autocenter) = (
                inner.settings.ff_gain.unwrap_or(100),
                inner.settings.autocenter.unwrap_or(0),
            );
            if let Some(ctl) = inner.control.as_mut() {
                let caps = ctl.caps();
                if caps.gain {
                    let _ = ctl.set_gain(gain);
                }
                if caps.autocenter {
                    let _ = ctl.set_autocenter(autocenter);
                }
            }
            let event = match result {
                Ok(raw) => match bench::analyze(&raw, wheel.max_range as f64) {
                    Some(report) => {
                        inner.bench_raw = Some(raw);
                        inner.bench_report = Some(report.clone());
                        BenchEvent::Done { report: Box::new(report) }
                    }
                    None => BenchEvent::Failed {
                        message: "O volante não se mexeu. Confira se a fonte está ligada e se ele gira livre."
                            .into(),
                    },
                },
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => BenchEvent::Cancelled,
                Err(e) => BenchEvent::Failed { message: e.to_string() },
            };
            let _ = app.emit("bench", event);
        })
        .map_err(err)?;
    Ok(())
}

/// The user's "go" / "I felt it" in the first test (a wheel button works too).
#[tauri::command]
fn bench_action(state: Cmd) {
    if let Some(s) = &state.0.lock().unwrap().bench {
        s.action.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[tauri::command]
fn bench_cancel(state: Cmd) {
    if let Some(s) = &state.0.lock().unwrap().bench {
        s.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Last results, if any; `running` tells whether a run is in progress.
#[derive(Serialize)]
struct BenchState {
    running: bool,
    report: Option<Report>,
}

#[tauri::command]
fn bench_last(state: Cmd) -> BenchState {
    let inner = state.0.lock().unwrap();
    BenchState {
        running: inner.bench.is_some(),
        report: inner.bench_report.clone(),
    }
}

/// Loads test data from a CSV (this app's or the Python app's).
#[tauri::command]
fn bench_import(state: Cmd, path: PathBuf) -> Result<Report, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let raw = bench::from_csv(&text)?;
    let mut inner = state.0.lock().unwrap();
    let range = inner.selected.as_ref().map_or(900, |w| w.max_range);
    let report = bench::analyze(&raw, range as f64)
        .ok_or("o arquivo não tem movimento do volante no teste de degrau")?;
    inner.bench_raw = Some(raw);
    inner.bench_report = Some(report.clone());
    Ok(report)
}

#[tauri::command]
fn bench_export(state: Cmd, path: PathBuf) -> Result<(), String> {
    let inner = state.0.lock().unwrap();
    let raw = inner.bench_raw.as_ref().ok_or("não há dados de teste")?;
    std::fs::write(&path, bench::to_csv(raw)).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState(Mutex::new(Inner {
            wheels: Vec::new(),
            selected: None,
            reader: None,
            control: None,
            store: Store::default(),
            prefs: AppPrefs::load_default(),
            profile: None,
            saved: defaults(),
            settings: defaults(),
            unsupported: Vec::new(),
            error: None,
            bench: None,
            bench_raw: None,
            bench_report: None,
        })))
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("oversteer-udev".into())
                .spawn(move || watch_wheels(handle))?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_wheels,
            get_status,
            select_wheel,
            set_ff_gain,
            set_autocenter,
            set_center_wheel,
            load_profile,
            clear_profile,
            save_profile,
            rename_profile,
            delete_profile,
            import_profile,
            export_profile,
            bench_start,
            bench_action,
            bench_cancel,
            bench_last,
            bench_import,
            bench_export
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
