use std::process::Command;

use satuk::effect::App;

use crate::log;
use crate::state::Satuk;

pub fn is_valid_desktop_id(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate.len() <= 255
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_')
        && !candidate.starts_with('.')
        && !candidate.ends_with('.')
}

pub fn launch(state: &mut Satuk, app: App) {
    let name = app.name().to_string();
    let Some(desktop_id) = state.policy.desktop_file(app) else {
        log::emit(
            "launch",
            &state.clock,
            &[
                ("app", name.clone().as_str()),
                ("status", "no desktop file configured"),
            ],
        );
        return;
    };
    if !is_valid_desktop_id(&desktop_id) {
        log::emit(
            "launch",
            &state.clock,
            &[
                ("app", name.clone().as_str()),
                ("status", "invalid desktop id"),
            ],
        );
        return;
    }
    let mut command = Command::new("gtk-launch");
    command.arg(&desktop_id);
    command.env("WAYLAND_DISPLAY", state.socket_name.clone());
    if let Ok(runtime) = std::env::var("XDG_RUNTIME_DIR") {
        command.env("XDG_RUNTIME_DIR", runtime);
    }
    match command.spawn() {
        Ok(child) => {
            let pid = child.id().to_string();
            log::emit(
                "launch",
                &state.clock,
                &[
                    ("app", name.clone().as_str()),
                    ("desktop", desktop_id.clone().as_str()),
                    ("pid", pid.as_str()),
                ],
            );
        }
        Err(err) => {
            let detail = err.to_string();
            log::emit(
                "launch",
                &state.clock,
                &[
                    ("app", name.clone().as_str()),
                    ("status", "spawn failed"),
                    ("error", detail.as_str()),
                ],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_ids_are_validated() {
        assert!(is_valid_desktop_id("org.gnome.Terminal"));
        assert!(is_valid_desktop_id(
            "org.gnome.Console.desktop".trim_end_matches(".desktop")
        ));
        assert!(!is_valid_desktop_id(""));
        assert!(!is_valid_desktop_id("with space"));
        assert!(!is_valid_desktop_id("with/slash"));
        assert!(!is_valid_desktop_id("../escape"));
        assert!(!is_valid_desktop_id("semicolon;inject"));
    }
}
