use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use calloop::generic::Generic;
use calloop::signals::{Signal, Signals};
use calloop::{EventLoop, Interest, Mode, PostAction};
use satuk::output::Output as SatukOutput;
use smithay::input::SeatState;
use smithay::reexports::wayland_server::Display;
use smithay::wayland::socket::ListeningSocketSource;

use crate::ipc;
use crate::locale::{Catalog, Locale};
use crate::log::{self, Clock};
use crate::policy::Policy;
use crate::render::{FrameTarget, draw};
use crate::socket::{self, SocketCleanup};
use crate::state::{ClientState, Satuk};
use crate::x11::X11Window;

pub const DEFAULT_WIDTH: i32 = 1366;
pub const DEFAULT_HEIGHT: i32 = 768;
pub const REPEAT_DELAY_MS: i32 = 400;
pub const REPEAT_RATE_MS: i32 = 25;
pub const IPC_DRAIN_INTERVAL: Duration = Duration::from_millis(100);

struct LoopData {
    window: X11Window,
    frame_target: FrameTarget,
    state: Satuk,
    display: Display<Satuk>,
    runtime: PathBuf,
}

fn fail(clock: Clock, message: String, fields: Vec<(&str, String)>) -> i32 {
    let mut pairs: Vec<(&str, String)> = vec![("error", message.clone())];
    pairs.extend(fields);
    log::emit("fatal", &clock, &pairs);
    eprintln!("{message}");
    1
}

fn reexec_without_wayland_environment() -> Result<std::convert::Infallible, String> {
    use std::os::unix::process::CommandExt;
    let exe = match std::fs::read_link("/proc/self/exe") {
        Ok(exe) => exe,
        Err(err) => return Err(err.to_string()),
    };
    let mut command = std::process::Command::new(exe);
    command.args(std::env::args_os().skip(1));
    let requested = std::env::var("WAYLAND_DISPLAY")
        .ok()
        .filter(|value| !value.is_empty());
    command.env_remove("WAYLAND_DISPLAY");
    command.env_remove("WAYLAND_SOCKET");
    if let Some(requested) = requested {
        command.env(crate::socket::INTERNAL_SOCKET_VAR, requested);
    }
    Err(command.exec().to_string())
}

