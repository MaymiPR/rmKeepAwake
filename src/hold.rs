//! Why the tablet is held awake: the switch, and timed holds. Only rules here, no files: the service reads the files
//! and asks these functions.
//!
//! - The switch is on while its file says `on` (any other text, or no file, is off).
//! - A timed hold is a file named after its holder whose text is a deadline in Unix seconds. It holds until that
//!   deadline, while its holder keeps writing it (a file not written for `LEASE` seconds is a holder that went away),
//!   and at most `LONGEST_HOLD` from when it began. A holder that lets go (writes `0`, removes the file, or stops
//!   writing it) and holds again within `REST` continues the same hold, so deleting or rewriting the file never
//!   restarts the limit; after `REST` without a hold it may begin a new one.
//! - At most `MAX_HOLDS` holders count, the first by name; the files are input from any program and are read with
//!   strict limits.
//! - While held, the pen moves only when nobody uses the tablet: not while a pen is near or a finger rests on the
//!   screen, and not within 30 s of real input (`when_to_poke`).

use std::collections::BTreeMap;

/// The longest one hold keeps the tablet awake, whatever its holder asks.
pub const LONGEST_HOLD: u64 = 4 * 3600;
/// A hold whose file was not written for this long is let go: its holder went away.
pub const LEASE: u64 = 180;
/// The longest name a holder may have.
pub const NAME_MAX: usize = 32;
/// How many holders count at once.
pub const MAX_HOLDS: usize = 16;
/// How long a holder must have held nothing before a new hold of its own begins a new limit.
pub const REST: u64 = 600;
/// How many holders are remembered at most (those that held within `REST`).
const REMEMBERED: usize = 256;

/// Whether `name` may name a holder: 1 to 32 of `a-z`, `0-9` and `-`, not starting with `-` or `.`.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Whether the switch file's text says on.
pub fn switch_on(text: &str) -> bool {
    text.trim() == "on"
}

/// A hold file's deadline: whole Unix seconds, up to 12 digits; anything else is no deadline (0).
pub fn deadline(text: &str) -> u64 {
    let t = text.trim();
    if t.is_empty() || t.len() > 12 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    t.parse().unwrap_or(0)
}

/// One hold file as read: its holder, its deadline and when it was last written, in Unix seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub name: String,
    pub deadline: u64,
    pub written: u64,
}

/// A hold that holds now: its holder and when it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    pub name: String,
    pub until: u64,
}

/// What the service holds the tablet for, now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Decision {
    pub switch: bool,
    pub holds: Vec<Active>,
}

impl Decision {
    /// Whether the tablet is held awake.
    pub fn holding(&self) -> bool {
        self.switch || !self.holds.is_empty()
    }

    /// The reasons, comma separated: `switch` first, then the holders by name; `none` without one.
    pub fn reasons(&self) -> String {
        let mut r: Vec<&str> = Vec::new();
        if self.switch {
            r.push("switch");
        }
        r.extend(self.holds.iter().map(|h| h.name.as_str()));
        if r.is_empty() {
            "none".into()
        } else {
            r.join(",")
        }
    }

    /// When the last timed hold ends, in Unix seconds; 0 without one.
    pub fn until(&self) -> u64 {
        self.holds.iter().map(|h| h.until).max().unwrap_or(0)
    }

    /// The earliest time something here changes by itself (a hold ends, or its holder's lease runs out), so the
    /// service looks again then; None when nothing ends by itself.
    pub fn next_change(&self, files: &[File]) -> Option<u64> {
        self.holds
            .iter()
            .filter_map(|h| {
                let lease = files.iter().find(|f| f.name == h.name)?.written + LEASE + 1;
                Some(h.until.min(lease))
            })
            .min()
    }
}

/// What is remembered of one holder: when its hold began, whether it reached its limit, and when it last held.
#[derive(Debug, Clone, Copy)]
struct Memory {
    began: u64,
    ended: bool,
    seen: u64,
}

/// The holds' memory between two looks.
#[derive(Debug, Default)]
pub struct Holds {
    holders: BTreeMap<String, Memory>,
}

