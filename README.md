<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/branding/rmkeepawake-banner-dark.svg">
    <img src="docs/branding/rmkeepawake-banner-light.svg"
      alt="rmKeepAwake: keep a reMarkable awake from the tablet itself" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/MaymiPR/rmKeepAwake/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/MaymiPR/rmKeepAwake/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Tested on: Paper Pro Move, software 3.29.1" src="https://img.shields.io/badge/tested%20on-Paper%20Pro%20Move%2C%203.29.1-1d2333">
  <a href="LICENSE"><img alt="License: AGPL v3" src="https://img.shields.io/badge/license-AGPL--3.0-0E7C66"></a>
  <a href="https://claude.com/claude-code"><img alt="Built with Claude Code" src="https://img.shields.io/badge/built%20with-Claude%20Code-D97757?logo=claude&logoColor=white"></a>
</p>

# rmKeepAwake

Keep a reMarkable Paper Pro tablet awake from the tablet itself, with a switch and timed holds for a home server's
web page, the tablet's Battery settings and apps such as rmPaprika. One small static Rust service that writes a
hovering-pen event the interface counts as use; installs without restarting the interface.

> **While it holds, the tablet does not sleep: it stays unlocked for whoever picks it up, and it uses battery.**

A reMarkable goes to sleep a few minutes after the last time you touched it (the delay is in Settings, Battery). That
is right most of the time, and wrong when the tablet shows a recipe while you cook, a score while you play, or a page
you read from across the room. rmKeepAwake keeps it awake while you ask it to, and lets it sleep again as soon as you
stop asking.

xovi and its extensions are not needed for the service; the toggle in Settings, Battery needs xovi with
qt-resource-rebuilder. rmKeepAwake is an independent project. It is not affiliated
with, endorsed by or sponsored by reMarkable AS. reMarkable is their name and only says which tablets it works with.
Changing a reMarkable's system is at your own risk.

## How it works

The tablet's interface starts its sleep timer over whenever it sees use. While something asks rmKeepAwake to hold,
its service writes, every 30 seconds, a short pen movement to the pen's own input device: the pen comes into range
above the screen, moves a few units and goes away again. It never touches the screen (no contact, no pressure), so
nothing is drawn and nothing is pressed. The whole movement is one write, so it is never cut in half.

- When you use the pen or the screen yourself, it writes nothing for 30 seconds: your own use already counts, and a
  movement never lands in the middle of a stroke or a gesture.
- It holds while the **switch** is on, or while a **timed hold** runs. With neither, it writes nothing at all.
- It only knows the Paper Pro family's pen (the input device named `Elan marker input`). On any other tablet it
  finds no pen it knows and writes nothing.

A pen that only comes into range, without a position, is not counted as use by the interface (tested on a Paper Pro
Move, software 3.29.1): that is what reManager's and the home server's earlier keep-awake wrote, and why they did not
keep this tablet awake.

## The switch and timed holds