pub fn run() -> i32 {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("WAYLAND_SOCKET").is_some()
    {
        let clock = Clock::new();
        let detail = match reexec_without_wayland_environment() {
            Ok(never) => match never {},
            Err(detail) => detail,
        };
        return fail(
            clock,
            "failed to relaunch the compositor without inherited client environment".to_string(),
            vec![("detail", detail)],
        );
    }
    let clock = Clock::new();
    let locale = Locale::detect_from_environment();
    let catalog = Catalog::global();
    log::emit("starting", &clock, &[("socket", socket::default_name())]);

    let name = socket::default_name();
    let path = match socket::prepare(&name) {
        Ok(path) => path,
        Err(err) => {
            let detail = err.name();
            let message = catalog.message(&locale, err.key(), &[("name", detail.as_str())]);
            return fail(clock, message, vec![("name", detail)]);
        }
    };
    let _cleanup = SocketCleanup::new(path.clone());

    let window = match X11Window::new(DEFAULT_WIDTH, DEFAULT_HEIGHT) {
        Ok(window) => window,
        Err(err) => {
            let detail = std::env::var("DISPLAY").unwrap_or_default();
            let message =
                catalog.message(&locale, "error.backend", &[("display", detail.as_str())]);
            return fail(
                clock,
                message,
                vec![("display", detail), ("detail", err.to_string())],
            );
        }
    };
    let _ = window.refocus();
    let (width, height) = window.size();
    log::emit(
        "backend_ready",
        &clock,
        &[
            ("width", width.to_string()),
            ("height", height.to_string()),
            ("renderer", "pixman".to_string()),
        ],
    );

    let frame_target = match FrameTarget::new(width, height) {
        Ok(target) => target,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };

    let mut event_loop = match EventLoop::<LoopData>::try_new() {
        Ok(looped) => looped,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };
    let handle = event_loop.handle();

    let display = match Display::<Satuk>::new() {
        Ok(display) => display,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };
    let dh = display.handle();

    let mut seat_state = SeatState::new();
    let mut seat = seat_state.new_wl_seat(&dh, "satuk");
    let mut config = crate::keyboard::configured();
    if !crate::keyboard::compiles(&config) {
        let message = catalog.message(
            &locale,
            "error.keyboard_compile",
            &[("rules", config.rules), ("layout", config.layout)],
        );
        log::emit(
            "keyboard_compile_failed",
            &clock,
            &crate::keyboard::describe(&config),
        );
        config = crate::keyboard::fallback();
        let mut fields = vec![("detail", message)];
        fields.extend(crate::keyboard::describe(&config));
        log::emit("keyboard_compile_fallback", &clock, &fields);
        if !crate::keyboard::compiles(&config) {
            let message = catalog.message(&locale, "error.keyboard", &[]);
            let detail = format!(
                "no keyboard rules compiled for layout {}",
                crate::keyboard::LAYOUT
            );
            return fail(clock, message, vec![("detail", detail)]);
        }
    }
    log::emit(
        "keyboard_ready",
        &clock,
        &crate::keyboard::describe(&config),
    );
    let keyboard = match seat.add_keyboard(config, REPEAT_DELAY_MS, REPEAT_RATE_MS) {
        Ok(keyboard) => keyboard,
        Err(err) => {
            let message = catalog.message(&locale, "error.keyboard", &[]);
            return fail(clock, message, vec![("detail", err.to_string())]);
        }
    };
    let pointer = seat.add_pointer();

    let output_entry = crate::outputs::create(&dh, width, height);
    log::emit(
        "output_added",
        &clock,
        &[
            ("name", crate::outputs::OUTPUT_NAME.to_string()),
            ("width", output_entry.logical.w.to_string()),
            ("height", output_entry.logical.h.to_string()),
        ],
    );

    let policy_output: SatukOutput = crate::outputs::satuk_output(&output_entry);
    let (policy, initial_effects) = Policy::new(policy_output);

    let socket_source = match ListeningSocketSource::with_name(&name) {
        Ok(source) => source,
        Err(err) => {
            return fail(clock, err.to_string(), Vec::new());
        }
    };
    if let Err(err) = socket::finalize(&path) {
        let detail = err.name();
        let message = catalog.message(&locale, err.key(), &[("name", detail.as_str())]);
        return fail(clock, message, vec![("name", detail)]);
    }
    log::emit("socket_ready", &clock, &[("socket", name.as_str())]);

    let ipc_binding = ipc::bind(&name, catalog, &locale);

    let x11_fd = match window.fd() {
        Ok(fd) => fd,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };

    let state = Satuk::new(
        clock,
        catalog,
        locale,
        name.clone(),
        &dh,
        seat_state,
        seat,
        keyboard,
        pointer,
        policy,
        output_entry,
    );

    let runtime = path
        .parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    let mut data = LoopData {
        window,
        frame_target,
        state,
        display,
        runtime,
    };
    data.state.execute(initial_effects);
    data.state.dirty = true;

    match ipc_binding {
        ipc::Binding::Ready(server, path, fd) => {
            if handle
                .insert_source(
                    Generic::new(fd, Interest::READ, Mode::Level),
                    |_readiness, _, data: &mut LoopData| {
                        data.state.poll_ipc();
                        Ok(PostAction::Continue)
                    },
                )
                .is_err()
            {
                return fail(
                    clock,
                    "failed to register the ipc source".to_string(),
                    Vec::new(),
                );
            }
            data.state.ipc = Some(server);
            log::emit(
                "ipc_ready",
                &clock,
                &[("socket", path.display().to_string())],
            );
        }
        ipc::Binding::Busy(message, path) => {
            log::emit(
                "ipc_busy",
                &clock,
                &[("socket", path.display().to_string()), ("error", message)],
            );
        }
        ipc::Binding::Unavailable(message, path) => {
            log::emit(
                "ipc_unavailable",
                &clock,
                &[("socket", path.display().to_string()), ("error", message)],
            );
        }
    }

    if handle
        .insert_source(socket_source, |stream, _, data: &mut LoopData| {
            if let Ok(client) = data
                .display
                .handle()
                .insert_client(stream, Arc::new(ClientState::default()))
            {
                let id = format!("{:?}", client.id());
                log::emit("client_connected", &data.state.clock, &[("id", id)]);
            }
        })
        .is_err()
    {
        return fail(
            clock,
            "failed to register socket source".to_string(),
            Vec::new(),
        );
    }

    if handle
        .insert_source(
            Generic::new(x11_fd, Interest::READ, Mode::Level),
            |_, _, data: &mut LoopData| match data.window.drain_events() {
                Ok(events) => {
                    for event in events {
                        data.state.on_window_event(event);
                    }
                    Ok(PostAction::Continue)
                }
                Err(err) => {
                    let detail = err.to_string();
                    log::emit("x11_error", &data.state.clock, &[("error", detail)]);
                    Ok(PostAction::Remove)
                }
            },
        )
        .is_err()
    {
        return fail(
            clock,
            "failed to register x11 source".to_string(),
            Vec::new(),
        );
    }

    let display_fd = match data.display.backend().poll_fd().try_clone_to_owned() {
        Ok(fd) => fd,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };
    if handle
        .insert_source(
            Generic::new(display_fd, Interest::READ, Mode::Level),
            |_, _, data: &mut LoopData| match data.display.dispatch_clients(&mut data.state) {
                Ok(_) => Ok(PostAction::Continue),
                Err(err) => {
                    let detail = err.to_string();
                    log::emit("display_error", &data.state.clock, &[("error", detail)]);
                    Ok(PostAction::Remove)
                }
            },
        )
        .is_err()
    {
        return fail(
            clock,
            "failed to register display source".to_string(),
            Vec::new(),
        );
    }

    let signals = match Signals::new(&[Signal::SIGINT, Signal::SIGTERM]) {
        Ok(signals) => signals,
        Err(err) => return fail(clock, err.to_string(), Vec::new()),
    };
    if handle
        .insert_source(signals, |_signal, _, data: &mut LoopData| {
            log::emit(
                "signal_exit",
                &data.state.clock,
                &[("signal", format!("{_signal:?}"))],
            );
            data.state.exit = true;
            data.state.exit_code = 0;
        })
        .is_err()
    {
        return fail(
            clock,
            "failed to register signal source".to_string(),
            Vec::new(),
        );
    }

    let exit_code = loop {
        match event_loop.dispatch(Some(IPC_DRAIN_INTERVAL), &mut data) {
            Ok(()) => {}
            Err(err) => {
                let detail = err.to_string();
                log::emit("loop_error", &data.state.clock, &[("error", detail)]);
                break 1;
            }
        }
        data.state.poll_ipc();
        if data.state.exit {
            break data.state.exit_code;
        }
        if data.state.dirty {
            data.state.dirty = false;
            if let Err(err) = draw(&mut data.window, &mut data.frame_target, &mut data.state) {
                let detail = err.to_string();
                log::emit("render_error", &data.state.clock, &[("error", detail)]);
                break 1;
            }
        }
        let repaired = crate::keyboard::repair_outgoing(&data.runtime);
        if repaired > 0 {
            log::emit(
                "keymap_repaired",
                &data.state.clock,
                &[("count", repaired.to_string())],
            );
        }
        if let Err(err) = data.display.flush_clients() {
            let detail = err.to_string();
            log::emit("flush_error", &data.state.clock, &[("error", detail)]);
            break 1;
        }
    };

    log::emit(
        "shutdown",
        &data.state.clock,
        &[("code", exit_code.to_string())],
    );
    exit_code
}
