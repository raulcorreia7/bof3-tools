// SPDX-License-Identifier: LicenseRef-MITNC-1.0
use bof3_emi::manifest;
use bof3_emi::pack::{self, Entry, FolderOptions, guess_type, pack};
use bof3_emi::{Archive, ensure_parent, entry_name};
use bof3_emi::{TYPE_VRAM, upload};
use bof3_formats::coverage;
use clap::{CommandFactory, Parser, Subcommand};
use psx_formats::clut;
use psx_formats::vram::{Plane, decode};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Exit codes: 0 success, 1 a measured negative (a reported problem), 2 an error.
const EXIT_OK: i32 = 0;
const EXIT_DIFFERS: i32 = 1;

/// List, extract, pack and inspect EMI archives.
#[derive(Parser)]
pub(crate) struct EmiCli {
    #[command(subcommand)]
    command: Option<EmiCommand>,
}

#[derive(Subcommand)]
enum EmiCommand {
    /// Write every entry of an archive, or one entry, as files.
    Extract(ExtractArgs),
    /// Build an archive from a folder or from named files.
    Pack(PackArgs),
    /// Show the entry table, as text or JSON.
    List(ListArgs),
    /// Decode the type-3 VRAM uploads into one page set.
    Vram(VramArgs),
    /// Decode one CLUT palette entry.
    Clut(ClutArgs),
    /// Parse one VAB sound bank entry.
    Vab(AudioArgs),
    /// Parse one sequence package entry.
    Sep(AudioArgs),
    /// Check which formats rebuild their own bytes.
    Coverage(CoverageArgs),
    /// Shorthand: `bof3 emi ARCHIVE.EMI [OPTIONS]` extracts the archive.
    #[command(external_subcommand)]
    Shorthand(Vec<OsString>),
}

pub(crate) fn run(cli: EmiCli) -> crate::error::Result<i32> {
    let Some(command) = cli.command else {
        let _ = EmiCli::command().print_help();
        println!();
        return Ok(EXIT_OK);
    };
    match command {
        EmiCommand::Extract(args) => run_extract(args),
        EmiCommand::Pack(args) => run_pack(args),
        EmiCommand::List(args) => run_list(args),
        EmiCommand::Vram(args) => run_vram(args),
        EmiCommand::Clut(args) => run_clut(args),
        EmiCommand::Vab(args) => run_vab(args),
        EmiCommand::Sep(args) => run_sep(args),
        EmiCommand::Coverage(args) => run_coverage(args),
        EmiCommand::Shorthand(args) => {
            let first = args.first().and_then(|value| value.to_str()).unwrap_or_default();
            if first.starts_with('-') || Path::new(first).exists() || first.to_ascii_lowercase().ends_with(".emi") {
                let parsed = ExtractArgs::try_parse_from(std::iter::once(OsString::from("extract")).chain(args)).map_err(|error| crate::error::Error::Invalid(error.to_string()))?;
                run_extract(parsed)
            } else {
                Err(crate::error::Error::Invalid(format!("unknown command {first:?}; run `bof3 emi --help` for the commands, or name an .EMI archive to extract it")))
            }
        }
    }
}

/// Write every entry of an archive, or one entry, as files.
#[derive(Parser)]
struct ExtractArgs {
    /// Add each entry's format extension.
    #[arg(short = 'e', long = "extensions", visible_alias = "typed-extensions")]
    typed: bool,
    /// No completion line.
    #[arg(short, long)]
    quiet: bool,
    /// Write nothing.
    #[arg(short, long = "dry-run")]
    dry_run: bool,
    /// Print the emi.json manifest to stdout.
    #[arg(long)]
    print_manifest: bool,
    /// Archive to read (or pass it as the only positional).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Output directory for every entry, or file for one index.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Write only this entry index.
    #[arg(short = 'n', long = "index")]
    explicit_index: Option<usize>,
    /// Also write emi.json (default: DIR/emi.json).
    #[arg(short = 'J', long = "manifest-json", num_args = 0..=1)]
    manifest: Option<Option<PathBuf>>,
    /// Archive path and optional entry index.
    positionals: Vec<OsString>,
}

