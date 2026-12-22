// SPDX-License-Identifier: MIT
//! Plays the disc in `$BOF3_DISC_DIR` and writes every SPU register write the game makes, one per
//! line as `frame offset value` (hex), then every sound RAM upload as `U frame address bytes`.
//!
//! ```sh
//! cargo build --release -p psx-machine --example spulog
//! BOF3_DISC_DIR=/path/to/disc target/release/examples/spulog [--memcard0 card1.mcr] [--memcard1 card2.mcr] 3000 route.txt writes.log
//! ```
//!
//! The route holds `MASK@FROM-UNTIL` words (hex pad mask, frames from up to but not including
//! until); `-` plays with no buttons.

use std::fmt::Write as _;
use std::path::PathBuf;

use psx_machine::Machine;

/// Buttons held from one frame up to, not including, another.
struct Press {
    mask: u16,
    from: u64,
    until: u64,
}

fn route(path: &str) -> Result<Vec<Press>, Box<dyn std::error::Error>> {
    if path == "-" {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path)?;
    let mut presses = Vec::new();
    for line in text.lines() {
        for word in line.split('#').next().unwrap_or_default().split_whitespace() {
            let (mask, span) = word.split_once('@').ok_or("a word is MASK@FROM-UNTIL")?;
            let (from, until) = span.split_once('-').ok_or("a word is MASK@FROM-UNTIL")?;
            presses.push(Press { mask: u16::from_str_radix(mask, 16)?, from: from.parse()?, until: until.parse()? });
        }
    }
    Ok(presses)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut memcards: [Option<PathBuf>; 2] = [None, None];
    let mut positional = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(path) = arg.strip_prefix("--memcard0=") {
            memcards[0] = Some(PathBuf::from(path));
        } else if arg == "--memcard0" {
            memcards[0] = Some(PathBuf::from(args.next().ok_or("--memcard0 needs a path")?));
        } else if let Some(path) = arg.strip_prefix("--memcard1=") {
            memcards[1] = Some(PathBuf::from(path));
        } else if arg == "--memcard1" {
            memcards[1] = Some(PathBuf::from(args.next().ok_or("--memcard1 needs a path")?));
        } else {
            positional.push(arg);
        }
    }
    let [frames, route_path, out] = positional.as_slice() else {
        eprintln!("usage: spulog [--memcard0 PATH] [--memcard1 PATH] FRAMES ROUTE|- OUT (disc in BOF3_DISC_DIR)");
        std::process::exit(2);
    };
    let dir = PathBuf::from(std::env::var_os("BOF3_DISC_DIR").ok_or("set BOF3_DISC_DIR")?);
    let image = if dir.is_dir() { psx_cd::discover_image(&dir)? } else { dir };
    let presses = route(route_path)?;
    let frames: u64 = frames.parse()?;
    let mut machine = Machine::boot_image(&image)?;
    for (port, path) in memcards.iter().enumerate() {
        if let Some(path) = path {
            machine.load_memcard(port, path)?;
        }
    }
    machine.set_rasterize(false);
    machine.log_spu_writes();
    while machine.frame() < frames {
        let frame = machine.frame();
        machine.kernel_mut().buttons = presses.iter().filter(|press| (press.from..press.until).contains(&frame)).fold(0, |all, press| all | press.mask);
        machine.run_until(|machine| machine.frame() > frame, 50_000_000)?;
    }
    let mut text = String::new();
    for write in machine.spu_writes() {
        writeln!(text, "{} {:03x} {:04x}", write.frame, write.offset, write.value)?;
    }
    for upload in machine.bus().spu.uploads() {
        writeln!(text, "U {} {:05x} {}", upload.frame, upload.address, upload.bytes)?;
    }
    std::fs::write(out, text)?;
    eprintln!("{} register writes in {} frames", machine.spu_writes().len(), machine.frame());
    Ok(())
}
