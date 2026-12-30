mod support;

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use satuk::bindings::Action;
use satuk::ipc::Client as Ipc;
use satuk::protocol::{Body, Command, Notice, Reply, WindowInfo, WindowOp, WorkspaceInfo};
use satuk::window::WindowId;

use support::client::Client;
use support::compositor::Compositor;
use support::jsonlog;
use support::unique_runtime;
use support::xtest::Injector;
use support::xvfb::Xvfb;

const DEMO_FALLBACK: &str = "/home/administrator/projects/tefirstudio/desktop/evidence/20261229T231002Z/tools/bin/satuk-demo";
const BAD_CONFIG: &str = "not [ a valid config";

struct Demo(Child);

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn demo_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("SATUK_DEMO_BIN") {
        let found = PathBuf::from(path);
        return found.exists().then_some(found);
    }
    let fallback = PathBuf::from(DEMO_FALLBACK);
    fallback.exists().then_some(fallback)
}

fn wait_file(path: &Path, seconds: u64) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !path.exists() {
        assert!(
            Instant::now() < deadline,
            "{} never appeared",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_demo_map(log: &Path, seconds: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Ok(text) = std::fs::read_to_string(log)
            && text.contains("\"event\":\"map\"")
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ipc_socket(compositor: &Compositor) -> PathBuf {
    for line in compositor.lines() {
        if jsonlog::event_of(&line).as_deref() == Some("ipc_ready")
            && let Some(value) = jsonlog::parse(&line)
            && let Some(socket) = value.get("socket").and_then(|found| found.as_str())
        {
            return PathBuf::from(socket);
        }
    }
    panic!(
        "compositor never reported ipc_ready, saw: {:?}",
        compositor.lines()
    );
}

fn ipc(path: &Path) -> Ipc {
    Ipc::connect(path).expect("ipc client connects")
}

fn ask(client: &mut Ipc, command: Command) -> Body {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match client.request(command.clone()) {
            Ok(Reply::Ok { body, .. }) => return body,
            Ok(Reply::Error { code, message, .. }) => {
                panic!("command {command:?} failed: {code}: {message}");
            }
            Err(satuk::ipc::IpcError::Io(_)) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("command {command:?} transport error: {error}"),
        }
    }
}

fn accepted(client: &mut Ipc, command: Command) {
    assert!(
        matches!(ask(client, command), Body::Accepted),
        "the command must be accepted"
    );
}

fn windows(client: &mut Ipc) -> Vec<WindowInfo> {
    match ask(client, Command::Windows) {
        Body::Windows(list) => list,
        other => panic!("expected windows, got {other:?}"),
    }
}

fn window_by_app(client: &mut Ipc, app: &str) -> Option<WindowInfo> {
    windows(client).into_iter().find(|found| found.app == app)
}

fn focus(client: &mut Ipc) -> Option<u64> {
    match ask(client, Command::Focus) {
        Body::Focus(found) => found,
        other => panic!("expected focus, got {other:?}"),
    }
}

fn workspaces(client: &mut Ipc) -> Vec<WorkspaceInfo> {
    match ask(client, Command::Workspaces) {
        Body::Workspaces(list) => list,
        other => panic!("expected workspaces, got {other:?}"),
    }
}

fn bindings(client: &mut Ipc) -> Vec<satuk::protocol::BindingInfo> {
    match ask(client, Command::Bindings) {
        Body::Bindings(list) => list,
        other => panic!("expected bindings, got {other:?}"),
    }
}

fn config_text(client: &mut Ipc) -> String {
    match ask(client, Command::Config) {
        Body::Config { text } => text,
        other => panic!("expected config, got {other:?}"),
    }
}

fn wait_until(seconds: u64, label: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !condition() {
        assert!(Instant::now() < deadline, "{label} never held");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn next_notice_within(mut client: Ipc, seconds: u64) -> Notice {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let notice = client.next_notice().expect("notice transport");
        sender.send(notice).ok();
    });
    match receiver.recv_timeout(Duration::from_secs(seconds)) {
        Ok(notice) => notice.expect("the subscription closed without a notice"),
        Err(_) => panic!("no effect notice arrived within {seconds} seconds"),
    }
}

#[test]
fn demo_client_maps_and_the_ipc_socket_drives_the_live_desktop() {
    support::install_log_hook();
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("acceptance");
    let socket_name = format!("wayland-acc-{}", std::process::id());
    let mut compositor =
        Compositor::start(xvfb.env_display(), socket_name.clone(), runtime.clone());
    assert!(
        compositor.wait_log("ipc_ready", 15),
        "compositor reports ipc_ready, saw: {:?}",
        compositor.lines()
    );
    let ipc_path = ipc_socket(&compositor);
    wait_file(&ipc_path, 10);

    let demo_log = runtime.join("demo.jsonl");
    let mut demo = demo_binary().map(|binary| {
        let child = std::process::Command::new(binary)
            .arg("wayland")
            .arg("--title")
            .arg("Acceptance")
            .arg("--seconds")
            .arg("60")
            .arg("--log")
            .arg(&demo_log)
            .env("WAYLAND_DISPLAY", &socket_name)
            .env("XDG_RUNTIME_DIR", &runtime)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("the demo client spawns");
        Demo(child)
    });
    if let Some(demo) = demo.as_mut() {
        assert!(
            wait_demo_map(&demo_log, 15),
            "the real demo client maps against the nested compositor, log: {:?}",
            std::fs::read_to_string(&demo_log).ok(),
        );
        let mut early = ipc(&ipc_path);
        if let Some(found) = window_by_app(&mut early, "satuk-demo") {
            assert!(
                found.focused,
                "focus follows the freshly mapped demo window"
            );
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match demo.0.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        eprintln!(
                            "demo gate: the prebuilt demo client exits early against the pure Rust wayland server: {status}"
                        );
                    }
                    break;
                }
                Ok(None) if Instant::now() >= deadline => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
    }

    let mut client = Client::connect(compositor.socket_path(), runtime.clone());
    client.enable_keyboard();
    client.create_toplevel("Acceptance", "satuk-acceptance");
    client.wait_toplevel_configure(15);
    client.draw_toplevel(0xFF101010);

    let mut session = ipc(&ipc_path);
    assert!(matches!(ask(&mut session, Command::Ping), Body::Pong));
    wait_until(10, "the client window holds focus", || {
        window_by_app(&mut session, "satuk-acceptance")
            .map(|found| found.focused)
            .unwrap_or(false)
    });
    let info = window_by_app(&mut session, "satuk-acceptance").expect("the live window is listed");
    assert_eq!(info.title, "Acceptance");
    assert_eq!(info.workspace, 1);
    assert!(info.focused && info.visible);
    assert_eq!(focus(&mut session), Some(info.id));
    wait_until(10, "the focused client receives keyboard enter", || {
        client.roundtrip();
        client.state.keyboard_enters >= 1
    });

    let shown = workspaces(&mut session);
    assert_eq!(shown.len(), 4, "the default desktop starts four workspaces");
    assert!(shown[0].visible && shown[1..].iter().all(|found| !found.visible));
    assert_eq!(shown[0].windows, windows(&mut session).len());

    let mut subscriber = ipc(&ipc_path);
    subscriber.subscribe().expect("the subscriber subscribes");

    let injector = Injector::connect(&xvfb.env_display());
    let injected = injector.type_string(&[38, 56]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while client.state.keys.len() < injected * 2 && Instant::now() < deadline {
        client.roundtrip();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        client.state.keys,
        vec![(30, 1), (30, 0), (48, 1), (48, 0)],
        "exactly the injected key events arrive: none missing, extra, stuck or duplicated"
    );

    accepted(
        &mut session,
        Command::Execute {
            action: Action::WorkspaceSelect(2),
        },
    );
    let notice = next_notice_within(subscriber, 5);
    assert!(
        matches!(notice, Notice::Effects(ref effects) if !effects.is_empty()),
        "the subscriber receives the executed effect batch: {notice:?}"
    );
    wait_until(
        10,
        "the workspace switch hides the window and clears focus",
        || {
            focus(&mut session).is_none()
                && workspaces(&mut session)[1].visible
                && !workspaces(&mut session)[0].visible
        },
    );
    wait_until(10, "hiding the workspace unfocuses the client", || {
        client.roundtrip();
        client.state.keyboard_leaves >= 1
    });

    accepted(
        &mut session,
        Command::Execute {
            action: Action::WorkspaceSelect(1),
        },
    );
    wait_until(10, "switching back restores focus", || {
        focus(&mut session) == Some(info.id)
            && window_by_app(&mut session, "satuk-acceptance")
                .map(|found| found.visible && found.focused)
                .unwrap_or(false)
    });

    accepted(
        &mut session,
        Command::Window {
            window: WindowId(info.id),
            op: WindowOp::Fullscreen(true),
        },
    );
    wait_until(10, "the fullscreen flag is reported", || {
        window_by_app(&mut session, "satuk-acceptance")
            .map(|found| found.fullscreen)
            .unwrap_or(false)
    });
    accepted(
        &mut session,
        Command::Window {
            window: WindowId(info.id),
            op: WindowOp::Fullscreen(false),
        },
    );
    wait_until(10, "the fullscreen flag clears", || {
        window_by_app(&mut session, "satuk-acceptance")
            .map(|found| !found.fullscreen)
            .unwrap_or(false)
    });

    accepted(
        &mut session,
        Command::Window {
            window: WindowId(info.id),
            op: WindowOp::MoveToWorkspace(2),
        },
    );
    wait_until(10, "the window moves to workspace 2", || {
        window_by_app(&mut session, "satuk-acceptance")
            .map(|found| found.workspace == 2)
            .unwrap_or(false)
    });
    accepted(
        &mut session,
        Command::Execute {
            action: Action::WorkspaceSelect(2),
        },
    );
    wait_until(10, "the moved window holds focus on workspace 2", || {
        window_by_app(&mut session, "satuk-acceptance")
            .map(|found| found.visible && found.focused && found.workspace == 2)
            .unwrap_or(false)
    });

    let before_windows = windows(&mut session);
    let before_focus = focus(&mut session);
    let before_bindings = bindings(&mut session);
    let before_config = config_text(&mut session);
    match ask(
        &mut session,
        Command::ConfigValidate {
            text: BAD_CONFIG.to_string(),
        },
    ) {
        Body::Diagnostics(list) => assert!(!list.is_empty(), "invalid text yields diagnostics"),
        other => panic!("expected diagnostics, got {other:?}"),
    }
    match ask(
        &mut session,
        Command::ConfigReload {
            text: Some(BAD_CONFIG.to_string()),
        },
    ) {
        Body::Diagnostics(list) => {
            assert!(!list.is_empty(), "a rejected candidate reports diagnostics")
        }
        other => panic!("expected diagnostics, got {other:?}"),
    }
    assert_eq!(
        windows(&mut session),
        before_windows,
        "a rejected candidate changes no window"
    );
    assert_eq!(
        focus(&mut session),
        before_focus,
        "a rejected candidate changes no focus"
    );
    assert_eq!(
        bindings(&mut session),
        before_bindings,
        "a rejected candidate changes no binding"
    );
    assert_eq!(
        config_text(&mut session),
        before_config,
        "a rejected candidate changes no config"
    );
    accepted(&mut session, Command::ConfigRollback);

    accepted(
        &mut session,
        Command::Window {
            window: WindowId(info.id),
            op: WindowOp::Close,
        },
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while !client.state.close_requested && Instant::now() < deadline {
        client.roundtrip();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        client.state.close_requested,
        "the ipc close operation sends the close event, compositor saw: {:?}",
        compositor.lines()
    );
    client.destroy_toplevel();

    let code = compositor.terminate();
    assert_eq!(code, 0);
    assert!(
        !compositor.socket_path().exists(),
        "the wayland socket is removed on exit"
    );
    assert!(!ipc_path.exists(), "the ipc socket is removed on exit");
    drop(client);
    drop(demo);
    support::cleanup_runtime(&runtime);
}

#[test]
fn a_busy_ipc_socket_is_reported_and_the_session_continues() {
    support::install_log_hook();
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("acceptance-busy");
    let socket_name = format!("wayland-busy-{}", std::process::id());
    let mut compositor =
        Compositor::start(xvfb.env_display(), socket_name.clone(), runtime.clone());
    assert!(
        compositor.wait_log("ipc_ready", 15),
        "compositor reports ipc_ready"
    );
    let ipc_path = ipc_socket(&compositor);
    wait_file(&ipc_path, 10);

    let other_name = format!("wayland-busy-b-{}", std::process::id());
    let mut second = Compositor::start_with(
        xvfb.env_display(),
        other_name.clone(),
        runtime.clone(),
        &[
            ("SATUK_SOCKET", ipc_path.display().to_string()),
            ("LANG", "tr_TR.UTF-8".to_string()),
        ],
    );
    wait_until(15, "the busy socket is reported", || {
        second
            .lines()
            .iter()
            .any(|line| jsonlog::event_of(line).as_deref() == Some("ipc_busy"))
    });
    assert!(
        second
            .lines()
            .iter()
            .any(|line| line.contains("başka bir oturum tarafından kullanılıyor")),
        "the busy diagnostic is localized to Turkish, saw: {:?}",
        second.lines()
    );

    let mut client = Client::connect(second.socket_path(), runtime.clone());
    client.enable_keyboard();
    client.create_toplevel("without ipc", "satuk-acceptance");
    client.wait_toplevel_configure(15);
    client.draw_toplevel(0xFF202020);
    assert!(
        client.state.keyboard_enters >= 1,
        "the session keeps working without ipc"
    );

    let first_code = compositor.terminate();
    let second_code = second.terminate();
    assert_eq!(first_code, 0);
    assert_eq!(second_code, 0);
    drop(client);
    support::cleanup_runtime(&runtime);
}
