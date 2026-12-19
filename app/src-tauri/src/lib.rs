//! Tauri side of Oversteer: commands the UI calls and events it listens to.
//!
//! Events:
//! - `wheels`: `WheelInfo[]` whenever the connected wheels change
//! - `status`: `Status` whenever the selection or settings change
//! - `input`:  `InputState` live, at most ~60 per second

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use oversteer_core::{list_wheels, spawn_reader, Control, FfCaps, Reader, WheelInfo};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

const INPUT_INTERVAL: Duration = Duration::from_millis(16);
const SCAN_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Inner {
    wheels: Vec<WheelInfo>,
    selected: Option<WheelInfo>,
    reader: Option<Reader>,
    control: Option<Control>,
    gain: u8,
    autocenter: u8,
    error: Option<String>,
}

struct AppState(Mutex<Inner>);

#[derive(Clone, Serialize)]
struct Status {
    selected: Option<WheelInfo>,
    caps: Option<FfCaps>,
    gain: u8,
    autocenter: u8,
    error: Option<String>,
}

impl Inner {
    fn status(&self) -> Status {
        Status {
            selected: self.selected.clone(),
            caps: self.control.as_ref().map(Control::caps),
            gain: self.gain,
            autocenter: self.autocenter,
            error: self.error.clone(),
        }
    }

    fn deselect(&mut self) {
        self.reader = None;
        self.control = None;
        self.selected = None;
    }

    /// Opens `wheel`, starts streaming its input and applies the current
    /// FF settings, so what the UI shows is what the wheel has.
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
            Ok(mut c) => {
                let caps = c.caps();
                let mut fail = |what: &str, r: std::io::Result<()>| {
                    if let Err(e) = r {
                        self.error = Some(format!("{what}: {e}"));
                    }
                };
                if caps.gain {
                    fail("FF gain", c.set_gain(self.gain));
                }
                if caps.autocenter {
                    fail("autocenter", c.set_autocenter(self.autocenter));
                }
                self.control = Some(c);
            }
            Err(e) => self.error = Some(format!("{}: {e}", wheel.devnode.display())),
        }
        self.selected = Some(wheel);
    }
}

fn emit_status(app: &AppHandle, inner: &Inner) {
    let _ = app.emit("status", inner.status());
}

/// Polls udev for wheels coming and going, like the Python app's input
/// thread, and keeps a wheel selected while one is connected.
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

#[tauri::command]
fn get_wheels(state: State<AppState>) -> Vec<WheelInfo> {
    state.0.lock().unwrap().wheels.clone()
}

#[tauri::command]
fn get_status(state: State<AppState>) -> Status {
    state.0.lock().unwrap().status()
}

#[tauri::command]
fn select_wheel(
    app: AppHandle,
    state: State<AppState>,
    devnode: PathBuf,
) -> Result<Status, String> {
    let mut inner = state.0.lock().unwrap();
    let wheel = inner
        .wheels
        .iter()
        .find(|w| w.devnode == devnode)
        .cloned()
        .ok_or_else(|| format!("{} is not connected", devnode.display()))?;
    inner.select(&app, wheel);
    emit_status(&app, &inner);
    Ok(inner.status())
}

#[tauri::command]
fn set_ff_gain(state: State<AppState>, value: u8) -> Result<(), String> {
    let mut inner = state.0.lock().unwrap();
    inner.gain = value.min(100);
    let v = inner.gain;
    match inner.control.as_mut() {
        Some(c) => c.set_gain(v).map_err(|e| e.to_string()),
        None => Err("no wheel selected".into()),
    }
}

#[tauri::command]
fn set_autocenter(state: State<AppState>, value: u8) -> Result<(), String> {
    let mut inner = state.0.lock().unwrap();
    inner.autocenter = value.min(100);
    let v = inner.autocenter;
    match inner.control.as_mut() {
        Some(c) => c.set_autocenter(v).map_err(|e| e.to_string()),
        None => Err("no wheel selected".into()),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState(Mutex::new(Inner {
            gain: 100,
            autocenter: 0,
            ..Default::default()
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
            set_autocenter
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
