//! Talking to a wheel: live input and force feedback through evdev.
//!
//! The reader thread and the control handle open the event device
//! separately, so FF settings never wait on a blocking read.

use std::collections::HashMap;
use std::io;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use evdev::raw_stream::RawDevice;
use evdev::{EventType, FFEffectCode, InputEvent};
use serde::Serialize;

use crate::ids::UsbId;
use crate::manager::WheelInfo;
use crate::normalize::{self, abs, AbsRange};
use crate::sysfs::{Sysfs, SysfsCaps};

/// Normalized live input, in Oversteer's conventions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InputState {
    /// 0..=65535, 32768 = centered.
    pub steering: i32,
    /// 0..=255, 255 = released.
    pub throttle: i32,
    pub brake: i32,
    pub clutch: i32,
    pub hat_x: i32,
    pub hat_y: i32,
    /// Bit `n` set = button `Bn` pressed.
    pub buttons: u32,
}

impl Default for InputState {
    fn default() -> Self {
        Self {
            steering: 32768,
            throttle: 255,
            brake: 255,
            clutch: 255,
            hat_x: 0,
            hat_y: 0,
            buttons: 0,
        }
    }
}

impl InputState {
    fn apply_axis(&mut self, code: u16, value: i32) -> bool {
        let slot = match code {
            abs::X => &mut self.steering,
            abs::Z => &mut self.throttle,
            abs::RZ => &mut self.brake,
            abs::Y => &mut self.clutch,
            abs::HAT0X => &mut self.hat_x,
            abs::HAT0Y => &mut self.hat_y,
            _ => return false,
        };
        let changed = *slot != value;
        *slot = value;
        changed
    }

    fn apply_button(&mut self, index: u8, pressed: bool) -> bool {
        let before = self.buttons;
        if pressed {
            self.buttons |= 1 << index;
        } else {
            self.buttons &= !(1 << index);
        }
        before != self.buttons
    }
}

fn ranges(dev: &RawDevice) -> io::Result<HashMap<u16, AbsRange>> {
    Ok(dev
        .get_absinfo()?
        .map(|(code, info)| {
            (
                code.0,
                AbsRange {
                    min: info.minimum(),
                    max: info.maximum(),
                },
            )
        })
        .collect())
}

/// Reads the axes' current positions, so the UI starts right instead of
/// waiting for the first movement.
fn initial_state(
    dev: &RawDevice,
    id: UsbId,
    rng: &HashMap<u16, AbsRange>,
) -> io::Result<InputState> {
    let mut state = InputState::default();
    // The SideWinder only reports on change, and the kernel holds 0 for
    // every axis until its first report (0 reads as "pedal fully pressed").
    if id == crate::ids::UsbId::new(crate::ids::VENDOR_MICROSOFT, 0x0034) {
        return Ok(state);
    }
    let abs_state = dev.get_abs_state()?;
    for &code in rng.keys() {
        let raw = abs_state[code as usize].value;
        let (c, v) = normalize::axis(id, code, raw, |c| rng.get(&c).copied());
        state.apply_axis(c, v);
    }
    Ok(state)
}

