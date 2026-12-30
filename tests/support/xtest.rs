use std::thread::sleep;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xtest::ConnectionExt as XtestConnectionExt;
use x11rb::rust_connection::RustConnection;

pub const X_SPACE: u8 = 65;
pub const X_SHIFT_L: u8 = 50;
pub const X_SUPER_L: u8 = 133;
pub const X_LEFT: u8 = 113;
pub const X_Q: u8 = 24;

const KEY_PRESS: u8 = 2;
const KEY_RELEASE: u8 = 3;

pub struct Injector {
    conn: RustConnection,
}

impl Injector {
    pub fn connect(display: &str) -> Injector {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match x11rb::connect(Some(display)) {
                Ok((conn, _)) => return Injector { conn },
                Err(error) if Instant::now() < deadline => {
                    let _ = error;
                    sleep(Duration::from_millis(50));
                }
                Err(error) => panic!("test injector connects to Xvfb {display}: {error}"),
            }
        }
    }

    pub fn fake_key(&self, keycode: u8, press: bool) {
        let event_type = if press { KEY_PRESS } else { KEY_RELEASE };
        let root = self.conn.setup().roots[0].root;
        self.conn
            .xtest_fake_input(event_type, keycode, 0, root, 0, 0, 0)
            .expect("XTEST fake_input");
        self.conn.flush().expect("XTEST flush");
    }

    pub fn chord(&self, modifiers: &[u8], key: u8) {
        for modifier in modifiers {
            self.fake_key(*modifier, true);
            sleep(Duration::from_millis(40));
        }
        self.fake_key(key, true);
        sleep(Duration::from_millis(40));
        self.fake_key(key, false);
        sleep(Duration::from_millis(40));
        for modifier in modifiers.iter().rev() {
            self.fake_key(*modifier, false);
            sleep(Duration::from_millis(40));
        }
    }

    pub fn type_string(&self, keys: &[u8]) -> usize {
        for key in keys {
            self.fake_key(*key, true);
            sleep(Duration::from_millis(30));
            self.fake_key(*key, false);
            sleep(Duration::from_millis(30));
        }
        keys.len()
    }
}
