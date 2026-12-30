use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Xvfb {
    pub display: u32,
    child: Child,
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
            while Instant::now() < deadline {
                if Path::new(&socket).exists() {
                    std::thread::sleep(Duration::from_millis(200));
                    return Xvfb { display, child };
                }
                if child
                    .try_wait()
                    .map(|status| status.is_some())
                    .unwrap_or(true)
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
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
        let socket = format!("/tmp/.X11-unix/X{}", self.display);
        let _ = std::fs::remove_file(&socket);
        let lock = format!("/tmp/.X{}-lock", self.display);
        let _ = std::fs::remove_file(&lock);
    }
}
