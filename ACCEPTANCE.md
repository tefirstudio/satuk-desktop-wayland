## Purpose

Build a native Wayland compositor in Rust using Smithay and the shared policy. Keep rendering and input alive when the shell is unavailable. Provide XWayland compatibility as an optional separate capability.

## Implementation

1. Start nested inside an isolated graphical session. Bring up a socket with a unique name, paint a known surface, map a real terminal, exchange keyboard focus and close gracefully. Ship a direct DRM/KMS backend only after nested operation is repeatable. Use seat and session management for device access.
2. Implement the relevant xdg-shell lifecycles, configure and acknowledge sequencing, subsurfaces, popups, server and client decorations, layer surfaces and exclusive zones. Handle output transforms, fractional scaling, damage, cursors, presentation feedback and monitor hotplug. Publish supported protocol versions.
3. Route libinput through xkbcommon. Track press and release by seat, serialize keymaps, publish repeat settings, clear held state on focus loss and device removal. Handle pointer constraints, relative motion, touchpads, gestures, compose and input methods. Test clipboard, drag and drop and selection ownership.
4. Drive rendering from damage, animation deadlines and presentation. Avoid idle swap loops. Keep a documented CPU-capable graphics path and verify it with 3D disabled. A software shell renderer alone does not prove software composition works. Use direct scanout only when valid and restore normal composition for overlays and capture.
5. Integrate the shell, portal and session locker. Honor locked state on all outputs including new ones and fail closed if the locker crashes. Isolate XWayland lifecycle and selection transfer. Do not require XWayland for native Wayland clients.

## Acceptance

- Exercise native clients from at least two independent toolkits, transient dialogs, fullscreen, copy and paste, multi-monitor scale and hotplug. Test with XWayland off and on.
- Record the first output frame, first useful client frame and shell readiness separately. Detect black frames by captured content during a known bright test, including compositor restart and logout.
- Test suspend, seat switch, keyboard removal, slow clients and shell failure. Recover without losing other applications. Confirm an untouched desktop sleeps and a software-only guest can reach a usable session.
