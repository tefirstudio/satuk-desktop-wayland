use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;

use smithay::input::keyboard::XkbConfig;
use xkbcommon::xkb;

pub const RULES: &str = "evdev";
pub const FALLBACK_RULES: &str = "base";
pub const MODEL: &str = "pc105";
pub const LAYOUT: &str = "us";
pub const VARIANT: &str = "";

const PROC_SELF_FD: &str = "/proc/self/fd";
const DELETED_SUFFIX: &str = " (deleted)";
const MAX_KEYMAP_FILE: usize = 4 * 1024 * 1024;

pub fn configured() -> XkbConfig<'static> {
    XkbConfig {
        rules: RULES,
        model: MODEL,
        layout: LAYOUT,
        variant: VARIANT,
        options: None,
    }
}

pub fn fallback() -> XkbConfig<'static> {
    XkbConfig {
        rules: FALLBACK_RULES,
        model: MODEL,
        layout: LAYOUT,
        variant: VARIANT,
        options: None,
    }
}

pub fn describe(config: &XkbConfig) -> Vec<(&'static str, String)> {
    vec![
        ("rules", config.rules.to_string()),
        ("model", config.model.to_string()),
        ("layout", config.layout.to_string()),
        ("variant", config.variant.to_string()),
    ]
}

pub fn compiles(config: &XkbConfig) -> bool {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::Keymap::new_from_names(
        &context,
        config.rules,
        config.model,
        config.layout,
        config.variant,
        config.options.clone(),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .is_some()
}

pub fn serialize(config: &XkbConfig) -> Option<String> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_names(
        &context,
        config.rules,
        config.model,
        config.layout,
        config.variant,
        config.options.clone(),
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )?;
    Some(keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1))
}

pub fn repair_outgoing(runtime: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(PROC_SELF_FD) else {
        return 0;
    };
    let mut repaired = 0;
    for entry in entries.flatten() {
        let Ok(target) = std::fs::read_link(entry.path()) else {
            continue;
        };
        let text = target.to_string_lossy();
        if !target.starts_with(runtime) || !text.ends_with(DELETED_SUFFIX) {
            continue;
        }
        if repair_file(&entry.path()) {
            repaired += 1;
        }
    }
    repaired
}

fn repair_file(path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
        return false;
    };
    let Ok(metadata) = file.metadata() else {
        return false;
    };
    let size = metadata.len() as usize;
    if size == 0 || size > MAX_KEYMAP_FILE {
        return false;
    }
    let mut content = vec![0u8; size];
    if read_exact_at(&file, &mut content, 0).is_err() {
        return false;
    }
    file.write_all_at(&content, size as u64).is_ok()
}

fn read_exact_at(file: &File, mut buffer: &mut [u8], mut offset: u64) -> io::Result<()> {
    while !buffer.is_empty() {
        let read = file.read_at(buffer, offset)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer = &mut buffer[read..];
        offset += read as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn configured_and_fallback_rmlvo_roundtrip() {
        for config in [configured(), fallback()] {
            assert!(compiles(&config), "rules {} must compile", config.rules);
            let text = serialize(&config).expect("keymap serializes");
            let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
            let reparsed = xkb::Keymap::new_from_string(
                &context,
                text,
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            );
            assert!(
                reparsed.is_some(),
                "the serialized keymap must reparse for rules {}",
                config.rules
            );
        }
    }

    #[test]
    fn repair_outgoing_ignores_paths_outside_runtime() {
        let runtime = std::env::temp_dir().join("satuk-keyboard-no-such-dir");
        assert_eq!(repair_outgoing(&runtime), 0);
    }

    #[test]
    fn describe_lists_rmlvo_names() {
        let fields = describe(&configured());
        let names: Vec<&str> = fields.iter().map(|field| field.0).collect();
        assert_eq!(names, vec!["rules", "model", "layout", "variant"]);
    }

    #[test]
    fn runtime_paths_compare_by_components() {
        let base = std::env::temp_dir();
        let runtime: PathBuf = base.join("satuk-check");
        let inside = runtime.join("#123 (deleted)");
        let outside = base.join("satuk-check-other").join("#123 (deleted)");
        assert!(inside.starts_with(&runtime));
        assert!(!outside.starts_with(&runtime));
    }
}
