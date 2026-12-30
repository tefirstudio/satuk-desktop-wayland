mod support;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use support::compositor::Compositor;
use support::unique_runtime;
use support::xtest::{Injector, X_LEFT, X_Q, X_SPACE};
use support::xvfb::Xvfb;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::{self, WlShmPool};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_registry, wl_surface::WlSurface};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};
use xkbcommon::xkb;

const SPACE_KEYSYM: u32 = 0x0020;
const Q_KEYSYM: u32 = 0x0071;
const LEFT_KEYSYM: u32 = 0xff51;

#[derive(Default)]
struct ClientState {
    keymap: Option<(Vec<u8>, u32)>,
    enters: u32,
    keys: Vec<(u32, u32)>,
    toplevel_configure: Option<(i32, i32)>,
    toplevel_serial: Option<u32>,
}

struct ClientApp {
    queue: wayland_client::EventQueue<ClientState>,
    qh: QueueHandle<ClientState>,
    state: ClientState,
    runtime: std::path::PathBuf,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    wm_base: Option<XdgWmBase>,
    surface: Option<WlSurface>,
    xdg_surface: Option<XdgSurface>,
    toplevel: Option<XdgToplevel>,
}

impl ClientApp {
    fn connect(socket_path: std::path::PathBuf, runtime: std::path::PathBuf) -> ClientApp {
        let stream = UnixStream::connect(socket_path).expect("client connects to the compositor");
        let conn = Connection::from_socket(stream).expect("connection becomes wayland client");
        let (globals, queue) =
            registry_queue_init::<ClientState>(&conn).expect("registry initialized");
        let qh = queue.handle();
        let compositor = globals
            .bind::<WlCompositor, _, _>(&qh, 4..=6, ())
            .expect("bind wl_compositor");
        let shm = globals
            .bind::<WlShm, _, _>(&qh, 1..=2, ())
            .expect("bind wl_shm");
        let wm_base = globals
            .bind::<XdgWmBase, _, _>(&qh, 1..=6, ())
            .expect("bind xdg_wm_base");
        let _seat = globals
            .bind::<WlSeat, _, _>(&qh, 1..=1, ())
            .expect("bind wl_seat version 1");
        ClientApp {
            queue,
            qh,
            state: ClientState::default(),
            runtime,
            compositor: Some(compositor),
            shm: Some(shm),
            wm_base: Some(wm_base),
            surface: None,
            xdg_surface: None,
            toplevel: None,
        }
    }

    fn roundtrip(&mut self) {
        self.queue
            .roundtrip(&mut self.state)
            .expect("client roundtrip");
    }

    fn pump(&mut self, until: impl Fn(&ClientState) -> bool, seconds: u64) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            self.queue
                .dispatch_pending(&mut self.state)
                .expect("client dispatch");
            if until(&self.state) {
                self.roundtrip();
                return;
            }
            assert!(
                Instant::now() < deadline,
                "client timed out waiting for the compositor"
            );
            self.roundtrip();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn create_toplevel(&mut self) {
        let compositor = self.compositor.clone().expect("compositor bound");
        let wm_base = self.wm_base.clone().expect("wm base bound");
        let surface = compositor.create_surface(&self.qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, &self.qh, ());
        let toplevel = xdg_surface.get_toplevel(&self.qh, ());
        toplevel.set_title("keymap test".to_string());
        surface.commit();
        self.surface = Some(surface);
        self.xdg_surface = Some(xdg_surface);
        self.toplevel = Some(toplevel);
        self.roundtrip();
    }

