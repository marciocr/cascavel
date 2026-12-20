//! Tauri side of Oversteer: commands the UI calls and events it listens to.
//!
//! Events:
//! - `wheels`: `WheelInfo[]` whenever the connected wheels change
//! - `status`: `Status` whenever the selection, settings or profiles change
//! - `input`:  `InputState` live, at most ~60 per second
//! - `overlay`: `Overlay`, to the overlay window (range and FFB meter)

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oversteer_core::bench::{
    self,
    run::{run_all, Progress, Signals},
    RawData, Report,
};
use oversteer_core::buttons::{self, Action, ButtonConfig, ButtonHandler};
use oversteer_core::sysfs::{ffb_meter_leds, Mode};
use oversteer_core::{
    apply, list_wheels, spawn_reader_with, AppPrefs, Control, FfCaps, Profile, Reader, Store,
    Sysfs, WheelInfo,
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
    app: AppHandle,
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
    /// Wheel buttons that change the range.
    buttons: ButtonHandler,
    /// Set while the buttons have the wheel grabbed.
    grab: Arc<AtomicBool>,
    /// Button events from the reader thread to the button thread.
    button_tx: Sender<(u16, bool)>,
    overlay_visible: bool,
    /// Last steering position, for the simulated FFB meter.
    steering: Arc<AtomicI32>,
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
    /// Every setting as it is now (`None` = this wheel doesn't have it).
    settings: Profile,
    modes: Vec<Mode>,
    /// Driver settings files this user can't write (udev rules missing).
    permission_problems: Vec<&'static str>,
    buttons: ButtonConfig,
    /// Step of the button setup in progress (`buttons::SETUP_STEPS`).
    button_setup: Option<usize>,
    grabbed: bool,
}

