use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;

use super::jsonlog;

pub struct Compositor {
    pub child: Child,
    pub socket_name: String,
    pub runtime: PathBuf,
    log: Arc<Mutex<Vec<String>>>,
}

impl Compositor {
    pub fn start(display: String, socket_name: String, runtime: PathBuf) -> Compositor {
        Compositor::start_with(display, socket_name, runtime, &[])
    }

    pub fn start_with(
        display: String,
        socket_name: String,
        runtime: PathBuf,
        variables: &[(&str, String)],
    ) -> Compositor {
        let exe = env!("CARGO_BIN_EXE_satuk-wayland");
        let mut child = Command::new(exe);
        child
            .env("DISPLAY", display)
            .env("WAYLAND_DISPLAY", &socket_name)
            .env("XDG_RUNTIME_DIR", &runtime);
        for (name, value) in variables {
            child.env(name, value);
        }
        let mut child = child
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("compositor spawns");
        let log = Arc::new(Mutex::new(Vec::new()));
        let reader_log = Arc::clone(&log);
        let stderr = child.stderr.take().expect("compositor stderr");
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                reader_log.lock().expect("log lock").push(line);
            }
        });
        super::share_log(Arc::clone(&log));
        super::share_log(Arc::clone(&log));
        let compositor = Compositor {
            child,
            socket_name,
            runtime,
            log,
        };
        assert!(
            compositor.wait_log("socket_ready", 20),
            "compositor reports socket_ready, saw: {:?}",
            compositor.lines()
        );
        compositor
    }

    pub fn wait_log(&self, event: &str, seconds: u64) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            {
                let log = self.log.lock().expect("log lock");
                if log
                    .iter()
                    .any(|line| jsonlog::event_of(line).as_deref() == Some(event))
                {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.log.lock().expect("log lock").clone()
    }

    pub fn terminate(&mut self) -> i32 {
        let pid = Pid::from_raw(self.child.id() as i32);
        kill(pid, Signal::SIGTERM).expect("SIGTERM delivered");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    return status.code().unwrap_or(-1);
                }
                Ok(None) => {}
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                let _ = self.child.wait();
                panic!("compositor did not exit after SIGTERM");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        -1
    }

    pub fn socket_path(&self) -> PathBuf {
        self.runtime.join(&self.socket_name)
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(self.socket_path());
    }
}