/// The one archive a command takes, from `-i` or the only positional.
fn archive_of(command: &str, input: Option<PathBuf>, mut positionals: Vec<PathBuf>) -> crate::error::Result<PathBuf> {
    if input.is_some() && !positionals.is_empty() || positionals.len() > 1 {
        return Err(crate::error::Error::Invalid(format!("{command} takes one archive: drop the extra -i or positional; run `bof3 emi {command} --help`.")));
    }
    input.or(positionals.pop()).ok_or_else(|| crate::error::Error::Invalid(format!("{command} needs an archive: pass it with -i ARCHIVE or as the only positional; run `bof3 emi {command} --help`.")))
}

/// The archive and the entry index of `clut`, `vab` and `sep`: `-i ARCHIVE INDEX` or `ARCHIVE INDEX`.
fn archive_and_index(command: &str, input: Option<PathBuf>, positionals: &[OsString]) -> crate::error::Result<(PathBuf, usize)> {
    let (archive, index) = match (input, positionals) {
        (Some(input), [index]) => (input, index),
        (None, [archive, index]) => (PathBuf::from(archive), index),
        (Some(_), _) => return Err(crate::error::Error::Invalid(format!("{command} takes one index: pass it as INDEX; run `bof3 emi {command} --help`."))),
        (None, _) => return Err(crate::error::Error::Invalid(format!("{command} needs an archive and an index: use `-i ARCHIVE INDEX` or `ARCHIVE INDEX`; run `bof3 emi {command} --help`."))),
    };
    Ok((archive, parse_num(index, &format!("{command} entry index"))?))
}

fn run_extract(options: ExtractArgs) -> crate::error::Result<i32> {
    let positional_index = match (&options.input, options.positionals.len()) {
        (Some(_), 0) => None,
        (Some(_), 1) => Some(parse_num(&options.positionals[0], "extract index")?),
        (Some(_), _) => {
            return Err(crate::error::Error::Invalid(
                "extract takes one archive and one index: pass the index as INDEX or -n INDEX, \
                 and drop the extra argument; run `bof3 emi extract --help`."
                    .into(),
            ));
        }
        (None, 1 | 2) => options.positionals.get(1).map(|value| parse_num(value, "extract index")).transpose()?,
        (None, _) => {
            return Err(crate::error::Error::Invalid(
                "extract needs an archive: pass it with -i ARCHIVE or as the only positional; \
                 run `bof3 emi extract --help`."
                    .into(),
            ));
        }
    };
    let source = match options.input {
        Some(input) => input,
        None => PathBuf::from(&options.positionals[0]),
    };
    if options.explicit_index.is_some() && positional_index.is_some() {
        return Err(crate::error::Error::Invalid("extract index was provided twice: pass it once, as INDEX or -n INDEX.".into()));
    }
    let entry_index = options.explicit_index.or(positional_index);
    if entry_index.is_some() && (options.manifest.is_some() || options.print_manifest) {
        return Err(crate::error::Error::Invalid("manifest output needs every entry: drop -J or the index.".into()));
    }
    let archive = Archive::open(&source)
        .map_err(|error| crate::error::Error::Invalid(format!("cannot read {}: {error}; check the path, or run `bof3 emi list {}` first", source.display(), source.display())))?;
    let default_output = source.with_extension("");
    if let Some(entry_index) = entry_index {
        let entry =
            archive.entries().get(entry_index).ok_or_else(|| crate::error::Error::Invalid(format!("entry index {entry_index} is out of range (archive has {} entries)", archive.entries().len())))?;
        let output = match options.output {
            Some(path) if path.is_dir() => path.join(entry_name(entry_index, entry.file_type, options.typed)),
            Some(path) => path,
            None => default_output.join(entry_name(entry_index, entry.file_type, options.typed)),
        };
        if !options.dry_run {
            archive.extract_entry(entry_index, output)?;
        }
        return Ok(EXIT_OK);
    }

    let output = options.output.unwrap_or(default_output);
    if !options.dry_run {
        archive.extract_all(&output, options.typed)?;
    }
    let manifest = if options.print_manifest || options.manifest.is_some() {
        let container = fs::read(&source)?;
        Some(bof3_formats::registry::manifest_json(&archive, &container, options.typed))
    } else {
        None
    };
    if options.print_manifest {
        println!("{}", manifest.as_deref().unwrap());
    }
    if let Some(requested) = options.manifest {
        let mut path = requested.unwrap_or_else(|| output.join("emi.json"));
        if path.is_dir() {
            path.push("emi.json");
        }
        if !options.dry_run {
            ensure_parent(&path)?;
            fs::write(path, manifest.unwrap())?;
        }
    }
    if !options.quiet && !options.dry_run {
        eprintln!("extracted {} entries", archive.entries().len());
    }
    Ok(EXIT_OK)
}

