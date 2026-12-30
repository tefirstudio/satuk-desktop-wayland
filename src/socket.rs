use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

pub const DEFAULT_SOCKET: &str = "wayland-1";

#[derive(Debug)]
pub enum SocketError {
    RuntimeDir(String),
    Taken(String),
    Io(String, io::Error),
}

impl SocketError {
    pub fn key(&self) -> &'static str {
        match self {
            SocketError::RuntimeDir(_) => "error.runtime_dir",
            SocketError::Taken(_) => "error.socket_taken",
            SocketError::Io(_, _) => "error.socket_io",
        }
    }

    pub fn name(&self) -> String {
        match self {
            SocketError::RuntimeDir(text) | SocketError::Taken(text) | SocketError::Io(text, _) => {
                text.clone()
            }
        }
    }
}

pub fn runtime_dir() -> Result<PathBuf, SocketError> {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(value) if !value.is_empty() => {
            let path = PathBuf::from(value);
            if path.is_dir() {
                Ok(path)
            } else {
                Err(SocketError::RuntimeDir(path.display().to_string()))
            }
        }
        _ => Err(SocketError::RuntimeDir(String::new())),
    }
}

pub fn socket_path(name: &str) -> Result<PathBuf, SocketError> {
    let dir = runtime_dir()?;
    Ok(dir.join(name))
}

pub fn prepare(name: &str) -> Result<PathBuf, SocketError> {
    let path = socket_path(name)?;
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err(SocketError::Taken(name.to_string()));
        }
        std::fs::remove_file(&path)
            .map_err(|err| SocketError::Io(path.display().to_string(), err))?;
    }
    Ok(path)
}

pub fn finalize(path: &PathBuf) -> Result<(), SocketError> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|err| SocketError::Io(path.display().to_string(), err))
}

pub struct SocketCleanup {
    path: PathBuf,
}

impl SocketCleanup {
    pub fn new(path: PathBuf) -> SocketCleanup {
        SocketCleanup { path }
    }
}

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub const INTERNAL_SOCKET_VAR: &str = "SATUK_WAYLAND_SOCKET";

pub fn default_name() -> String {
    default_name_from(|name| std::env::var(name).ok())
}

pub fn default_name_from(lookup: impl Fn(&str) -> Option<String>) -> String {
    if let Some(value) = lookup(INTERNAL_SOCKET_VAR) {
        if !value.is_empty() {
            return value;
        }
    }
    match lookup("WAYLAND_DISPLAY") {
        Some(value) if !value.is_empty() => value,
        _ => DEFAULT_SOCKET.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_name_honors_environment() {
        assert_eq!(
            default_name_from(|name| match name {
                "WAYLAND_DISPLAY" => Some("wayland-9".to_string()),
                _ => None,
            }),
            "wayland-9"
        );
        assert_eq!(default_name_from(|_| None), DEFAULT_SOCKET);
    }
}
