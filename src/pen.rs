//! The poke: a pen that comes into range above the screen, moves a little and goes away again, written to the pen's
//! own input device. The interface counts that as use, so its sleep timer starts over. A pen that only comes into
//! range, without a position, is not counted (tested on a Paper Pro Move, software 3.29.1).
//!
//! The whole sequence goes in one `write`, so it is never cut in half: a pen left "in range" would stop the touch
//! screen from working until a real pen came near.

/// Event types and codes from the kernel's input headers.
pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_ABS: u16 = 3;
pub const SYN_REPORT: u16 = 0;
pub const BTN_TOOL_PEN: u16 = 320;
pub const BTN_TOUCH: u16 = 330;
pub const ABS_X: u16 = 0;
pub const ABS_Y: u16 = 1;
pub const ABS_DISTANCE: u16 = 25;
pub const ABS_MT_POSITION_X: u16 = 53;

/// The pens this has been tried with, by their input device's name: the Paper Pro family's marker. On any other
/// tablet nothing is written.
pub const KNOWN_PENS: [&str; 1] = ["Elan marker input"];

/// Whether an input device's name is a pen this has been tried with.
pub fn known_pen(name: &str) -> bool {
    KNOWN_PENS.contains(&name.trim())
}

/// The size of the kernel's `struct input_event` for this build: a `timeval` of two longs, then two u16 and an i32.
pub const EVENT_SIZE: usize = 2 * std::mem::size_of::<usize>() + 8;

/// One event as the kernel reads it from a program of this word size: the time left 0 (the kernel stamps it), then
/// type, code and value, little-endian.
pub fn encode(kind: u16, code: u16, value: i32) -> [u8; EVENT_SIZE] {
    let mut e = [0u8; EVENT_SIZE];
    let at = EVENT_SIZE - 8;
    e[at..at + 2].copy_from_slice(&kind.to_le_bytes());
    e[at + 2..at + 4].copy_from_slice(&code.to_le_bytes());
    e[at + 4..].copy_from_slice(&value.to_le_bytes());
    e
}

/// An event's time in milliseconds since 1970, its type and its code, from its bytes.
pub fn decode(b: &[u8]) -> Option<(u64, u16, u16)> {
    if b.len() < EVENT_SIZE {
        return None;
    }
    let long = std::mem::size_of::<usize>();
    let word = |at: usize| -> u64 {
        let mut v = [0u8; 8];
        v[..long].copy_from_slice(&b[at..at + long]);
        u64::from_le_bytes(v)
    };
    let ms = word(0).saturating_mul(1000).saturating_add(word(long) / 1000);
    let at = 2 * long;
    Some((
        ms,
        u16::from_le_bytes([b[at], b[at + 1]]),
        u16::from_le_bytes([b[at + 2], b[at + 3]]),
    ))
}

/// One axis's range as the device reports it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub min: i32,
    pub max: i32,
}

/// The point a poke hovers over: three quarters along each axis, away from the edges.
pub fn point(r: Range) -> i32 {
    let span = i64::from(r.max) - i64::from(r.min);
    (i64::from(r.min) + span * 3 / 4) as i32
}

/// A hover height inside the distance range: half of it, and never 0 (0 can mean on the screen).
pub fn height(r: Range) -> i32 {
    let span = i64::from(r.max) - i64::from(r.min);
    let h = i64::from(r.min) + span / 2;
    if h <= 0 {
        1
    } else {
        h as i32
    }
}

