#![forbid(unsafe_code)]

pub mod boot;
pub mod input;
pub mod ipc;
pub mod keyboard;
pub mod launch;
pub mod layers;
pub mod locale;
pub mod log;
pub mod map;
pub mod outputs;
pub mod policy;
pub mod render;
pub mod socket;
pub mod state;
pub mod x11;

pub const NAME: &str = "satuk-wayland";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use boot::run;
