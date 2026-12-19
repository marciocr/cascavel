use clap::Parser;
use oversteer_core::WHEELS;

/// Oversteer: steering wheel manager for Linux.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// List the supported wheel models.
    #[arg(long)]
    supported: bool,
}

fn main() {
    let args = Args::parse();
    if args.supported {
        for w in WHEELS {
            println!("{}  {:>4}°  {}", w.id, w.max_range, w.name);
        }
        return;
    }
    println!("Device detection arrives in phase 1. Try --supported.");
}
