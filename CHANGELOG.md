# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html). Tags are v and the version, for example `v1.2.3`.

## [Unreleased]

### Added

- `rmkeepawake run`, the service: while the switch is on or a timed hold runs, it writes a hovering pen movement to
  the Paper Pro family's pen every 30 seconds, which the interface counts as use; never within 30 seconds of real pen
  or touch input or while a finger rests on the screen, never a touch or pressure, and nothing on a tablet whose pen
  it does not know. It reads the pen's and the touch screen's queued events only when a movement is due, so writing on
  the tablet never wakes it. Every axis changes within each movement, so an interface started after the last real pen
  use still counts it. The service runs hardened: no network, no writes outside its runtime folder, no device but the
  input devices, restarted only when it fails.
- `on`, `off`, `hold NAME SECS` and `status`, with one stable status line for scripts; timed holds last at most four
  hours and end when their holder stops renewing them for three minutes.
- `install`, `repair` and `uninstall` (each with `--dry-run`): the service is installed lastingly without unmounting
  `/etc` and without restarting the interface; uninstall removes everything it wrote.
- The files for QML apps and patches (the switch, the holds, the state; root's alone), documented in
  [docs/INTERFACE.md](docs/INTERFACE.md).
- A "Keep awake" toggle in the tablet's Settings, Battery (a qt-resource-rebuilder patch for software 3.29), put in
  place by `install` and `repair` and removed by `uninstall` and on another software version; `status` reports it as
  `toggle=`. Its blocks are closed, which qmldiff needs to load it. It names who holds in words ("Kept awake by a
  Paprika timer"), and points to the server's Tools when the service is not running.
- A static binary for the Paper Pro family (`aarch64`), with `SHA256SUMS` and a build provenance attestation.
