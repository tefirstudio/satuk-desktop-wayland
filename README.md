# Satuk Wayland Compositor

[![Checks](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml/badge.svg)](https://github.com/tefirstudio/satuk-desktop-wayland/actions/workflows/check.yml)

Smithay-based Wayland compositor and XWayland integration for Satuk Desktop.

**Stage** · Design and acceptance criteria. This repository has no runnable desktop component or published release yet.

Build a native Wayland compositor in Rust using Smithay and the shared policy. Keep rendering and input alive when the shell is unavailable. Provide XWayland compatibility as an optional separate capability.

## Start here

Read the [implementation scope and acceptance cases](ACCEPTANCE.md) and [desktop architecture](https://github.com/tefirstudio/satuk-desktop). Run `bash scripts/check.sh` at the repository root. It checks project structure today. It enforces formatting, lint, tests and release builds once a Rust manifest exists.

Changes belong in this repository. The [integrated source tree](https://github.com/tefirstudio/satuk-desktop/tree/main/components/wayland) tracks the verified main revision.

## Community

[Contributing](CONTRIBUTING.md) · [Conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) · [Issues](https://github.com/tefirstudio/satuk-desktop-wayland/issues)

License pending. No open source license has been granted.