/// Build an EMI archive from a folder, or from named files.
#[derive(Parser)]
struct PackArgs {
    /// Archive to write.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Write nothing.
    #[arg(short, long = "dry-run")]
    dry_run: bool,
    /// No completion line.
    #[arg(short, long)]
    quiet: bool,
    /// Keep the input files (default).
    #[arg(short = 'k', long = "keep-original", overrides_with = "no_keep")]
    _keep: bool,
    /// Delete the inputs after the archive is written.
    #[arg(short = 'K', long = "no-keep", overrides_with = "_keep")]
    no_keep: bool,
    /// File type for inputs whose extension names none (default: 255).
    #[arg(short = 't', long = "type")]
    default_type: Option<u16>,
    /// Folder files to include.
    #[arg(short = 'I', long)]
    include: Vec<String>,
    /// Folder files to exclude (default: emi.json).
    #[arg(short = 'X', long)]
    exclude: Vec<String>,
    /// Read emi.json instead of guessing types (default: FOLDER/emi.json).
    #[arg(short = 'J', long = "manifest-json", num_args = 0..=1)]
    manifest: Option<Option<PathBuf>>,
    /// Files to pack, in order.
    #[arg(short, long = "input", num_args = 1..)]
    inputs: Vec<PathBuf>,
    /// Input folder to pack.
    folder: Vec<PathBuf>,
}

/// What `pack` does, as the arguments name it.
struct Options {
    output: Option<PathBuf>,
    dry_run: bool,
    keep: bool,
    default_type: Option<u16>,
    include: Vec<String>,
    exclude: Vec<String>,
    manifest: Option<Option<PathBuf>>,
    folder: Option<PathBuf>,
    inputs: Vec<Entry>,
}

fn parse_pack_args(args: PackArgs) -> crate::error::Result<Options> {
    if args.folder.len() > 1 || (!args.folder.is_empty() && !args.inputs.is_empty()) {
        return Err(crate::error::Error::Invalid(format!("unexpected positional in pack mode: {}", args.folder[args.folder.len() - 1].display())));
    }
    let inputs = args.inputs.into_iter().map(|path| Entry { file_type: guess_type(&path).or(args.default_type).unwrap_or(255), path, ram_ptr: 0 }).collect();
    Ok(Options {
        output: args.output,
        dry_run: args.dry_run,
        keep: !args.no_keep,
        default_type: args.default_type,
        include: args.include,
        exclude: args.exclude,
        manifest: args.manifest,
        folder: args.folder.into_iter().next(),
        inputs,
    })
}

