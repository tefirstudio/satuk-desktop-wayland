use std::sync::Arc;

use satuk::effect::Effect;
use satuk::event::{Drag, DragKind, Event, Phase, Request};
use satuk::geometry::{Edges, Pos, Rect, Size};
use satuk::ipc::Server;
use satuk::window::{Kind, WindowId, WindowSpec};
use smithay::backend::input::{AxisRelativeDirection, AxisSource, ButtonState, KeyState};
use smithay::backend::renderer::utils::on_commit_buffer_handler;
use smithay::input::keyboard::{FilterResult, KeyboardHandle};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent as PointerButtonEvt, CursorImageStatus, MotionEvent, PointerHandle,
};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::reexports::wayland_server::backend::{
    ClientData, ClientId, DisconnectReason, GlobalId,
};
use smithay::reexports::wayland_server::protocol::{
    wl_buffer, wl_output, wl_seat,
    wl_surface::{self, WlSurface},
};
use smithay::reexports::wayland_server::{Client, DisplayHandle};
use smithay::utils::{Logical, Point, SERIAL_COUNTER, Serial, Size as WlSize};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes, with_states,
};
use smithay::wayland::fractional_scale::{FractionalScaleHandler, FractionalScaleManagerState};
use smithay::wayland::pointer_constraints::PointerConstraintsHandler;
use smithay::wayland::selection::SelectionHandler;
use smithay::wayland::selection::data_device::{
    DataDeviceHandler, DataDeviceState, WaylandDndGrabHandler,
};
use smithay::wayland::shell::wlr_layer::{
    Layer, LayerSurface, LayerSurfaceConfigure, WlrLayerShellHandler, WlrLayerShellState,
};
use smithay::wayland::shell::xdg::decoration::{XdgDecorationHandler, XdgDecorationState};
use smithay::wayland::shell::xdg::{
    Configure, PopupSurface, PositionerState, SurfaceCachedState, ToplevelSurface, XdgShellHandler,
    XdgShellState, XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::viewporter::ViewporterState;
use wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode;
use wayland_protocols::xdg::shell::server::xdg_toplevel::{self, ResizeEdge};

use crate::input as keymap;
use crate::launch;
use crate::layers::{self, LayerEntry};
use crate::locale::{Catalog, Locale};
use crate::log::{self, Clock};
use crate::map::WindowMap;
use crate::outputs::OutputEntry;
use crate::policy::Policy;

#[derive(Clone, Copy)]
pub struct DragState {
    pub window: WindowId,
    pub kind: DragKind,
}

#[derive(Default)]
pub struct ClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct Satuk {
    pub clock: Clock,
    pub catalog: &'static Catalog,
    pub locale: Locale,
    pub socket_name: String,
    pub dh: DisplayHandle,
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub decoration_state: XdgDecorationState,
    pub layer_state: WlrLayerShellState,
    pub viewport_state: ViewporterState,
    pub fractional_state: FractionalScaleManagerState,
    pub shm_state: ShmState,
    pub seat_state: SeatState<Satuk>,
    pub data_device_state: DataDeviceState,
    pub seat: Seat<Satuk>,
    pub keyboard: KeyboardHandle<Satuk>,
    pub pointer: PointerHandle<Satuk>,
    pub policy: Policy,
    pub windows: WindowMap,
    pub layer_list: Vec<LayerEntry>,
    pub output_entry: OutputEntry,
    pub decoration_global: Option<GlobalId>,
    pub reserved: Edges,
    pub focused: Option<WindowId>,
    pub layer_keyboard: Option<WlSurface>,
    pub pointer_location: Point<f64, Logical>,
    pub drag: Option<DragState>,
    pub ipc: Option<Server>,
    pub dirty: bool,
    pub first_frame_done: bool,
    pub exit: bool,
    pub exit_code: i32,
}

impl Satuk {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        clock: Clock,
        catalog: &'static Catalog,
        locale: Locale,
        socket_name: String,
        dh: &DisplayHandle,
        seat_state: SeatState<Satuk>,
        seat: Seat<Satuk>,
        keyboard: KeyboardHandle<Satuk>,
        pointer: PointerHandle<Satuk>,
        policy: Policy,
        output_entry: OutputEntry,
    ) -> Satuk {
        let compositor_state = CompositorState::new::<Satuk>(dh);
        let xdg_shell_state = XdgShellState::new::<Satuk>(dh);
        let decoration_state = XdgDecorationState::new::<Satuk>(dh);
        let layer_state = WlrLayerShellState::new::<Satuk>(dh);
        let viewport_state = ViewporterState::new::<Satuk>(dh);
        let fractional_state = FractionalScaleManagerState::new::<Satuk>(dh);
        let shm_state = ShmState::new::<Satuk>(dh, Vec::new());
        let data_device_state = DataDeviceState::new::<Satuk>(dh);
        let decoration_global = Some(decoration_state.global());
        Satuk {
            clock,
            catalog,
            locale,
            socket_name,
            dh: dh.clone(),
            compositor_state,
            xdg_shell_state,
            decoration_state,
            layer_state,
            viewport_state,
            fractional_state,
            shm_state,
            seat_state,
            data_device_state,
            seat,
            keyboard,
            pointer,
            policy,
            windows: WindowMap::default(),
            layer_list: Vec::new(),
            output_entry,
            decoration_global,
            reserved: Edges::default(),
            focused: None,
            layer_keyboard: None,
            pointer_location: Point::new(0.0, 0.0),
            drag: None,
            ipc: None,
            dirty: false,
            first_frame_done: false,
            exit: false,
            exit_code: 0,
        }
    }

    pub fn output_rect(&self) -> Rect {
        self.output_entry.logical
    }

    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        let effects = self.policy.apply(event);
        self.execute(effects.clone());
        effects
    }

    pub fn execute(&mut self, effects: Vec<Effect>) {
        self.handle_effects(effects.clone());
        if let Some(server) = self.ipc.as_mut() {
            server.broadcast(&effects);
            let lost = server.notifications().len();
            if lost > 0 {
                log::emit(
                    "ipc_subscriber_gone",
                    &self.clock,
                    &[("count", lost.to_string())],
                );
            }
        }
    }

    pub fn poll_ipc(&mut self) {
        let Some(server) = self.ipc.as_mut() else {
            return;
        };
        let mut events = Vec::new();
        let effects = server.poll(self.policy.desktop_mut(), &mut events);
        for event in &events {
            if let Ok(value) = serde_json::to_value(event) {
                log::emit_value("ipc", &self.clock, value);
            }
        }
        self.execute(effects);
    }

    pub fn handle_effects(&mut self, effects: Vec<Effect>) {
        let mut flush: Vec<WindowId> = Vec::new();
        for effect in effects {
            match effect {
                Effect::Configure { window, rect } => {
                    let Some(entry) = self.windows.get_mut(window) else {
                        continue;
                    };
                    if !entry.toplevel.alive() {
                        continue;
                    }
                    entry.configured = rect;
                    let size = rect.size();
                    let target = if size.is_empty() {
                        None
                    } else {
                        Some(WlSize::new(size.w, size.h))
                    };
                    entry.toplevel.with_pending_state(|state| {
                        state.size = target;
                    });
                    flush.push(window);
                    self.dirty = true;
                }
                Effect::State { window, flags } => {
                    let Some(entry) = self.windows.get_mut(window) else {
                        continue;
                    };
                    if !entry.toplevel.alive() {
                        continue;
                    }
                    entry.fullscreen = flags.fullscreen;
                    entry.maximized = flags.maximized;
                    entry.toplevel.with_pending_state(|state| {
                        if flags.fullscreen {
                            state.states.set(xdg_toplevel::State::Fullscreen);
                        } else {
                            state.states.unset(xdg_toplevel::State::Fullscreen);
                        }
                        if flags.maximized {
                            state.states.set(xdg_toplevel::State::Maximized);
                        } else {
                            state.states.unset(xdg_toplevel::State::Maximized);
                        }
                    });
                    flush.push(window);
                    self.dirty = true;
                }
                Effect::Focus { window } => {
                    let previous = self.focused;
                    if previous != window {
                        self.focused = window;
                        if let Some(old) = previous.and_then(|id| self.windows.get_mut(id))
                            && old.toplevel.alive()
                            && old.mapped
                        {
                            old.toplevel.with_pending_state(|state| {
                                state.states.unset(xdg_toplevel::State::Activated)
                            });
                            flush.push(old.id);
                        }
                        if let Some(id) = window
                            && let Some(entry) = self.windows.get_mut(id)
                            && entry.toplevel.alive()
                        {
                            entry.toplevel.with_pending_state(|state| {
                                state.states.set(xdg_toplevel::State::Activated)
                            });
                            flush.push(id);
                        }
                    }
                    if self.layer_keyboard.is_none() {
                        let keyboard = self.keyboard.clone();
                        let target = window
                            .and_then(|id| self.windows.get(id))
                            .filter(|entry| entry.mapped)
                            .map(|entry| entry.surface().clone());
                        let serial = SERIAL_COUNTER.next_serial();
                        keyboard.set_focus(self, target, serial);
                    }
                    self.dirty = true;
                }
                Effect::Raise { window } => {
                    self.windows.raise(window);
                    self.dirty = true;
                }
                Effect::Show { window } => {
                    if let Some(entry) = self.windows.get_mut(window) {
                        entry.visible = true;
                    }
                    self.dirty = true;
                }
                Effect::Hide { window } => {
                    if let Some(entry) = self.windows.get_mut(window) {
                        entry.visible = false;
                    }
                    self.dirty = true;
                }
                Effect::Close { window } => {
                    if let Some(entry) = self.windows.get(window)
                        && entry.toplevel.alive()
                    {
                        entry.toplevel.send_close();
                    }
                }
                Effect::Bindings(_) => {}
                Effect::Launch(app) => launch::launch(self, app),
                Effect::Workspace { .. }
                | Effect::Layout { .. }
                | Effect::Shell(_)
                | Effect::Session(_)
                | Effect::Config(_)
                | Effect::Reload
                | Effect::OutputFocus(_) => self.log_effect(&effect),
            }
        }
        for id in flush {
            let alive = self
                .windows
                .get(id)
                .map(|entry| entry.toplevel.alive())
                .unwrap_or(false);
            if !alive {
                continue;
            }
            let pending = self.windows.get(id).map(|entry| entry.toplevel.clone());
            if let Some(toplevel) = pending
                && let Some(serial) = toplevel.send_pending_configure()
            {
                let rect = self.windows.get(id).map(|entry| entry.configured);
                if let Some(entry) = self.windows.get_mut(id) {
                    entry.acked = false;
                    entry.last_configure = Some(serial);
                }
                let rect = rect.unwrap_or_default();
                log::emit(
                    "configure",
                    &self.clock,
                    &[
                        ("id", id.0.to_string()),
                        ("serial", format!("{serial:?}")),
                        ("x", rect.x.to_string()),
                        ("y", rect.y.to_string()),
                        ("width", rect.w.to_string()),
                        ("height", rect.h.to_string()),
                    ],
                );
            }
        }
    }

    fn log_effect(&self, effect: &Effect) {
        if let Ok(value) = serde_json::to_value(effect) {
            log::emit_value("effect", &self.clock, value);
        }
    }

    pub fn surface_has_buffer(surface: &WlSurface) -> bool {
        with_states(surface, |states| {
            states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer
                .is_some()
        })
    }

    pub fn read_surface_metadata(
        surface: &WlSurface,
    ) -> (Option<String>, Option<String>, Option<WlSurface>, Size) {
        let mut title = None;
        let mut app_id = None;
        let mut parent = None;
        let mut min = Size::default();
        with_states(surface, |states| {
            if let Some(data) = states.data_map.get::<XdgToplevelSurfaceData>() {
                let attributes = data.lock().unwrap();
                title = attributes.title.clone();
                app_id = attributes.app_id.clone();
                parent = attributes.parent.clone();
            }
            let mut cached_state = states.cached_state.get::<SurfaceCachedState>();
            let cached = cached_state.current();
            min = Size::new(cached.min_size.w, cached.min_size.h);
        });
        (title, app_id, parent, min)
    }

    pub fn map_window(&mut self, id: WindowId) {
        let (title, app_id, parent, min) = {
            let Some(entry) = self.windows.get(id) else {
                return;
            };
            Self::read_surface_metadata(entry.surface())
        };
        let transient = parent
            .as_ref()
            .and_then(|parent| self.windows.id_for_surface(parent));
        if let Some(entry) = self.windows.get_mut(id) {
            entry.mapped = true;
            entry.min = (min.w, min.h);
        }
        let spec = WindowSpec {
            id,
            app: app_id.unwrap_or_default(),
            instance: String::new(),
            title: title.unwrap_or_default(),
            kind: Kind::Normal,
            transient,
            min,
            floating: None,
            tiled: None,
            flags: satuk::window::Flags::default(),
        };
        self.apply(Event::WindowAdded(spec));
        self.dirty = true;
    }

    pub fn unmap_window(&mut self, id: WindowId) {
        if let Some(entry) = self.windows.get_mut(id) {
            entry.mapped = false;
            entry.visible = false;
        }
        if self.focused == Some(id) {
            self.focused = None;
        }
        self.apply(Event::WindowRemoved(id));
        self.dirty = true;
    }

    pub fn hit_test(&self, point: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let px = point.x;
        let py = point.y;
        for entry in self.layer_list.iter().rev() {
            if !entry.mapped {
                continue;
            }
            let rect = entry.geometry;
            if px >= rect.x as f64
                && px < rect.right() as f64
                && py >= rect.y as f64
                && py < rect.bottom() as f64
            {
                let surface = entry.wl_surface().clone();
                let origin = Point::new(rect.x as f64, rect.y as f64);
                return Some((surface, origin));
            }
        }
        for id in self.windows.stack().iter().rev() {
            let Some(entry) = self.windows.get(*id) else {
                continue;
            };
            if !entry.mapped || !entry.visible {
                continue;
            }
            let rect = entry.configured;
            if px >= rect.x as f64
                && px < rect.right() as f64
                && py >= rect.y as f64
                && py < rect.bottom() as f64
            {
                let surface = entry.surface().clone();
                let origin = Point::new(rect.x as f64, rect.y as f64);
                return Some((surface, origin));
            }
        }
        None
    }

    pub fn update_pointer_focus(&mut self) {
        let under = self.hit_test(self.pointer_location);
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        let location = self.pointer_location;
        pointer.motion(
            self,
            under,
            &MotionEvent {
                location,
                serial,
                time: smithay::backend::input::InputTime::now(),
            },
        );
        pointer.frame(self);
    }

    pub fn pointer_pos(&self) -> Pos {
        Pos::new(
            self.pointer_location.x.round() as i32,
            self.pointer_location.y.round() as i32,
        )
    }

    pub fn on_window_event(&mut self, event: crate::x11::WindowEvent) {
        match event {
            crate::x11::WindowEvent::Damage => {
                self.dirty = true;
            }
            crate::x11::WindowEvent::Close => {
                log::emit("close_exit", &self.clock, &[] as &[(&str, &str)]);
                self.exit = true;
            }
            crate::x11::WindowEvent::Key { code, state } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = smithay::backend::input::InputTime::now();
                let keyboard = self.keyboard.clone();
                keyboard.input::<(), _>(
                    self,
                    smithay::input::keyboard::Keycode::from(code as u16),
                    state,
                    serial,
                    time,
                    |satuk, mods, keysym| {
                        if state != KeyState::Pressed {
                            return FilterResult::Forward;
                        }
                        let sym = keysym
                            .raw_latin_sym_or_raw_current_sym()
                            .unwrap_or_else(|| keysym.modified_sym());
                        let Some(chord) = keymap::chord(mods, sym) else {
                            return FilterResult::Forward;
                        };
                        if satuk.policy.is_bound(&chord) {
                            let effects = satuk.policy.apply(Event::Key(chord));
                            satuk.execute(effects);
                            log::emit("binding", &satuk.clock, &[("chord", chord.to_string())]);
                            FilterResult::Intercept(())
                        } else {
                            FilterResult::Forward
                        }
                    },
                );
                self.dirty = true;
            }
            crate::x11::WindowEvent::Motion { x, y } => {
                self.pointer_location = Point::new(x, y);
                self.drag_update();
                self.update_pointer_focus();
                self.dirty = true;
            }
            crate::x11::WindowEvent::Button { code, state } => {
                if state == ButtonState::Released && self.drag.is_some() {
                    self.end_drag();
                }
                if state == ButtonState::Pressed {
                    let under = self.hit_test(self.pointer_location);
                    if let Some((surface, _)) = under
                        && let Some(id) = self.windows.id_for_surface(&surface)
                        && self.focused != Some(id)
                    {
                        self.apply(Event::WindowRequest {
                            window: id,
                            request: Request::Activate,
                        });
                    }
                }
                let pointer = self.pointer.clone();
                let serial = SERIAL_COUNTER.next_serial();
                let time = smithay::backend::input::InputTime::now();
                pointer.button(
                    self,
                    &PointerButtonEvt {
                        serial,
                        time,
                        button: code,
                        state,
                    },
                );
                pointer.frame(self);
                self.dirty = true;
            }
            crate::x11::WindowEvent::Axis { vertical } => {
                let pointer = self.pointer.clone();
                let time = smithay::backend::input::InputTime::now();
                let frame = AxisFrame {
                    source: Some(AxisSource::Wheel),
                    relative_direction: (
                        AxisRelativeDirection::Identical,
                        AxisRelativeDirection::Identical,
                    ),
                    time,
                    axis: (0.0, vertical),
                    v120: None,
                    stop: (false, false),
                };
                pointer.axis(self, frame);
                pointer.frame(self);
                self.dirty = true;
            }
        }
    }

    pub fn drag_update(&mut self) {
        if let Some(found) = self.drag {
            let drag = Drag {
                window: found.window,
                kind: found.kind,
                phase: Phase::Update,
                pointer: self.pointer_pos(),
            };
            let effects = self.policy.apply(Event::Drag(drag));
            self.execute(effects);
            self.dirty = true;
        }
    }

    pub fn start_drag(&mut self, window: WindowId, kind: DragKind) {
        self.drag = Some(DragState { window, kind });
        let drag = Drag {
            window,
            kind,
            phase: Phase::Start,
            pointer: self.pointer_pos(),
        };
        let effects = self.policy.apply(Event::Drag(drag));
        self.execute(effects);
        self.dirty = true;
    }

    pub fn end_drag(&mut self) {
        let Some(found) = self.drag.take() else {
            return;
        };
        let drag = Drag {
            window: found.window,
            kind: found.kind,
            phase: Phase::End,
            pointer: self.pointer_pos(),
        };
        let effects = self.policy.apply(Event::Drag(drag));
        self.execute(effects);
        self.dirty = true;
    }

    pub fn reconfigure_layers(&mut self) {
        let output = self.output_rect();
        let count = self.layer_list.len();
        for index in 0..count {
            self.configure_layer_at(index, output);
        }
        self.refresh_reserved();
    }

    pub fn configure_layer_at(&mut self, index: usize, output: Rect) {
        let Some(entry) = self.layer_list.get_mut(index) else {
            return;
        };
        let Some(state) = entry.committed() else {
            return;
        };
        let geometry = layers::desired_geometry(&state, output);
        let size = geometry.size();
        entry.geometry = geometry;
        entry.exclusive = layers::reserved_edges(&state);
        entry.keyboard = entry.wants_keyboard(&state);
        entry.configured = true;
        let surface = entry.surface.clone();
        if surface.alive() {
            surface.with_pending_state(|pending| {
                pending.size = Some(WlSize::new(size.w, size.h));
            });
            surface.send_configure();
            log::emit(
                "layer_configure",
                &self.clock,
                &[
                    ("x", geometry.x.to_string().as_str()),
                    ("y", geometry.y.to_string().as_str()),
                    ("width", size.w.to_string().as_str()),
                    ("height", size.h.to_string().as_str()),
                ],
            );
        }
    }

    pub fn refresh_reserved(&mut self) {
        let edges = layers::total_reserved(&self.layer_list);
        if edges != self.reserved {
            self.reserved = edges;
            let effects = self.policy.apply(Event::OutputReserved {
                output: self.output_entry.id,
                reserved: edges,
            });
            self.execute(effects);
            self.dirty = true;
        }
    }

    pub fn on_layer_commit(&mut self, surface: &WlSurface, has_buffer: bool) {
        let Some(index) = self
            .layer_list
            .iter()
            .position(|entry| entry.wl_surface() == surface)
        else {
            return;
        };
        let was_mapped = self.layer_list[index].mapped;
        let was_configured = self.layer_list[index].configured;
        let needs_configure = !was_configured || (!was_mapped && has_buffer);
        let previous = self.layer_list[index].geometry;
        if needs_configure || was_mapped {
            let output = self.output_rect();
            self.configure_layer_at(index, output);
        }
        if !was_mapped && has_buffer {
            self.layer_list[index].mapped = true;
            let wants = self.layer_list[index].keyboard;
            if wants {
                let focus = self.layer_list[index].wl_surface().clone();
                self.layer_keyboard = Some(focus.clone());
                let keyboard = self.keyboard.clone();
                let serial = SERIAL_COUNTER.next_serial();
                keyboard.set_focus(self, Some(focus), serial);
            }
        } else if was_mapped && !has_buffer {
            self.layer_list[index].mapped = false;
            let still_holds = self
                .layer_list
                .get(index)
                .and_then(|entry| {
                    self.layer_keyboard
                        .as_ref()
                        .map(|held| held == entry.wl_surface())
                })
                .unwrap_or(false);
            if still_holds {
                self.layer_keyboard = None;
            }
            self.restore_window_focus();
        }
        self.refresh_reserved();
        if self.layer_list[index].geometry != previous || needs_configure {
            self.dirty = true;
        }
    }

    pub fn remove_layer(&mut self, surface: &LayerSurface) {
        let was_keyboard = self
            .layer_list
            .iter()
            .any(|entry| entry.keyboard && entry.surface == *surface);
        self.layer_list.retain(|entry| entry.surface != *surface);
        if was_keyboard {
            self.layer_keyboard = None;
        }
        self.refresh_reserved();
        self.dirty = true;
    }

    pub fn layer_entries(&self) -> impl Iterator<Item = &LayerEntry> {
        self.layer_list.iter()
    }

    pub fn window_stack(&self) -> &[WindowId] {
        self.windows.stack()
    }

    pub fn restore_window_focus(&mut self) {
        if self.layer_keyboard.is_some() {
            return;
        }
        let target = self
            .focused
            .and_then(|id| self.windows.get(id))
            .filter(|entry| entry.mapped)
            .map(|entry| entry.surface().clone());
        let keyboard = self.keyboard.clone();
        let serial = SERIAL_COUNTER.next_serial();
        keyboard.set_focus(self, target, serial);
    }
}

