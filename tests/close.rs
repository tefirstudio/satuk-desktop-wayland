mod support;

use std::time::{Duration, Instant};

use support::client::Client;
use support::compositor::Compositor;
use support::unique_runtime;
use support::xtest::{Injector, X_Q, X_SUPER_L};
use support::xvfb::Xvfb;

fn wait_size(client: &mut Client, width: i32, height: i32, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        client.roundtrip();
        if client.state.toplevel_configure == Some((width, height)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "client never received {label} configure {width}x{height}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn close_key_closes_focus_and_survivor_takes_the_output() {
    support::install_log_hook();
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("close");
    let socket_name = format!("wayland-close-{}", std::process::id());
    let mut compositor =
        Compositor::start(xvfb.env_display(), socket_name.clone(), runtime.clone());

    let mut first = Client::connect(compositor.socket_path(), runtime.clone());
    first.enable_keyboard();
    first.create_toplevel("one", "satuk-test");
    first.wait_toplevel_configure(15);
    first.draw_toplevel(0xFF101010);

    let mut second = Client::connect(compositor.socket_path(), runtime.clone());
    second.enable_keyboard();
    second.create_toplevel("two", "satuk-test");
    second.wait_toplevel_configure(15);
    second.draw_toplevel(0xFF202020);
    wait_size(&mut second, 683, 768, "stacked");

    let injector = Injector::connect(&xvfb.env_display());
    injector.chord(&[X_SUPER_L], X_Q);

    let deadline = Instant::now() + Duration::from_secs(10);
    while !second.state.close_requested && Instant::now() < deadline {
        second.roundtrip();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        second.state.close_requested,
        "close key sends the close event, compositor saw: {:?}",
        compositor.lines()
    );

    second.destroy_toplevel();
    wait_size(&mut first, 1366, 768, "survivor full output");

    let code = compositor.terminate();
    assert_eq!(code, 0);
    drop(first);
    drop(second);
    support::cleanup_runtime(&runtime);
}