| Reason | Set by | Holds until |
|---|---|---|
| The switch | `rmkeepawake on` over SSH (the home server's web page), or the toggle in Settings, Battery | it is switched off. It stays on across a restart of the interface and a reboot. |
| A timed hold | an app on the tablet, such as rmPaprika while a timer runs | its deadline, or when the app stops renewing it for 3 minutes (the app closed or crashed), and at most 4 hours |

A hold that reached its 4 hours ends even when the app keeps asking; deleting and writing the hold again does not
start a new 4 hours. After 10 minutes without a hold the app may begin a new one. Holds are kept in memory and are
gone after a reboot. The 4 hours guard against an app that forgets to let go, not against a program that means to
keep the tablet awake: a holder that changes its name, or a restart of the service, starts a new 4 hours (and any
program running as root can turn the switch on).

## Battery

The service itself wakes once every 30 seconds for one write: its own cost is too small to measure. The cost is the
tablet staying awake: the screen keeps its picture (e-ink needs no power for that), but the processor and Wi-Fi do not
go to sleep. Measured on a Paper Pro Move: about 5% of the battery an hour while held
([details](docs/HOW-IT-WORKS.md#battery)). When nothing holds, the tablet sleeps exactly as without rmKeepAwake.

## Quick start

The home server's Mods page installs it as an Extra (never by default). By hand: download
`rmkeepawake-<version>-aarch64` and `SHA256SUMS` from the [latest release](https://github.com/MaymiPR/rmKeepAwake/releases/latest).
On your computer:

```sh
sha256sum -c --ignore-missing SHA256SUMS
gh attestation verify rmkeepawake-<version>-aarch64 --repo MaymiPR/rmKeepAwake   # optional
scp rmkeepawake-<version>-aarch64 root@<tablet>:/tmp/rmkeepawake
```

On the tablet, as root:

```sh
/tmp/rmkeepawake install --dry-run   # what would change; writes nothing
/tmp/rmkeepawake install
/home/root/rmkeepawake/rmkeepawake on
/home/root/rmkeepawake/rmkeepawake status
```

To remove it, with everything it wrote: `/home/root/rmkeepawake/rmkeepawake uninstall`.

## Usage

| Command | Does |
|---|---|
| `on`, `off` | Turns the switch on or off, then prints the status line as the service reports it. |
| `status` | One line: the installation, and what the service holds the tablet for now. Exits 3 when not installed. |
| `hold NAME SECS` | A timed hold for `NAME` for `SECS` seconds (at most 4 hours; `0` lets go). It ends after 3 minutes unless renewed. |
| `install` | Installs or upgrades the binary, its service and the Battery toggle, and starts the service. The switch starts off. |
| `repair` | Writes the service again after an OS update. |
| `uninstall` | Stops and removes the service and the toggle, and deletes `/home/root/rmkeepawake` and `/run/rmkeepawake`. |
| `run` | Keeps the tablet awake while held (what the service runs). |
| `version` | Prints the version. |

`--dry-run` with `install`, `repair` or `uninstall` says what would change and changes nothing. Nothing here restarts
the interface. After every OS update, run `status`; if it says `repair=needed`, run `repair`. The service's log is in
`journalctl -u rmkeepawake`.

## For other programs

Everything another program needs is in [docs/INTERFACE.md](docs/INTERFACE.md): the status line, the switch file, the
hold files and the state file, with a QML example for an app or patch inside the interface. In short:

- **Over SSH** (a server's web page): `rmkeepawake on`, `rmkeepawake off`, `rmkeepawake status`. Show what `status`
  says, never a flag of your own.
- **From QML** (an app or a qt-resource-rebuilder patch; xovi allows XMLHttpRequest to files): write a deadline in
  Unix seconds to `file:///run/rmkeepawake/holds/<name>` and write it again every 60 seconds while you need the
  hold; read `file:///run/rmkeepawake/state` for the true state.

## The toggle in Settings, Battery

`install` also puts a "Keep awake" toggle at the end of the tablet's own Settings, Battery page: a
qt-resource-rebuilder patch (`patch/rmkeepawake-3.29.qmd`), copied to `/home/root/xovi/exthome/qt-resource-rebuilder/`.
It shows after the interface next starts with xovi (rmKeepAwake never restarts it), and only while rmKeepAwake is
installed. It is made for the software version 3.29: on another version `install` and `repair` leave it out (and take
it away after an OS update), and `status` says `toggle=other-version`. Without it the service, the switch over SSH and
the timed holds work the same.

## Documentation

| Document | For |
|---|---|
| [docs/INTERFACE.md](docs/INTERFACE.md) | The lines, exit codes and files other programs can rely on |
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | Every file it writes, OS updates, the battery, what was tested |
| [CHANGELOG.md](CHANGELOG.md) | Changes per version |
| [CLAUDE.md](CLAUDE.md) | The design, and what is proven where |

## Building from source

Rust stable. `scripts/check.sh` runs the lint, clippy and the unit tests; `scripts/build.sh` makes the static
`aarch64` binary with `SHA256SUMS` (CI runs it, with Ubuntu's cross compiler).

## Contributing

Found a bug? Open an [issue](https://github.com/MaymiPR/rmKeepAwake/issues) with the version, your tablet's model and
software, and the output of `status`. To change the code, read [CONTRIBUTING.md](CONTRIBUTING.md).

## Security

**What it does.** It runs as root, reads the pen and the touch screen to see when you use them, and writes the pen
movement above to the pen's input device while held. It has no network access and no open port.

**What it does not.** It never touches the screen, never takes the input devices away from the interface, never
changes the interface or its settings, and never restarts it. With nothing holding, it writes nothing.

**What you do.** Remember that a held tablet stays unlocked. Check each download against `SHA256SUMS` (and its
attestation), and run `status` after every OS update.

A way to make it write anything but its pen movement, hold past its limits, or write outside the files it names, is a
security bug: please report it privately, as [SECURITY.md](SECURITY.md) describes, not in a public issue.

## How it was built, and what was learned from reManager

The code, the tests and this documentation are made with Claude (Anthropic's AI). The idea of keeping the tablet
awake with pen events comes from reManager (GPL-3.0), which writes "pen in range, then out of range" to the pen's
input device every 20 seconds while it is connected. Only that behaviour was studied; none of its code is used. On a
Paper Pro Move with software 3.29.1 that pen without a position did not count as use, so rmKeepAwake writes a pen
with a position and a small move instead, finds the pen by its name and capabilities, and runs on the tablet itself.

## License

rmKeepAwake is free software under the [GNU Affero General Public License v3](LICENSE).
