//! Where everything lives, the service's unit, and the lines this tool prints for scripts.

use crate::persist::Op;

/// The home partition keeps these across reboots and OS updates.
pub const DIR: &str = "/home/root/rmkeepawake";
pub const BIN: &str = "/home/root/rmkeepawake/rmkeepawake";
pub const VERSION_FILE: &str = "/home/root/rmkeepawake/version.txt";
/// `on` or `off`: the switch. Written by `rmkeepawake on|off`, or by a QML patch through XMLHttpRequest.
pub const SWITCH: &str = "/home/root/rmkeepawake/switch";
/// In memory (tmpfs), made by systemd for the service and gone when it stops or the tablet restarts.
pub const RUN: &str = "/run/rmkeepawake";
/// One file per timed hold, named after its holder, holding a deadline in Unix seconds.
pub const HOLDS: &str = "/run/rmkeepawake/holds";
/// The service's own account of what it does: one `key=value` line, rewritten on every change and every poke.
pub const STATE: &str = "/run/rmkeepawake/state";
pub const UNIT_NAME: &str = "rmkeepawake.service";
pub const UNIT: &str = "/etc/systemd/system/rmkeepawake.service";
pub const WANTS: &str = "/etc/systemd/system/multi-user.target.wants/rmkeepawake.service";

/// The toggle in Settings, Battery: a qt-resource-rebuilder patch, made for one software version.
pub const PATCH_DIR: &str = "/home/root/xovi/exthome/qt-resource-rebuilder";
pub const PATCH: &str = "/home/root/xovi/exthome/qt-resource-rebuilder/rmkeepawake-3.29.qmd";
pub const PATCH_TEXT: &str = include_str!("../patch/rmkeepawake-3.29.qmd");
/// The software versions the patch is made for.
pub const PATCH_FOR: &str = "3.29.";

/// The tablet's software version, from `/etc/os-release` (`IMG_VERSION=3.29.1.0`).
pub fn os_version(os_release: &str) -> Option<String> {
    os_release.lines().find_map(|l| {
        let v = l.strip_prefix("IMG_VERSION=")?.trim().trim_matches('"');
        (!v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.')).then(|| v.to_string())
    })
}

/// Whether the toggle's patch is made for this software version.
pub fn patch_fits(version: Option<&str>) -> bool {
    version.is_some_and(|v| v.starts_with(PATCH_FOR))
}

/// The toggle as `status` reports it: `yes` in place, `no` not there, `other-version` (made for another software
/// version, so not installed), `no-xovi` (qt-resource-rebuilder is not there).
pub fn toggle_word(fits: bool, xovi: bool, present: bool) -> &'static str {
    match (present, fits, xovi) {
        (true, _, _) => "yes",
        (false, false, _) => "other-version",
        (false, true, false) => "no-xovi",
        (false, true, true) => "no",
    }
}

/// The name every line for scripts starts with: the binary's.
pub const TOOL: &str = "rmkeepawake";

/// The service. It needs the home partition (the binary, the switch) and writes only its runtime directory, which
/// systemd makes and removes; it has no network, and of the devices only the input devices. After five failed starts
/// in ten minutes (no pen device, say) systemd stops trying until the next boot or `systemctl restart`. Nothing in it
/// orders it against the interface or can restart the interface.
pub const UNIT_TEXT: &str = "\
[Unit]
Description=Keep the tablet awake while its switch is on or a timed hold runs (rmKeepAwake)
RequiresMountsFor=/home/root
StartLimitIntervalSec=600
StartLimitBurst=5

[Service]
Type=simple
ExecStart=/home/root/rmkeepawake/rmkeepawake run
Restart=on-failure
RestartSec=10
RuntimeDirectory=rmkeepawake
RuntimeDirectoryMode=0700
PrivateNetwork=yes
NoNewPrivileges=yes
ProtectSystem=strict
ReadOnlyPaths=/home/root/rmkeepawake
DevicePolicy=closed
DeviceAllow=char-input rw
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictRealtime=yes
RestrictSUIDSGID=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes

[Install]
WantedBy=multi-user.target
";

/// The system files the service needs: its unit and the link that enables it.
pub fn installed_ops() -> Vec<Op<'static>> {
    vec![
        Op::Put {
            path: UNIT,
            data: UNIT_TEXT.as_bytes().to_vec(),
            mode: 0o644,
        },
        Op::Link {
            path: WANTS,
            target: UNIT,
        },
    ]
}

/// The same files gone.
pub fn removed_ops() -> Vec<Op<'static>> {
    vec![Op::Remove { path: WANTS }, Op::Remove { path: UNIT }]
}

/// The last line of `install`, `repair` and `uninstall`, for scripts: the tool, what it did (past tense), then
/// `key=value` fields; a later version may add fields, so a reader ignores keys it does not know. This tool never
/// restarts the interface, so `restart` is always `no`.
pub fn result_line(verb: &str, dry: bool) -> String {
    format!(
        "{TOOL} {verb} restart=no{}",
        if dry { " dry-run=yes" } else { "" }
    )
}

