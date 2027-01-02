// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! `bof3 migrate`: convert legacy `schema = 1` packs (`.zip` or `.pk4`) or loose folders to
//! deterministic `schema = 2` `.zip` archives or unpacked `dev/` workspaces.

mod archive;
mod transform;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use clap::{Args as ClapArgs, ValueEnum};

use archive::{is_zip_file, read_dir_entries, read_zip_entries, sha256_hex, tree_sha256_hex, write_dir_entries, write_stored_zip};
use transform::{MigrationPlan, migrate_entries};

/// Output container format for `bof3 migrate`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum OutputFormat {
    /// Deterministic stored PKZIP `.zip` archive (alias: `pk4`).
    #[value(name = "zip", alias = "pk4")]
    Zip,
    /// Unpacked `dev/` workspace directory.
    Dev,
}

/// CLI arguments for `bof3 migrate`.
#[derive(ClapArgs, Debug)]
pub struct Args {
    /// Legacy `.zip`/`.pk4` archive or loose override directory.
    pub input: PathBuf,
    /// Output `.zip` path or `dev/` directory.
    #[arg(short, long)]
    pub output: Option<PathBuf>,
    /// Output format (`zip` or `dev`; accepts `pk4` alias). Defaults to `dev` for directory in-place writes, else `zip`.
    #[arg(long, value_enum)]
    pub format: Option<OutputFormat>,
    /// Validate input and migration rules without writing any files.
    #[arg(long)]
    pub check: bool,
    /// Print the dry-run migration plan without writing any files.
    #[arg(long)]
    pub diff: bool,
    /// Allow overwriting `<input>` in place (writes atomically via a sibling temporary path).
    #[arg(long)]
    pub in_place: bool,
}

/// Executes `bof3 migrate` and returns the process exit code.
pub fn run(args: Args) -> crate::error::Result<i32> {
    if !args.input.exists() {
        return Err(crate::error::Error::Invalid(format!("input does not exist: {}", args.input.display())));
    }
    let input_is_dir = args.input.is_dir();
    let input_entries = load_input(&args.input, input_is_dir)?;
    let fallback_id = derive_fallback_id(&args.input);
    let plan = migrate_entries(input_entries, &fallback_id)?;

    if args.check {
        print_check_summary(&args.input, &plan);
        return Ok(0);
    }
    if args.diff {
        print_diff_summary(&args.input, &plan);
        return Ok(0);
    }

    let output = resolve_output_path(&args)?;
    let format = resolve_output_format(&args, &output, input_is_dir);
    let same_target = paths_match(&args.input, &output);
    if same_target && !args.in_place {
        return Err(crate::error::Error::Invalid(format!("refusing to overwrite input '{}' without --in-place", args.input.display())));
    }

    let (digest_label, digest_hex) = if same_target { write_in_place(&output, format, &plan.entries)? } else { write_output(&output, format, &plan.entries)? };
    print_write_summary(&output, format, &plan, digest_label, &digest_hex);
    Ok(0)
}

fn load_input(input: &Path, is_dir: bool) -> crate::error::Result<BTreeMap<String, Vec<u8>>> {
    if is_dir {
        read_dir_entries(input)
    } else if is_zip_file(input) {
        read_zip_entries(input)
    } else {
        Err(crate::error::Error::Invalid(format!("input must be a directory or a valid .pk4/.zip archive: {}", input.display())))
    }
}

fn resolve_output_path(args: &Args) -> crate::error::Result<PathBuf> {
    match &args.output {
        Some(path) => Ok(path.clone()),
        None if args.in_place => Ok(args.input.clone()),
        None => Err(crate::error::Error::Invalid("--output <path> is required unless --check, --diff, or --in-place is set".into())),
    }
}

fn resolve_output_format(args: &Args, output: &Path, input_is_dir: bool) -> OutputFormat {
    if let Some(fmt) = args.format {
        return fmt;
    }
    if args.in_place && output == args.input && input_is_dir {
        return OutputFormat::Dev;
    }
    if output.is_dir() {
        return OutputFormat::Dev;
    }
    if let Some(ext) = output.extension().and_then(|e| e.to_str())
        && (ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("pk4"))
    {
        return OutputFormat::Zip;
    }
    OutputFormat::Zip
}

fn derive_fallback_id(input: &Path) -> String {
    let raw = input.file_stem().and_then(|s| s.to_str()).unwrap_or("migrated-pack");
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() { "migrated-pack".into() } else { trimmed.into() }
}

