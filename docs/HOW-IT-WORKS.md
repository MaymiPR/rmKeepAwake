# How it works

## The signal

The tablet's interface (xochitl) goes to sleep in two steps. With the sleep delay in Settings, Battery set to 5
minutes, its light sleep timer runs out 4 minutes after the last use (the journal says `Light sleep timer timed out`
and `Changing display state from Normal to DeepSleep`), and the tablet suspends about 34 seconds later. Any use starts
the timer over.

What counts as use, tested on a Paper Pro Move with software 3.29.1:

| Written to the pen's input device every 20 to 30 s | Counted as use |
|---|---|
| Pen in range (`BTN_TOOL_PEN` 1), a distance, a report; pen out of range, a report | no: the light sleep came 4 minutes after each wake |
| Pen in range with a position (`ABS_X`, `ABS_Y`, `ABS_DISTANCE`), a report; a move of 10 units, a report; pen out of range, a report | yes: no sleep while it ran; the light sleep came 4 minutes after the last one |

rmKeepAwake writes the second, with the distance also changing by 1 in the second report. A write to an input device
takes whole events (24 bytes each on the Paper Pro); the whole movement goes in one write, so the pen is never left
"in range" (which would stop the touch screen until a real pen came near).

The kernel keeps the last value of each axis and drops an event that repeats it, for every reader. A movement that
wrote the same distance every time delivered it only once: an interface started afterwards, with no real pen use
since, never saw a distance and counted none of the movements as use (found on 2026-12-19, after an interface
restart). So every axis changes within each movement and ends on a value the next movement's first report differs
from.

## The service

`rmkeepawake.service` runs `/home/root/rmkeepawake/rmkeepawake run`. It:

1. finds the pen: the input device named `Elan marker input` that has `BTN_TOOL_PEN` and the X and Y axes; and the
   touch screen, the other device with multi-touch positions. Without the pen it stops with an error and writes
   nothing (systemd tries five times in ten minutes, then gives up until the next boot);
2. reads the switch and the hold files, and watches their folders for changes (inotify);
3. while held, writes the pen movement every 30 seconds, over a point three quarters along each axis, hovering half
   way up the distance range; not while the pen is in range or touching or a finger rests on the screen (`EVIOCGKEY`),
   and not within 30 seconds of any real event from the pen or the touch screen. It reads those two devices only when
   a movement is due: their events carry their own time, so the queue since the last look says when the tablet was
   last used, and writing on the tablet never wakes the service. Found in use, it looks again when the 30 seconds
   have passed;
4. writes its state to `/run/rmkeepawake/state` on every change and every movement.

It wakes only when the switch or a hold file changes, when a movement is due, and when a hold ends by itself.

It never grabs the input devices, never writes `BTN_TOUCH` or pressure, and has no network (`PrivateNetwork=yes`). The
rest of the system is read-only to it (`ProtectSystem=strict`); it writes only its runtime folder (`0700`, its files
`0600`), reads its own folder read-only, and may open no device but the input devices (`DevicePolicy=closed`,
`DeviceAllow=char-input rw`). It cannot gain privileges, load kernel modules, change kernel settings or cgroups, or
make memory both writable and executable. systemd restarts it only when it fails, at most five times in ten minutes.
The unit names no other service: it waits for nothing and nothing waits for it, so it can neither hold up nor
restart the interface.

### The 4 hour cap

A timed hold lasts at most 4 hours from when its holder began it, however often it is renewed, and deleting or
rewriting the file does not start a new 4 hours. The cap is a guard against an app that forgets to let go, not a
guarantee: a holder that uses a new name each time, or a restart of the service (which forgets the holds), starts a
new 4 hours. The switch has no cap at all, by the owner's decision.

### Across a restart of the interface, a reboot, an OS update