/// The poke: in range at (x, y) above the screen, a move of a few units, out of range; each step closed by a
/// report. Nothing touches the screen: no `BTN_TOUCH`, no pressure.
///
/// The kernel drops an axis value equal to the one it holds, so every axis changes within the poke and ends on a
/// value the next poke's first report differs from: the position moves by 10 units and the distance by 1. An
/// interface that starts while the held distance already equals the poke's would otherwise never see a distance,
/// and then counts no poke as use.
pub fn hover(x: i32, y: i32, distance: i32) -> Vec<u8> {
    let farther = if distance < i32::MAX { distance + 1 } else { distance - 1 };
    let events = [
        (EV_KEY, BTN_TOOL_PEN, 1),
        (EV_ABS, ABS_X, x),
        (EV_ABS, ABS_Y, y),
        (EV_ABS, ABS_DISTANCE, distance),
        (EV_SYN, SYN_REPORT, 0),
        (EV_ABS, ABS_X, x.saturating_add(10)),
        (EV_ABS, ABS_Y, y.saturating_add(10)),
        (EV_ABS, ABS_DISTANCE, farther),
        (EV_SYN, SYN_REPORT, 0),
        (EV_KEY, BTN_TOOL_PEN, 0),
        (EV_SYN, SYN_REPORT, 0),
    ];
    events.iter().flat_map(|&(k, c, v)| encode(k, c, v)).collect()
}

/// Whether bit `bit` is set in a capability bitmap from sysfs (`/sys/class/input/eventN/device/capabilities/key`):
/// hex words of the kernel's long, most significant first, separated by spaces; `word_bits` is 64 or 32.
pub fn has_bit(bitmap: &str, bit: usize, word_bits: usize) -> bool {
    let words: Vec<&str> = bitmap.split_whitespace().collect();
    let index = bit / word_bits;
    if index >= words.len() {
        return false;
    }
    u64::from_str_radix(words[words.len() - 1 - index], 16)
        .map(|w| (w >> (bit % word_bits)) & 1 == 1)
        .unwrap_or(false)
}

/// Whether bit `bit` is set in a key state as `EVIOCGKEY` returns it: bytes, lowest bit first.
pub fn key_down(state: &[u8], bit: usize) -> bool {
    state.get(bit / 8).is_some_and(|b| (b >> (bit % 8)) & 1 == 1)
}

