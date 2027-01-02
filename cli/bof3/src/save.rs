// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use bof3_assets::coverage::source::{Directory, Disc, Source};
use bof3_assets::tables::save_rules;
use bof3_formats::save::{self, CHARACTERS};
use clap::{Parser, Subcommand};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// List, show and edit the saves on a memory card image.
#[derive(Subcommand)]
pub(crate) enum Command {
    /// List the game's saves on a card.
    List { card: PathBuf },
    /// Show a save's party and summary.
    Show(SlotArgs),
    /// Set a character's level, recomputing experience, stats, abilities, the summary and the checksum.
    SetLevel(SetLevelArgs),
}

#[derive(Parser)]
pub(crate) struct SlotArgs {
    /// The 128 KiB card image (.mcr).
    card: PathBuf,
    /// The save's block number, as `list` shows it.
    #[arg(long)]
    slot: usize,
}

#[derive(Parser)]
pub(crate) struct SetLevelArgs {
    #[command(flatten)]
    slot: SlotArgs,
    /// The character: its name or its record number (0 = Ryu).
    #[arg(long)]
    character: String,
    #[arg(long)]
    level: u8,
    /// The disc image (.cue) or extracted disc folder the level tables are read from.
    #[arg(long)]
    disc: PathBuf,
    /// Write the edited card here; it must not exist. Without it the card is edited in place after a timestamped backup.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Show the field changes and write nothing.
    #[arg(long)]
    dry_run: bool,
    /// Accept a lowered level, whose stats are rebuilt from the new-game record.
    #[arg(long)]
    lossy: bool,
}

pub(crate) fn run(command: Command) -> crate::error::Result<i32> {
    match command {
        Command::List { card } => {
            let card = read_card(&card)?;
            for slot in save::slots(&card)? {
                let fields = save::fields(save::payload(&card, slot.block));
                let level = fields.iter().find(|(name, _)| name == "summary.level").map_or("?", |(_, value)| value.as_str());
                println!("{:>2}  {}  level {level}", slot.block, slot.name);
            }
            Ok(0)
        }
        Command::Show(args) => {
            let card = read_card(&args.card)?;
            for (name, value) in save::fields(slot_payload(&card, args.slot)?) {
                println!("{name} = {value}");
            }
            Ok(0)
        }
        Command::SetLevel(args) => set_level(args),
    }
}

fn set_level(args: SetLevelArgs) -> crate::error::Result<i32> {
    let mut card = read_card(&args.slot.card)?;
    let original = card.clone();
    let before = slot_payload(&card, args.slot.slot)?.to_vec();
    let index = character(&before, &args.character)?;
    let rules = if args.disc.is_dir() { save_rules(&Directory(&args.disc)) } else { Disc::open(&args.disc).and_then(|disc| save_rules(&disc as &dyn Source)) }
        .map_err(|e| crate::error::Error::Invalid(format!("{}: {e}", args.disc.display())))?;
    let change = save::set_level(save::payload_mut(&mut card, args.slot.slot), index, args.level, &rules)?;
    for note in &change.lossy {
        println!("lossy: {note}");
    }
    for ability in &change.removed {
        println!("remove: {ability}");
    }
    let after = save::fields(save::payload(&card, args.slot.slot));
    for ((name, old), (_, new)) in save::fields(&before).iter().zip(&after).filter(|(old, new)| old != new) {
        println!("{name}: {old} -> {new}");
    }
    if args.dry_run {
        return Ok(0);
    }
    if card == original && args.out.is_none() {
        println!("nothing to change");
        return Ok(0);
    }
    if !change.lossy.is_empty() && !args.lossy {
        return Err(crate::error::Error::Invalid("nothing written: the change is lossy; pass --lossy to accept it".into()));
    }
    let written = write_card(&args.slot.card, args.out.as_deref(), &original, &card)?;
    println!("wrote {written}");
    Ok(0)
}