fn normalize_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let abs = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(path) };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    if let (Some(parent), Some(name)) = (out.parent(), out.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return canon_parent.join(name);
    }
    out
}

fn paths_match(a: &Path, b: &Path) -> bool {
    normalize_path(a) == normalize_path(b)
}

fn sibling_temp_path(target: &Path, tag: &str) -> PathBuf {
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("pack");
    let pid = std::process::id();
    let candidate = target.with_file_name(format!(".{name}.{tag}.{pid}"));
    if !candidate.exists() {
        return candidate;
    }
    for seq in 1u32..1000u32 {
        let next = target.with_file_name(format!(".{name}.{tag}.{pid}.{seq}"));
        if !next.exists() {
            return next;
        }
    }
    candidate
}

fn write_output(output: &Path, format: OutputFormat, entries: &BTreeMap<String, Vec<u8>>) -> crate::error::Result<(&'static str, String)> {
    match format {
        OutputFormat::Zip => {
            if output.is_dir() {
                return Err(crate::error::Error::Invalid(format!("output '{}' is a directory; pass --format dev or a .zip file path", output.display())));
            }
            let bytes = write_stored_zip(output, entries)?;
            Ok(("sha256", sha256_hex(&bytes)))
        }
        OutputFormat::Dev => {
            if output.is_file() {
                return Err(crate::error::Error::Invalid(format!("output '{}' is a file; pass --format zip or a directory path", output.display())));
            }
            write_dir_entries(output, entries)?;
            Ok(("tree_sha256", tree_sha256_hex(entries)))
        }
    }
}

fn write_in_place(target: &Path, format: OutputFormat, entries: &BTreeMap<String, Vec<u8>>) -> crate::error::Result<(&'static str, String)> {
    match format {
        OutputFormat::Zip => {
            let tmp = sibling_temp_path(target, "migrate-tmp");
            let bytes = write_stored_zip(&tmp, entries).inspect_err(|_| {
                let _ = fs::remove_file(&tmp);
            })?;
            if let Err(err) = fs::rename(&tmp, target) {
                let _ = fs::remove_file(&tmp);
                return Err(crate::error::Error::Invalid(format!("replace {}: {err}", target.display())));
            }
            Ok(("sha256", sha256_hex(&bytes)))
        }
        OutputFormat::Dev => {
            let staging = sibling_temp_path(target, "migrate-stage");
            let backup = sibling_temp_path(target, "migrate-bak");
            write_dir_entries(&staging, entries).inspect_err(|_| {
                let _ = fs::remove_dir_all(&staging);
            })?;
            if target.exists() {
                fs::rename(target, &backup).map_err(|err| {
                    let _ = fs::remove_dir_all(&staging);
                    crate::error::Error::Invalid(format!("backup {}: {err}", target.display()))
                })?;
            }
            if let Err(err) = fs::rename(&staging, target) {
                if backup.exists() {
                    let _ = fs::rename(&backup, target);
                }
                let _ = fs::remove_dir_all(&staging);
                return Err(crate::error::Error::Invalid(format!("replace {}: {err}", target.display())));
            }
            if backup.exists() {
                let _ = fs::remove_dir_all(&backup);
            }
            Ok(("tree_sha256", tree_sha256_hex(entries)))
        }
    }
}

fn print_check_summary(input: &Path, plan: &MigrationPlan) {
    println!("ok: {} (schema {} -> 2, {} entries, {} generated, {} removed)", input.display(), plan.source_schema_label(), plan.entries.len(), plan.generated_count(), plan.removed_count());
}

fn print_diff_summary(input: &Path, plan: &MigrationPlan) {
    println!("dry-run: {} (schema {} -> 2)", input.display(), plan.source_schema_label());
    print!("{}", plan.format_diff());
}

fn print_write_summary(output: &Path, format: OutputFormat, plan: &MigrationPlan, digest_label: &str, digest_hex: &str) {
    let kind = match format {
        OutputFormat::Zip => "zip",
        OutputFormat::Dev => "dev",
    };
    println!(
        "migrated: {} (format={kind}, schema={}->2, entries={}, generated={}, removed={}, {digest_label}={digest_hex})",
        output.display(),
        plan.source_schema_label(),
        plan.entries.len(),
        plan.generated_count(),
        plan.removed_count()
    );
}
