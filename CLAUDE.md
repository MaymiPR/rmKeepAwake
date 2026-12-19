# CLAUDE.md: instructions for working in rmKeepAwake

Keep a reMarkable Paper Pro tablet awake from the tablet itself, while a switch is on or a timed hold runs. One small
static Rust binary with its systemd service. Read this page first, then [CONTRIBUTING.md](CONTRIBUTING.md).

## The check

```text
scripts/check.sh   lint, clippy (zero warnings), unit tests; the tablet build where the tools exist, else CI
scripts/build.sh   the static aarch64 binary into dist/, with SHA256SUMS (CI runs it)
```

## Where things are

- `src/hold.rs`: the rules for the switch and the holds (4 h cap, 3 min lease, 10 min rest, 16 holders), and when
  to move the pen (never within 30 s of real input or while a pen or finger is down). Pure.
- `src/pen.rs`: the pen movement's bytes, the capability bitmaps, the known pen names; the devices on Linux.
- `src/setup.rs`: paths, the unit, the status and state lines. `src/service.rs`: the commands and the service loop.
- `src/persist.rs`: lasting writes to the root partition's own `/etc`, the same module as xovi-tripletap-rs
  (proven there and in `tests/overlay.sh`).
- `docs/INTERFACE.md`: what other programs rely on (the rmfakecloud-rs link script and web page, rmPaprika, the
  Battery toggle). Change it only with a changelog entry, and tell those projects.

## Rules

- Work on a branch and merge through a pull request with squash auto-merge once Lint and CI pass.
- Tests run on a computer without a tablet; anything that touches the tablet is behind `cfg(target_os = "linux")`.
- Nothing is installed on the maintainer's computer to build for the tablet: CI builds the binary.
- Before the maintainer tags a release, a pull request renames `## [Unreleased]` in CHANGELOG.md to
  `## [x.y.z] - YYYY-MM-DD`: the release workflow takes the release notes from that section.
- The safety rules from the project's audit stay: no movement within 30 s of real input, never `BTN_TOUCH`, pressure
  or a grab, the pen found by name and capabilities and nothing written otherwise, the whole movement in one write,
  the hold and switch files read as untrusted input, a tested uninstall.

## Never

- Never write a host name, address, device id, account name or token of a real installation into a tracked file, a
  commit message, an issue or a log excerpt. Examples use `example.com` and `CHANGE_ME`.
- Never push a tag: releases are the maintainer's.
- Never touch the tablet's bootloader, partitions, A/B slots or firmware, and never restart the interface from here
  (the tablet reboots itself on its fifth interface start in ten minutes).
- Never copy reManager's code (GPL-3.0); only its behaviour was studied.