/// Writes `edited` to `out`, which must not exist, or over `card` after a backup, but only while `card` still holds
/// `original`. A file this creates is new (`create_new`), so nothing is overwritten except `card` itself, by rename.
fn write_card(card: &Path, out: Option<&Path>, original: &[u8], edited: &[u8]) -> crate::error::Result<String> {
    if read(card)? != original {
        return Err(crate::error::Error::Invalid(format!("{} changed while it was being edited; nothing written", card.display())));
    }
    if let Some(out) = out {
        create_new(out, edited)?;
        return Ok(out.display().to_string());
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| crate::error::Error::Invalid(e.to_string()))?.as_nanos();
    let backup = card.with_extension(format!("{stamp}.bak"));
    create_new(&backup, original)?;
    let partial = card.with_extension(format!("{stamp}.partial"));
    create_new(&partial, edited)?;
    if read(card)? != original {
        let _ = fs::remove_file(&partial);
        return Err(crate::error::Error::Invalid(format!("{} changed while it was being edited; nothing written", card.display())));
    }
    fs::rename(&partial, card).map_err(|e| {
        let _ = fs::remove_file(&partial);
        crate::error::Error::Invalid(format!("{}: {e}", card.display()))
    })?;
    Ok(format!("{} (backup {})", card.display(), backup.display()))
}

fn read(path: &Path) -> crate::error::Result<Vec<u8>> {
    fs::read(path).map_err(|e| crate::error::Error::Invalid(format!("{}: {e}", path.display())))
}

/// A new file holding `bytes`, flushed to disk; an existing file is an error and stays as it was.
fn create_new(path: &Path, bytes: &[u8]) -> crate::error::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| crate::error::Error::Invalid(format!("{}: {e}", path.display())))?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|e| {
        let _ = fs::remove_file(path);
        crate::error::Error::Invalid(format!("{}: {e}", path.display()))
    })
}

fn read_card(path: &Path) -> crate::error::Result<Vec<u8>> {
    let card = read(path)?;
    save::slots(&card).map_err(|e| crate::error::Error::Invalid(format!("{}: {e}", path.display())))?;
    Ok(card)
}

fn slot_payload(card: &[u8], block: usize) -> crate::error::Result<&[u8]> {
    if !save::slots(card)?.iter().any(|slot| slot.block == block) {
        return Err(crate::error::Error::Invalid(format!("block {block} holds no save; `bof3 save list` shows the saves")));
    }
    Ok(save::payload(card, block))
}

/// A record number, or a character's name.
fn character(payload: &[u8], wanted: &str) -> crate::error::Result<usize> {
    let names = save::names(payload);
    wanted
        .parse::<usize>()
        .ok()
        .filter(|&index| index < CHARACTERS)
        .or_else(|| names.iter().position(|name| name.eq_ignore_ascii_case(wanted)))
        .ok_or_else(|| crate::error::Error::Invalid(format!("no character {wanted:?}; the records are {names:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bof3-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("the folder");
        dir
    }

    #[test]
    fn an_edit_replaces_the_card_only_after_a_backup_and_never_overwrites_another_file() {
        let dir = scratch("save_write_card");
        let (card, out) = (dir.join("card.mcr"), dir.join("out.mcr"));
        fs::write(&card, [1u8; 8]).expect("the card");
        fs::write(&out, [9u8; 8]).expect("an existing file");

        assert!(write_card(&card, Some(&out), &[1; 8], &[2; 8]).is_err());
        assert_eq!(fs::read(&out).expect("out"), [9; 8]);
        assert!(write_card(&card, None, &[3; 8], &[2; 8]).is_err(), "the card no longer holds what was edited");
        assert_eq!(fs::read(&card).expect("card"), [1; 8]);

        write_card(&card, None, &[1; 8], &[2; 8]).expect("the edit writes");
        assert_eq!(fs::read(&card).expect("card"), [2; 8]);
        let left: Vec<Vec<u8>> = fs::read_dir(&dir)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").path())
            .filter(|path| path.extension().is_some_and(|e| e == "bak"))
            .map(|path| fs::read(path).expect("the backup"))
            .collect();
        assert_eq!(left, [vec![1; 8]]);
        assert!(!fs::read_dir(&dir).expect("the folder").any(|entry| entry.expect("an entry").path().extension().is_some_and(|e| e == "partial")));
        fs::remove_dir_all(&dir).expect("the folder goes");
    }
}
