//! The commands on the tablet: the service itself (`run`), the switch and holds, status, and installing.

#[cfg(target_os = "linux")]
pub use linux::{hold, install, run, set_switch, status, uninstall};

#[cfg(not(target_os = "linux"))]
mod elsewhere {
    fn tablet_only<T>() -> Result<T, String> {
        Err("this command runs on the tablet (Linux) only".into())
    }
    pub fn run() -> Result<(), String> {
        tablet_only()
    }
    pub fn install(_: bool, _: bool) -> Result<(), String> {
        tablet_only()
    }
    pub fn uninstall(_: bool) -> Result<(), String> {
        tablet_only()
    }
    pub fn status() -> Result<bool, String> {
        tablet_only()
    }
    pub fn set_switch(_: bool) -> Result<bool, String> {
        tablet_only()
    }
    pub fn hold(_: &str, _: u64) -> Result<bool, String> {
        tablet_only()
    }
}
#[cfg(not(target_os = "linux"))]
pub use elsewhere::{hold, install, run, set_switch, status, uninstall};

#[cfg(target_os = "linux")]
mod linux {
    use crate::hold::{self, Holds};
    use crate::pen::{self, Inputs, ABS_DISTANCE, ABS_X, ABS_Y, BTN_TOOL_PEN, BTN_TOUCH, EVENT_SIZE};
    use crate::persist;
    use crate::setup::*;
    use std::fs;
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::fd::AsRawFd;
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    /// How often the pen comes near while held: well inside the shortest sleep delay the tablet offers.
    const POKE_EVERY: Duration = Duration::from_secs(30);
    /// Real use of the pen or the touch screen this recently keeps the tablet awake by itself: no poke then, so a
    /// poke never lands in the middle of a stroke or a gesture.
    const QUIET_MS: u64 = 30_000;
    /// Events stamped this close to a poke's write are the poke's own, read back.
    const OWN_MS: u64 = 250;

