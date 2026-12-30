# Satuk Wayland Compositor

[![Checks](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml/badge.svg)](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml)

Smithay-based Wayland compositor for Satuk Desktop. The compositor reuses the shared policy library `satuk-desktop-core` (`satuk::desktop::Desktop`) for layout, keybindings and window state, and keeps rendering and input alive when the shell is unavailable.

**Stage** · A nested-only compositor runs today: it opens a window inside an existing X session (Xvfb in tests), advertises a Wayland socket, tiles real Wayland clients in a master-stack layout, handles the xdg toplevel lifecycle, keyboard focus and chords, floating, layer surfaces with exclusive zones, close requests, a clean SIGTERM shutdown, and an IPC socket that answers queries and applies commands through the shared policy. Verified end to end on Xvfb with real shared-memory clients, the prebuilt demo client and XTEST keyboard injection. Not implemented yet: the direct DRM/KMS backend, libinput and session seat handling, XWayland, pointer constraints, relative motion, gestures, input methods, clipboard and drag and drop transfer, presentation feedback and damage timing, output hotplug, direct scanout and screen capture protocols.

## Start here

Read the [implementation scope and acceptance cases](ACCEPTANCE.md) and [desktop architecture](https://github.com/tefirstudio/satuk-desktop). Run `bash scripts/check.sh` at the repository root. It enforces formatting, lint, tests and locked release builds.

Changes belong in this repository. The [integrated source tree](https://github.com/tefirstudio/satuk-desktop/tree/main/components/wayland) tracks the verified main revision.

## Backend and renderer

The first increment is nested only. The binary opens a plain X11 window through `x11rb` (pure Rust), renders into a pixman memory image with the Smithay `renderer_pixman` software renderer and presents the framebuffer with `XPutImage`. Rendering happens only on surface commits, input events, layout changes or output changes; there is no idle redraw loop.

The two Smithay backend candidates named for this stage are not usable on this target:

- `backend_winit`: the winit X11 path dlopens `libxkbcommon-x11.so` at startup and that library is not installed, so winit aborts before the first event.
- `backend_x11`: requires the `gbm` and `drm` development files (pkg-config) which are absent.

The nested window is therefore a small first-party X11 backend module (`src/x11.rs`) that feeds key, pointer and axis events into the same Smithay seat APIs a native backend would use, and the renderer is the Smithay pixman renderer over a compositor-owned image. The Smithay EGL and GLES paths are unused in this build because first-party code forbids `unsafe`, and the EGL display constructors of this Smithay revision are `unsafe`. Native dependency cost at runtime: `libX11`, `libxcb` and friends through x11rb, `libpixman-1` through the renderer, and `libxkbcommon` for the keymap. Rendering is CPU-only (Mesa software rendering is not involved in the nested path).

## Smithay revision

Pinned revision: `smithay = { git = "https://github.com/Smithay/smithay.git", rev = "0bb29c0e6719d72b8f77dfdd95d79cf0b6e78497" }` (master of 2026-12-29, crate version 0.7.0-dev). Enabled features: `wayland_frontend`, `renderer_pixman`. Everything else, including the DRM, GBM, libinput, udev, libseat, Vulkan, XWayland and winit backends, is compiled out. Smithay internally uses `unsafe` for EGL, GL and input handling; first-party code in this repository forbids `unsafe` and contains none.

## Socket rule

The socket name is `WAYLAND_DISPLAY` when set, otherwise `wayland-1`. The socket is created under `XDG_RUNTIME_DIR` with mode `0600`. If the name is already taken by a live compositor the process fails with a localized error (English or Turkish from `LC_ALL`, `LC_MESSAGES`, `LANG`, `LANGUAGE`). A stale socket file is removed before binding. The socket file is removed again on exit, including on `SIGTERM` and `SIGINT`.

## IPC

The compositor embeds the shared `satuk::ipc::Server` from `satuk-desktop-core`. The session manager exports `SATUK_SOCKET` as the full socket path and the compositor binds exactly there; when `SATUK_SOCKET` is unset the socket is derived as `$XDG_RUNTIME_DIR/satuk-desktop/wayland-<namespace>.sock`, taking the namespace from `SATUK_NAMESPACE` or, in its absence, from the compositor's own Wayland socket name, so standalone runs and tests work without a session manager. The directory is created with mode 0700 and the socket with mode 0600, following the shared library rules. If another session already serves the path the compositor logs a localized diagnostic (`ipc_busy`, English or Turkish from the environment) and keeps running without IPC; any other bind failure is logged as `ipc_unavailable`. The socket file is removed on exit, including on `SIGTERM` and `SIGINT`.

Queries (`ping`, `version`, `inspect`, `windows`, `workspaces`, `outputs`, `focus`, `bindings`, `config`, `config check`) answer from the live desktop state that the policy library tracks. Mutating commands (`config reload`, `config reset`, `config rollback`, `exec`, `window <id> <operation>`) are applied by the policy and the returned effects are executed exactly like compositor-driven ones: xdg configures, keyboard focus, raise, show and hide, close requests and launches. Every executed effect batch is broadcast to subscribers as `Notice::Effects`, including batches caused by keyboard chords, and a rejected config candidate changes nothing. `window` operations act on real toplevels: `close`, `focus`, `fullscreen`, `maximize`, `minimize`, `restore`, `toggle-floating` and `move <workspace>` map to the same policy events the seat input produces, and `toggle-floating` and `move` require the target to hold focus, as the shared library specifies.

The event loop is calloop based. The server listener is registered as a readiness source and the loop additionally drains the server behind a 100 ms bound, so a request on a quiet connection answers within that bound while an idle session neither renders nor spins. `satuk-core windows --socket <path>` and the sibling queries `workspaces`, `outputs`, `focus` and `bindings`, `satuk-core exec <action> --socket <path>`, `satuk-core window <id> <operation> --socket <path>`, `satuk-core config get|check|reload|reset|rollback --socket <path>`, and `satuk-core subscribe --socket <path>` all work against a live session.

## Protocols

Advertised to clients, with the version Smithay 0bb29c0 implements:

- `wl_compositor` 5, `wl_surface`, `wl_subcompositor` and subsurfaces, `wl_region`
- `wl_shm` 2 with `wl_shm_pool`, ARGB8888 and XRGB8888 among the supported formats
- `xdg_wm_base` with the full toplevel lifecycle: initial and tiled configures, `ack_configure` serial tracking, title, app id, min and max sizes, parent (transient), window geometry, close requests, maximized and fullscreen state, plus `xdg_popup` configure basics and repositioning
- `wl_seat` 8 with `wl_keyboard` (xkbcommon keymap, repeat info 400 ms delay and 25 ms rate, enter and leave with the focused surface) and `wl_pointer` (motion, button, axis, enter and leave with surface-local coordinates). The keymap is published only after the compositor compiles its RMLVO combination (`evdev`, `pc105`, `us`) with the same xkbcommon the seat uses: the names are logged as `keyboard_ready`, a compile failure reports a localized diagnostic and retries the stock `base` rules before giving up. Clients that bind `wl_seat` version 1 receive the keymap through a tempfile whose shared file offset sits at the end of the data in the pinned Smithay revision, so before each flush the compositor duplicates the keymap content behind that offset (traced as `keymap_repaired`) and such clients read the full keymap and parse it with zero errors
- `wl_output` 4 with modes, geometry, scale 1 and done events, plus `xdg_output`
- `wl_data_device` selection plumbing (no transfer yet)
- `xdg_decoration` 2 preferring server-side decorations
- `zwlr_layer_shell_v1` 5 with surfaces, anchors, margins, exclusive zones and keyboard interactivity
- `wp_viewporter` 1 and `wp_fractional_scale` 1 manager globals at startup (scale stays 1 in the nested output)

## Composition policy

A mapped toplevel becomes `Event::WindowAdded` in the policy library. Layout effects drive xdg configures with serial tracking; `Effect::Focus` moves `wl_keyboard` focus; `Effect::Raise` changes render order; `Effect::Show` and `Effect::Hide` decide rendering and input; `Effect::State` carries fullscreen and maximize; `Effect::Close` sends the toplevel close event; `Effect::Launch` spawns `gtk-launch` with a validated desktop id and the compositor's Wayland environment; `Effect::Shell`, `Effect::Session`, `Effect::Layout` and `Effect::Config` are logged as JSON lines on stderr for now. A pressed chord that matches a binding is consumed by the compositor, forwarded to the policy as `Event::Key` and never reaches the focused client. Layer surfaces report their exclusive zones as `Event::OutputReserved` and the policy re-tiles around them.

## Verified on Xvfb

`cargo test` starts `Xvfb :<n> -screen 0 1366x768x24 -nolisten tcp` (n at or above 200, stopped by exact pid on every path), spawns `satuk-wayland` with a unique `WAYLAND_DISPLAY` and a temporary `XDG_RUNTIME_DIR`, and drives real clients written against `wayland-client` and the xdg shell and shm protocols:

- Startup, socket presence, client map with keyboard enter, first frame log, clean `SIGTERM` exit with no leftover process or socket.
- Two clients receive the two halves of the output (683x768) and the second holds focus. XTEST-injected key presses reach the focused client with the same count, evdev codes and no duplicates or stuck keys; the unfocused client receives none.
- `Super+Shift+Space` floats the focused client into the centered sixty percent rectangle (273,154,819,460) and back; `Super+Left` moves focus between clients.
- A layer surface with an exclusive zone of 32 at the top edge configures to 1366x32 and re-tiles both clients to y=32 with height 736.
- The close key sends the close event to the focused client; after the client destroys its surface the survivor takes the whole output.
- The acceptance test binds the IPC socket, runs the prebuilt `satuk-demo` Wayland client (found through `SATUK_DEMO_BIN`, with the build server's evidence tools path as the fallback) under a 60 second bound and asserts the demo map event; the demo acks its first configure and holds focus while it lives. The prebuilt demo binds `wl_compositor` at version 1 and then uses `wl_surface.damage_buffer`, a request that exists since wl_surface version 4. libwayland-based compositors never validate request versions on the server, while the pure Rust `wayland-backend` server validates them and kills the client with a protocol error right after the map, so on this stack the demo cannot get past the map until the demo binds a higher version or the Rust backend adopts libwayland's leniency; the test prints the documented outcome and continues with the rest of the gate.
- The same acceptance test then drives a real client through the IPC socket: keyboard enter, XTEST-injected keys arriving exactly (none missing, extra, stuck or duplicated), `exec workspace.2` and `workspace.1` moving focus and visibility, `window fullscreen` and `window move` acting on the real toplevel, a rejected config candidate leaving windows, focus, bindings and config text untouched, `window close` delivering the close event, the effect broadcast reaching a subscriber, both sockets removed on exit and a clean `SIGTERM` exit code of 0.
- A second session started with `SATUK_SOCKET` pointing at the first session's IPC socket logs the localized busy diagnostic (Turkish under `LANG=tr_TR.UTF-8`) and keeps serving clients without IPC.

## Community

[Contributing](CONTRIBUTING.md) · [Conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) · [Issues](https://github.com/tefirstudio/satuk-desktop-wayland/issues)

License pending. No open source license has been granted.
