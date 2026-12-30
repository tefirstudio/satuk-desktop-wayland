#![forbid(unsafe_code)]

pub mod locale;
pub mod log;
pub mod run;

pub const NAME: &str = "satuk-wayland";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