fn run_pack(args: PackArgs) -> crate::error::Result<i32> {
    let options = parse_pack_args(args)?;
    let output = options.output.clone().ok_or_else(|| crate::error::Error::Invalid("pack requires -o <archive.EMI>".into()))?;
    if options.folder.is_some() && !options.inputs.is_empty() {
        return Err(crate::error::Error::Invalid("pack accepts either a folder or -i inputs, not both".into()));
    }
    if options.manifest.is_some() && options.folder.is_none() {
        return Err(crate::error::Error::Invalid("manifest input is only supported when packing a folder".into()));
    }

    // The containment root the folder modes validated their inputs against; the
    // cleanup rechecks every path against it. `-i` inputs have no folder: the
    // caller named those files, so their scope stays caller-selected.
    let (keep, dry_run) = (options.keep, options.dry_run);
    let (packed_paths, cleanup_root) = match options.folder.clone() {
        Some(folder) => {
            if !folder.is_dir() {
                return Err(crate::error::Error::Invalid(format!("input folder does not exist: {}", folder.display())));
            }
            let root = fs::canonicalize(&folder).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", folder.display())))?;
            (pack_from_folder(&output, &folder, options)?, Some(root))
        }
        None => (pack_from_inputs(&output, &options)?, None),
    };
    if !keep && !dry_run {
        cleanup_inputs(packed_paths, cleanup_root.as_deref())?;
    }
    Ok(EXIT_OK)
}

/// Packs a folder, by its manifest or by its selected files; returns the packed paths.
fn pack_from_folder(output: &Path, folder: &Path, options: Options) -> crate::error::Result<Vec<PathBuf>> {
    if let Some(requested) = options.manifest {
        let manifest = requested.unwrap_or_else(|| folder.join("emi.json"));
        // The manifest loads and validates once; these entries serve the
        // pack, the dry run and the cleanup, which never rereads it.
        let (entries, archive_version) =
            manifest::entries(folder, &manifest).map_err(|error| crate::error::Error::Invalid(format!("cannot read the manifest {}: {error}; pass -J FILE or drop -J", manifest.display())))?;
        if !options.dry_run {
            pack(output, &entries, archive_version)?;
        }
        return Ok(entries.into_iter().map(|entry| entry.path).collect());
    }
    let mut exclude = options.exclude;
    if !exclude.iter().any(|pattern| pattern == "emi.json") {
        exclude.push("emi.json".into());
    }
    let folder_options = FolderOptions { default_type: options.default_type, include_patterns: options.include, exclude_patterns: exclude };
    let paths = enumerate_paths(folder, &folder_options)?;
    if !options.dry_run {
        pack::folder(output, folder, &folder_options)?;
    }
    Ok(paths)
}

/// Packs the files named with `-i`; returns their paths.
fn pack_from_inputs(output: &Path, options: &Options) -> crate::error::Result<Vec<PathBuf>> {
    if options.inputs.is_empty() {
        return Err(crate::error::Error::Invalid("no input files or folder provided".into()));
    }
    for input in &options.inputs {
        let metadata = fs::metadata(&input.path).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", input.path.display())))?;
        if !metadata.is_file() {
            return Err(crate::error::Error::Invalid(format!("{} is not a regular file", input.path.display())));
        }
    }
    if !options.dry_run {
        pack(output, &options.inputs, 0)?;
    }
    Ok(options.inputs.iter().map(|entry| entry.path.clone()).collect())
}

fn enumerate_paths(folder: &Path, options: &FolderOptions) -> crate::error::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let included = options.include_patterns.is_empty() || options.include_patterns.iter().any(|pattern| bof3_emi::pack::glob_match(pattern, &name));
        let excluded = options.exclude_patterns.iter().any(|pattern| bof3_emi::pack::glob_match(pattern, &name));
        if included && !excluded {
            // Entries are recorded resolved, so the cleanup step can compare a
            // path against the identity that was validated and packed.
            paths.push(fs::canonicalize(entry.path()).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", entry.path().display())))?);
        }
    }
    paths.sort();
    if paths.is_empty() {
        return Err(crate::error::Error::Invalid("folder contains no selected regular files".into()));
    }
    Ok(paths)
}