impl Holds {
    /// Decides from the switch and the hold files at `now` (Unix seconds), and remembers when each hold began.
    pub fn decide(&mut self, switch: bool, files: &[File], now: u64) -> Decision {
        let mut valid: Vec<&File> = files.iter().filter(|f| valid_name(&f.name)).collect();
        valid.sort_by(|a, b| a.name.cmp(&b.name));
        valid.dedup_by(|a, b| a.name == b.name);
        valid.truncate(MAX_HOLDS);
        // a holder that held nothing for `REST` is forgotten: its next hold is a new one
        self.holders.retain(|_, m| now.saturating_sub(m.seen) < REST);
        let mut holds = Vec::new();
        for f in valid {
            let live = f.deadline > now && now.saturating_sub(f.written) <= LEASE;
            if !live {
                continue;
            }
            let m = self.holders.entry(f.name.clone()).or_insert(Memory {
                began: now,
                ended: false,
                seen: now,
            });
            m.seen = now;
            if m.ended || now >= m.began.saturating_add(LONGEST_HOLD) {
                m.ended = true;
                continue;
            }
            holds.push(Active {
                name: f.name.clone(),
                until: f.deadline.min(m.began + LONGEST_HOLD),
            });
        }
        while self.holders.len() > REMEMBERED {
            let oldest = self
                .holders
                .iter()
                .min_by_key(|(_, m)| m.seen)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.holders.remove(&k),
                None => break,
            };
        }
        Decision { switch, holds }
    }
}

/// What the service does when a poke is due.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    /// Nobody is using the tablet: poke now, and look again a full period later.
    Poke,
    /// The tablet is in use, which keeps it awake by itself: look again after this long.
    Later(std::time::Duration),
}