/// Waits up to `timeout` for the device to become readable.
fn wait_readable(dev: &RawDevice, timeout: Duration) -> io::Result<bool> {
    let mut pfd = libc::pollfd {
        fd: dev.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let ms = timeout.as_millis() as libc::c_int;
    let r = unsafe { libc::poll(&mut pfd, 1, ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted {
            Ok(false)
        } else {
            Err(e)
        };
    }
    if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
        return Err(io::Error::new(io::ErrorKind::BrokenPipe, "device removed"));
    }
    Ok(r > 0)
}

/// Background reader; stops when dropped.
pub struct Reader {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Starts reading `wheel` in a thread. `on_state` receives the normalized
/// state at most once per `min_interval`, and only when it changed.
/// The thread ends on drop or when the device goes away.
pub fn spawn_reader(
    wheel: &WheelInfo,
    min_interval: Duration,
    on_state: impl FnMut(&InputState) + Send + 'static,
) -> io::Result<Reader> {
    spawn_reader_with(wheel, min_interval, on_state, |_, _| {}, None)
}

/// Like `spawn_reader`, also reporting each button press and release to
/// `on_button` (hat directions as 100..=103, presses only; see
/// `buttons`), and grabbing the device while `grab` is set, so games stop
/// seeing it.
pub fn spawn_reader_with(
    wheel: &WheelInfo,
    min_interval: Duration,
    mut on_state: impl FnMut(&InputState) + Send + 'static,
    mut on_button: impl FnMut(u16, bool) + Send + 'static,
    grab: Option<Arc<AtomicBool>>,
) -> io::Result<Reader> {
    let mut dev = RawDevice::open(&wheel.devnode)?;
    let id = wheel.id;
    let rng = ranges(&dev)?;
    let mut state = initial_state(&dev, id, &rng)?;
    on_state(&state);

    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let handle = std::thread::Builder::new()
        .name("oversteer-reader".into())
        .spawn(move || {
            let mut dirty = false;
            let mut last_sent = Instant::now();
            let mut grabbed = false;
            while !stop2.load(Ordering::Relaxed) {
                let want = grab.as_ref().is_some_and(|g| g.load(Ordering::Relaxed));
                if want != grabbed {
                    let r = if want { dev.grab() } else { dev.ungrab() };
                    if r.is_ok() {
                        grabbed = want;
                    }
                }
                match wait_readable(&dev, Duration::from_millis(50)) {
                    Ok(true) => {}
                    Ok(false) => {
                        if dirty {
                            on_state(&state);
                            dirty = false;
                            last_sent = Instant::now();
                        }
                        continue;
                    }
                    Err(_) => break,
                }
                let Ok(events) = dev.fetch_events() else {
                    break;
                };
                for ev in events {
                    dirty |= match ev.event_type() {
                        EventType::ABSOLUTE => {
                            let (c, v) = normalize::axis(id, ev.code(), ev.value(), |c| {
                                rng.get(&c).copied()
                            });
                            let changed = state.apply_axis(c, v);
                            if changed && (c == abs::HAT0X || c == abs::HAT0Y) && v != 0 {
                                let base = if c == abs::HAT0X { 100 } else { 102 };
                                on_button(base + u16::from(v > 0), true);
                            }
                            changed
                        }
                        EventType::KEY => {
                            match normalize::button_index(normalize::key(id, ev.code())) {
                                Some(i) => {
                                    if ev.value() != 2 {
                                        on_button(i as u16, ev.value() != 0);
                                    }
                                    state.apply_button(i, ev.value() != 0)
                                }
                                None => false,
                            }
                        }
                        _ => false,
                    };
                }
                if dirty && last_sent.elapsed() >= min_interval {
                    on_state(&state);
                    dirty = false;
                    last_sent = Instant::now();
                }
            }
        })?;
    Ok(Reader {
        stop,
        handle: Some(handle),
    })
}

/// Settings the device offers.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct FfCaps {
    /// Through the driver's sysfs file or evdev.
    pub gain: bool,
    pub autocenter: bool,
    /// Everything the driver's sysfs directory has.
    pub sysfs: SysfsCaps,
}

/// Control handle for wheel settings: evdev for gain and autocenter, and
/// the driver's sysfs files when there are any (which win, as in the
/// Python app).
pub struct Control {
    dev: RawDevice,
    caps: FfCaps,
    sysfs: Option<Sysfs>,
    wheel: Option<WheelInfo>,
}

impl Control {
    /// Opens just the event device (no sysfs settings).
    pub fn open(devnode: &Path) -> io::Result<Self> {
        Self::build(RawDevice::open(devnode)?, None, None)
    }

    /// Opens a wheel with its sysfs settings.
    pub fn for_wheel(wheel: &WheelInfo) -> io::Result<Self> {
        let sysfs = wheel.sysfs.as_ref().map(Sysfs::new);
        Self::build(RawDevice::open(&wheel.devnode)?, sysfs, Some(wheel.clone()))
    }

    fn build(dev: RawDevice, sysfs: Option<Sysfs>, wheel: Option<WheelInfo>) -> io::Result<Self> {
        let ff = dev.supported_ff();
        let has = |c: FFEffectCode| ff.is_some_and(|s| s.contains(c));
        let sc = sysfs.as_ref().map(Sysfs::caps).unwrap_or_default();
        let caps = FfCaps {
            gain: sc.gain || has(FFEffectCode::FF_GAIN),
            autocenter: sc.autocenter || has(FFEffectCode::FF_AUTOCENTER),
            sysfs: sc,
        };
        Ok(Self {
            dev,
            caps,
            sysfs,
            wheel,
        })
    }

    pub fn caps(&self) -> FfCaps {
        self.caps
    }

    pub fn sysfs(&self) -> Option<&Sysfs> {
        self.sysfs.as_ref()
    }

    /// The wheel this handle was opened for (it changes after a mode switch).
    pub fn wheel(&self) -> Option<&WheelInfo> {
        self.wheel.as_ref()
    }

    /// The wheel's current settings, where it can tell (`read_device_settings`).
    pub fn read_settings(&self) -> crate::profile::Profile {
        let s = self.sysfs.as_ref();
        let sc = self.caps.sysfs;
        crate::profile::Profile {
            mode: s.and_then(Sysfs::mode),
            range: s.and_then(Sysfs::range),
            combine_pedals: s.and_then(Sysfs::combine_pedals),
            ff_gain: s.and_then(Sysfs::gain).or(self.caps.gain.then_some(100)),
            autocenter: s
                .and_then(Sysfs::autocenter)
                .or(self.caps.autocenter.then_some(0)),
            spring_level: s.and_then(|s| s.level("spring_level")),
            damper_level: s.and_then(|s| s.level("damper_level")),
            friction_level: s.and_then(|s| s.level("friction_level")),
            ffb_leds: s.and_then(Sysfs::ffb_leds).map(u8::from),
            ffb_overlay: sc.peak_ffb_level.then_some(false),
            range_overlay: sc.peak_ffb_level.then(|| "never".to_owned()),
            use_buttons: sc.range.then_some(false),
            center_wheel: Some(false),
            start_app_manually: Some(false),
        }
    }

    /// Switches the compatibility mode and waits (up to 10 s, like the
    /// Python app) for the wheel to come back on the same USB port, then
    /// reopens it. Returns the wheel as it is now.
    pub fn set_mode(&mut self, id: &str) -> io::Result<WheelInfo> {
        let sysfs = self
            .sysfs
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "no compatibility modes"))?;
        let old = self
            .wheel
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "no compatibility modes"))?;
        if sysfs.mode().as_deref() == Some(id) {
            return Ok(old);
        }
        if old.simulated {
            crate::sysfs::simulate_mode_switch(sysfs.dir(), id)?;
            return Ok(old);
        }
        sysfs.set_mode(id)?;
        // Give the old device time to go away first.
        std::thread::sleep(Duration::from_millis(500));
        for _ in 0..40 {
            let found = crate::manager::list_wheels()?.into_iter().find(|w| {
                w.devnode != old.devnode
                    && (old.usb_port.is_none() || w.usb_port == old.usb_port)
                    && w.sysfs
                        .as_ref()
                        .is_some_and(|d| d.join("alternate_modes").exists())
            });
            if let Some(w) = found {
                // udev may not have fixed permissions yet.
                std::thread::sleep(Duration::from_millis(500));
                *self = Self::for_wheel(&w)?;
                return Ok(w);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the wheel didn't come back after changing mode",
        ))
    }

    fn write(&mut self, code: FFEffectCode, percent: u8) -> io::Result<()> {
        let value = (percent.min(100) as i32 * 0xFFFF) / 100;
        self.dev
            .send_events(&[InputEvent::new(EventType::FORCEFEEDBACK.0, code.0, value)])
    }

    /// Global force feedback gain, 0..=100 %.
    pub fn set_gain(&mut self, percent: u8) -> io::Result<()> {
        match &self.sysfs {
            Some(s) if self.caps.sysfs.gain => s.set_gain(percent),
            _ => self.write(FFEffectCode::FF_GAIN, percent),
        }
    }

    /// Autocenter spring strength, 0..=100 %.
    pub fn set_autocenter(&mut self, percent: u8) -> io::Result<()> {
        match &self.sysfs {
            Some(s) if self.caps.sysfs.autocenter => s.set_autocenter(percent),
            _ => self.write(FFEffectCode::FF_AUTOCENTER, percent),
        }
    }

    /// Pulls the wheel to the center: full autocenter for a second, then
    /// off (the caller restores its own autocenter level afterwards).
    pub fn center_wheel(&mut self) -> io::Result<()> {
        self.set_autocenter(100)?;
        std::thread::sleep(Duration::from_secs(1));
        self.set_autocenter(0)
    }
}