/// Deletes the inputs the pack step already owns, once each.
///
/// `owned` is that list, so repeated manifest entries collapse here instead of
/// through a second collection of the payloads. Each path is re-resolved first:
/// one that has disappeared, no longer resolves to itself, is no longer a
/// regular file, or no longer lies inside `folder` was replaced while the
/// archive was written. Such a path is refused by name and nothing is deleted,
/// which leaves the completed archive in place. `-i` inputs pass no folder: the
/// caller named them, and only their own identity is rechecked.
fn cleanup_inputs(owned: Vec<PathBuf>, folder: Option<&Path>) -> crate::error::Result<()> {
    let mut resolved_paths: Vec<PathBuf> = Vec::with_capacity(owned.len());
    let mut pending: Vec<PathBuf> = Vec::with_capacity(owned.len());
    for path in owned {
        let resolved = fs::canonicalize(&path).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", path.display())))?;
        if !resolved.is_file() {
            return Err(crate::error::Error::Invalid(format!("{} is not a regular file", path.display())));
        }
        if let Some(root) = folder
            && (resolved != path || !resolved.starts_with(root))
        {
            return Err(crate::error::Error::Invalid(format!("{} no longer resolves inside {}", path.display(), root.display())));
        }
        if resolved_paths.contains(&resolved) {
            continue;
        }
        resolved_paths.push(resolved);
        pending.push(path);
    }
    for path in pending {
        fs::remove_file(&path).map_err(|error| crate::error::Error::Invalid(format!("cannot remove {}: {error}", path.display())))?;
    }
    Ok(())
}

fn parse_num<T: FromStr>(value: &OsStr, label: &str) -> crate::error::Result<T> {
    value.to_str().ok_or_else(|| crate::error::Error::Invalid(format!("{label} must be valid UTF-8")))?.parse().map_err(|_| crate::error::Error::Invalid(format!("invalid {label}")))
}

/// Show an archive's entry table.
#[derive(Parser)]
struct ListArgs {
    /// Archive to read (or pass it as the only positional).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Print one JSON object per entry, as a JSON array.
    #[arg(long)]
    json: bool,
    /// Archive to read.
    archive: Vec<PathBuf>,
}

fn run_list(ListArgs { input, json, archive }: ListArgs) -> crate::error::Result<i32> {
    let source = archive_of("list", input, archive)?;
    let archive = Archive::open(&source).map_err(|error| crate::error::Error::Invalid(format!("cannot read {}: {error}; check the path, or run `bof3 emi list --help`", source.display())))?;
    if json {
        let entries: Vec<serde_json::Value> = archive
            .entries()
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                serde_json::json!({
                    "index": index,
                    "offset": entry.offset,
                    "ram_ptr": entry.ram_ptr,
                    "size": entry.size,
                    "type": entry.file_type,
                    "first4": entry.first4,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&entries)?);
    } else {
        println!("{:<5} {:<10} {:<12} {:<10} {:<6} FIRST4", "IDX", "OFFSET", "RAM_PTR", "SIZE", "TYPE");
        for (index, entry) in archive.entries().iter().enumerate() {
            println!("{:<5} {:<10} {:<#12x} {:<#10x} {:<6} {:#x}", index, format!("{:#x}", entry.offset), entry.ram_ptr, entry.size, entry.file_type, entry.first4,);
        }
    }
    Ok(EXIT_OK)
}

/// Decode an archive's type-3 VRAM uploads into one page set.
#[derive(Parser)]
struct VramArgs {
    /// Archive to read (or pass it as the only positional).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Also write the page set as a PNG.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Archive to read.
    archive: Vec<PathBuf>,
}

/// Decodes an archive's type-3 uploads into one page set, optionally as PNG.
fn run_vram(VramArgs { input, output, archive }: VramArgs) -> crate::error::Result<i32> {
    let source = archive_of("vram", input, archive)?;
    let archive =
        Archive::open(&source).map_err(|error| crate::error::Error::Invalid(format!("cannot read {}: {error}; check the path, or run `bof3 emi list {}`", source.display(), source.display())))?;
    let retail = fs::read(&source).map_err(|error| crate::error::Error::Invalid(format!("cannot read {}: {error}; check the path and its permissions", source.display())))?;
    let mut page_set = Plane::new();
    print_uploads(&archive, &retail, &mut page_set, &source)?;
    if let Some(output) = output {
        ensure_parent(&output)?;
        page_set.write_png(&output).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", output.display())))?;
        eprintln!("wrote {}", output.display());
    }

    Ok(EXIT_OK)
}