    fn draw(&mut self, color: u32) {
        let (width, height) = self
            .state
            .toplevel_configure
            .filter(|size| size.0 > 0 && size.1 > 0)
            .unwrap_or((320, 240));
        let serial = self.state.toplevel_serial.expect("configure serial seen");
        let xdg_surface = self.xdg_surface.clone().expect("xdg surface alive");
        xdg_surface.ack_configure(serial);
        let buffer = self.make_buffer(width, height, color);
        let surface = self.surface.clone().expect("surface alive");
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, width, height);
        surface.commit();
        self.roundtrip();
    }

    fn make_buffer(&mut self, width: i32, height: i32, color: u32) -> WlBuffer {
        let shm = self.shm.clone().expect("shm bound");
        let stride = width as usize * 4;
        let size = stride * height as usize;
        let path = self
            .runtime
            .join(format!("keymap-buffer-{}-{size}", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .expect("create buffer file");
        let pixel = color.to_be_bytes();
        let mut row = Vec::with_capacity(stride);
        for _ in 0..width as usize {
            row.extend_from_slice(&pixel);
        }
        for _ in 0..height as usize {
            file.write_all(&row).expect("write buffer row");
        }
        file.flush().expect("flush buffer file");
        file.seek(SeekFrom::Start(0)).expect("rewind buffer file");
        let pool = shm.create_pool(file.as_fd(), size as i32, &self.qh, ());
        let buffer = pool.create_buffer(
            0,
            width,
            height,
            stride as i32,
            wl_shm::Format::Argb8888,
            &self.qh,
            (),
        );
        let _ = std::fs::remove_file(&path);
        buffer
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for ClientState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCompositor, ()> for ClientState {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: wayland_client::protocol::wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShm, ()> for ClientState {
    fn event(
        _: &mut Self,
        _: &WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShmPool, ()> for ClientState {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlBuffer, ()> for ClientState {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for ClientState {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: wayland_client::protocol::wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for ClientState {
    fn event(
        _state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event {
            let Ok(capabilities) = capabilities.into_result() else {
                return;
            };
            if capabilities.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, ());
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for ClientState {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { format, fd, size } => {
                if matches!(format.into_result(), Ok(wl_keyboard::KeymapFormat::XkbV1)) {
                    let mut file = File::from(fd);
                    let mut buffer = vec![0u8; size as usize];
                    let read = file.read(&mut buffer).expect("single read of the keymap");
                    buffer.truncate(read);
                    state.keymap = Some((buffer, size));
                }
            }
            wl_keyboard::Event::Enter { .. } => state.enters += 1,
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let pressed = matches!(key_state.into_result(), Ok(wl_keyboard::KeyState::Pressed));
                state.keys.push((key, u32::from(pressed)));
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgWmBase, ()> for ClientState {
    fn event(
        _: &mut Self,
        wm_base: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for ClientState {
    fn event(
        state: &mut Self,
        _: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            state.toplevel_serial = Some(serial);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for ClientState {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event {
            state.toplevel_configure = Some((width, height));
        }
    }
}

#[test]
fn legacy_client_reads_repairs_and_translates_the_keymap() {
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("keymap");
    let socket_name = format!("wayland-keymap-{}", std::process::id());
    let mut compositor =
        Compositor::start(xvfb.env_display(), socket_name.clone(), runtime.clone());

    let mut app = ClientApp::connect(compositor.socket_path(), runtime.clone());
    app.create_toplevel();
    app.pump(
        |state| state.toplevel_configure.is_some() && state.toplevel_serial.is_some(),
        15,
    );
    app.draw(0xff222222);
    app.pump(|state| state.keymap.is_some() && state.enters > 0, 15);

    let (bytes, wire_size) = app.state.keymap.clone().expect("keymap received");
    assert_eq!(
        bytes.len(),
        wire_size as usize,
        "a single read must return the full keymap of {wire_size} bytes"
    );
    assert!(
        bytes.last() == Some(&0),
        "the keymap must be nul terminated"
    );
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .expect("nul terminator inside the keymap");
    let text = String::from_utf8(bytes[..end].to_vec()).expect("keymap is utf8");
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_string(
        &context,
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    );
    let keymap = keymap.expect("the compositor keymap parses with zero errors");

    assert!(
        compositor
            .lines()
            .iter()
            .any(|line| line.contains("keymap_repaired")),
        "the compositor must log the legacy keymap repair: {:?}",
        compositor.lines()
    );

    let mut xkb_state = xkb::State::new(&keymap);
    let injector = Injector::connect(&xvfb.env_display());
    injector.fake_key(X_Q, true);
    injector.fake_key(X_Q, false);
    injector.fake_key(X_SPACE, true);
    injector.fake_key(X_SPACE, false);
    injector.fake_key(X_LEFT, true);
    injector.fake_key(X_LEFT, false);
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.state.keys.len() < 6 {
        app.roundtrip();
        assert!(
            Instant::now() < deadline,
            "client never received all injected keys: {:?}",
            app.state.keys
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut translated = Vec::new();
    for (key, pressed) in app.state.keys.clone() {
        let keycode = xkb::Keycode::new(key + 8);
        let direction = if pressed == 1 {
            xkb::KeyDirection::Down
        } else {
            xkb::KeyDirection::Up
        };
        xkb_state.update_key(keycode, direction);
        translated.push((xkb_state.key_get_one_sym(keycode).raw(), pressed));
    }
    translated.sort_unstable();
    let mut expected = vec![
        (Q_KEYSYM, 1),
        (Q_KEYSYM, 0),
        (SPACE_KEYSYM, 1),
        (SPACE_KEYSYM, 0),
        (LEFT_KEYSYM, 1),
        (LEFT_KEYSYM, 0),
    ];
    expected.sort_unstable();
    assert_eq!(translated, expected);

    compositor.terminate();
    support::cleanup_runtime(&runtime);
}

#[test]
fn configured_rmlvo_serializes_and_reparses_outside_the_compositor() {
    let config = satukwayland::keyboard::configured();
    let text = satukwayland::keyboard::serialize(&config)
        .expect("the configured rmlvo compiles outside the compositor");
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let reparsed = xkb::Keymap::new_from_string(
        &context,
        text,
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    );
    assert!(
        reparsed.is_some(),
        "the serialized keymap must reparse outside the compositor"
    );
}
