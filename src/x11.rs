use std::error::Error;
use std::os::fd::{AsFd, OwnedFd};

use smithay::backend::input::{ButtonState, KeyState};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt as XProtoConnectionExt;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, CreateGCAux, CreateWindowAux, EventMask, Gcontext, ImageFormat, InputFocus,
    Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperConnectionExt;

pub const WINDOW_TITLE: &str = "satuk-wayland";

pub enum WindowEvent {
    Key { code: u32, state: KeyState },
    Motion { x: f64, y: f64 },
    Button { code: u32, state: ButtonState },
    Axis { vertical: f64 },
    Damage,
    Close,
}

pub struct X11Window {
    conn: RustConnection,
    window: Window,
    gc: Gcontext,
    delete_atom: Atom,
    width: i32,
    height: i32,
}

const EVDEV_BTN_LEFT: u32 = 0x110;
const EVDEV_BTN_RIGHT: u32 = 0x111;
const EVDEV_BTN_MIDDLE: u32 = 0x112;

fn evdev_button(detail: u8) -> u32 {
    match detail {
        1 => EVDEV_BTN_LEFT,
        3 => EVDEV_BTN_RIGHT,
        2 => EVDEV_BTN_MIDDLE,
        _ => EVDEV_BTN_LEFT,
    }
}

impl X11Window {
    pub fn new(width: i32, height: i32) -> Result<X11Window, Box<dyn Error>> {
        let (conn, screen_index) = x11rb::connect(None)?;
        let screen = &conn.setup().roots[screen_index];
        let window = conn.generate_id()?;
        let values = CreateWindowAux::new()
            .background_pixel(screen.white_pixel)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::STRUCTURE_NOTIFY
                    | EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION
                    | EventMask::FOCUS_CHANGE,
            );
        conn.create_window(
            screen.root_depth,
            window,
            screen.root,
            0,
            0,
            width as u16,
            height as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &values,
        )?;
        let gc = conn.generate_id()?;
        conn.create_gc(
            gc,
            window,
            &CreateGCAux::new().foreground(screen.black_pixel),
        )?;
        let wm_protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
        let wm_delete = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
        conn.change_property32(
            x11rb::protocol::xproto::PropMode::REPLACE,
            window,
            wm_protocols,
            AtomEnum::ATOM,
            &[wm_delete],
        )?;
        conn.change_property8(
            x11rb::protocol::xproto::PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            WINDOW_TITLE.as_bytes(),
        )?;
        conn.map_window(window)?;
        conn.set_input_focus(InputFocus::PARENT, window, 0u32)?;
        conn.flush()?;
        Ok(X11Window {
            conn,
            window,
            gc,
            delete_atom: wm_delete,
            width,
            height,
        })
    }

    pub fn refocus(&self) -> Result<(), Box<dyn Error>> {
        self.conn
            .set_input_focus(InputFocus::PARENT, self.window, 0u32)?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    pub fn fd(&self) -> Result<OwnedFd, Box<dyn Error>> {
        let stream = self.conn.stream();
        let owned = stream.as_fd().try_clone_to_owned()?;
        Ok(owned)
    }

    pub fn drain_events(&mut self) -> Result<Vec<WindowEvent>, Box<dyn Error>> {
        let mut events = Vec::new();
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                x11rb::protocol::Event::KeyPress(press) => {
                    events.push(WindowEvent::Key {
                        code: press.detail as u32,
                        state: KeyState::Pressed,
                    });
                }
                x11rb::protocol::Event::KeyRelease(release) => {
                    events.push(WindowEvent::Key {
                        code: release.detail as u32,
                        state: KeyState::Released,
                    });
                }
                x11rb::protocol::Event::MotionNotify(motion) => {
                    events.push(WindowEvent::Motion {
                        x: motion.event_x as f64,
                        y: motion.event_y as f64,
                    });
                }
                x11rb::protocol::Event::ButtonPress(press) => match press.detail {
                    4 => events.push(WindowEvent::Axis { vertical: -1.0 }),
                    5 => events.push(WindowEvent::Axis { vertical: 1.0 }),
                    detail => events.push(WindowEvent::Button {
                        code: evdev_button(detail),
                        state: ButtonState::Pressed,
                    }),
                },
                x11rb::protocol::Event::ButtonRelease(release) => {
                    if release.detail <= 3 {
                        events.push(WindowEvent::Button {
                            code: evdev_button(release.detail),
                            state: ButtonState::Released,
                        });
                    }
                }
                x11rb::protocol::Event::Expose(_) => {
                    events.push(WindowEvent::Damage);
                }
                x11rb::protocol::Event::ClientMessage(message)
                    if message.type_ == self.delete_atom
                        && message.data.as_data32()[0] == self.delete_atom =>
                {
                    events.push(WindowEvent::Close);
                }
                _ => {}
            }
        }
        self.conn.flush()?;
        Ok(events)
    }

    pub fn present(&mut self, data: &[u8]) -> Result<(), Box<dyn Error>> {
        self.conn.put_image(
            ImageFormat::Z_PIXMAP,
            self.window,
            self.gc,
            self.width as u16,
            self.height as u16,
            0,
            0,
            0,
            24,
            data,
        )?;
        self.conn.flush()?;
        Ok(())
    }
}
