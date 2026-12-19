//! Oversteer core: everything that talks to the wheel, with no UI.

pub mod device;
pub mod ids;
pub mod manager;
pub mod normalize;

pub use device::{spawn_reader, Control, FfCaps, InputState, Reader};
pub use ids::{find_wheel, UsbId, Wheel, WHEELS};
pub use manager::{list_wheels, WheelInfo};
