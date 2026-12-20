//! Running the three tests on a wheel, ported from `test.py`.
//!
//! The wheel moves on its own during tests 2 and 3, so the user is told
//! to let go of it first.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

use evdev::raw_stream::RawDevice;
use evdev::{EventType, FFEffect, FFEffectData, FFEffectKind, FFEnvelope, FFReplay, FFTrigger};
use serde::Serialize;

use super::analysis::RawData;
use super::signal::Sample;
use crate::device::Control;
use crate::manager::WheelInfo;
use crate::normalize::{self, abs, AbsRange};

const LEFT: u16 = 0x4000;
const RIGHT: u16 = 0xc000;
const MAX_LEVEL: i16 = 0x7fff;

/// Where a run is, for the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Progress {
    /// Test 1: centering, about to wait for the user.
    Preparing { test: u8 },
    /// Test 1: waiting for the user to press a wheel button to start.
    WaitingStart,
    /// Test 1: force rising; the user presses a button when they feel it.
    Feeling { level_percent: f64 },
    /// Tests 2 and 3: the wheel is moving on its own.
    Running { test: u8 },
}

/// Shared flags between the run and the UI.
#[derive(Clone, Default)]
pub struct Signals {
    /// Set by a wheel button press, or by the UI's button.
    pub action: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
}

impl Signals {
    fn take_action(&self) -> bool {
        self.action.swap(false, Ordering::Relaxed)
    }

    fn check_cancel(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(io::Error::new(io::ErrorKind::Interrupted, "test cancelled"))
        } else {
            Ok(())
        }
    }

    fn sleep(&self, d: Duration) -> io::Result<()> {
        let end = SystemTime::now() + d;
        while SystemTime::now() < end {
            self.check_cancel()?;
            thread::sleep(Duration::from_millis(10).min(d));
        }
        self.check_cancel()
    }
}

/// Reads the wheel in the background: steering samples while collecting,
/// the last position, and button presses (which count as the action).
struct Capture {
    stop: Arc<AtomicBool>,
    collecting: Arc<AtomicBool>,
    start: Arc<Mutex<SystemTime>>,
    samples: Arc<Mutex<Vec<Sample>>>,
    /// Last steering position, -1..=1, as f64 bits.
    last_pos: Arc<AtomicU64>,
    handle: Option<JoinHandle<()>>,
}

impl Capture {
    fn start(wheel: &WheelInfo, signals: &Signals) -> io::Result<Self> {
        let mut dev = RawDevice::open(&wheel.devnode)?;
        let ranges: HashMap<u16, AbsRange> = dev
            .get_absinfo()?
            .map(|(c, i)| {
                (
                    c.0,
                    AbsRange {
                        min: i.minimum(),
                        max: i.maximum(),
                    },
                )
            })
            .collect();
        let id = wheel.id;

        let stop = Arc::new(AtomicBool::new(false));
        let collecting = Arc::new(AtomicBool::new(false));
        let start = Arc::new(Mutex::new(SystemTime::now()));
        let samples = Arc::new(Mutex::new(Vec::new()));
        let last_pos = Arc::new(AtomicU64::new(0f64.to_bits()));

        let (stop2, coll2, start2, samples2, last2, action) = (
            stop.clone(),
            collecting.clone(),
            start.clone(),
            samples.clone(),
            last_pos.clone(),
            signals.action.clone(),
        );
        let handle = thread::Builder::new()
            .name("oversteer-bench".into())
            .spawn(move || {
                use std::os::fd::AsRawFd;
                while !stop2.load(Ordering::Relaxed) {
                    let mut pfd = libc::pollfd {
                        fd: dev.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut pfd, 1, 50) } <= 0 {
                        continue;
                    }
                    let Ok(events) = dev.fetch_events() else {
                        break;
                    };
                    for ev in events {
                        match ev.event_type() {
                            EventType::ABSOLUTE => {
                                let (c, v) = normalize::axis(id, ev.code(), ev.value(), |c| {
                                    ranges.get(&c).copied()
                                });
                                if c != abs::X {
                                    continue;
                                }
                                let pos = (v as f64 - 32768.0) / 32768.0;
                                last2.store(pos.to_bits(), Ordering::Relaxed);
                                if coll2.load(Ordering::Relaxed) {
                                    let t0 = *start2.lock().unwrap();
                                    let t = ev
                                        .timestamp()
                                        .duration_since(t0)
                                        .map_or(0.0, |d| d.as_secs_f64());
                                    samples2.lock().unwrap().push((t, pos));
                                }
                            }
                            EventType::KEY if ev.value() == 1 => {
                                action.store(true, Ordering::Relaxed)
                            }
                            _ => {}
                        }
                    }
                }
            })?;
        Ok(Self {
            stop,
            collecting,
            start,
            samples,
            last_pos,
            handle: Some(handle),
        })
    }

    fn last_pos(&self) -> f64 {
        f64::from_bits(self.last_pos.load(Ordering::Relaxed))
    }

    /// Starts collecting with the clock at zero now.
    fn begin(&self) -> SystemTime {
        let now = SystemTime::now();
        *self.start.lock().unwrap() = now;
        self.samples.lock().unwrap().clear();
        now
    }

    fn take(&self) -> Vec<Sample> {
        self.collecting.store(false, Ordering::Relaxed);
        std::mem::take(&mut *self.samples.lock().unwrap())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn constant(direction: u16, level: i16) -> FFEffectData {
    FFEffectData {
        direction,
        trigger: FFTrigger::default(),
        // length 0 = until stopped
        replay: FFReplay {
            length: 0,
            delay: 0,
        },
        kind: FFEffectKind::Constant {
            level,
            envelope: FFEnvelope {
                attack_length: 0,
                attack_level: 0,
                fade_length: 0,
                fade_level: 0,
            },
        },
    }
}

struct Bench<'a> {
    ff: RawDevice,
    ctl: Control,
    cap: Capture,
    signals: &'a Signals,
}

