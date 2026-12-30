use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;

pub struct Xvfb {
    pub display: u32,
    child: Child,
}

fn pid_in_lock(display: u32) -> Option<u32> {
    let text = std::fs::read_to_string(format!("/tmp/.X{display}-lock")).ok()?;
    text.trim().parse::<u32>().ok()
}

impl Xvfb {
    pub fn start() -> Xvfb {
        for display in 200..280 {
            let socket = format!("/tmp/.X11-unix/X{display}");
            if Path::new(&socket).exists() {
                continue;
            }
            let mut child = match Command::new("Xvfb")
                .arg(format!(":{display}"))
                .arg("-screen")
                .arg("0")
                .arg("1366x768x24")
                .arg("-nolisten")
                .arg("tcp")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => child,
                Err(_) => continue,
            };
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut connected = false;
            while Instant::now() < deadline {
                if child
                    .try_wait()
                    .map(|status| status.is_some())
                    .unwrap_or(true)
                {
                    break;
                }
                if Path::new(&socket).exists()
                    && x11rb::connect(Some(&format!(":{display}"))).is_ok()
                {
                    std::thread::sleep(Duration::from_millis(200));
                    if child
                        .try_wait()
                        .map(|status| status.is_some())
                        .unwrap_or(true)
                    {
                        break;
                    }
                    connected = true;
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            if connected && pid_in_lock(display) == Some(child.id()) {
                return Xvfb { display, child };
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        panic!("no free display found for Xvfb");
    }

    pub fn env_display(&self) -> String {
        format!(":{}", self.display)
    }
}

impl Drop for Xvfb {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if pid_in_lock(self.display) == Some(self.child.id()) {
            let socket = format!("/tmp/.X11-unix/X{}", self.display);
            let _ = std::fs::remove_file(&socket);
            let lock = format!("/tmp/.X{}-lock", self.display);
            let _ = std::fs::remove_file(&lock);
        }
    }
}