/// What the overlay window shows.
#[derive(Clone, Serialize)]
struct Overlay {
    range: Option<u16>,
    show_range: bool,
    /// FFB meter LEDs as a bitmask, when the meter is on.
    leds: Option<u8>,
    /// The FFB meter is on.
    meter: bool,
    grabbed: bool,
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
            settings: self.settings.clone(),
            modes: self.sysfs().and_then(|s| s.modes()).unwrap_or_default(),
            permission_problems: self
                .sysfs()
                .map(|s| s.permission_problems())
                .unwrap_or_default(),
            buttons: self.buttons.config.clone(),
            button_setup: self.buttons.setup_step(),
            grabbed: self.buttons.grabbed,
        }
    }

    fn sysfs(&self) -> Option<Sysfs> {
        self.selected.as_ref()?.sysfs.as_ref().map(Sysfs::new)
    }

    fn overlay(&self) -> Overlay {
        let mode = self.settings.range_overlay.as_deref().unwrap_or("never");
        Overlay {
            range: self.settings.range,
            show_range: self.settings.range.is_some()
                && (mode == "always" || (mode == "auto" && self.buttons.grabbed)),
            leds: None,
            meter: self.settings.ffb_overlay == Some(true)
                && self.sysfs().is_some_and(|s| s.has("peak_ffb_level")),
            grabbed: self.buttons.grabbed,
        }
    }

    fn overlay_wanted(&self) -> bool {
        let o = self.overlay();
        self.selected.is_some() && (o.show_range || o.meter)
    }

    /// Shows or hides the overlay window to match the settings.
    ///
    /// Window calls wait for the main thread, which may itself be waiting
    /// for this state's lock, so they run on a thread of their own.
    fn update_overlay(&mut self) {
        let _ = self.app.emit_to("overlay", "overlay", self.overlay());
        let want = self.overlay_wanted();
        if want == self.overlay_visible {
            return;
        }
        self.overlay_visible = want;
        if let Some(win) = self.app.get_webview_window("overlay") {
            std::thread::spawn(move || {
                let _ = if want { win.show() } else { win.hide() };
            });
        }
    }

    fn start_reader(&mut self, wheel: &WheelInfo) -> Result<(), String> {
        let emitter = self.app.clone();
        let tx = self.button_tx.clone();
        let steering = self.steering.clone();
        self.reader = None;
        self.grab.store(false, Ordering::Relaxed);
        self.buttons.grabbed = false;
        let r = spawn_reader_with(
            wheel,
            INPUT_INTERVAL,
            move |s| {
                steering.store(s.steering, Ordering::Relaxed);
                let _ = emitter.emit("input", s);
            },
            move |b, pressed| {
                let _ = tx.send((b, pressed));
            },
            Some(self.grab.clone()),
        )
        .map_err(|e| format!("{}: {e}", wheel.devnode.display()))?;
        self.reader = Some(r);
        Ok(())
    }

    /// Applies some settings and keeps track of what the wheel did with
    /// them; follows the wheel when a mode change reconnects it.
    fn write(&mut self, p: &Profile) {
        let Some(ctl) = self.control.as_mut() else {
            return;
        };
        let report = apply(p, ctl);
        let new_wheel = report.reconnected.then(|| ctl.wheel().cloned()).flatten();
        if let Some(w) = new_wheel {
            if let Err(e) = self.start_reader(&w) {
                self.error = Some(e);
            }
            // The new id should come back with the same profile.
            self.selected = Some(w);
            self.remember_profile();
            let read = self.control.as_ref().map(Control::read_settings);
            if let Some(read) = read {
                // Whatever the profile didn't set comes from the wheel.
                let mut s = read;
                s.merge(&self.settings);
                self.settings = s;
            }
        }
        for k in &report.unsupported {
            if !self.unsupported.contains(k) {
                self.unsupported.push(k);
            }
        }
        if let Some((key, e)) = report.failed.first() {
            self.error = Some(format!("{key}: {e}"));
        }
        self.update_overlay();
    }

    fn deselect(&mut self) {
        self.reader = None;
        self.control = None;
        self.selected = None;
        self.grab.store(false, Ordering::Relaxed);
        self.buttons.grabbed = false;
        self.update_overlay();
    }

    /// Writes the current settings to the wheel.
    fn flush(&mut self) {
        self.unsupported.clear();
        let s = self.settings.clone();
        self.write(&s);
    }

    /// What the wheel has now, or the defaults when it can't say.
    fn wheel_settings(&self) -> Profile {
        let mut p = defaults();
        if let Some(c) = &self.control {
            p.merge(&c.read_settings());
        }
        p
    }

    /// Makes `name` the current profile and applies it. Settings the
    /// profile doesn't have stay as the wheel has them.
    fn load_profile(&mut self, name: &str) -> Result<(), String> {
        let p = self.store.load(name).map_err(|e| format!("{name}: {e}"))?;
        let mut settings = self.wheel_settings();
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
        let _ = app;
        self.deselect();
        self.error = None;

        if let Err(e) = self.start_reader(&wheel) {
            self.error = Some(e);
            return;
        }
        match Control::for_wheel(&wheel) {
            Ok(c) => self.control = Some(c),
            Err(e) => self.error = Some(format!("{}: {e}", wheel.devnode.display())),
        }
        let last = self.prefs.last_profile.get(&wheel.id.to_string()).cloned();
        self.selected = Some(wheel);
        self.settings = self.wheel_settings();
        self.saved = self.settings.clone();
        self.profile = None;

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

/// Changes one setting by its profile key (`range`, `mode`,
/// `spring_level`, `range_overlay`, ...) and applies it.
#[tauri::command]
fn set_setting(
    app: AppHandle,
    state: Cmd,
    key: String,
    value: serde_json::Value,
) -> Result<Status, String> {
    with(&app, state, |inner| {
        let mut p = Profile::default();
        let bad = || format!("{key}: valor inválido");
        let int = |max: u64| value.as_u64().filter(|v| *v <= max).ok_or_else(bad);
        match key.as_str() {
            "mode" => p.mode = Some(value.as_str().ok_or_else(bad)?.to_owned()),
            "range" => {
                let max = inner.selected.as_ref().map_or(1080, |w| w.max_range) as u64;
                p.range = Some(int(max)?.max(40) as u16)
            }
            "combine_pedals" => p.combine_pedals = Some(int(2)? as u8),
            "ff_gain" => p.ff_gain = Some(int(100)? as u8),
            "autocenter" => p.autocenter = Some(int(100)? as u8),
            "spring_level" => p.spring_level = Some(int(100)? as u8),
            "damper_level" => p.damper_level = Some(int(100)? as u8),
            "friction_level" => p.friction_level = Some(int(100)? as u8),
            "ffb_leds" => p.ffb_leds = Some(u8::from(value.as_bool().ok_or_else(bad)?)),
            "ffb_overlay" => p.ffb_overlay = Some(value.as_bool().ok_or_else(bad)?),
            "range_overlay" => {
                let v = value
                    .as_str()
                    .filter(|v| ["never", "always", "auto"].contains(v));
                p.range_overlay = Some(v.ok_or_else(bad)?.to_owned())
            }
            "use_buttons" => {
                let on = value.as_bool().ok_or_else(bad)?;
                p.use_buttons = Some(on);
                if !on {
                    inner.grab.store(false, Ordering::Relaxed);
                    inner.buttons.grabbed = false;
                }
            }
            "start_app_manually" => p.start_app_manually = Some(value.as_bool().ok_or_else(bad)?),
            _ => return Err(format!("{key}: ajuste desconhecido")),
        }
        inner.settings.merge(&p);
        inner.write(&p);
        Ok(())
    })
}

/// Starts (or, when one is running, cancels) the button setup: the user
/// then presses the buttons on the wheel, one step at a time.
#[tauri::command]
fn button_setup(app: AppHandle, state: Cmd, start: bool) -> Result<Status, String> {
    with(&app, state, |inner| {
        if start {
            inner.buttons.start_setup();
        } else {
            inner.buttons.cancel_setup();
        }
        Ok(())
    })
}

/// Handles wheel button events: setup steps, grabbing, range changes.
fn button_thread(app: AppHandle, rx: std::sync::mpsc::Receiver<(u16, bool)>) {
    for (button, pressed) in rx {
        let state = app.state::<AppState>();
        let mut inner = state.0.lock().unwrap();
        // The FFB test uses a button press as "go"; leave buttons alone then.
        if inner.bench.is_some() {
            continue;
        }
        let enabled = inner.settings.use_buttons == Some(true);
        let actions = inner.buttons.handle(button, pressed, enabled);
        if actions.is_empty() {
            continue;
        }
        for a in actions {
            match a {
                Action::SetRange(_) | Action::AddRange(_) if inner.settings.range.is_some() => {
                    let max = inner.selected.as_ref().map_or(900, |w| w.max_range);
                    let cur = inner.settings.range.unwrap_or(900);
                    let new = match a {
                        Action::SetRange(r) => r.min(max),
                        Action::AddRange(d) => buttons::add_range(cur, d, max),
                        _ => cur,
                    };
                    let p = Profile {
                        range: Some(new),
                        ..Default::default()
                    };
                    inner.settings.range = Some(new);
                    inner.write(&p);
                }
                Action::Grab(on) => {
                    inner.grab.store(on, Ordering::Relaxed);
                    inner.update_overlay();
                }
                Action::SetupDone(cfg) => {
                    inner.prefs.buttons = cfg;
                    if let Err(e) = inner.prefs.save() {
                        inner.error = Some(format!("app.ini: {e}"));
                    }
                }
                _ => {}
            }
        }
        emit_status(&app, &inner);
    }
}

/// Feeds the overlay's FFB meter from the driver's peak level, every 250 ms
/// like the Python app.
fn ffb_meter_thread(app: AppHandle) {
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let state = app.state::<AppState>();
        let inner = state.0.lock().unwrap();
        if inner.settings.ffb_overlay != Some(true) || !inner.overlay_wanted() {
            continue;
        }
        let simulated = inner.selected.as_ref().is_some_and(|w| w.simulated);
        if let (true, Some(dir)) = (simulated, inner.sysfs()) {
            // No driver to measure force: turning the wheel stands in for
            // it, clipping near full lock.
            let off =
                (inner.steering.load(Ordering::Relaxed) - 32768).unsigned_abs() as f64 / 32768.0;
            let _ = std::fs::write(
                dir.dir().join("peak_ffb_level"),
                ((off * 45000.0) as i64).to_string(),
            );
        }
        let Some(level) = inner.sysfs().and_then(|s| s.take_peak_ffb_level()) else {
            continue;
        };
        let mut o = inner.overlay();
        o.leds = Some(ffb_meter_leds(level));
        let _ = app.emit_to("overlay", "overlay", o);
    }
}

