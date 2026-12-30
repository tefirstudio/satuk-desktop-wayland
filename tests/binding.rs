mod support;

use std::time::{Duration, Instant};

use support::client::Client;
use support::compositor::Compositor;
use support::unique_runtime;
use support::xtest::{Injector, X_LEFT, X_SHIFT_L, X_SPACE, X_SUPER_L};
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

fn wait_enters(client: &mut Client, minimum: u32, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        client.roundtrip();
        if client.state.keyboard_enters >= minimum {
            return;
        }
        assert!(Instant::now() < deadline, "client never reached {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn wait_leaves(client: &mut Client, minimum: u32, label: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        client.roundtrip();
        if client.state.keyboard_leaves >= minimum {
            return;
        }
        assert!(Instant::now() < deadline, "client never reached {label}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn floating_chord_and_focus_chord_follow_the_bindings() {
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("binding");
    let socket_name = format!("wayland-binding-{}", std::process::id());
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
    injector.chord(&[X_SUPER_L, X_SHIFT_L], X_SPACE);

    wait_size(&mut second, 819, 460, "floating");
    wait_size(&mut first, 1366, 768, "master alone");

    injector.chord(&[X_SUPER_L, X_SHIFT_L], X_SPACE);
    wait_size(&mut second, 683, 768, "tiled again");
    wait_size(&mut first, 683, 768, "master back");

    injector.chord(&[X_SUPER_L], X_LEFT);
    wait_enters(&mut first, 2, "first client refocused");
    wait_leaves(&mut second, 1, "second client unfocused");

    let code = compositor.terminate();
    assert_eq!(code, 0);
    drop(first);
    drop(second);
    support::cleanup_runtime(&runtime);
}
