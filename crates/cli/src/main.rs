//! `cascavel` command line, with the options of the Python app's
//! `application.py`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use cascavel_core::{
    apply, bench, list_wheels, spawn_reader, Control, Profile, Store, WheelInfo, WHEELS,
};
use clap::{ArgAction, Parser};

fn percent() -> clap::builder::RangedI64ValueParser<u8> {
    clap::value_parser!(u8).range(0..=100)
}

/// Cascavel: steering wheel manager for Linux, made for the Microsoft SideWinder
/// Force Feedback Wheel. A fork of Oversteer.
#[derive(Parser)]
#[command(name = "cascavel", version, about)]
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
    /// Show the wheel's current settings and compatibility modes.
    #[arg(long)]
    show: bool,
    /// Pretend the wheel has a Logitech driver (fake settings files), to
    /// try range, modes and the other driver settings on any wheel. Same
    /// as CASCAVEL_SIMULATE=1.
    #[arg(long)]
    simulate: bool,

    /// Analyze a test CSV (from this app or the Python one) and print the results.
    #[arg(long, value_name = "CSV")]
    analyze: Option<PathBuf>,
    /// Wheel rotation range for --analyze, in degrees (default: the connected wheel's).
    #[arg(long, value_name = "DEGREES")]
    wheel_range: Option<u16>,
    /// Print results as JSON.
    #[arg(long)]
    json: bool,
    /// Run the force feedback performance tests (the wheel moves on its own).
    #[arg(long)]
    bench: bool,
    /// With --bench: also save the raw test data to this CSV.
    #[arg(long, value_name = "CSV")]
    export: Option<PathBuf>,

    /// Run this command after applying the settings, and exit with its
    /// status (companion mode). In Steam launch options:
    /// `cascavel -p <profile> -- %command%`
    #[arg(last = true, value_name = "COMMAND")]
    command: Vec<String>,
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
    if args.simulate {
        // Before any other thread starts.
        std::env::set_var(cascavel_core::sysfs::SIMULATE_ENV, "1");
    }
    if let Some(csv) = &args.analyze {
        let text = std::fs::read_to_string(csv).map_err(|e| format!("{}: {e}", csv.display()))?;
        let raw = bench::from_csv(&text).map_err(|e| format!("{}: {e}", csv.display()))?;
        let range = match args.wheel_range {
            Some(r) => r,
            None => pick(args.device.clone())
                .map(|w| w.max_range)
                .map_err(|e| format!("{e} (or pass --wheel-range)"))?,
        };
        let report =
            bench::analyze(&raw, range as f64).ok_or("the wheel didn't move in the step test")?;
        print_metrics(&report.metrics, args.json);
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

    let wheel = match pick(args.device.clone()) {
        Ok(w) => w,
        // Companion mode still starts the game without a wheel, like the
        // Python app.
        Err(e) if !args.command.is_empty() => {
            eprintln!("cascavel: {e}; starting the command anyway");
            return run_command(&args.command);
        }
        Err(e) => return Err(e),
    };
    let mut wheel = wheel;
    if let Some(dir) = &wheel.sysfs {
        let bad = cascavel_core::Sysfs::new(dir).permission_problems();
        if !bad.is_empty() {
            eprintln!(
                "cascavel: no permission to change {} on {}; install the udev rules from data/udev \
                 (sudo cp data/udev/*.rules /etc/udev/rules.d/ && sudo udevadm control --reload && \
                 sudo udevadm trigger), then reconnect the wheel",
                bad.join(", "),
                wheel.name
            );
        }
    }
    if args.show {
        let ctl =
            Control::for_wheel(&wheel).map_err(|e| format!("{}: {e}", wheel.devnode.display()))?;
        show(&wheel, &ctl);
        return Ok(());
    }
    if settings != Profile::default() {
        let mut ctl =
            Control::for_wheel(&wheel).map_err(|e| format!("{}: {e}", wheel.devnode.display()))?;
        let report = apply(&settings, &mut ctl);
        if report.reconnected {
            if let Some(w) = ctl.wheel() {
                eprintln!(
                    "cascavel: wheel is now {} ({})",
                    w.name,
                    w.devnode.display()
                );
                wheel = w.clone();
            }
        }
        if !report.unsupported.is_empty() {
            eprintln!(
                "cascavel: not supported by {}: {}",
                wheel.name,
                report.unsupported.join(", ")
            );
        }
        if let Some((key, e)) = report.failed.first() {
            return Err(format!("{key}: {e}"));
        }
    }

    if args.bench {
        return run_bench(&wheel, args.export.as_deref(), args.json);
    }
    if !args.command.is_empty() {
        return run_command(&args.command);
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

fn show(wheel: &WheelInfo, ctl: &Control) {
    let p = ctl.read_settings();
    println!("{} ({}, {})", wheel.name, wheel.id, wheel.devnode.display());
    if let Some(dir) = &wheel.sysfs {
        let sim = if wheel.simulated { " (simulated)" } else { "" };
        println!("  sysfs           {}{sim}", dir.display());
    }
    let opt = |v: Option<String>| v.unwrap_or_else(|| "—".into());
    println!("  mode            {}", opt(p.mode.clone()));
    println!(
        "  range           {}",
        opt(p.range.map(|v| format!("{v}°")))
    );
    println!(
        "  combine pedals  {}",
        opt(p.combine_pedals.map(|v| v.to_string()))
    );
    println!(
        "  ff gain         {}",
        opt(p.ff_gain.map(|v| format!("{v} %")))
    );
    println!(
        "  autocenter      {}",
        opt(p.autocenter.map(|v| format!("{v} %")))
    );
    println!(
        "  spring level    {}",
        opt(p.spring_level.map(|v| format!("{v} %")))
    );
    println!(
        "  damper level    {}",
        opt(p.damper_level.map(|v| format!("{v} %")))
    );
    println!(
        "  friction level  {}",
        opt(p.friction_level.map(|v| format!("{v} %")))
    );
    println!(
        "  ffb leds        {}",
        opt(p
            .ffb_leds
            .map(|v| if v != 0 { "on".into() } else { "off".into() }))
    );
    if let Some(modes) = ctl.sysfs().and_then(|s| s.modes()) {
        println!("  modes:");
        for m in modes {
            println!(
                "    {}{:8} {}",
                if m.selected { "*" } else { " " },
                m.id,
                m.name
            );
        }
    }
}

/// Runs the game (or any command): a single argument goes through the
/// shell, several are run as-is (Steam's `%command%` expands to several).
fn run_command(command: &[String]) -> Result<(), String> {
    let mut cmd = if command.len() == 1 {
        let mut c = std::process::Command::new("sh");
        c.arg("-c").arg(&command[0]);
        c
    } else {
        let mut c = std::process::Command::new(&command[0]);
        c.args(&command[1..]);
        c
    };
    let status = cmd.status().map_err(|e| format!("{}: {e}", command[0]))?;
    match status.code() {
        Some(0) => Ok(()),
        Some(code) => std::process::exit(code),
        None => Err(format!("{} was killed by a signal", command[0])),
    }
}

/// The three tests, with prompts on the terminal. Enter (or any wheel
/// button) is the "action" of the first test.
fn run_bench(
    wheel: &WheelInfo,
    export: Option<&std::path::Path>,
    json: bool,
) -> Result<(), String> {
    use bench::run::{run_all, Progress, Signals};
    use std::io::Write;
    use std::sync::atomic::Ordering;

    let signals = Signals::default();
    let action = signals.action.clone();
    std::thread::spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            action.store(true, Ordering::Relaxed);
            line.clear();
        }
    });

    eprintln!(
        "Force feedback tests on {} ({}°).",
        wheel.name, wheel.max_range
    );
    eprintln!("Clear the space around the wheel; in tests 2 and 3 it turns on its own.");
    let mut last_pct = -1.0;
    let raw = run_all(wheel, &signals, |p| match p {
        Progress::Preparing { test } => eprintln!("\nTest {test}/3: centering the wheel…"),
        Progress::WaitingStart => eprintln!(
            "Test 1/3, lowest force: rest your hands lightly on the wheel and press Enter (or a wheel button) to start.\n\
             Press again as soon as you feel the wheel move."
        ),
        Progress::Feeling { level_percent } => {
            if level_percent - last_pct >= 0.5 {
                last_pct = level_percent;
                eprint!("\r  force {level_percent:4.1} %");
                let _ = std::io::stderr().flush();
            }
        }
        Progress::Running { test } => eprintln!("\nTest {test}/3 running: hands off the wheel…"),
    })
    .map_err(|e| format!("test: {e}"))?;

    if let Some(path) = export {
        std::fs::write(path, bench::to_csv(&raw))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("Raw data saved to {}", path.display());
    }
    let report = bench::analyze(&raw, wheel.max_range as f64)
        .ok_or("the wheel didn't move: check that it's powered and free to turn")?;
    eprintln!();
    print_metrics(&report.metrics, json);
    Ok(())
}

fn print_metrics(m: &bench::Metrics, json: bool) {
    if json {
        println!("{}", serde_json::to_string_pretty(m).unwrap_or_default());
        return;
    }
    let opt = |v: Option<f64>| v.map_or("—".to_owned(), |v| format!("{v:.0}"));
    println!("Latency            {} ms", opt(m.latency_ms));
    println!("Max. velocity      {:.0} RPM", m.max_velocity_rpm);
    println!("Mean accel.        {} RPM/s", opt(m.mean_accel));
    println!("Mean decel.        {:.0} RPM/s", m.mean_decel);
    println!("Max. accel.        {:.0} RPM/s", m.max_accel);
    println!("Time to max accel. {:.0} ms", m.time_to_max_accel_ms);
    println!("Max. decel.        {:.0} RPM/s", m.max_decel);
    println!("Time to max decel. {:.0} ms", m.time_to_max_decel_ms);
    println!("Residual decel.    {:.0} RPM/s", m.residual_decel);
    println!("Estimated SNR      {:.0} dB", m.estimated_snr_db);
    println!("Min. force level   {:.1} %", m.minimum_level_percent);
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cascavel: {e}");
            ExitCode::FAILURE
        }
    }
}