/// The overlay window asks for its state when it loads.
#[tauri::command]
fn get_overlay(state: Cmd) -> Overlay {
    state.0.lock().unwrap().overlay()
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
        .setup(|app| {
            let prefs = AppPrefs::load_default();
            let (button_tx, button_rx) = channel();
            app.manage(AppState(Mutex::new(Inner {
                app: app.handle().clone(),
                wheels: Vec::new(),
                selected: None,
                reader: None,
                control: None,
                store: Store::default(),
                buttons: ButtonHandler::new(prefs.buttons.clone()),
                prefs,
                profile: None,
                saved: defaults(),
                settings: defaults(),
                unsupported: Vec::new(),
                error: None,
                bench: None,
                bench_raw: None,
                bench_report: None,
                grab: Arc::new(AtomicBool::new(false)),
                button_tx,
                overlay_visible: false,
                steering: Arc::new(AtomicI32::new(32768)),
            })));
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("oversteer-udev".into())
                .spawn(move || watch_wheels(handle))?;
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("oversteer-buttons".into())
                .spawn(move || button_thread(handle, button_rx))?;
            let handle = app.handle().clone();
            std::thread::Builder::new()
                .name("oversteer-ffbmeter".into())
                .spawn(move || ffb_meter_thread(handle))?;
            Ok(())
        })
        .on_window_event(|win, event| {
            // The hidden overlay window would keep the app alive.
            if win.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                win.app_handle().exit(0);
            }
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
            bench_export,
            set_setting,
            button_setup,
            get_overlay
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
