mod support;

use std::time::{Duration, Instant};

use support::client::Client;
use support::compositor::Compositor;
use support::jsonlog;
use support::unique_runtime;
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
fn layer_exclusive_zone_reserves_the_top_edge() {
    let xvfb = Xvfb::start();
    let runtime = unique_runtime("layer");
    let socket_name = format!("wayland-layer-{}", std::process::id());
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

    second.layer_surface(1366, 32);
    let layer_size = second.wait_layer_configure(15);
    assert_eq!(
        layer_size,
        (1366, 32),
        "the layer surface fills the top edge"
    );
    second.draw_layer(0xFF005500);

    wait_size(&mut first, 683, 736, "master shrunk");
    wait_size(&mut second, 683, 736, "stack shrunk");

    let lines = compositor.lines();
    let configures = jsonlog::matching(&lines, "configure");
    let moved: Vec<_> = configures
        .iter()
        .filter(|entry| {
            entry.get("y").and_then(|value| value.as_str()) == Some("32")
                && entry.get("height").and_then(|value| value.as_str()) == Some("736")
        })
        .collect();
    assert!(
        moved.len() >= 2,
        "both clients move below the reserved edge: {configures:?}"
    );
    let layer_configures = jsonlog::matching(&lines, "layer_configure");
    assert!(
        layer_configures
            .iter()
            .any(
                |entry| entry.get("y").and_then(|value| value.as_str()) == Some("0")
                    && entry.get("height").and_then(|value| value.as_str()) == Some("32")
            ),
        "the layer surface sits at the top edge"
    );

    let code = compositor.terminate();
    assert_eq!(code, 0);
    drop(first);
    drop(second);
    support::cleanup_runtime(&runtime);
}
