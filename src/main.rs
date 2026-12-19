//! rmKeepAwake: keep a reMarkable tablet awake from the tablet itself, while a switch is on or a timed hold runs.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod hold;
mod pen;
mod persist;
mod service;
mod setup;

use std::process::ExitCode;

const USAGE: &str = "\
rmkeepawake: keep a reMarkable tablet awake while its switch is on or a timed hold runs

Usage: rmkeepawake <command> [--dry-run]

  on               turn the switch on: the tablet stays awake until it is turned off
  off              turn the switch off
  status           one line: the installation, and what the service holds the tablet for now
  hold NAME SECS   hold the tablet awake for NAME for SECS seconds (at most 4 hours; 0 lets go);
                   a hold also ends when NAME does not renew it within 3 minutes
  run              keep the tablet awake while held (what the service runs)
  install          install this binary and its service, and start it
  repair           put the service back after an OS update, from the installed files
  uninstall        stop and remove the service, /home/root/rmkeepawake and /run/rmkeepawake
  version          the version

--dry-run with install, repair or uninstall says what would change and changes nothing.
on, off, hold and status print the status line; status exits 3 when the mod is not installed.
Nothing here restarts the interface.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry = args.iter().any(|a| a == "--dry-run" || a == "-n");
    let rest: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|a| *a != "--dry-run" && *a != "-n")
        .collect();
    let status = |r: Result<bool, String>| r.map(|missing| if missing { 3 } else { 0 });
    let result: Result<u8, String> = match rest.as_slice() {
        ["run"] => service::run().map(|()| 0),
        ["install"] => service::install(dry, false).map(|()| 0),
        ["repair"] => service::install(dry, true).map(|()| 0),
        ["uninstall"] => service::uninstall(dry).map(|()| 0),
        ["status"] => status(service::status()),
        ["on"] => status(service::set_switch(true)),
        ["off"] => status(service::set_switch(false)),
        ["hold", name, secs] => match secs.parse::<u64>() {
            Ok(s) => status(service::hold(name, s.min(hold::LONGEST_HOLD))),
            Err(_) => Err(format!("{secs}: seconds are a whole number")),
        },
        ["version" | "--version" | "-V"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        ["help" | "--help" | "-h"] => {
            println!("{USAGE}");
            Ok(0)
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("rmkeepawake: {e}");
            ExitCode::FAILURE
        }
    }
}
