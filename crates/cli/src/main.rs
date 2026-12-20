//! `oversteer` command line, with the options of the Python app's
//! `application.py`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{ArgAction, Parser};
use oversteer_core::{
    apply, list_wheels, spawn_reader, Control, Profile, Store, WheelInfo, WHEELS,
};

fn percent() -> clap::builder::RangedI64ValueParser<u8> {
    clap::value_parser!(u8).range(0..=100)
}

/// Oversteer: steering wheel manager for Linux.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Event device to use (default: first connected wheel).
    #[arg(long)]
    device: Option<PathBuf>,
    /// List connected wheels.
    #[arg(long)]
    list: bool,
    /// List the supported wheel models.
    #[arg(long)]
    supported: bool,
    /// List saved profiles.
    #[arg(long)]
    profiles: bool,
    /// Load settings from a profile (options given too override it).
    #[arg(short, long)]
    profile: Option<String>,

    /// Set the compatibility mode.
    #[arg(long)]
    mode: Option<String>,
    /// Set the rotation range [40-1080].
    #[arg(long, value_parser = clap::value_parser!(u16).range(40..=1080))]
    range: Option<u16>,
    /// Combine pedals: 0 none, 1 accelerator+brakes, 2 accelerator+clutch.
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=2))]
    combine_pedals: Option<u8>,
    /// Set the autocenter strength [0-100].
    #[arg(long, value_parser = percent())]
    autocenter: Option<u8>,
    /// Set the force feedback gain [0-100].
    #[arg(long, value_parser = percent())]
    ff_gain: Option<u8>,
    /// Set the spring level [0-100].
    #[arg(long, value_parser = percent())]
    spring_level: Option<u8>,
    /// Set the damper level [0-100].
    #[arg(long, value_parser = percent())]
    damper_level: Option<u8>,
    /// Set the friction level [0-100].
    #[arg(long, value_parser = percent())]
    friction_level: Option<u8>,
    /// Enable the FFBmeter leds.
    #[arg(long, action = ArgAction::SetTrue, overrides_with = "no_ffb_leds")]
    ffb_leds: bool,
    /// Disable the FFBmeter leds.
    #[arg(long, action = ArgAction::SetTrue)]
    no_ffb_leds: bool,
    /// Center the wheel.
    #[arg(long, action = ArgAction::SetTrue, overrides_with = "no_center_wheel")]
    center_wheel: bool,
    /// Don't center the wheel (overrides a profile).
    #[arg(long, action = ArgAction::SetTrue)]
    no_center_wheel: bool,

    /// Print live input until Ctrl+C.
    #[arg(long)]
    monitor: bool,
}

impl Args {
    /// Settings given on the command line, as a profile overlay.
    fn overrides(&self) -> Profile {
        let flag = |on: bool, off: bool| match (on, off) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        };
        Profile {
            mode: self.mode.clone(),
            range: self.range,
            combine_pedals: self.combine_pedals,
            autocenter: self.autocenter,
            ff_gain: self.ff_gain,
            spring_level: self.spring_level,
            damper_level: self.damper_level,
            friction_level: self.friction_level,
            ffb_leds: flag(self.ffb_leds, self.no_ffb_leds).map(u8::from),
            center_wheel: flag(self.center_wheel, self.no_center_wheel),
            ..Default::default()
        }
    }
}

fn pick(device: Option<PathBuf>) -> Result<WheelInfo, String> {
    let wheels = list_wheels().map_err(|e| format!("udev: {e}"))?;
    match device {
        Some(p) => {
            let p = std::fs::canonicalize(&p).unwrap_or(p);
            wheels
                .into_iter()
                .find(|w| w.devnode == p)
                .ok_or_else(|| format!("{} is not a supported wheel", p.display()))
        }
        None => wheels
            .into_iter()
            .next()
            .ok_or_else(|| "no supported wheel connected".into()),
    }
}

fn run(args: Args) -> Result<(), String> {
    if args.supported {
        for w in WHEELS {
            println!("{}  {:>4}°  {}", w.id, w.max_range, w.name);
        }
        return Ok(());
    }
    if args.list {
        for w in list_wheels().map_err(|e| format!("udev: {e}"))? {
            println!("{}  {}  {}", w.devnode.display(), w.id, w.name);
        }
        return Ok(());
    }
    let store = Store::default();
    if args.profiles {
        for name in store.list().map_err(|e| e.to_string())? {
            println!("{name}");
        }
        return Ok(());
    }

    let mut settings = match &args.profile {
        Some(name) if !store.exists(name) => return Err(format!("profile {name:?} doesn't exist")),
        Some(name) => store
            .load(name)
            .map_err(|e| format!("profile {name:?}: {e}"))?,
        None => Profile::default(),
    };
    settings.merge(&args.overrides());

    let wheel = pick(args.device.clone())?;
    if settings != Profile::default() {
        let mut ctl = Control::open(&wheel.devnode)
            .map_err(|e| format!("{}: {e}", wheel.devnode.display()))?;
        let report = apply(&settings, &mut ctl);
        if !report.unsupported.is_empty() {
            eprintln!(
                "oversteer: not supported by {}: {}",
                wheel.name,
                report.unsupported.join(", ")
            );
        }
        if let Some((key, e)) = report.failed.first() {
            return Err(format!("{key}: {e}"));
        }
    }

    if args.monitor {
        let _reader = spawn_reader(&wheel, Duration::from_millis(100), |s| {
            println!(
                "steer {:5}  thr {:3}  brk {:3}  clu {:3}  hat {:2},{:2}  btn {:#010x}",
                s.steering, s.throttle, s.brake, s.clutch, s.hat_x, s.hat_y, s.buttons
            )
        })
        .map_err(|e| e.to_string())?;
        loop {
            std::thread::park();
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("oversteer: {e}");
            ExitCode::FAILURE
        }
    }
}
