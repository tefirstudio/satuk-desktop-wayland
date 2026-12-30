use std::io::Write;
use std::time::Instant;

use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    start: Instant,
}

impl Clock {
    pub fn new() -> Clock {
        Clock {
            start: Instant::now(),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
}

impl Default for Clock {
    fn default() -> Clock {
        Clock::new()
    }
}

pub fn emit<S: AsRef<str> + std::fmt::Display>(event: &str, clock: &Clock, fields: &[(&str, S)]) {
    let mut record = serde_json::json!({
        "ts": clock.elapsed_ms(),
        "event": event,
    });
    if let Some(object) = record.as_object_mut() {
        for (name, value) in fields {
            object.insert((*name).to_string(), Value::from((*value).to_string()));
        }
    }
    let line = record.to_string();
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}

pub fn emit_value(event: &str, clock: &Clock, value: Value) {
    let record = serde_json::json!({
        "ts": clock.elapsed_ms(),
        "event": event,
        "data": value,
    });
    let line = record.to_string();
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}