    fn now_s() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }
    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }

    fn modified_s(m: &fs::Metadata) -> u64 {
        m.modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// A small file another program wrote, read as untrusted: a regular file only (a link, a pipe or a device is
    /// refused without blocking), at most `max` bytes; with when it was last written.
    fn read_small(path: &Path, max: u64) -> Option<(String, u64)> {
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .ok()?;
        let meta = f.metadata().ok().filter(|m| m.is_file())?;
        let mut text = String::new();
        f.take(max).read_to_string(&mut text).ok()?;
        Some((text, modified_s(&meta)))
    }

    /// The hold files as they are now. A file that cannot be read counts as no deadline.
    fn hold_files() -> Vec<hold::File> {
        let Ok(dir) = fs::read_dir(HOLDS) else {
            return Vec::new();
        };
        dir.flatten()
            .take(4 * hold::MAX_HOLDS)
            .filter_map(|d| {
                let name = d.file_name().to_str()?.to_string();
                if !hold::valid_name(&name) {
                    return None;
                }
                let (text, written) = read_small(&d.path(), 32)?;
                Some(hold::File {
                    name,
                    deadline: hold::deadline(&text),
                    written,
                })
            })
            .collect()
    }

    fn switch_text() -> String {
        read_small(Path::new(SWITCH), 16).map(|t| t.0).unwrap_or_default()
    }

    fn switch_file() -> bool {
        hold::switch_on(&switch_text())
    }

    /// Writes a small file through a temporary one, so a reader never sees half of it.
    fn write_small(path: &str, text: &str) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let tmp = format!("{path}.new");
        fs::write(&tmp, text)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        fs::rename(&tmp, path)
    }

    /// Makes a folder that only root may read and write.
    fn root_dir(path: &str) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
    }

    /// Watches the switch's directory and the holds' for changes, so a change is seen at once.
    struct Watch {
        fd: i32,
    }

    impl Watch {
        fn new(paths: &[&str]) -> Option<Self> {
            // SAFETY: plain system calls with valid C strings
            let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
            if fd < 0 {
                return None;
            }
            let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_DELETE | libc::IN_CREATE;
            for p in paths {
                let c = std::ffi::CString::new(*p).ok()?;
                // SAFETY: as above
                unsafe { libc::inotify_add_watch(fd, c.as_ptr(), mask) };
            }
            Some(Watch { fd })
        }
        fn drain(&self) {
            let mut buf = [0u8; 4096];
            // SAFETY: reads into a buffer of its own size
            while unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
    }

    /// Reads what an input device has said since the last look; the time of the newest event that is not the poke's
    /// own (stamped within `OWN_MS` of `own`, the last poke's time in ms).
    fn heard(dev: &mut fs::File, own: u64) -> Option<u64> {
        let mut buf = vec![0u8; EVENT_SIZE * 64];
        let mut newest = None;
        while let Ok(n) = dev.read(&mut buf) {
            if n == 0 {
                break;
            }
            for e in buf[..n].chunks_exact(EVENT_SIZE).filter_map(pen::decode) {
                if own == 0 || e.0.abs_diff(own) > OWN_MS {
                    newest = Some(newest.map_or(e.0, |n: u64| n.max(e.0)));
                }
            }
        }
        newest
    }

    pub fn run() -> Result<(), String> {
        root_dir(HOLDS).map_err(|e| format!("{HOLDS}: {e}"))?;
        let mut inputs = Inputs::find()?;
        let range = |axis| inputs.pen.range(axis);
        let (x, y) = match (range(ABS_X), range(ABS_Y)) {
            (Some(rx), Some(ry)) => (pen::point(rx), pen::point(ry)),
            _ => return Err(format!("{}: no X and Y ranges", inputs.pen.name)),
        };
        let distance = range(ABS_DISTANCE).map(pen::height).unwrap_or(1);
        let poke = pen::hover(x, y, distance);
        println!(
            "rmkeepawake {}: pen {}, touch {}; pokes every {} s while held",
            env!("CARGO_PKG_VERSION"),
            inputs.pen.name,
            inputs.touch.as_ref().map_or("none", |t| t.name.as_str()),
            POKE_EVERY.as_secs()
        );
        let watch = Watch::new(&[DIR, HOLDS]);
        if watch.is_none() {
            println!("cannot watch for changes; looking every 5 s instead");
        }
        let mut holds = Holds::default();
        let mut last_poke: Option<Instant> = None;
        let mut poked_s = 0u64;
        let mut own_ms = 0u64;
        let mut real_ms = 0u64;
        let mut last_state = String::new();
        let mut last_reasons = String::new();
        loop {
            let now = now_s();
            let files = hold_files();
            let d = holds.decide(switch_file(), &files, now);
            if d.reasons() != last_reasons {
                println!("held for: {}", d.reasons());
                last_reasons = d.reasons();
            }
            if d.holding() {
                let due = last_poke.is_none_or(|t| t.elapsed() >= POKE_EVERY);
                // a pen near or on the screen, or a finger resting on it (which sends no events while still)
                let pen_near = inputs.pen.down(BTN_TOOL_PEN) || inputs.pen.down(BTN_TOUCH);
                let finger = inputs.touch.as_ref().is_some_and(|t| t.down(BTN_TOUCH));
                let in_use = pen_near || finger || now_ms().saturating_sub(real_ms) < QUIET_MS;
                if due && !in_use {
                    own_ms = now_ms();
                    match inputs.pen.write_all_once(&poke) {
                        Ok(()) => poked_s = now,
                        Err(e) => println!("poke: {e}"),
                    }
                    last_poke = Some(Instant::now());
                } else if due {
                    // real use counts by itself; look again a full period later
                    last_poke = Some(Instant::now());
                }
            } else {
                last_poke = None;
            }
            let state = state_line(&d, poked_s, &inputs.pen.name);
            if state != last_state {
                if let Err(e) = write_small(STATE, &format!("{state}\n")) {
                    println!("{STATE}: {e}");
                }
                last_state = state;
            }
            // wait for a change, an input event, the next poke, or a hold that ends by itself
            let mut wait_ms: i64 = if watch.is_some() { -1 } else { 5_000 };
            let mut at_most = |ms: i64| {
                if wait_ms < 0 || ms < wait_ms {
                    wait_ms = ms.max(0);
                }
            };
            if d.holding() {
                let left = last_poke.map_or(Duration::ZERO, |t| POKE_EVERY.saturating_sub(t.elapsed()));
                at_most(left.as_millis() as i64 + 10);
            }
            if let Some(t) = d.next_change(&files) {
                at_most((t.saturating_sub(now) as i64) * 1000 + 10);
            }
            // the pen and the touch screen are listened to only while held: otherwise their events do not matter, and
            // writing on the tablet would wake this service for every one of them
            let mut fds = Vec::new();
            if d.holding() {
                fds.push(libc::pollfd {
                    fd: inputs.pen.file.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
                if let Some(t) = &inputs.touch {
                    fds.push(libc::pollfd {
                        fd: t.file.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    });
                }
            }
            if let Some(w) = &watch {
                fds.push(libc::pollfd {
                    fd: w.fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            }
            let timeout = wait_ms.min(i64::from(i32::MAX)) as i32;
            // SAFETY: `fds` is a valid array of its own length
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
            // read (or, while not held, throw away) what the inputs said; only events of the last 30 s matter, and they
            // carry their own time
            if let Some(t) = heard(&mut inputs.pen.file, own_ms) {
                real_ms = real_ms.max(t);
            }
            if let Some(touch) = inputs.touch.as_mut() {
                if let Some(t) = heard(&mut touch.file, 0) {
                    real_ms = real_ms.max(t);
                }
            }
            if let Some(w) = &watch {
                w.drain();
            }
        }
    }

    fn quiet(args: &[&str]) -> bool {
        Command::new("systemctl")
            .args(args)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn systemctl(args: &[&str]) -> Result<(), String> {
        let st = Command::new("systemctl")
            .args(args)
            .status()
            .map_err(|e| format!("systemctl: {e}"))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("systemctl {} failed ({st})", args.join(" ")))
        }
    }

    /// What is installed; a part that cannot be read counts as not there, so status always answers.
    fn found() -> Found {
        let out = persist::change(&installed_ops(), false).ok();
        Found {
            installed: Path::new(BIN).is_file(),
            lasting: out.as_ref().is_some_and(|o| o.lasting.is_empty()),
            running_unit: out.as_ref().is_some_and(|o| o.running.is_empty()),
            enabled: quiet(&["is-enabled", "--quiet", UNIT_NAME]),
            active: quiet(&["is-active", "--quiet", UNIT_NAME]),
            toggle: toggle_word(patch_fits(software().as_deref()), Path::new(PATCH_DIR).is_dir(), Path::new(PATCH).is_file()),
        }
    }

    fn software() -> Option<String> {
        os_version(&fs::read_to_string("/etc/os-release").unwrap_or_default())
    }

    /// Puts the toggle's patch in place when it fits this software and qt-resource-rebuilder is there, and removes
    /// it when it does not fit (after an OS update). It shows from the next start of the interface with xovi; this
    /// never restarts the interface.
    fn place_toggle(dry: bool) -> Result<(), String> {
        let version = software();
        if !patch_fits(version.as_deref()) {
            println!(
                "toggle: made for software {PATCH_FOR}x, this is {}; not installed (everything else works)",
                version.as_deref().unwrap_or("unknown")
            );
            return remove_toggle(dry);
        }
        if !Path::new(PATCH_DIR).is_dir() {
            println!("toggle: {PATCH_DIR} is not there (xovi with qt-resource-rebuilder); not installed");
            return Ok(());
        }
        let was = Path::new(PATCH).is_file();
        write_home(PATCH, PATCH_TEXT.as_bytes(), 0o600, dry)?;
        if !was {
            println!("toggle: shows in Settings, Battery after the interface next starts with xovi");
        }
        Ok(())
    }

    fn remove_toggle(dry: bool) -> Result<(), String> {
        if Path::new(PATCH).is_file() {
            if !dry {
                fs::remove_file(PATCH).map_err(|e| format!("{PATCH}: {e}"))?;
            }
            println!("{}: {PATCH}", if dry { "would remove" } else { "removed" });
        }
        Ok(())
    }

    /// Prints the status line; true when the mod is not installed (the binary is not in its place). Never fails.
    pub fn status() -> Result<bool, String> {
        let f = found();
        let state = read_small(Path::new(STATE), 512).map(|t| t.0).unwrap_or_default();
        println!("{}", status_line(&f, &state, &switch_text()));
        Ok(!f.installed)
    }

    /// Waits up to 3 s for the service's state to show `want` (a `key=value`), then prints the status line.
    fn settle(want: &str) -> Result<bool, String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            let state = read_small(Path::new(STATE), 512).map(|t| t.0).unwrap_or_default();
            if state.split_whitespace().any(|w| w == want) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        status()
    }

    /// Turns the switch on or off and prints the status line as the service then reports it.
    pub fn set_switch(on: bool) -> Result<bool, String> {
        if !Path::new(DIR).is_dir() {
            return Err(format!("{DIR} is not there: install first"));
        }
        write_small(SWITCH, if on { "on\n" } else { "off\n" }).map_err(|e| format!("{SWITCH}: {e}"))?;
        settle(if on { "switch=on" } else { "switch=off" })
    }

    /// Holds the tablet awake for `name` for `secs` seconds from now (0 lets go), as a QML holder would, then prints
    /// the status line. A hold made here also ends when it is not written again within the lease.
    pub fn hold(name: &str, secs: u64) -> Result<bool, String> {
        if !hold::valid_name(name) {
            return Err(format!("{name}: a holder's name is 1 to {} of a-z, 0-9 and -", hold::NAME_MAX));
        }
        if !Path::new(HOLDS).is_dir() {
            return Err(format!("{HOLDS} is not there: is the service running?"));
        }
        let deadline = if secs == 0 { 0 } else { now_s() + secs };
        write_small(&format!("{HOLDS}/{name}"), &format!("{deadline}\n")).map_err(|e| format!("{HOLDS}/{name}: {e}"))?;
        settle(if secs == 0 { "holding=no" } else { "holding=yes" })
    }

    fn report(what: &str, dry: bool, out: &persist::Outcome) {
        let verb = if dry { "would change" } else { "changed" };
        for p in &out.lasting {
            println!("{what}: {verb} {p} (lasting)");
        }
        for p in &out.running {
            if !out.lasting.contains(p) {
                println!("{what}: {verb} {p} (until the next restart)");
            }
        }
        if !out.changed() {
            println!("{what}: the system files are already in place");
        }
    }

    fn write_home(path: &str, data: &[u8], mode: u32, dry: bool) -> Result<(), String> {
        let changed = persist::apply(
            Path::new("/"),
            &[persist::Op::Put {
                path,
                data: data.to_vec(),
                mode,
            }],
            !dry,
        )
        .map_err(|e| format!("{path}: {e}"))?;
        if !changed.is_empty() {
            println!("{}: {path}", if dry { "would write" } else { "wrote" });
        }
        Ok(())
    }

    pub fn install(dry: bool, repair: bool) -> Result<(), String> {
        if repair {
            if !Path::new(BIN).exists() {
                return Err(format!("{BIN} is not there: install first"));
            }
        } else {
            let me = std::env::current_exe().map_err(|e| format!("this binary: {e}"))?;
            if fs::canonicalize(&me).ok() != fs::canonicalize(BIN).ok() {
                let data = fs::read(&me).map_err(|e| format!("{}: {e}", me.display()))?;
                write_home(BIN, &data, 0o700, dry)?;
            }
            // a new install starts with the switch off; a reinstall keeps it as it was
            if !Path::new(SWITCH).exists() {
                write_home(SWITCH, b"off\n", 0o600, dry)?;
            }
            write_home(VERSION_FILE, format!("{}\n", env!("CARGO_PKG_VERSION")).as_bytes(), 0o600, dry)?;
            if !dry {
                root_dir(DIR).map_err(|e| format!("{DIR}: {e}"))?;
            }
        }
        place_toggle(dry)?;
        let out = persist::change(&installed_ops(), !dry).map_err(|e| format!("the system files: {e}"))?;
        report(if repair { "repair" } else { "install" }, dry, &out);
        let verb = if repair { "repaired" } else { "installed" };
        if dry {
            println!("would run: systemctl daemon-reload; systemctl restart {UNIT_NAME}");
            println!("{}", result_line(verb, true));
            return Ok(());
        }
        systemctl(&["daemon-reload"])?;
        systemctl(&["restart", UNIT_NAME])?;
        println!("rmkeepawake {} is running; the interface was not restarted", env!("CARGO_PKG_VERSION"));
        println!("{}", result_line(verb, false));
        Ok(())
    }

    pub fn uninstall(dry: bool) -> Result<(), String> {
        if dry {
            println!("would run: systemctl stop {UNIT_NAME}");
        } else {
            let _ = Command::new("systemctl").args(["stop", UNIT_NAME]).status();
        }
        let out = persist::change(&removed_ops(), !dry).map_err(|e| format!("the system files: {e}"))?;
        report("uninstall", dry, &out);
        remove_toggle(dry)?;
        if dry {
            println!("would run: systemctl daemon-reload");
            for d in [DIR, RUN] {
                if Path::new(d).exists() {
                    println!("would remove: {d}");
                }
            }
            println!("{}", result_line("uninstalled", true));
            return Ok(());
        }
        systemctl(&["daemon-reload"])?;
        // systemd removes the runtime directory when the service stops; this is for one left by a manual run
        for d in [DIR, RUN] {
            if Path::new(d).exists() {
                fs::remove_dir_all(d).map_err(|e| format!("{d}: {e}"))?;
                println!("removed: {d}");
            }
        }
        println!("{}", result_line("uninstalled", false));
        Ok(())
    }
}
