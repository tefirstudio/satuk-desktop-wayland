mod support;

use std::time::{Duration, Instant};

use support::client::Client;
use support::compositor::Compositor;
use support::unique_runtime;
use support::xtest::{Injector, X_Q};
use support::xvfb::Xvfb;

const HALF_WIDTH: i32 = 683;
const HEIGHT: i32 = 768;

fn wait_size(client: &mut Client, width: i32, height: i32) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        client.roundtrip();
        if client.state.toplevel_configure == Some((width, height)) {
            client.pump(
                |state| state.toplevel_configure == Some((width, height)),
                15,
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "client never received configure {width}x{height}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_keys_stable(client: &mut Client) -> usize {
    let mut count = client.state.keys.len();
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        client.roundtrip();
        let fresh = client.state.keys.len();
        if fresh != count {
            count = fresh;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    count
}

#[test]
fn two_clients_tile_master_stack_and_keys_reach_focus() {
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("tiling");
    let socket_name = format!("wayland-tiling-{}", std::process::id());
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

    wait_size(&mut second, HALF_WIDTH, HEIGHT);
    wait_size(&mut first, HALF_WIDTH, HEIGHT);

    assert!(second.state.keyboard_enters >= 1, "second client has focus");
    assert!(first.state.keyboard_leaves >= 1, "first client lost focus");

    let injector = Injector::connect(&xvfb.env_display());
    let injected = injector.type_string(&[38, 38, 38, 38, 38]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while second.state.keys.len() < injected * 2 && Instant::now() < deadline {
        second.roundtrip();
        std::thread::sleep(Duration::from_millis(30));
    }
    let stable = wait_keys_stable(&mut second);
    assert_eq!(
        stable,
        injected * 2,
        "the focused client receives every press and release"
    );
    assert!(
        second.state.keys.iter().all(|(key, _)| *key == 30),
        "injected keys arrive as evdev codes without duplication"
    );
    assert!(
        first.state.keys.is_empty(),
        "the unfocused client receives no keys"
    );

    let focus_lines = compositor.lines();
    let _ = focus_lines;
    let code = compositor.terminate();
    assert_eq!(code, 0);
    drop(first);
    drop(second);
    support::cleanup_runtime(&runtime);
    let _ = X_Q;
}
