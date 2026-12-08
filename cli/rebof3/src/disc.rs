// SPDX-License-Identifier: MIT
use std::env;
use std::path::{Path, PathBuf};

use clap::{Args, CommandFactory, Parser, Subcommand};
use psx_cd::{Entry, checksum, metadata};

pub(crate) use rebof3_emi::disc::{IMAGE_DIR, find_image as find_disc_image};

/// Read, extract, checksum, rebuild and verify a PlayStation disc image.
#[derive(Parser)]
pub(crate) struct DiscCli {
    #[command(subcommand)]
    command: Option<DiscCommand>,
}

#[derive(Subcommand)]
enum DiscCommand {
    /// Write every file of an image, plus its project XML.
    Extract(ExtractArgs),
    /// Write the LBA table of an extracted tree.
    LbaJson(LbaJsonArgs),
    /// Hash the .bin, .cue, .img and .iso files below a folder.
    Checksum(DirOutputArgs),
    /// Compare those files with their checksums; exit 1 on a mismatch.
    Verify(DirOutputArgs),
    /// Build a synthetic ISO from top-level files.
    Rebuild(DirOutputArgs),
}

#[derive(Args)]
struct ExtractArgs {
    /// Disc image or .cue sheet (default: the image in inputs/external, then ./disk).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Folder to extract into (default: build/extracted).
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Project XML to write (default: DIR/IMAGE.xml).
    #[arg(short, long)]
    project: Option<PathBuf>,
    /// No completion line.
    #[arg(short, long)]
    quiet: bool,
}

#[derive(Args)]
struct LbaJsonArgs {
    /// Disc image or .cue sheet.
    #[arg(short, long)]
    input: PathBuf,
    /// JSON table to write.
    #[arg(short, long)]
    output: PathBuf,
    /// Extraction folder the table describes.
    #[arg(short = 'x', long)]
    extract: PathBuf,
    /// Project XML of that extraction.
    #[arg(short, long)]
    project: PathBuf,
    /// Archive root (default: processed/emi_raw).
    #[arg(short = 'r', long = "raw-root")]
    raw_root: Option<PathBuf>,
    /// No completion line.
    #[arg(short, long)]
    quiet: bool,
}

#[derive(Args)]
struct DirOutputArgs {
    /// Input folder.
    #[arg(short, long)]
    input: PathBuf,
    /// Output file.
    #[arg(short, long)]
    output: PathBuf,
    /// No completion line.
    #[arg(short, long)]
    quiet: bool,
}

/// Exit codes: 0 success, 1 a measured negative (a verify mismatch), 2 an error.
const EXIT_OK: i32 = 0;
const EXIT_DIFFERS: i32 = 1;
/// Primary volume descriptor text of every synthetic bof3 disc.
const SYSTEM_IDENTIFIER: &str = "BOF3-DISK";
const VOLUME_IDENTIFIER: &str = "BOF3 SYNTHETIC";
/// The archive extension and manifest name the bof3 disc metadata has always used.
const ARCHIVE_EXTENSION: &str = "EMI";
const MANIFEST_NAME: &str = "emi.json";

pub(crate) fn run(cli: DiscCli) -> Result<i32, String> {
    let Some(command) = cli.command else {
        let _ = DiscCli::command().print_help();
        println!();
        return Ok(EXIT_OK);
    };
    match command {
        DiscCommand::Extract(args) => extract(args),
        DiscCommand::LbaJson(args) => lba_json(args),
        DiscCommand::Checksum(args) => checksum_cmd(args),
        DiscCommand::Rebuild(args) => rebuild(args),
        DiscCommand::Verify(args) => verify(args),
    }
}

