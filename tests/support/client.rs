use std::io::{Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_keyboard::WlKeyboard;
use wayland_client::protocol::{
    wl_buffer,
    wl_compositor::WlCompositor,
    wl_keyboard,
    wl_output::WlOutput,
    wl_registry,
    wl_seat::{self, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::{self, WlShmPool},
    wl_surface::{self, WlSurface},
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, ZwlrLayerSurfaceV1},
};

pub struct Client {
    pub conn: Connection,
    pub queue: wayland_client::EventQueue<State>,
    pub qh: QueueHandle<State>,
    pub state: State,
    pub runtime: PathBuf,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    seat: Option<WlSeat>,
    wm_base: Option<XdgWmBase>,
    layer_shell: Option<ZwlrLayerShellV1>,
    surface: Option<WlSurface>,
    xdg_surface: Option<XdgSurface>,
    toplevel: Option<XdgToplevel>,
    layer_surface: Option<WlSurface>,
    layer: Option<ZwlrLayerSurfaceV1>,
}

pub struct State {
    pub toplevel_configure: Option<(i32, i32)>,
    pub layer_configure: Option<(i32, i32)>,
    pub layer_serial: Option<u32>,
    pub toplevel_serial: Option<u32>,
    pub keyboard_enters: u32,
    pub keyboard_leaves: u32,
    pub keys: Vec<(u32, u32)>,
    pub close_requested: bool,
}

impl State {
    fn new() -> State {
        State {
            toplevel_configure: None,
            layer_configure: None,
            layer_serial: None,
            toplevel_serial: None,
            keyboard_enters: 0,
            keyboard_leaves: 0,
            keys: Vec::new(),
            close_requested: false,
        }
    }
}

impl Client {
    pub fn connect(socket_path: PathBuf, runtime: PathBuf) -> Client {
        let stream = std::os::unix::net::UnixStream::connect(&socket_path)
            .expect("client connects to the compositor socket");
        let conn = Connection::from_socket(stream).expect("connection becomes wayland client");
        let (globals, queue) = registry_queue_init::<State>(&conn).expect("registry initialized");
        let qh = queue.handle();
        let mut client = Client {
            conn,
            queue,
            qh,
            state: State::new(),
            runtime,
            compositor: None,
            shm: None,
            seat: None,
            wm_base: None,
            layer_shell: None,
            surface: None,
            xdg_surface: None,
            toplevel: None,
            layer_surface: None,
            layer: None,
        };
        client.bind_globals(&globals);
        client.roundtrip();
        client.roundtrip();
        assert!(client.compositor.is_some(), "wl_compositor advertised");
        assert!(client.shm.is_some(), "wl_shm advertised");
        assert!(client.seat.is_some(), "wl_seat advertised");
        assert!(client.wm_base.is_some(), "xdg_wm_base advertised");
        assert!(
            client.layer_shell.is_some(),
            "zwlr_layer_shell_v1 advertised"
        );
        client
    }

    fn bind_globals(&mut self, globals: &GlobalList) {
        if self.compositor.is_none() {
            let compositor = globals
                .bind::<WlCompositor, _, _>(&self.qh, 4..=6, ())
                .expect("bind wl_compositor");
            self.compositor = Some(compositor);
        }
        if self.shm.is_none() {
            let shm = globals
                .bind::<WlShm, _, _>(&self.qh, 1..=2, ())
                .expect("bind wl_shm");
            self.shm = Some(shm);
        }
        if self.seat.is_none() {
            let seat = globals
                .bind::<WlSeat, _, _>(&self.qh, 1..=8, ())
                .expect("bind wl_seat");
            self.seat = Some(seat);
        }
        if self.wm_base.is_none() {
            let wm_base = globals
                .bind::<XdgWmBase, _, _>(&self.qh, 1..=6, ())
                .expect("bind xdg_wm_base");
            self.wm_base = Some(wm_base);
        }
        if self.layer_shell.is_none()
            && let Ok(layer_shell) = globals.bind::<ZwlrLayerShellV1, _, _>(&self.qh, 1..=5, ())
        {
            self.layer_shell = Some(layer_shell);
        }
    }

    pub fn roundtrip(&mut self) {
        self.queue
            .roundtrip(&mut self.state)
            .expect("client roundtrip");
        self.queue.flush().expect("client flush");
    }

    pub fn pump(&mut self, until: impl Fn(&State) -> bool, seconds: u64) {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            self.queue
                .dispatch_pending(&mut self.state)
                .expect("client dispatch");
            if until(&self.state) {
                self.roundtrip();
                return;
            }
            if Instant::now() >= deadline {
                panic!("client timed out waiting for the compositor");
            }
            self.roundtrip();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn enable_keyboard(&mut self) {
        let seat = self.seat.clone().expect("seat bound");
        seat.get_keyboard(&self.qh, ());
        self.roundtrip();
    }

    pub fn create_toplevel(&mut self, title: &str, app_id: &str) {
        let compositor = self.compositor.clone().expect("compositor bound");
        let wm_base = self.wm_base.clone().expect("xdg_wm_base bound");
        let surface = compositor.create_surface(&self.qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, &self.qh, ());
        let toplevel = xdg_surface.get_toplevel(&self.qh, ());
        toplevel.set_title(title.to_string());
        toplevel.set_app_id(app_id.to_string());
        surface.commit();
        self.surface = Some(surface);
        self.xdg_surface = Some(xdg_surface);
        self.toplevel = Some(toplevel);
        self.roundtrip();
    }

    pub fn wait_toplevel_configure(&mut self, seconds: u64) -> (i32, i32) {
        self.pump(
            |state| state.toplevel_configure.is_some() && state.toplevel_serial.is_some(),
            seconds,
        );
        self.state.toplevel_configure.expect("toplevel configured")
    }

    pub fn draw_toplevel(&mut self, color: u32) {
        let configured = self.state.toplevel_configure.expect("toplevel configured");
        let (width, height) = if configured.0 <= 0 || configured.1 <= 0 {
            (320, 240)
        } else {
            configured
        };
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

    pub fn layer_surface(&mut self, width: i32, height: i32) {
        let compositor = self.compositor.clone().expect("compositor bound");
        let layer_shell = self.layer_shell.clone().expect("layer shell advertised");
        let surface = compositor.create_surface(&self.qh, ());
        let layer = layer_shell.get_layer_surface(
            &surface,
            None::<&WlOutput>,
            zwlr_layer_shell_v1::Layer::Top,
            "satuk-test".to_string(),
            &self.qh,
            (),
        );
        layer.set_anchor(Anchor::Top | Anchor::Left | Anchor::Right);
        layer.set_exclusive_zone(32);
        layer.set_size(width as u32, height as u32);
        surface.commit();
        self.layer_surface = Some(surface);
        self.layer = Some(layer);
        self.roundtrip();
    }

    pub fn wait_layer_configure(&mut self, seconds: u64) -> (i32, i32) {
        self.pump(
            |state| state.layer_configure.is_some() && state.layer_serial.is_some(),
            seconds,
        );
        self.state.layer_configure.expect("layer configured")
    }

    pub fn draw_layer(&mut self, color: u32) {
        let (width, height) = self.state.layer_configure.expect("layer configured");
        let serial = self.state.layer_serial.expect("layer serial seen");
        let layer = self.layer.clone().expect("layer alive");
        layer.ack_configure(serial);
        let buffer = self.make_buffer(width, height, color);
        let surface = self.layer_surface.clone().expect("layer surface alive");
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, width, height);
        surface.commit();
        self.roundtrip();
    }

    pub fn destroy_toplevel(&mut self) {
        if let Some(toplevel) = self.toplevel.take() {
            toplevel.destroy();
        }
        if let Some(xdg_surface) = self.xdg_surface.take() {
            xdg_surface.destroy();
        }
        if let Some(surface) = self.surface.take() {
            surface.destroy();
        }
        self.roundtrip();
    }

    pub fn destroy_layer(&mut self) {
        if let Some(layer) = self.layer.take() {
            layer.destroy();
        }
        if let Some(surface) = self.layer_surface.take() {
            surface.destroy();
        }
        self.roundtrip();
    }

    fn make_buffer(&mut self, width: i32, height: i32, color: u32) -> WlBuffer {
        let shm = self.shm.clone().expect("wl_shm bound");
        let stride = width as usize * 4;
        let size = stride * height as usize;
        let path = self
            .runtime
            .join(format!("client-buffer-{}-{size}", std::process::id()));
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

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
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

impl Dispatch<WlCompositor, ()> for State {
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

impl Dispatch<WlShm, ()> for State {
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

impl Dispatch<WlShmPool, ()> for State {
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

impl Dispatch<WlBuffer, ()> for State {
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

impl Dispatch<WlSurface, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap { .. } => {}
            wl_keyboard::Event::Enter { .. } => {
                state.keyboard_enters += 1;
            }
            wl_keyboard::Event::Leave { .. } => {
                state.keyboard_leaves += 1;
            }
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let pressed = key_state == WEnum::Value(wl_keyboard::KeyState::Pressed);
                state.keys.push((key, if pressed { 1 } else { 0 }));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlOutput,
        _: wayland_client::protocol::wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for State {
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

impl Dispatch<XdgSurface, ()> for State {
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

impl Dispatch<XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                state.toplevel_configure = Some((width, height));
            }
            xdg_toplevel::Event::Close => {
                state.close_requested = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<zwlr_layer_shell_v1::ZwlrLayerShellV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zwlr_layer_shell_v1::ZwlrLayerShellV1,
        _: zwlr_layer_shell_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                state.layer_configure = Some((width as i32, height as i32));
                state.layer_serial = Some(serial);
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.close_requested = true;
            }
            _ => {}
        }
    }
}
