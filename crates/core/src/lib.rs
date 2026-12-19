//! Oversteer core: everything that talks to the wheel, with no UI.
//!
//! Phase 0 holds the supported-wheel table and axis normalization.
//! Device discovery (udev) and force feedback (evdev) come in phase 1.

pub mod ids;
pub mod normalize;

pub use ids::{find_wheel, UsbId, Wheel, WHEELS};