fn extract(options: ExtractArgs) -> Result<i32, String> {
    let current = env::current_dir().map_err(|error| error.to_string())?;
    let input = match options.input {
        Some(path) => path,
        None => find_disc_image(&current).map_err(|error| {
            format!(
                "extract has no disc image: pass -i IMAGE.cue or put one in inputs/external ({error}); \
                 run `bof3 disc extract --help`"
            )
        })?,
    };
    let output = options.output.unwrap_or_else(|| current.join("build/extracted"));
    let project = options.project.unwrap_or_else(|| output.join(format!("{}.xml", file_stem(&input))));
    let entries = open_walk_extract(&input, &output, &project)?;
    if !options.quiet {
        eprintln!("extracted {} files to {}", entries.iter().filter(|value| !value.is_directory).count(), output.display());
        eprintln!("project XML: {}", project.display());
    }
    Ok(EXIT_OK)
}

fn file_stem(path: &Path) -> &str {
    path.file_stem().and_then(|value| value.to_str()).unwrap_or("disc")
}

fn rebuild(options: DirOutputArgs) -> Result<i32, String> {
    psx_cd::rebuild::iso_with_labels(&options.input, &options.output, psx_cd::rebuild::VolumeLabels { system: SYSTEM_IDENTIFIER, volume: VOLUME_IDENTIFIER }).map_err(display_error(&options.input))?;
    if !options.quiet {
        eprintln!("wrote synthetic ISO: {}", options.output.display());
    }
    Ok(EXIT_OK)
}

fn lba_json(options: LbaJsonArgs) -> Result<i32, String> {
    let entries = open_walk_extract(&options.input, &options.extract, &options.project)?;
    metadata::write_lba_json_with(
        &options.output,
        &entries,
        options.raw_root.as_deref().unwrap_or(Path::new("processed/emi_raw")),
        &options.extract,
        metadata::ArchiveNaming { extension: Some(ARCHIVE_EXTENSION), manifest: MANIFEST_NAME },
    )
    .map_err(|error| error.to_string())?;
    if !options.quiet {
        eprintln!("wrote LBA JSON: {}", options.output.display());
    }
    Ok(EXIT_OK)
}

fn checksum_cmd(options: DirOutputArgs) -> Result<i32, String> {
    let current = env::current_dir().map_err(|error| error.to_string())?;
    let records = checksum::scan(&options.input, &current).map_err(|error| error.to_string())?;
    checksum::write(&options.output, &records).map_err(|error| error.to_string())?;
    if !options.quiet {
        eprintln!("wrote disk checksums: {}", options.output.display());
    }
    Ok(EXIT_OK)
}

fn verify(options: DirOutputArgs) -> Result<i32, String> {
    let current = env::current_dir().map_err(|error| error.to_string())?;
    let expected = checksum::read(&options.output).map_err(|error| error.to_string())?;
    let mismatches = checksum::verify(&options.input, &current, &expected).map_err(|error| error.to_string())?;
    if !mismatches.is_empty() {
        for mismatch in &mismatches {
            eprintln!("{mismatch}");
        }
        eprintln!("bof3 disc: verify failed with {} mismatch(es)", mismatches.len());
        return Ok(EXIT_DIFFERS);
    }
    if !options.quiet {
        eprintln!("verify passed: {} file(s) matched", expected.len());
    }
    Ok(EXIT_OK)
}

fn display_error(path: &Path) -> impl FnOnce(psx_cd::Error) -> String + '_ {
    move |error| format!("{}: {error}", path.display())
}

/// Extracts every file of `input` into `output` and writes the project XML beside them; returns the file count.
#[cfg(feature = "assets")]
pub(crate) fn extract_image(input: &Path, output: &Path) -> Result<usize, String> {
    let project = output.join(format!("{}.xml", file_stem(input)));
    let entries = open_walk_extract(input, output, &project)?;
    Ok(entries.iter().filter(|value| !value.is_directory).count())
}

fn open_walk_extract(input: &Path, output: &Path, project: &Path) -> Result<Vec<Entry>, String> {
    rebof3_emi::disc::extract(input, output, project).map_err(|error| error.to_string())
}
