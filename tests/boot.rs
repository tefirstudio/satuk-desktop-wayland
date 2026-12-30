mod support;

use support::client::Client;
use support::compositor::Compositor;
use support::jsonlog;
use support::unique_runtime;
use support::xvfb::Xvfb;

#[test]
fn compositor_boots_maps_client_and_exits_cleanly() {
    support::install_log_hook();
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("boot");
    let socket_name = format!("wayland-boot-{}", std::process::id());
    let mut compositor =
        Compositor::start(xvfb.env_display(), socket_name.clone(), runtime.clone());

    assert!(compositor.socket_path().exists(), "socket file exists");
    assert!(
        compositor.wait_log("first_frame", 15),
        "compositor renders a first frame"
    );

    let mut client = Client::connect(compositor.socket_path(), runtime.clone());
    client.enable_keyboard();
    client.create_toplevel("boot", "satuk-test");
    let size = client.wait_toplevel_configure(15);
    client.draw_toplevel(0xFF00FF00);
    assert_eq!(
        size,
        (0, 0),
        "initial configure leaves the size to the client"
    );

    assert!(
        compositor.wait_log("first_frame", 15),
        "first frame logged once"
    );
    let deadline_ms = 3_000;
    let start = std::time::Instant::now();
    while client.state.keyboard_enters == 0 && start.elapsed().as_millis() < deadline_ms {
        client.roundtrip();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        client.state.keyboard_enters >= 1,
        "client receives keyboard enter, compositor saw: {:?}",
        compositor.lines()
    );

    let code = compositor.terminate();
    assert_eq!(code, 0, "compositor exits with code zero on SIGTERM");
    let lines = compositor.lines();
    let shutdown = jsonlog::matching(&lines, "shutdown");
    assert_eq!(shutdown.len(), 1, "one shutdown line");
    assert!(
        !compositor.socket_path().exists(),
        "socket removed after shutdown"
    );

    drop(client);
    support::cleanup_runtime(&runtime);
}