/// What `status` found about the installation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Found {
    pub installed: bool,
    pub lasting: bool,
    pub running_unit: bool,
    pub enabled: bool,
    pub active: bool,
    /// The toggle's word, as `toggle_word` makes it; empty means not looked at.
    pub toggle: &'static str,
}

/// Whether `status` asks for a repair: the binary is there and the service is not, in full.
pub fn repair_needed(f: &Found) -> bool {
    f.installed && !(f.lasting && f.running_unit)
}

/// The fields the service's state line may carry, in the order they are printed.
pub const STATE_KEYS: [&str; 6] = ["switch", "holding", "reasons", "until", "poked", "pen"];

/// The status line: the installation, then the service's own state (only while it runs; otherwise the switch as its
/// file says, and `holding=no`).
pub fn status_line(f: &Found, state: &str, switch_file: &str) -> String {
    let yn = |b: bool| if b { "yes" } else { "no" };
    let unit = match (f.lasting, f.running_unit) {
        (true, true) => "yes",
        (false, true) => "until-restart",
        (true, false) => "after-restart",
        (false, false) => "no",
    };
    let mut line = format!(
        "{TOOL} status version={} installed={} unit={unit} enabled={} active={} repair={} toggle={}",
        env!("CARGO_PKG_VERSION"),
        yn(f.installed),
        yn(f.enabled),
        yn(f.active),
        if repair_needed(f) { "needed" } else { "no" },
        if f.toggle.is_empty() { "no" } else { f.toggle }
    );
    let fields = parse_state(state);
    let get = |k: &str| fields.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());
    if f.active && get("holding").is_some() {
        for k in STATE_KEYS {
            if let Some(v) = get(k) {
                line.push_str(&format!(" {k}={v}"));
            }
        }
    } else {
        let switch = if crate::hold::switch_on(switch_file) { "on" } else { "off" };
        line.push_str(&format!(
            " switch={switch} holding=no reasons=none until=0 poked=0"
        ));
    }
    line
}

/// The service's state line: `key=value` fields; a value never holds a space.
pub fn state_line(d: &crate::hold::Decision, poked: u64, pen: &str) -> String {
    format!(
        "switch={} holding={} reasons={} until={} poked={poked} pen={}",
        if d.switch { "on" } else { "off" },
        if d.holding() { "yes" } else { "no" },
        d.reasons(),
        d.until(),
        if pen.is_empty() { "none" } else { pen }
    )
}