/// Places every type-3 entry of the archive into `page_set`, printing one row
/// per upload and the totals.
fn print_uploads(archive: &Archive, retail: &[u8], page_set: &mut Plane, source: &Path) -> crate::error::Result<()> {
    let mut uploads = 0;
    let mut rectangles = 0;
    let mut dropped = 0;
    println!("{:<5} {:<22} {:<12} {:>8} {:>8}", "IDX", "DESCRIPTOR", "RECTANGLES", "BYTES", "DROPPED");
    for (index, entry) in archive.entries().iter().enumerate() {
        if entry.file_type != TYPE_VRAM {
            continue;
        }
        uploads += 1;
        let payload = &retail[entry.offset as usize..(entry.offset + entry.size as u64) as usize];
        let descriptor = upload::descriptor(entry.ram_ptr);
        let decoded = decode(payload, descriptor).map_err(|error| crate::error::Error::Invalid(format!("{}#{index}: {error}", source.display())))?;
        let skipped = page_set.blit(&decoded);
        rectangles += decoded.len();
        dropped += skipped;
        println!("{:<5} {:<22} {:<12} {:>8} {:>8}", index, format!("col={} row={} per_row={}", descriptor.column, descriptor.row, descriptor.chunks_per_row), decoded.len(), entry.size, skipped,);
    }
    if uploads == 0 {
        return Err(crate::error::Error::Invalid(format!("{}: no type-3 entry", source.display())));
    }
    eprintln!("{uploads} uploads, {rectangles} rectangles, {dropped} outside the frame buffer");
    Ok(())
}

/// Decode one CLUT palette entry.
#[derive(Parser)]
struct ClutArgs {
    /// Archive to read (or pass it as the first positional).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Write the palette as JSON.
    #[arg(short, long)]
    json: Option<PathBuf>,
    /// Write the palette as a swatch strip PNG.
    #[arg(short, long)]
    png: Option<PathBuf>,
    /// Archive path and entry index.
    positionals: Vec<OsString>,
}

fn run_clut(ClutArgs { input, json, png, positionals }: ClutArgs) -> crate::error::Result<i32> {
    let (source, entry_index) = archive_and_index("clut", input, &positionals)?;
    let palette = bof3_emi::entry::palette(&source, entry_index)
        .map_err(|error| crate::error::Error::Invalid(format!("cannot read {}#{entry_index}: {error}; run `bof3 emi list {}` to see the entry table", source.display(), source.display())))?;
    if let Some(path) = json {
        ensure_parent(&path)?;
        fs::write(&path, palette.json())?;
    }
    if let Some(path) = png {
        ensure_parent(&path)?;
        fs::write(&path, palette.png_strip())?;
    }
    println!(
        "{entry_index}: {} color words, {} rows of {}{}",
        palette.words().len(),
        palette.rows_4bpp(),
        clut::ROW_WORDS_4BPP,
        match palette.rows_8bpp() {
            Some(_) => " (8bpp-aligned)",
            None => "",
        }
    );
    Ok(EXIT_OK)
}

/// Parse one VAB sound bank or SEP sequence package entry.
#[derive(Parser)]
struct AudioArgs {
    /// Archive to read (or pass it as the first positional).
    #[arg(short, long)]
    input: Option<PathBuf>,
    /// Print every field of the entry.
    #[arg(long)]
    dump: bool,
    /// Archive path and entry index.
    positionals: Vec<OsString>,
}

/// The archive, the entry index and `--dump` of an audio verb.
fn audio_args(AudioArgs { input, dump, positionals }: AudioArgs, command: &str) -> crate::error::Result<(bool, PathBuf, usize)> {
    let (archive, index) = archive_and_index(command, input, &positionals)?;
    Ok((dump, archive, index))
}