#[cfg(target_os = "linux")]
pub use linux::Inputs;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    const WORD_BITS: usize = 8 * std::mem::size_of::<usize>();

    /// `_IOC(_IOC_READ, 'E', nr, size)`, as the kernel's ioctl numbers are made on ARM and x86.
    fn ior(nr: u64, size: u64) -> u64 {
        (2 << 30) | (size << 16) | ((b'E' as u64) << 8) | nr
    }

    /// An input device opened for reading (and for the pen, writing).
    pub struct Device {
        pub file: fs::File,
        pub name: String,
    }

    impl Device {
        fn open(name: &str, write: bool) -> std::io::Result<Self> {
            let file = fs::OpenOptions::new()
                .read(true)
                .write(write)
                .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(format!("/dev/input/{name}"))?;
            Ok(Device {
                file,
                name: name.to_string(),
            })
        }

        /// An axis's range (`EVIOCGABS`), or None when the device does not have it.
        pub fn range(&self, axis: u16) -> Option<Range> {
            let mut info = [0i32; 6];
            // SAFETY: EVIOCGABS fills a struct input_absinfo, six i32, which `info` is
            let rc = unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    ior(0x40 + u64::from(axis), 24) as _,
                    info.as_mut_ptr(),
                )
            };
            (rc == 0).then_some(Range {
                min: info[1],
                max: info[2],
            })
        }

        /// Whether a key is held now (`EVIOCGKEY`): for the pen, whether a real pen is in range or on the screen.
        pub fn down(&self, key: u16) -> bool {
            let mut state = [0u8; 96];
            // SAFETY: EVIOCGKEY(len) fills at most len bytes of `state`
            let rc = unsafe {
                libc::ioctl(
                    self.file.as_raw_fd(),
                    ior(0x18, state.len() as u64) as _,
                    state.as_mut_ptr(),
                )
            };
            rc >= 0 && key_down(&state, usize::from(key))
        }

        /// Writes `bytes` in one `write`.
        pub fn write_all_once(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            let n = self.file.write(bytes)?;
            if n == bytes.len() {
                Ok(())
            } else {
                Err(std::io::Error::other(format!(
                    "{} of {} bytes written",
                    n,
                    bytes.len()
                )))
            }
        }
    }

    /// The pen's device, and the touch screen's when there is one.
    pub struct Inputs {
        pub pen: Device,
        pub touch: Option<Device>,
    }

    fn caps(event: &str, kind: &str) -> String {
        fs::read_to_string(format!(
            "/sys/class/input/{event}/device/capabilities/{kind}"
        ))
        .unwrap_or_default()
    }

    impl Inputs {
        /// Finds the pen (the first device with a known pen's name, `BTN_TOOL_PEN` and the X, Y axes) and the
        /// touch screen (the first other one with `ABS_MT_POSITION_X`). Without a known pen nothing is opened.
        pub fn find() -> Result<Self, String> {
            let mut names: Vec<String> = fs::read_dir("/sys/class/input")
                .map_err(|e| format!("/sys/class/input: {e}"))?
                .flatten()
                .filter_map(|d| d.file_name().to_str().map(str::to_string))
                .filter(|n| n.starts_with("event"))
                .collect();
            names.sort_by_key(|n| n[5..].parse::<u32>().unwrap_or(u32::MAX));
            let is_pen = |n: &str| {
                known_pen(&fs::read_to_string(format!("/sys/class/input/{n}/device/name")).unwrap_or_default())
                    && has_bit(&caps(n, "key"), usize::from(BTN_TOOL_PEN), WORD_BITS)
                    && has_bit(&caps(n, "abs"), usize::from(ABS_X), WORD_BITS)
                    && has_bit(&caps(n, "abs"), usize::from(ABS_Y), WORD_BITS)
            };
            let pen = names
                .iter()
                .find(|n| is_pen(n))
                .ok_or("no known pen input device (tried on the Paper Pro family only); nothing is written")?;
            let touch = names
                .iter()
                .filter(|n| *n != pen)
                .find(|n| has_bit(&caps(n, "abs"), usize::from(ABS_MT_POSITION_X), WORD_BITS));
            Ok(Inputs {
                pen: Device::open(pen, true).map_err(|e| format!("/dev/input/{pen}: {e}"))?,
                touch: touch.and_then(|t| Device::open(t, false).ok()),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_the_kernels_layout() {
        let e = encode(EV_KEY, BTN_TOOL_PEN, 1);
        assert_eq!(e.len(), EVENT_SIZE);
        assert!(e[..EVENT_SIZE - 8].iter().all(|b| *b == 0));
        assert_eq!(&e[EVENT_SIZE - 8..], &[1, 0, 0x40, 1, 1, 0, 0, 0]);
        let e = encode(EV_ABS, ABS_X, -2);
        assert_eq!(&e[EVENT_SIZE - 4..], &[0xfe, 0xff, 0xff, 0xff]);
        let mut stamped = encode(EV_ABS, ABS_Y, 5);
        stamped[0] = 2; // 2 s
        // 10000 µs (0x2710)
        stamped[std::mem::size_of::<usize>()] = 0x10;
        stamped[std::mem::size_of::<usize>() + 1] = 0x27;
        assert_eq!(decode(&stamped), Some((2010, EV_ABS, ABS_Y)));
        assert_eq!(decode(&stamped[1..]), None);
    }

    #[test]
    fn the_poke_hovers_moves_and_leaves_and_never_touches() {
        let p = hover(1000, 2000, 50);
        assert_eq!(p.len(), 11 * EVENT_SIZE);
        let events = parts(&p);
        assert_eq!(events[0], (EV_KEY, BTN_TOOL_PEN, 1));
        assert!(events.contains(&(EV_ABS, ABS_X, 1000)) && events.contains(&(EV_ABS, ABS_Y, 2010)));
        assert_eq!(events[events.len() - 2], (EV_KEY, BTN_TOOL_PEN, 0));
        assert_eq!(events[events.len() - 1], (EV_SYN, SYN_REPORT, 0));
        assert!(!events.iter().any(|e| e.0 == EV_KEY && e.1 == BTN_TOUCH));
        assert!(!events.iter().any(|e| e.0 == EV_ABS && e.1 == ABS_DISTANCE && e.2 == 0));
    }

    fn parts(p: &[u8]) -> Vec<(u16, u16, i32)> {
        p.chunks_exact(EVENT_SIZE)
            .map(|c| {
                let at = EVENT_SIZE - 8;
                (
                    u16::from_le_bytes([c[at], c[at + 1]]),
                    u16::from_le_bytes([c[at + 2], c[at + 3]]),
                    i32::from_le_bytes([c[at + 4], c[at + 5], c[at + 6], c[at + 7]]),
                )
            })
            .collect()
    }

    /// The kernel keeps one value per axis and drops an event that repeats it. Played against that, each poke after
    /// the first must still deliver every axis it writes: the interface may have started after the last real pen use.
    #[test]
    fn every_poke_changes_every_axis_the_kernel_holds() {
        for distance in [1, 50, 32767, i32::MAX] {
            let p = parts(&hover(1000, 2000, distance));
            let mut held = std::collections::HashMap::new();
            let mut delivered = std::collections::HashMap::new();
            for round in 0..3 {
                delivered.clear();
                for &(kind, code, value) in &p {
                    if kind == EV_ABS && held.insert(code, value) != Some(value) {
                        *delivered.entry(code).or_insert(0) += 1;
                    }
                }
                if round > 0 {
                    for axis in [ABS_X, ABS_Y, ABS_DISTANCE] {
                        assert!(delivered.get(&axis).copied().unwrap_or(0) >= 1, "axis {axis} at {distance}");
                    }
                }
            }
            assert!(!p.iter().any(|e| e.0 == EV_ABS && e.1 == ABS_DISTANCE && e.2 <= 0));
        }
    }

    #[test]
    fn the_point_and_height_stay_inside_the_ranges() {
        assert_eq!(point(Range { min: 0, max: 20966 }), 15724);
        assert_eq!(point(Range { min: -100, max: 100 }), 50);
        assert_eq!(point(Range { min: 0, max: i32::MAX }), 1_610_612_735);
        assert_eq!(height(Range { min: 0, max: 255 }), 127);
        assert_eq!(height(Range { min: 0, max: 0 }), 1);
    }

    #[test]
    fn only_a_known_pen_is_used() {
        assert!(known_pen("Elan marker input") && known_pen("Elan marker input\n"));
        assert!(!known_pen("Elan touch input") && !known_pen("Wacom I2C Digitizer") && !known_pen(""));
    }

    #[test]
    fn capability_bitmaps_are_read_as_the_kernel_writes_them() {
        // the Paper Pro Move's marker: KEY=1c03 0 0 0 0 0 (64-bit words): bits 320, 321, 330, 331, 332
        let key = "1c03 0 0 0 0 0";
        assert!(has_bit(key, 320, 64) && has_bit(key, 330, 64) && !has_bit(key, 322, 64));
        assert!(!has_bit(key, 116, 64) && !has_bit(key, 384, 64));
        let abs = "f000003";
        assert!(has_bit(abs, 0, 64) && has_bit(abs, 1, 64) && has_bit(abs, 25, 64));
        assert!(!has_bit(abs, 53, 64) && !has_bit("", 0, 64) && !has_bit("zz", 0, 64));
        // the same key bitmap in 32-bit words
        assert!(has_bit("1c03 0 0 0 0 0 0 0 0 0 0", 320, 32));
        let mut state = [0u8; 96];
        state[40] = 1; // bit 320
        assert!(key_down(&state, 320) && !key_down(&state, 330) && !key_down(&state, 9999));
    }
}