impl Bench<'_> {
    fn effect(&mut self, direction: u16, level: i16) -> io::Result<FFEffect> {
        self.ff.upload_ff_effect(constant(direction, level))
    }

    /// Full autocenter for a second, then let it settle (like test.py).
    fn center(&mut self) -> io::Result<()> {
        self.ctl.set_autocenter(100)?;
        self.signals.sleep(Duration::from_secs(1))?;
        self.ctl.set_autocenter(0)?;
        self.signals.sleep(Duration::from_millis(500))
    }

    /// A small push so the wheel reports its position.
    fn seed_position(&mut self) -> io::Result<()> {
        let mut e = self.effect(LEFT, 0x2000)?;
        e.play(1)?;
        self.signals.sleep(Duration::from_millis(100))?;
        e.stop()
    }

    /// Test 1: returns the lowest level the user felt (0..=0x7fff).
    fn min_torque(&mut self, progress: &mut dyn FnMut(Progress)) -> io::Result<f64> {
        progress(Progress::Preparing { test: 1 });
        self.center()?;
        self.signals.take_action();
        progress(Progress::WaitingStart);
        while !self.signals.take_action() {
            self.signals.sleep(Duration::from_millis(100))?;
        }

        let mut left = self.effect(LEFT, 0)?;
        let mut right = self.effect(RIGHT, 0)?;
        left.play(1)?;
        right.play(1)?;
        let mut felt = 0.0;
        for level in (0..MAX_LEVEL).step_by(30) {
            progress(Progress::Feeling {
                level_percent: level as f64 * 100.0 / MAX_LEVEL as f64,
            });
            left.update(constant(LEFT, level))?;
            self.signals.sleep(Duration::from_millis(100))?;
            left.update(constant(LEFT, 0))?;
            right.update(constant(RIGHT, level))?;
            self.signals.sleep(Duration::from_millis(100))?;
            right.update(constant(RIGHT, 0))?;
            if self.signals.take_action() {
                felt = level as f64;
                break;
            }
        }
        Ok(felt)
    }

    /// Test 2: alternating pushes of rising force.
    fn linear(
        &mut self,
        progress: &mut dyn FnMut(Progress),
    ) -> io::Result<(Vec<Sample>, Vec<Sample>)> {
        progress(Progress::Running { test: 2 });
        self.seed_position()?;
        self.center()?;
        let mut left = self.effect(LEFT, 0)?;
        let mut right = self.effect(RIGHT, 0)?;

        let start = self.cap.begin();
        let since = || {
            SystemTime::now()
                .duration_since(start)
                .map_or(0.0, |d| d.as_secs_f64())
        };
        let mut input = vec![(0.0, 0.0)];
        let mut output = vec![(0.0, self.cap.last_pos())];
        self.signals.sleep(Duration::from_millis(100))?;
        self.cap.collecting.store(true, Ordering::Relaxed);

        let mut to_right = true;
        for i in 0..=50u32 {
            let level = (i as f64 * MAX_LEVEL as f64 / 50.0).round() as i16;
            let (e, dir, sign) = if to_right {
                (&mut right, RIGHT, 1.0)
            } else {
                (&mut left, LEFT, -1.0)
            };
            e.update(constant(dir, level))?;
            e.play(1)?;
            input.push((since(), sign * level as f64 / MAX_LEVEL as f64));
            self.signals.sleep(Duration::from_millis(300))?;
            e.stop()?;
            to_right = !to_right;
        }
        input.push((since(), 0.0));
        output.extend(self.cap.take());
        Ok((input, output))
    }

    /// Test 3: full force right, left, right, then coast.
    fn step(
        &mut self,
        progress: &mut dyn FnMut(Progress),
    ) -> io::Result<(Vec<Sample>, Vec<Sample>)> {
        progress(Progress::Running { test: 3 });
        self.seed_position()?;
        self.center()?;
        let mut left = self.effect(LEFT, MAX_LEVEL)?;
        let mut right = self.effect(RIGHT, MAX_LEVEL)?;

        let start = self.cap.begin();
        let since = || {
            SystemTime::now()
                .duration_since(start)
                .map_or(0.0, |d| d.as_secs_f64())
        };
        let mut input = vec![(0.0, 0.0)];
        let mut output = vec![(0.0, self.cap.last_pos())];
        self.signals.sleep(Duration::from_millis(100))?;
        self.cap.collecting.store(true, Ordering::Relaxed);

        for (e, v) in [(&mut right, 1.0), (&mut left, -1.0)] {
            input.push((since(), v));
            e.play(1)?;
            self.signals.sleep(Duration::from_millis(300))?;
            e.stop()?;
        }
        input.push((since(), 1.0));
        right.play(1)?;
        self.signals.sleep(Duration::from_millis(300))?;
        right.stop()?;
        input.push((since(), 0.0));
        self.signals.sleep(Duration::from_millis(500))?;
        input.push((since(), 0.0));
        output.extend(self.cap.take());
        Ok((input, output))
    }
}

