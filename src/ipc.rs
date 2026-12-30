use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;

use satuk::ipc::{self, IpcError, Server};

use crate::locale::{Catalog, Locale};

pub const OVERRIDE_VAR: &str = "SATUK_SOCKET";
pub const NAMESPACE_VAR: &str = "SATUK_NAMESPACE";

pub enum Binding {
    Ready(Server, PathBuf, OwnedFd),
    Busy(String, PathBuf),
    Unavailable(String, PathBuf),
}

pub fn derive_path(name: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var(OVERRIDE_VAR)
        .ok()
        .filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(path));
    }
    path_from(|variable| std::env::var(variable).ok(), name)
}

fn path_from(env: impl Fn(&str) -> Option<String>, name: &str) -> Option<PathBuf> {
    ipc::socket_path(|variable| match variable {
        NAMESPACE_VAR => match env(variable) {
            Some(value) if !value.is_empty() => Some(value),
            _ => Some(format!("wayland-{name}")),
        },
        other => env(other),
    })
}

pub fn bind(name: &str, catalog: &Catalog, locale: &Locale) -> Binding {
    let Some(path) = derive_path(name) else {
        let message = catalog.message(locale, "error.runtime_dir", &[]);
        return Binding::Unavailable(message, PathBuf::new());
    };
    let shown = path.display().to_string();
    match Server::bind(&path) {
        Ok(server) => match server.as_fd().try_clone_to_owned() {
            Ok(fd) => Binding::Ready(server, path, fd),
            Err(_) => Binding::Unavailable(
                catalog.message(locale, "error.ipc_unavailable", &[("name", &shown)]),
                path,
            ),
        },
        Err(IpcError::Busy(_)) => Binding::Busy(
            catalog.message(locale, "error.ipc_taken", &[("name", &shown)]),
            path,
        ),
        Err(_) => Binding::Unavailable(
            catalog.message(locale, "error.ipc_unavailable", &[("name", &shown)]),
            path,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(table: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            table
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn derived_path_follows_the_core_scheme() {
        let path = path_from(
            env_of(&[
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
                ("WAYLAND_DISPLAY", "wayland-3"),
            ]),
            "wayland-3",
        )
        .expect("runtime dir set");
        assert_eq!(
            path,
            PathBuf::from("/run/user/1000/satuk-desktop/wayland-wayland-3.sock")
        );
    }

    #[test]
    fn namespace_variable_beats_the_wayland_derived_namespace() {
        let path = path_from(
            env_of(&[
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
                ("SATUK_NAMESPACE", "session-1"),
            ]),
            "wayland-3",
        )
        .expect("runtime dir set");
        assert_eq!(
            path,
            PathBuf::from("/run/user/1000/satuk-desktop/session-1.sock")
        );
    }

    #[test]
    fn missing_runtime_dir_yields_no_path() {
        assert!(path_from(env_of(&[]), "wayland-3").is_none());
    }
}
