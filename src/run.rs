use crate::locale::{Catalog, Locale};

pub fn run() -> i32 {
    let locale = Locale::detect_from_environment();
    let catalog = Catalog::global();
    let _ = catalog.message(&locale, "error.socket_taken", &[("name", "?")]);
    0
}