/// Runs the three tests. Sets FF gain to 100 % and autocenter to 0 for the
/// run (the caller restores its own settings afterwards), and the range to
/// 900° on wheels that have it, put back here when the run ends.
pub fn run_all(
    wheel: &WheelInfo,
    signals: &Signals,
    mut progress: impl FnMut(Progress),
) -> io::Result<RawData> {
    let mut ctl = Control::for_wheel(wheel)?;
    let caps = ctl.caps();
    if !caps.autocenter {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this wheel has no autocenter",
        ));
    }
    let old_range = ctl.sysfs().and_then(|s| s.range());
    if let (Some(s), Some(_)) = (ctl.sysfs(), old_range) {
        s.set_range(900)?;
    }
    let sysfs = ctl.sysfs().cloned();
    let result = (|| {
        if caps.gain {
            ctl.set_gain(100)?;
        }
        ctl.set_autocenter(0)?;

        let mut bench = Bench {
            ff: RawDevice::open(&wheel.devnode)?,
            ctl,
            cap: Capture::start(wheel, signals)?,
            signals,
        };
        let minimum_level = bench.min_torque(&mut progress)?;
        let (linear_input, linear_output) = bench.linear(&mut progress)?;
        let (step_input, step_output) = bench.step(&mut progress)?;
        Ok(RawData {
            minimum_level,
            linear_input,
            linear_output,
            step_input,
            step_output,
        })
    })();
    if let (Some(s), Some(r)) = (sysfs, old_range) {
        let _ = s.set_range(r);
    }
    result
}
