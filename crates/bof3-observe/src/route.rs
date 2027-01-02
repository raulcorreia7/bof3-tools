// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! A route: the buttons a run presses, frame by frame, stored as a TOML file.
//!
//! ```toml
//! name = "new-game"
//! frames = 8100
//!
//! [[press]]
//! buttons = ["start"]
//! from = 900      # first frame
//! until = 2300    # first frame after the press stops; absent runs to the end
//! every = 90      # the press repeats every 90 frames
//! hold = 4        # and holds the buttons for 4 of them
//!
//! [[sweep]]          # steps the game's own requests through RAM, one value per step
//! at = 8100          # the frame of the first step
//! every = 600        # frames between steps
//! values = [0, 24]   # the step values: a list, or `range = [first, end]`
//! until = { address = 0x80143F00, width = 2 }  # optional: repeat the writes every frame of the
//!                    # step until this RAM holds the step's value (or `value`), which marks the
//!                    # step reached; a step not reached plays again from a new boot
//! fresh = true       # optional: every step after the first starts from a new boot, which plays
//!                    # the frames before the sweep again
//! [[sweep.write]]    # written at each step, before the frame runs
//! address = 0x80143F10
//! width = 2          # bytes: 1, 2 or 4, little-endian
//! # value = 5        # a fixed value; absent writes the step's value
//! ```

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::Error;

/// The routes the repository carries, by name.
const BUILT_IN: [(&str, &str); 4] = [
    ("new-game", include_str!("../routes/new-game.toml")),
    ("areas", include_str!("../routes/areas.toml")),
    ("menus", include_str!("../routes/menus.toml")),
    ("bosses", include_str!("../routes/bosses.toml")),
];

/// The pad's button bits in the word the kernel returns, pressed as 1 (psx-spx "Controllers and
/// Memory Cards", "Standard Digital/Analog Controllers": the switch bits of the second and third
/// response bytes, inverted).
const BUTTONS: [(&str, u16); 16] = [
    ("select", 1 << 0),
    ("l3", 1 << 1),
    ("r3", 1 << 2),
    ("start", 1 << 3),
    ("up", 1 << 4),
    ("right", 1 << 5),
    ("down", 1 << 6),
    ("left", 1 << 7),
    ("l2", 1 << 8),
    ("r2", 1 << 9),
    ("l1", 1 << 10),
    ("r1", 1 << 11),
    ("triangle", 1 << 12),
    ("circle", 1 << 13),
    ("cross", 1 << 14),
    ("square", 1 << 15),
];

/// A button script: how long the run lasts and what it presses when.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Route {
    /// The route's name, which also names its cache file.
    pub name: String,
    /// Frames the run lasts.
    pub frames: u64,
    presses: Vec<Press>,
    sweeps: Vec<Sweep>,
    /// The SHA-256 of the route's text, so a cache knows when the route changed.
    pub sha: String,
}

/// One repeating press.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Press {
    buttons: u16,
    from: u64,
    until: Option<u64>,
    every: u64,
    hold: u64,
}

/// RAM writes repeated once per value, `every` frames apart from frame `at`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Sweep {
    at: u64,
    every: u64,
    values: Vec<u32>,
    until: Option<Until>,
    fresh: bool,
    /// Address, width and fixed value; no value writes the step's.
    writes: Vec<(u32, u8, Option<u32>)>,
}

/// The RAM that shows a sweep step was reached when it holds the step's value, or `value`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Until {
    address: u32,
    width: u8,
    value: Option<u32>,
}

impl Until {
    fn holds(&self, ram: &[u8], step: u32) -> bool {
        let value = self.value.unwrap_or(step);
        let base = (self.address & 0x1F_FFFF) as usize;
        let mut word = [0; 4];
        for (at, byte) in word.iter_mut().take(usize::from(self.width)).enumerate() {
            *byte = ram.get(base + at).copied().unwrap_or(0);
        }
        u32::from_le_bytes(word) == value
    }
}

