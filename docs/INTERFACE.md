# The interface

What other programs may rely on: the commands, the lines they print, the exit codes, and the files. Until 1.0.0 a
change is named in the changelog; from 1.0.0 on, a change to any of them is a new major version, and a new field is
not.

## Is it installed?

The mod is installed when `/home/root/rmkeepawake/rmkeepawake` is there (and `/home/root/rmkeepawake/version.txt`
holds its version, for example `0.1.0`). A program that finds neither offers to install it; nothing else on the tablet
depends on it.

## Commands (over SSH, as root)

```text
rmkeepawake on | off | status
rmkeepawake hold NAME SECS
rmkeepawake install [--dry-run] | repair [--dry-run] | uninstall [--dry-run]
rmkeepawake run | version | help
```

`on`, `off`, `hold` and `status` print one status line. `on`, `off` and `hold` first wait up to 3 seconds for the
service to take the change, so the line says what the service does after it, not what was asked.

## The status line

One line on standard output: the tool's name, `status`, then `key=value` fields separated by single spaces. Values hold
no spaces. A later version may add fields: read the keys you know and ignore the others.

```text
rmkeepawake status version=0.1.0 installed=yes unit=yes enabled=yes active=yes repair=no toggle=yes switch=on holding=yes reasons=switch,paprika until=1766150000 poked=1766149970 pen=event2
```

| Field | Values |
|---|---|
| `version` | This binary's version, without a `v`. |
| `installed` | `yes` when the binary is in `/home/root/rmkeepawake`. |
| `unit` | The service file and its link: `yes` in place, `no` missing, `until-restart` only in the running system, `after-restart` only in the lasting copy. |
| `enabled`, `active` | What systemd says of `rmkeepawake.service`. |
| `repair` | `needed` when the binary is there and the service is not in full (after an OS update); `repair` fixes it. |
| `toggle` | The toggle in Settings, Battery: `yes` in place, `no` not there, `other-version` (the software is not the one it is made for), `no-xovi` (qt-resource-rebuilder is not there). |
| `switch` | `on` or `off`: the switch. |
| `holding` | `yes` while the service holds the tablet awake. Always `no` when the service is not running. |
| `reasons` | Why it holds: `switch`, then the holders' names, comma separated; `none` without a reason. |
| `until` | When the last timed hold ends, in Unix seconds; `0` without one. |
| `poked` | When the service last wrote its pen movement, in Unix seconds; `0` never. |
| `pen` | The pen's input device (`event2`), or `none`. Present only while the service runs. |

Show the tablet's own answer: a web page shows `switch` and `holding` from this line, never a flag the server keeps.

The last line of `install`, `repair` and `uninstall`:

```text
rmkeepawake <installed|repaired|uninstalled> restart=no [dry-run=yes]
```

`restart` is always `no`: nothing here restarts the interface.

## Exit codes

| Code | Means |
|---|---|
| 0 | Done. |
| 1 | Failed; the reason is on standard error. |
| 2 | The command line was not understood; the usage is on standard error. |
| 3 | `on`, `off`, `hold`, `status`: the mod is not installed (the status line is still printed). |

`status` never fails: what it cannot read counts as not there.

## The files

| File | Written by | Read by | Holds |
|---|---|---|---|
| `/home/root/rmkeepawake/switch` | `rmkeepawake on/off`, a QML toggle | the service | `on` or `off` and a newline. Anything else is off. It survives a reboot. |
| `/run/rmkeepawake/holds/<name>` | a holder (QML, or `rmkeepawake hold`) | the service | A deadline in Unix seconds and a newline; `0` lets go. |
| `/run/rmkeepawake/state` | the service | anyone | The service's state line (below). Missing when the service is not running. |

All of them are root's alone (folders `0700`, files `0600`); the interface and its apps run as root. `/run/rmkeepawake`
is in memory: systemd makes it when the service starts and removes it when the service stops, so
holds are gone after a reboot or a stop.

### Holds

- `<name>`: 1 to 32 of `a-z`, `0-9` and `-`, not starting with `-`. Use your app's name (`paprika`).
- The file holds the deadline, the Unix time in whole seconds when the hold may end, for example the end of a timer.
- Write the file again at least every 60 seconds while you need the hold. A file not written for 3 minutes is a
  holder that went away, and its hold ends.
- A hold lasts at most 4 hours from when it began, even when renewed. Writing `0`, removing the file or rewriting it
  does not start a new 4 hours; only 10 minutes without a hold from that holder does. The cap is not a guarantee: a
  new name, or a restart of the service, starts a new 4 hours.
- At most 16 holders count (the first by name). The files must be regular files of at most 32 bytes; anything else is
  ignored.

### The state line

```text
switch=on holding=yes reasons=switch,paprika until=1766150000 poked=1766149970 pen=event2
```

The same fields as the status line from `switch` on. The service writes it whole (a new file renamed into place) on
every change and every pen movement.

## From QML

xovi's qt-resource-rebuilder sets `QML_XHR_ALLOW_FILE_READ=1` and `QML_XHR_ALLOW_FILE_WRITE=1` for the interface, so an
app or a patch inside it can read and write these files with `XMLHttpRequest`. A timed hold, for example while a timer
runs:

```qml
Timer {
    id: keepAwake
    property int deadline: 0          // Unix seconds when the timer ends; 0 when no timer runs
    interval: 60000; repeat: true; triggeredOnStart: true
    running: deadline > 0
    onTriggered: write(deadline)
    onRunningChanged: if (!running) write(0)
    function write(value) {
        const x = new XMLHttpRequest();
        x.open("PUT", "file:///run/rmkeepawake/holds/paprika");
        x.send(String(value) + "\n");
    }
}
```

Reading the true state, and whether the mod is there:

```qml
function readState(done) {
    const x = new XMLHttpRequest();
    x.onreadystatechange = function () {
        if (x.readyState !== XMLHttpRequest.DONE) return;
        // empty: the service is not running (not installed, or stopped)
        const fields = {};
        x.responseText.trim().split(" ").forEach(function (w) {
            const i = w.indexOf("=");
            if (i > 0) fields[w.slice(0, i)] = w.slice(i + 1);
        });
        done(fields);   // fields.holding === "yes", fields.switch === "on", ...
    };
    x.open("GET", "file:///run/rmkeepawake/state");
    x.send();
}
```

A toggle writes the switch: `PUT file:///home/root/rmkeepawake/switch` with `on\n` or `off\n`, then reads the state.
An `XMLHttpRequest` write to a file is not a rename: for a moment a reader can see the file empty or half written. The
service reads such a switch as off and reads it again when the write closes the file (it watches for that), so the
state settles within a moment; a hold read that way counts as let go for that moment and continues its 4 hours.
Check `file:///home/root/rmkeepawake/version.txt` to tell "not installed" (missing) from "installed, service not
running" (present, no state).
