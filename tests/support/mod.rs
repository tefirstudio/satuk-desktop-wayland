pub mod client;
pub mod compositor;
pub mod jsonlog;
pub mod xtest;
pub mod xvfb;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub fn unique_runtime(name: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!(
        "satuk-{}-{}-{}",
        name,
        std::process::id(),
        unique
    ));
    std::fs::create_dir_all(&path).expect("create runtime dir");
    path
}

pub fn cleanup_runtime(path: &PathBuf) {
    let _ = std::fs::remove_dir_all(path);
}

static LOG_SINK: std::sync::OnceLock<Arc<Mutex<Vec<String>>>> = std::sync::OnceLock::new();

pub fn install_log_hook() {
    std::panic::set_hook(Box::new(|info| {
        eprintln!("test panic: {info}");
        if let Some(log) = LOG_SINK.get() {
            let lines = log.lock().expect("log lock");
            eprintln!("compositor log: {lines:?}");
        }
    }));
}

pub fn share_log(log: Arc<Mutex<Vec<String>>>) {
    let _ = LOG_SINK.set(log);
}