impl ShmHandler for Satuk {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl CompositorHandler for Satuk {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("client data present")
            .compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        let has_buffer = Self::surface_has_buffer(surface);
        on_commit_buffer_handler::<Satuk>(surface);
        if let Some(id) = self.windows.id_for_surface(surface) {
            let mapped = self
                .windows
                .get(id)
                .map(|entry| entry.mapped)
                .unwrap_or(false);
            if !mapped && has_buffer {
                self.map_window(id);
            } else if mapped && !has_buffer {
                self.unmap_window(id);
            } else if mapped {
                let (_, _, _, min) = Self::read_surface_metadata(surface);
                let stored = self
                    .windows
                    .get(id)
                    .map(|entry| entry.min)
                    .unwrap_or((0, 0));
                if (min.w, min.h) != stored {
                    if let Some(entry) = self.windows.get_mut(id) {
                        entry.min = (min.w, min.h);
                    }
                    self.apply(Event::WindowMinSize { window: id, min });
                }
                self.dirty = true;
            }
            return;
        }
        if self
            .layer_list
            .iter()
            .any(|entry| entry.wl_surface() == surface)
        {
            self.on_layer_commit(surface, has_buffer);
        }
    }
}

impl XdgShellHandler for Satuk {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let id = self.windows.allocate(surface.clone());
        if surface.alive() {
            surface.with_pending_state(|state| {
                state.decoration_mode = Some(DecorationMode::ServerSide);
            });
            surface.send_configure();
        }
        log::emit("toplevel", &self.clock, &[("id", id.0.to_string())]);
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        let geometry = positioner.get_geometry();
        surface.with_pending_state(|state| {
            state.geometry = geometry;
            state.positioner = positioner;
        });
        let _ = surface.send_configure();
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: wl_seat::WlSeat, _serial: Serial) {}

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.send_repositioned(token);
        let geometry = positioner.get_geometry();
        surface.with_pending_state(|state| {
            state.geometry = geometry;
            state.positioner = positioner;
        });
        let _ = surface.send_configure();
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: wl_seat::WlSeat, _serial: Serial) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.start_drag(id, DragKind::Move);
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: wl_seat::WlSeat,
        _serial: Serial,
        edges: ResizeEdge,
    ) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.start_drag(id, DragKind::Resize(keymap::anchor_from_edge(edges)));
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.apply(Event::WindowRequest {
            window: id,
            request: Request::Maximize(true),
        });
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.apply(Event::WindowRequest {
            window: id,
            request: Request::Maximize(false),
        });
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<wl_output::WlOutput>,
    ) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.apply(Event::WindowRequest {
            window: id,
            request: Request::Fullscreen(true),
        });
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.apply(Event::WindowRequest {
            window: id,
            request: Request::Fullscreen(false),
        });
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        self.apply(Event::WindowRequest {
            window: id,
            request: Request::Minimize,
        });
    }

    fn ack_configure(&mut self, surface: wl_surface::WlSurface, configure: Configure) {
        if let Configure::Toplevel(configured) = configure {
            let serial = configured.serial;
            let id = self.windows.id_for_surface(&surface);
            if let Some(entry) = self.windows.by_surface_mut(&surface) {
                entry.acked = true;
            }
            if let Some(id) = id {
                log::emit(
                    "ack_configure",
                    &self.clock,
                    &[("id", id.0.to_string()), ("serial", format!("{serial:?}"))],
                );
            }
        }
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        let (title, _, _, _) = Self::read_surface_metadata(surface.wl_surface());
        self.apply(Event::WindowTitle {
            window: id,
            title: title.unwrap_or_default(),
        });
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let Some(id) = self.windows.id_for_surface(surface.wl_surface()) else {
            return;
        };
        let mapped = self
            .windows
            .get(id)
            .map(|entry| entry.mapped)
            .unwrap_or(false);
        if mapped {
            self.apply(Event::WindowRemoved(id));
        }
        self.windows.remove(id);
        if self.focused == Some(id) {
            self.focused = None;
        }
        self.dirty = true;
    }
}