/// When a poke is due: never while a pen is near or a finger rests on the screen (`busy`), nor within `quiet_ms` of
/// the newest real input (`real_ms`, ms since 1970); then look again when that quiet time has passed, or after
/// `every` while the pen or finger stays.
pub fn when_to_poke(busy: bool, real_ms: u64, now_ms: u64, quiet_ms: u64, every: std::time::Duration) -> Look {
    if busy {
        return Look::Later(every);
    }
    let since = now_ms.saturating_sub(real_ms);
    if real_ms > 0 && since < quiet_ms {
        Look::Later(std::time::Duration::from_millis(quiet_ms - since))
    } else {
        Look::Poke
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(name: &str, deadline: u64, written: u64) -> File {
        File {
            name: name.into(),
            deadline,
            written,
        }
    }

    #[test]
    fn names_switch_and_deadlines_are_read_strictly() {
        assert!(valid_name("paprika") && valid_name("a-1") && valid_name(&"a".repeat(32)));
        assert!(!valid_name("") && !valid_name("-a") && !valid_name("A") && !valid_name("a.b"));
        assert!(!valid_name("../x") && !valid_name(&"a".repeat(33)) && !valid_name(".x"));
        assert!(switch_on("on") && switch_on("on\n") && switch_on(" on "));
        assert!(!switch_on("off") && !switch_on("") && !switch_on("1") && !switch_on("onn"));
        assert_eq!(deadline("1766100000\n"), 1_766_100_000);
        assert_eq!(deadline("0"), 0);
        assert_eq!(deadline("-5"), 0);
        assert_eq!(deadline("12.5"), 0);
        assert_eq!(deadline("9999999999999"), 0);
        assert_eq!(deadline(""), 0);
    }

    #[test]
    fn the_switch_alone_holds_and_nothing_holds_without_a_reason() {
        let mut h = Holds::default();
        let d = h.decide(true, &[], 1000);
        assert!(d.holding() && d.reasons() == "switch" && d.until() == 0);
        let d = h.decide(false, &[], 1000);
        assert!(!d.holding() && d.reasons() == "none");
    }

    #[test]
    fn a_hold_ends_at_its_deadline_or_when_its_holder_stops_writing() {
        let mut h = Holds::default();
        let d = h.decide(false, &[f("paprika", 1600, 1000)], 1000);
        assert_eq!(d.reasons(), "paprika");
        assert_eq!(d.until(), 1600);
        // the next change: the lease (written 1000, 180 s) before the deadline
        assert_eq!(d.next_change(&[f("paprika", 1600, 1000)]), Some(1181));
        assert!(!h.decide(false, &[f("paprika", 1600, 1000)], 1600).holding());
        // not written for longer than the lease: the holder went away
        assert!(h.decide(false, &[f("paprika", 1600, 1000)], 1100).holding());
        assert!(!h.decide(false, &[f("paprika", 1600, 1000)], 1181).holding());
        // a deadline of 0, or one already past, lets go
        assert!(!h.decide(false, &[f("paprika", 0, 1000)], 1000).holding());
        assert!(!h.decide(false, &[f("paprika", 999, 1000)], 1000).holding());
    }

    #[test]
    fn a_hold_lasts_at_most_four_hours_and_letting_go_does_not_restart_it() {
        let mut h = Holds::default();
        let far = 100_000;
        let d = h.decide(false, &[f("paprika", far, 0)], 0);
        assert_eq!(d.until(), LONGEST_HOLD);
        // re-armed all along, it still ends at four hours
        let mut t = 60;
        while t < LONGEST_HOLD {
            assert!(h.decide(false, &[f("paprika", far, t)], t).holding(), "{t}");
            t += 60;
        }
        assert!(!h.decide(false, &[f("paprika", far, t)], t).holding());
        // asked again, after letting go (0) or removing the file, within the rest: still ended
        assert!(!h.decide(false, &[f("paprika", 0, t + 60)], t + 60).holding());
        let _ = h.decide(false, &[], t + 120);
        assert!(!h.decide(false, &[f("paprika", far, t + 180)], t + 180).holding());
        // after the rest without a hold: a new hold of up to four hours
        let later = t + 180 + REST;
        let d = h.decide(false, &[f("paprika", far, later)], later);
        assert!(d.holding() && d.until() == far.min(later + LONGEST_HOLD));
        // a short break inside a hold continues its limit instead of starting a new one
        let _ = h.decide(false, &[], later + 100);
        let d = h.decide(false, &[f("paprika", far, later + 200)], later + 200);
        assert_eq!(d.until(), far.min(later + LONGEST_HOLD));
    }

    #[test]
    fn at_most_sixteen_holders_count_and_names_are_unique() {
        let mut h = Holds::default();
        let files: Vec<File> = (0..40).map(|i| f(&format!("h{i:02}"), 2000, 1000)).collect();
        let d = h.decide(false, &files, 1000);
        assert_eq!(d.holds.len(), MAX_HOLDS);
        assert_eq!(d.holds[0].name, "h00");
        let twice = [f("a", 2000, 1000), f("a", 3000, 1000)];
        assert_eq!(h.decide(false, &twice, 1000).holds.len(), 1);
    }

    #[test]
    fn several_holders_and_the_switch_together() {
        let mut h = Holds::default();
        let files = [f("zeta", 2000, 1000), f("paprika", 1500, 1000), f("Bad", 3000, 1000)];
        let d = h.decide(true, &files, 1000);
        assert_eq!(d.reasons(), "switch,paprika,zeta");
        assert_eq!(d.until(), 2000);
        let d = h.decide(false, &files, 1100);
        assert_eq!(d.reasons(), "paprika,zeta");
    }

    #[test]
    fn no_poke_while_in_use_and_the_next_look_when_the_quiet_time_ends() {
        use std::time::Duration;
        let every = Duration::from_secs(30);
        // nobody used it yet, or long ago
        assert_eq!(when_to_poke(false, 0, 1_000_000, 30_000, every), Look::Poke);
        assert_eq!(when_to_poke(false, 900_000, 1_000_000, 30_000, every), Look::Poke);
        assert_eq!(when_to_poke(false, 970_000, 1_000_000, 30_000, every), Look::Poke);
        // used 10 s ago: look again in 20 s, when the 30 s have passed
        assert_eq!(when_to_poke(false, 990_000, 1_000_000, 30_000, every), Look::Later(Duration::from_secs(20)));
        // a pen near or a finger resting: never now, whatever the last event
        assert_eq!(when_to_poke(true, 0, 1_000_000, 30_000, every), Look::Later(every));
        // an event stamped in the future (the clock moved back) waits the whole quiet time, no longer
        assert_eq!(when_to_poke(false, 1_005_000, 1_000_000, 30_000, every), Look::Later(Duration::from_secs(30)));
    }
}