fn run_vab(args: AudioArgs) -> crate::error::Result<i32> {
    let (dump, source, index) = audio_args(args, "vab")?;
    let bank = bof3_emi::entry::vab(&source, index).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", source.display())))?;
    if dump {
        print!("{}", bank.dump());
    } else {
        println!(
            "{}#{index}: version={} header={} body={} programs={} tones={}/{} vags={} \
             mvol={} mpan={}",
            source.display(),
            bank.version,
            bank.header_size(),
            bank.body_len(),
            bank.program_count,
            bank.tone_count,
            bank.declared_tones,
            bank.vag_count,
            bank.master_vol,
            bank.master_pan,
        );
    }
    Ok(report_problems(bank.problems().into_iter().map(|problem| problem.to_string())))
}

fn run_sep(args: AudioArgs) -> crate::error::Result<i32> {
    let (dump, source, index) = audio_args(args, "sep")?;
    let package = bof3_emi::entry::sep(&source, index).map_err(|error| crate::error::Error::Invalid(format!("{}: {error}", source.display())))?;
    if dump {
        print!("{}", package.dump());
    } else {
        println!("{}#{index}: sequences={}", source.display(), package.sequences.len());
        for (sequence, item) in package.sequences.iter().enumerate() {
            println!("seq {sequence} id={} resolution={} tempo_us={} time={}/{} events={}", item.seq_id, item.resolution, item.tempo_us, item.time_num, item.time_den, item.events.len(),);
        }
    }
    Ok(report_problems(package.problems().into_iter().map(|problem| problem.to_string())))
}

/// Prints one line per problem and fails when the parse has any.
/// Prints each problem and returns the code the caller reports: 1 when there is
/// one, because a format the retail bytes disagree with is a measured negative,
/// not a tool failure.
fn report_problems(problems: impl Iterator<Item = String>) -> i32 {
    let mut count = 0;
    for problem in problems {
        println!("problem {problem}");
        count += 1;
    }
    if count == 0 {
        EXIT_OK
    } else {
        println!("{count} problem(s)");
        EXIT_DIFFERS
    }
}

/// Where `coverage` looks for the retail archives when `--corpus` is absent,
/// relative to the working directory.
const COVERAGE_CORPUS: &str = "raw/disc/BIN";

/// Check which formats rebuild their own bytes.
#[derive(Parser)]
struct CoverageArgs {
    /// Folder of .EMI archives to check (default: raw/disc/BIN).
    #[arg(short = 'i', long = "input", visible_aliases = ["corpus"], short_alias = 'c')]
    corpus: Option<PathBuf>,
    /// Write the JSONL table to FILE.
    #[arg(short = 'o', long = "output", visible_aliases = ["jsonl"], short_alias = 'j')]
    jsonl: Option<PathBuf>,
    /// Print the JSONL table instead of the text table.
    #[arg(long)]
    json: bool,
    positional: Vec<OsString>,
}

/// Prints the format coverage scoreboard over the retail archives and, with
/// `--jsonl`, writes it as the coverage table.
fn run_coverage(CoverageArgs { corpus, jsonl, json, positional }: CoverageArgs) -> crate::error::Result<i32> {
    if !positional.is_empty() {
        return Err(crate::error::Error::Invalid("coverage takes no positional: pass the archive folder with -i DIR; run `bof3 emi coverage --help`.".into()));
    }
    let corpus = corpus.unwrap_or_else(|| PathBuf::from(COVERAGE_CORPUS));
    let report = coverage::check(&corpus).map_err(|error| crate::error::Error::Invalid(format!("cannot read the archives under {}: {error}; pass the folder with -i DIR", corpus.display())))?;
    if json {
        print!("{}", report.jsonl());
    } else {
        print!("{}", report.table());
    }
    if let Some(path) = jsonl {
        ensure_parent(&path)?;
        fs::write(&path, report.jsonl()).map_err(|error| crate::error::Error::Invalid(format!("cannot write {}: {error}; check the folder exists and is writable", path.display())))?;
        eprintln!("wrote {}", path.display());
    }
    Ok(report_problems(report.all_failures().into_iter()))
}