impl WlrLayerShellHandler for Satuk {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_state
    }

    fn new_layer_surface(
        &mut self,
        surface: LayerSurface,
        _output: Option<wl_output::WlOutput>,
        _layer: Layer,
        _namespace: String,
    ) {
        let entry = LayerEntry::new(surface, _layer);
        self.layer_list.push(entry);
        self.dirty = true;
    }

    fn ack_configure(
        &mut self,
        _surface: wl_surface::WlSurface,
        _configure: LayerSurfaceConfigure,
    ) {
    }

    fn layer_destroyed(&mut self, surface: LayerSurface) {
        self.remove_layer(&surface);
        self.restore_window_focus();
    }
}

impl XdgDecorationHandler for Satuk {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        if toplevel.alive() {
            toplevel.with_pending_state(|state| {
                state.decoration_mode = Some(DecorationMode::ServerSide);
            });
            toplevel.send_pending_configure();
        }
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _mode: DecorationMode) {
        if toplevel.alive() {
            toplevel.with_pending_state(|state| {
                state.decoration_mode = Some(DecorationMode::ServerSide);
            });
            toplevel.send_pending_configure();
        }
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        if toplevel.alive() {
            toplevel.with_pending_state(|state| {
                state.decoration_mode = Some(DecorationMode::ServerSide);
            });
            toplevel.send_pending_configure();
        }
    }

    fn decoration_destroyed(&mut self, _toplevel: ToplevelSurface) {}
}

impl SeatHandler for Satuk {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Satuk> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, _seat: &Seat<Satuk>, _focused: Option<&WlSurface>) {}

    fn cursor_image(&mut self, _seat: &Seat<Satuk>, _image: CursorImageStatus) {}
}

impl SelectionHandler for Satuk {
    type SelectionUserData = Arc<()>;
}

impl DataDeviceHandler for Satuk {
    fn data_device_state(&mut self) -> &mut DataDeviceState {
        &mut self.data_device_state
    }
}

impl FractionalScaleHandler for Satuk {}

impl PointerConstraintsHandler for Satuk {}

impl BufferHandler for Satuk {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl WaylandDndGrabHandler for Satuk {}

smithay::delegate_dispatch2!(Satuk);