| Event | What happens |
|---|---|
| The interface restarts | Nothing: the service does not depend on it and keeps its pen device open. Every movement changes each axis, so the new interface sees a whole movement from the first one on. |
| The tablet reboots | The service starts with the system; the switch is on the home partition and stays as it was. Timed holds are gone. |
| The tablet sleeps (power button) | The service sleeps with it and goes on when it wakes. It does not wake the tablet. |
| An OS update | The new system has no service file: nothing holds until `rmkeepawake repair` (or the server's repair) puts it back. The binary and the switch stay on `/home`. |
| The service stops or is removed | Nothing holds; the tablet sleeps as usual. |

## Every file it writes

| Path | When | Lasts |
|---|---|---|
| `/home/root/rmkeepawake/rmkeepawake` | install | until uninstall |
| `/home/root/rmkeepawake/version.txt` | install | until uninstall |
| `/home/root/rmkeepawake/switch` | install (`off`, only when missing), `on`, `off` | until uninstall |
| `/home/root/xovi/exthome/qt-resource-rebuilder/rmkeepawake-3.29.qmd` (the Battery toggle) | install and repair, on software 3.29 with qt-resource-rebuilder; removed on another version | until uninstall |
| `/run/rmkeepawake/state`, `/run/rmkeepawake/holds/` | the service, while it runs | until the service stops |
| `/run/rmkeepawake/holds/<name>` | `hold` (and QML holders) | until the service stops |
| `/etc/systemd/system/rmkeepawake.service` | install, repair | until uninstall or an OS update |
| `/etc/systemd/system/multi-user.target.wants/rmkeepawake.service` (a link) | install, repair | until uninstall or an OS update |

Each file is written through a temporary file beside it (`.<name>.new` or `<name>.new`) that is renamed into place.
The two files in `/etc` are written twice, like xovi-tripletap-rs does: through the running `/etc` (an overlay in
memory, so systemd sees them at once) and into the root partition's own `/etc` (so they last across a reboot). For
the second, a thread of the installer makes the read-only root partition writable in a private mount namespace,
writes, and makes it read-only again; if the kernel refuses that as busy, the installer drops the kernel's file name
caches (`2` to `/proc/sys/vm/drop_caches`) and tries again. Nothing else on the root partition is touched, and the
interface is never restarted.

`uninstall` stops the service, removes both files from both `/etc` copies and the toggle's patch, and deletes
`/home/root/rmkeepawake` and `/run/rmkeepawake`.

## The toggle

The patch adds one panel at the end of Settings, Battery, after the interface's own toggles, and two timers. While
the page shows it reads `/home/root/rmkeepawake/version.txt` (the panel shows only when it is there) and
`/run/rmkeepawake/state` every 5 seconds; a tap writes `on` or `off` to `/home/root/rmkeepawake/switch`. It changes
nothing else on the page and reads no other file.

## Battery

Measured on a Paper Pro Move (2026-12-19, front light off, Wi-Fi on, 10 minutes held by the switch): the battery gauge
showed about 115 mA on average, about 5% of the battery an hour. Asleep, the tablet uses a small fraction of that. The
service's own share (one wake and one write every 30 seconds) is too small to see in those numbers.

## What was tested

- The signal, on a Paper Pro Move with software 3.29.1 (2026-12-19), with a test script before the service existed:
  see the table above.
- Version 0.1.0 on the same tablet (2026-12-19): installed without restarting the interface (the root partition
  read-only again afterwards); with the switch on from 05:24:54 the tablet stayed awake past the moment it would have
  slept (4 minutes after its wake at 05:24:05) until the switch went off at 05:34:37, more than two sleep delays, with
  a movement every 30 seconds; switched off, its light sleep came at 05:38:25, exactly 4 minutes after the last
  movement. A 40 second hold ended at its deadline, and a hold that was not renewed ended by itself after 3 minutes.
  `uninstall` left nothing: no unit or link in the running `/etc` or in the root partition's own `/etc` (checked
  through a read-only bind of `/`), no folders, no patch. The Battery toggle's patch loads with qmldiff.
- The Battery toggle, by the owner on the same tablet (2026-12-19): it shows at the end of Settings, Battery, turns
  the switch on and off, and writing for a minute with the switch on behaved normally; the service sent no movement
  while they wrote.
- A timed hold from rmPaprika (2026-12-19): a 10 minute timer held the tablet awake, its `0` let go at once,
  and the light sleep came 4 minutes after the last movement.
- A bug found the same night: after the interface restarted, with no real pen use since, the switch held nothing; the
  movement wrote the same distance every time, and the kernel delivers a repeated value only once (see the signal
  above). Fixed by changing the distance within each movement; the fix still has to be proven on the tablet across an
  interface restart and a sleep and wake by the power button.
- Not yet measured: the service's own processor time while someone writes with the switch on.
- In CI: the rules for the switch and holds and for when to move the pen, the event layout and the kernel's filter,
  the pen search, the unit, the lines for scripts, and the lasting writes on real mounts shaped like the tablet's
  (`tests/overlay.sh`).
