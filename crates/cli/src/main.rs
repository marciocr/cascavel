use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use oversteer_core::{list_wheels, spawn_reader, Control, WheelInfo, WHEELS};

/// Oversteer: steering wheel manager for Linux.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// List the supported wheel models.
    #[arg(long)]
    supported: bool,
    /// List connected wheels.
    #[arg(long)]
    list: bool,
    /// Event device to use (default: first connected wheel).
    #[arg(long)]
    device: Option<PathBuf>,
    /// Set the force feedback gain [0-100].
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    ff_gain: Option<u8>,
    /// Set the autocenter strength [0-100].
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=100))]
    autocenter: Option<u8>,
    /// Print live input until Ctrl+C.
    #[arg(long)]
    monitor: bool,
}

fn pick(device: Option<PathBuf>) -> Result<WheelInfo, String> {
    let wheels = list_wheels().map_err(|e| format!("udev: {e}"))?;
    match device {
        Some(p) => wheels
            .into_iter()
            .find(|w| w.devnode == p)
            .ok_or_else(|| format!("{} is not a supported wheel", p.display())),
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

    let wheel = pick(args.device)?;
    if args.ff_gain.is_some() || args.autocenter.is_some() {
        let mut ctl = Control::open(&wheel.devnode).map_err(|e| e.to_string())?;
        if let Some(g) = args.ff_gain {
            ctl.set_gain(g).map_err(|e| format!("FF gain: {e}"))?;
        }
        if let Some(a) = args.autocenter {
            ctl.set_autocenter(a)
                .map_err(|e| format!("autocenter: {e}"))?;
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
