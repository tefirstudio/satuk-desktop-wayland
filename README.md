# Satuk Wayland Compositor

[![Checks](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml/badge.svg)](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml)

Smithay-based Wayland compositor for Satuk Desktop. The compositor reuses the shared policy library `satuk-desktop-core` (`satuk::desktop::Desktop`) for layout, keybindings and window state, and keeps rendering and input alive when the shell is unavailable.

**Stage** · A nested-only compositor runs today: it opens a window inside an existing X session (Xvfb in tests), advertises a Wayland socket, tiles real Wayland clients in a master-stack layout, handles the xdg toplevel lifecycle, keyboard focus and chords, floating, layer surfaces with exclusive zones, close requests and a clean SIGTERM shutdown. Verified end to end on Xvfb with real shared-memory clients and XTEST keyboard injection. Not implemented yet: the direct DRM/KMS backend, libinput and session seat handling, XWayland, pointer constraints, relative motion, gestures, input methods, clipboard and drag and drop transfer, presentation feedback and damage timing, output hotplug, direct scanout, screen capture protocols and the IPC transport for shell and session effects.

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

## Protocols

Advertised to clients, with the version Smithay 0bb29c0 implements:

- `wl_compositor` 5, `wl_surface`, `wl_subcompositor` and subsurfaces, `wl_region`
- `wl_shm` 2 with `wl_shm_pool`, ARGB8888 and XRGB8888 among the supported formats
- `xdg_wm_base` with the full toplevel lifecycle: initial and tiled configures, `ack_configure` serial tracking, title, app id, min and max sizes, parent (transient), window geometry, close requests, maximized and fullscreen state, plus `xdg_popup` configure basics and repositioning
- `wl_seat` 8 with `wl_keyboard` (xkbcommon keymap, repeat info 400 ms delay and 25 ms rate, enter and leave with the focused surface) and `wl_pointer` (motion, button, axis, enter and leave with surface-local coordinates)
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

## Community

[Contributing](CONTRIBUTING.md) · [Conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) · [Issues](https://github.com/tefirstudio/satuk-desktop-wayland/issues)

License pending. No open source license has been granted.