impl Sweep {
    /// The first frame and value of the step running in `frame`, while the sweep lasts.
    fn step(&self, frame: u64) -> Option<(u64, u32)> {
        let since = frame.checked_sub(self.at)?;
        let index = usize::try_from(since / self.every).ok()?;
        Some((self.at + since / self.every * self.every, *self.values.get(index)?))
    }
}

/// One RAM write of a sweep step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Write {
    /// The RAM address, in any segment.
    pub address: u32,
    /// The bytes written: 1, 2 or 4.
    pub width: u8,
    /// The value written.
    pub value: u32,
}

impl Write {
    /// The value's bytes, little-endian.
    pub fn bytes(&self) -> Vec<u8> {
        self.value.to_le_bytes()[..usize::from(self.width)].to_vec()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteFile {
    name: String,
    frames: u64,
    #[serde(default)]
    press: Vec<PressFile>,
    #[serde(default)]
    sweep: Vec<SweepFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SweepFile {
    at: u64,
    every: u64,
    values: Option<Vec<u32>>,
    range: Option<[u32; 2]>,
    until: Option<Until>,
    #[serde(default)]
    fresh: bool,
    write: Vec<WriteFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteFile {
    address: u32,
    width: u8,
    value: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PressFile {
    buttons: Vec<String>,
    from: u64,
    until: Option<u64>,
    every: u64,
    hold: u64,
}

impl Route {
    /// Reads a route from its TOML text.
    ///
    /// # Errors
    ///
    /// [`Error::Route`] when the text is not a route: bad TOML, an unknown button, a press that
    /// repeats every 0 frames or holds longer than it repeats.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let file: RouteFile = toml::from_str(text).map_err(|error| Error::Route(error.to_string()))?;
        if file.name.is_empty() || !file.name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(Error::Route(format!("route name {:?} is not letters, digits, - and _", file.name)));
        }
        let mut presses = Vec::new();
        for press in file.press {
            let mut buttons = 0;
            for name in &press.buttons {
                let bit = BUTTONS.iter().find(|(button, _)| button.eq_ignore_ascii_case(name)).map(|(_, bit)| *bit).ok_or_else(|| Error::Route(format!("unknown button {name:?}")))?;
                buttons |= bit;
            }
            if press.every == 0 || press.hold == 0 || press.hold > press.every {
                return Err(Error::Route(format!("a press from frame {} holds {} of every {} frames; hold 1 to every frames", press.from, press.hold, press.every)));
            }
            presses.push(Press { buttons, from: press.from, until: press.until, every: press.every, hold: press.hold });
        }
        let mut sweeps = Vec::new();
        for sweep in file.sweep {
            let values = match (sweep.values, sweep.range) {
                (Some(values), None) => values,
                (None, Some([first, end])) => (first..end).collect(),
                _ => return Err(Error::Route(format!("the sweep at frame {} needs either values or range", sweep.at))),
            };
            if sweep.every == 0 || values.is_empty() {
                return Err(Error::Route(format!("the sweep at frame {} needs a value and every of 1 or more frames", sweep.at)));
            }
            let widths = sweep.write.iter().map(|write| (write.address, write.width)).chain(sweep.until.map(|until| (until.address, until.width)));
            if let Some((address, width)) = widths.into_iter().find(|(_, width)| ![1, 2, 4].contains(width)) {
                return Err(Error::Route(format!("{address:#010x} is read or written {width} bytes wide; use 1, 2 or 4")));
            }
            let writes = sweep.write.into_iter().map(|write| (write.address, write.width, write.value)).collect();
            sweeps.push(Sweep { at: sweep.at, every: sweep.every, values, until: sweep.until, fresh: sweep.fresh, writes });
        }
        let sha = hex(&Sha256::digest(text.as_bytes()));
        Ok(Self { name: file.name, frames: file.frames, presses, sweeps, sha })
    }

    /// The route the repository carries under `name`.
    pub fn built_in(name: &str) -> Option<Self> {
        BUILT_IN.iter().find(|(known, _)| *known == name).and_then(|(_, text)| Self::parse(text).ok())
    }

    /// The names of the routes the repository carries.
    pub fn built_in_names() -> impl Iterator<Item = &'static str> {
        BUILT_IN.iter().map(|(name, _)| *name)
    }

    /// The RAM writes to make before `frame` runs: a step's writes on its first frame, or, for a
    /// sweep with `until`, on every frame of the step until `ram` shows it reached.
    pub fn writes(&self, frame: u64, ram: &[u8]) -> Vec<Write> {
        let mut writes = Vec::new();
        for sweep in &self.sweeps {
            let Some((start, value)) = sweep.step(frame) else { continue };
            let due = match sweep.until {
                Some(until) => !until.holds(ram, value),
                None => start == frame,
            };
            if due {
                writes.extend(sweep.writes.iter().map(|&(address, width, fixed)| Write { address, width, value: fixed.unwrap_or(value) }));
            }
        }
        writes
    }

    /// The step values of sweeps with `until` that `ram` shows reached during `frame`.
    pub fn reached(&self, frame: u64, ram: &[u8]) -> Vec<u32> {
        self.sweeps.iter().filter_map(|sweep| Some((sweep.until?, sweep.step(frame)?.1))).filter(|(until, value)| until.holds(ram, *value)).map(|(_, value)| value).collect()
    }

    /// The first frame of the first sweep with `until` or `fresh`: the frames before it are the
    /// prefix a new boot plays again.
    pub fn checked_from(&self) -> Option<u64> {
        self.restartable().map(|sweep| sweep.at).min()
    }

    /// The first frame of the next step when `frame` ends a step of a `fresh` sweep.
    pub fn fresh_after(&self, frame: u64) -> Option<u64> {
        self.sweeps.iter().filter(|sweep| sweep.fresh).find_map(|sweep| {
            let (start, _) = sweep.step(frame).filter(|&(start, _)| frame + 1 == start + sweep.every)?;
            sweep.step(start + sweep.every).map(|(next, _)| next)
        })
    }

    fn restartable(&self) -> impl Iterator<Item = &Sweep> {
        self.sweeps.iter().filter(|sweep| sweep.until.is_some() || sweep.fresh)
    }

    /// The step of a sweep with `until` whose last frame is `frame`: its first frame and value.
    pub fn step_ending(&self, frame: u64) -> Option<(u64, u32)> {
        self.sweeps.iter().filter(|sweep| sweep.until.is_some()).find_map(|sweep| sweep.step(frame).filter(|&(start, _)| frame + 1 == start + sweep.every))
    }

    /// The step of a sweep with `until` or `fresh` running in `frame`: its first frame and value.
    pub fn checked_step(&self, frame: u64) -> Option<(u64, u32)> {
        self.restartable().find_map(|sweep| sweep.step(frame))
    }

    /// The first frame of the step after the one of a sweep with `until` or `fresh` running in `frame`.
    pub fn step_after(&self, frame: u64) -> Option<u64> {
        self.restartable().find_map(|sweep| {
            let (start, _) = sweep.step(frame)?;
            sweep.step(start + sweep.every).map(|(next, _)| next)
        })
    }

    /// The step values of every sweep with `until`.
    pub fn checked_steps(&self) -> impl Iterator<Item = u32> + '_ {
        self.sweeps.iter().filter(|sweep| sweep.until.is_some()).flat_map(|sweep| sweep.values.iter().copied())
    }

    /// The value of the last sweep step started by `frame`.
    pub fn step_at(&self, frame: u64) -> Option<u32> {
        self.sweeps.iter().filter_map(|sweep| sweep.step(frame)).max_by_key(|&(start, _)| start).map(|(_, value)| value)
    }

    /// The buttons held during `frame`, pressed as 1.
    pub fn buttons(&self, frame: u64) -> u16 {
        self.presses
            .iter()
            .filter(|press| frame >= press.from && press.until.is_none_or(|until| frame < until))
            .filter(|press| (frame - press.from) % press.every < press.hold)
            .fold(0, |buttons, press| buttons | press.buttons)
    }
}

/// Lower-case hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_route_says_what_is_wrong() {
        let unknown = "name = \"x\"\nframes = 1\n[[press]]\nbuttons = [\"jump\"]\nfrom = 0\nevery = 1\nhold = 1\n";
        assert!(matches!(Route::parse(unknown), Err(Error::Route(message)) if message.contains("jump")));
        let long = "name = \"x\"\nframes = 1\n[[press]]\nbuttons = [\"start\"]\nfrom = 0\nevery = 2\nhold = 3\n";
        assert!(matches!(Route::parse(long), Err(Error::Route(message)) if message.contains("holds 3")));
        assert!(Route::parse("name = \"../x\"\nframes = 1\n").is_err(), "a name cannot leave the cache folder");
        let both = "name = \"x\"\nframes = 1\n[[sweep]]\nat = 0\nevery = 1\nvalues = [1]\nrange = [0, 2]\nwrite = []\n";
        assert!(matches!(Route::parse(both), Err(Error::Route(message)) if message.contains("either values or range")));
        let wide = "name = \"x\"\nframes = 1\n[[sweep]]\nat = 0\nevery = 1\nvalues = [1]\n[[sweep.write]]\naddress = 16\nwidth = 3\n";
        assert!(matches!(Route::parse(wide), Err(Error::Route(message)) if message.contains("3 bytes")));
    }

    /// A sweep of two areas, 10 frames apart from frame 100, that writes the step value and a fixed
    /// request until RAM word 0x20 holds the area.
    const SWEEP: &str = "name = \"x\"\nframes = 120\n[[sweep]]\nat = 100\nevery = 10\nrange = [7, 9]\nuntil = { address = 0x80000020, width = 2 }\n[[sweep.write]]\naddress = 0x80000010\nwidth = 2\n[[sweep.write]]\naddress = 0x80000014\nwidth = 1\nvalue = 5\n";

    #[test]
    fn a_sweep_writes_each_step_until_the_game_reaches_it() {
        let route = Route::parse(SWEEP).expect("the sweep parses");
        let mut ram = vec![0u8; 0x40];
        assert!(route.writes(99, &ram).is_empty(), "nothing before the first step");
        let writes = route.writes(100, &ram);
        assert_eq!(writes, [Write { address: 0x8000_0010, width: 2, value: 7 }, Write { address: 0x8000_0014, width: 1, value: 5 }]);
        assert_eq!(writes[0].bytes(), [7, 0]);
        assert_eq!(route.writes(101, &ram).len(), 2, "written again while the game has not taken it");
        ram[0x20] = 7;
        assert!(route.writes(102, &ram).is_empty(), "the step is reached");
        assert_eq!(route.reached(102, &ram), [7]);
        assert_eq!(route.step_at(115), Some(8));
        assert_eq!(route.writes(110, &ram)[0].value, 8);
        assert!(route.writes(120, &ram).is_empty(), "the sweep has ended");
    }

    #[test]
    fn a_sweep_names_its_steps_for_a_restart() {
        let route = Route::parse(SWEEP).expect("the sweep parses");
        assert_eq!(route.checked_from(), Some(100));
        assert_eq!(route.checked_step(104), Some((100, 7)));
        assert_eq!(route.step_ending(109), Some((100, 7)));
        assert_eq!(route.step_ending(108), None);
        assert_eq!(route.step_after(104), Some(110));
        assert_eq!(route.step_after(110), None);
        assert_eq!(route.checked_steps().collect::<Vec<_>>(), [7, 8]);
        assert_eq!(route.fresh_after(109), None, "only a fresh sweep boots again after a step it reached");
        let fresh = Route::parse(&SWEEP.replacen("[[sweep.write]]", "fresh = true\n[[sweep.write]]", 1)).expect("a fresh sweep parses");
        assert_eq!(fresh.fresh_after(109), Some(110));
        assert_eq!(fresh.fresh_after(119), None, "the last step has no next one");
    }

    #[test]
    fn the_built_in_routes_parse() {
        for name in Route::built_in_names() {
            assert!(Route::built_in(name).is_some(), "{name}");
        }
    }
}