/// The `key=value` fields of a line; words without `=` are skipped.
pub fn parse_state(line: &str) -> Vec<(String, String)> {
    line.split_whitespace()
        .filter_map(|w| w.split_once('='))
        .filter(|(k, v)| !k.is_empty() && !v.is_empty())
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hold::{Active, Decision};

    #[test]
    fn the_unit_runs_the_installed_binary_and_is_enabled_by_its_link() {
        assert!(UNIT_TEXT.contains(&format!("ExecStart={BIN} run")));
        assert!(UNIT_TEXT.contains("WantedBy=multi-user.target") && WANTS.contains("multi-user.target.wants"));
        let unit_part = UNIT_TEXT.split("[Service]").next().unwrap();
        assert!(unit_part.contains("StartLimitIntervalSec=600") && unit_part.contains("StartLimitBurst=5"));
        // the runtime directory is the one the files below live in, and the service has no network
        assert_eq!(format!("/run/{}", "rmkeepawake"), RUN);
        assert!(UNIT_TEXT.contains("RuntimeDirectory=rmkeepawake") && UNIT_TEXT.contains("PrivateNetwork=yes"));
        // the hardening the audit asked for: root-only runtime folder, nothing writable but it, the input devices
        // only, restarted only when it fails, and nothing tied to the interface
        for line in [
            "RuntimeDirectoryMode=0700",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "ReadOnlyPaths=/home/root/rmkeepawake",
            "DevicePolicy=closed",
            "DeviceAllow=char-input rw",
            "Restart=on-failure",
        ] {
            assert!(UNIT_TEXT.lines().any(|l| l == line), "{line}");
        }
        for word in ["xochitl", "Before=", "After=", "Requires=", "BindsTo=", "PartOf=", "Wants="] {
            assert!(!UNIT_TEXT.contains(word), "{word}");
        }
        assert!(HOLDS.starts_with(RUN) && STATE.starts_with(RUN));
        assert!(BIN.starts_with(DIR) && SWITCH.starts_with(DIR) && VERSION_FILE.starts_with(DIR));
        assert_eq!(installed_ops().iter().map(|o| o.path()).collect::<Vec<_>>(), [UNIT, WANTS]);
        assert_eq!(removed_ops().iter().map(|o| o.path()).collect::<Vec<_>>(), [WANTS, UNIT]);
    }

    fn all_fields(line: &str) -> bool {
        let mut words = line.split(' ');
        words.next() == Some(TOOL)
            && words.next().is_some_and(|w| !w.contains('='))
            && words.all(|w| w.split_once('=').is_some_and(|(k, v)| !k.is_empty() && !v.is_empty()))
    }

    #[test]
    fn every_line_for_scripts_is_the_tool_a_word_and_key_value_fields() {
        assert_eq!(result_line("installed", false), "rmkeepawake installed restart=no");
        assert_eq!(result_line("repaired", true), "rmkeepawake repaired restart=no dry-run=yes");
        let f = Found {
            installed: true,
            lasting: true,
            running_unit: true,
            enabled: true,
            active: true,
            toggle: "yes",
        };
        let d = Decision {
            switch: true,
            holds: vec![Active {
                name: "paprika".into(),
                until: 1700,
            }],
        };
        let state = state_line(&d, 1650, "event2");
        assert_eq!(
            state,
            "switch=on holding=yes reasons=switch,paprika until=1700 poked=1650 pen=event2"
        );
        let line = status_line(&f, &state, "on");
        assert!(all_fields(&line), "{line}");
        assert!(line.ends_with(" active=yes repair=no toggle=yes switch=on holding=yes reasons=switch,paprika until=1700 poked=1650 pen=event2"), "{line}");
        assert!(all_fields(&result_line("uninstalled", true)));
    }

    #[test]
    fn a_stopped_service_holds_nothing_whatever_its_last_state_said() {
        let stopped = Found {
            installed: true,
            lasting: true,
            running_unit: true,
            enabled: true,
            active: false,
            toggle: "other-version",
        };
        let line = status_line(&stopped, "switch=on holding=yes reasons=switch until=0 poked=5 pen=event2", "on\n");
        assert!(line.ends_with("active=no repair=no toggle=other-version switch=on holding=no reasons=none until=0 poked=0"), "{line}");
        let none = status_line(&Found::default(), "", "");
        assert!(none.contains("installed=no") && none.contains("switch=off holding=no"), "{none}");
        assert!(all_fields(&none));
        // after an OS update the home partition still has the binary, the system has no unit
        let after_update = Found {
            installed: true,
            ..Found::default()
        };
        assert!(repair_needed(&after_update) && status_line(&after_update, "", "").contains("unit=no"));
        assert!(!repair_needed(&Found::default()));
    }

    #[test]
    fn the_toggle_goes_only_onto_the_software_it_is_made_for() {
        let v = os_version("NAME=x\nIMG_VERSION=\"3.29.1.0\"\nOTHER=1\n");
        assert_eq!(v.as_deref(), Some("3.29.1.0"));
        assert!(patch_fits(v.as_deref()));
        assert!(!patch_fits(Some("3.30.0.12")) && !patch_fits(Some("3.2.9")) && !patch_fits(None));
        assert_eq!(os_version("IMG_VERSION=../x"), None);
        assert_eq!(os_version(""), None);
        assert_eq!(toggle_word(true, true, true), "yes");
        assert_eq!(toggle_word(false, true, false), "other-version");
        assert_eq!(toggle_word(true, false, false), "no-xovi");
        assert_eq!(toggle_word(true, true, false), "no");
        // the patch changes only the Battery settings page, and writes only the two files of the interface
        assert!(PATCH_TEXT.contains("AFFECT /qml/device/view/settings/Battery.qml"));
        assert_eq!(PATCH_TEXT.matches("AFFECT ").count(), 1);
        // qmldiff needs every TRAVERSE and AFFECT closed, or it refuses the whole file
        assert_eq!(PATCH_TEXT.matches("\n    TRAVERSE ").count() + PATCH_TEXT.matches("\n        TRAVERSE ").count(), 2);
        assert_eq!(PATCH_TEXT.matches("END TRAVERSE").count(), 2);
        assert!(PATCH_TEXT.trim_end().ends_with("END AFFECT"));
        assert!(PATCH.starts_with(PATCH_DIR) && PATCH.ends_with(".qmd"));
        assert_eq!(PATCH_TEXT.matches("\"PUT\"").count(), 1);
        assert!(PATCH_TEXT.contains("file:///home/root/rmkeepawake/switch"));
        // the page says who holds in words, never a holder's raw name
        assert!(PATCH_TEXT.contains("\"Kept awake by \"") && PATCH_TEXT.contains("\"a Paprika timer\""));
        assert!(!PATCH_TEXT.contains("Kept awake now for") && !PATCH_TEXT.contains("service is not running"));
    }

    #[test]
    fn state_fields_are_read_back() {
        let f = parse_state("switch=on holding=yes junk =x y= reasons=switch");
        assert_eq!(
            f,
            [
                ("switch".to_string(), "on".to_string()),
                ("holding".to_string(), "yes".to_string()),
                ("reasons".to_string(), "switch".to_string())
            ]
        );
    }
}
