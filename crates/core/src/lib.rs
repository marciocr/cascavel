//! Oversteer core: everything that talks to the wheel, with no UI.

pub mod bench;
pub mod device;
pub mod ids;
pub mod manager;
pub mod normalize;
pub mod profile;
pub mod settings;

pub use device::{spawn_reader, Control, FfCaps, InputState, Reader};
pub use ids::{find_wheel, UsbId, Wheel, WHEELS};
pub use manager::{list_wheels, WheelInfo};
pub use profile::{AppPrefs, Profile, Store};
pub use settings::{apply, ApplyReport};
