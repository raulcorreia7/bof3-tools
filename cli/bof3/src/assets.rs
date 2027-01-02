// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! `assets`: extract every game asset from the disc, or convert one asset.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::disc::find_disc_image;
use bof3_assets::codec::{self, Direction, Index, Job};
use bof3_assets::coverage;
use bof3_assets::disc;
use bof3_assets::extract::{self, Options, SUMMARY_FILE, TABLE_FILE};
use bof3_assets::import;
use bof3_assets::sprites;
use bof3_assets::text::{self, DEFAULT_DISC};
use bof3_assets::types::{AssetType, AudioFormat, Mode, Selection};
use clap::{Args, CommandFactory, Parser, Subcommand};

/// What a `bof3 assets` command reports: a mistake in the command line, or the library's error.
#[derive(Debug)]
pub enum Error {
    Usage(String),
    Assets(bof3_assets::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Usage(message) => f.write_str(message),
            Self::Assets(error) => error.fmt(f),
        }
    }
}

impl<E: Into<bof3_assets::Error>> From<E> for Error {
    fn from(error: E) -> Self {
        Self::Assets(error.into())
    }
}

type Result<T, E = Error> = std::result::Result<T, E>;
use bof3_formats::map::terrain;
use bof3_formats::vab::soundfont;
use bof3_formats::vram::TextureImport;

mod font;
mod psyq;

/// Exit codes: 0 success, 1 some payloads failed to write, 2 an error.
const EXIT_OK: i32 = 0;
const EXIT_FAILURES: i32 = 1;
/// Default output directory, relative to the repository root.
const DEFAULT_OUT: &str = "build/game-assets";

/// Extract the disc's assets, or convert one asset.
#[derive(Parser)]
pub(crate) struct AssetsCli {
    #[command(subcommand)]
    command: Option<AssetsCommand>,
}

#[derive(Subcommand)]
enum AssetsCommand {
    /// Write the disc's assets, one file per asset.
    Extract(ExtractArgs),
    /// Every asset of the disc, one folder per step, plus index.json.
    ExtractAll(crate::extract_all::ExtractAllArgs),
    /// Report which types rebuild their own bytes.
    Coverage(CoverageArgs),
    /// List the asset types and what each writes.
    Types,
    /// Write one map bundle's terrain as glTF or OBJ.
    Terrain(OneFile),
    /// Write one VAB bank as a SoundFont 2 file.
    Soundfont(OneFile),
    /// Write the game tables of ETC/GAME.EMI entry 0 as JSON.
    Tables(OneFile),
    /// Write one area's encounter block as JSON.
    Encounters(OneFile),
    /// Write one asset's open form from its stored bytes.
    Export(ExportCli),
    /// Read an open form back into its stored bytes.
    Import(ImportCli),
}

#[derive(Parser)]
struct ExportCli {
    #[command(subcommand)]
    command: Option<ExportCommand>,
}

#[derive(Subcommand)]
enum ExportCommand {
    /// Write a texture's stored payload as a PNG view or indexed PNG.
    Texture(ExportTexture),
    /// Write a texture as a PlayStation TIM file.
    Tim(psyq::ExportTim),
    /// Write a CLUT block as JSON.
    Palette(Convert),
    /// Write one map bundle's terrain as glTF or OBJ.
    Terrain(OneFile),
    /// Write one sample of a VAB bank as a WAVE file.
    Vag(Convert),
    /// Join a bank's header and body into one VAB file.
    Vab(Convert),
    /// Write one sequence of a package as MIDI.
    Sequence(Convert),
    /// Write one sequence of a package as a SEQ file.
    Seq(Convert),
    /// Write a sequence package as a SEP file.
    Sep(Convert),
    /// Write a message table as JSON.
    Message(Convert),
    /// Write a message table as a PO catalogue for translators.
    MessagePo(Convert),
    /// Write a script table's animation streams as text, one op per line.
    Script(Convert),
    /// Write the strings of a payload as JSON.
    Strings(Convert),
    /// Write the eight playable characters as JSON.
    Characters(Convert),
    /// Write the character sprites' palette tables as JSON.
    #[command(alias = "character-bank")]
    CharacterSprites(Convert),
    /// Write a character sprites section as a PNG sheet and Aseprite JSON.
    SpriteSheet(ExportSpriteSheet),
    /// Write the game's bitmap fonts as atlases, BMFont, BDF, C headers and JSON.
    Font(font::ExportFont),
}

#[derive(Parser)]
struct ImportCli {
    #[command(subcommand)]
    command: Option<ImportCommand>,
}

#[derive(Subcommand)]
enum ImportCommand {
    /// Read a texture PNG back into its stored payload.
    Texture(ImportTexture),
    /// Read a TIM file back into a texture payload and its palette.
    Tim(psyq::ImportTim),
    /// Read palette JSON back into color words.
    Palette(Convert),
    /// Read a glTF or OBJ mesh back into its map bundle.
    Terrain(Convert),
    /// Read a WAVE file back into a sample.
    Vag(Convert),
    /// Split a VAB file into its header (VH) and body (VB).
    Vab(psyq::ImportVab),
    /// Write a sequence package from SEQ files.
    Seq(ImportPackage),
    /// Read a SEP file back into a sequence package.
    Sep(Convert),
    /// Read one game table back into ETC/GAME.EMI entry 0.
    Table(Convert),
    /// Read encounter JSON back into its block.
    Encounters(Convert),
    /// Read map layout JSON back into a bundle.
    Layout(Convert),
    /// Rebuild a container with named entries replaced.
    Emi(ImportEmi),
    /// Write a sequence package from MIDI files.
    Sequence(ImportPackage),
    /// Write a patched copy of the whole disc.
    Disc(ImportDisc),
    /// Read a SoundFont 2 file back into a VAB bank.
    Soundfont(OneFile),
    /// Read message JSON back into a message table.
    Message(Convert),
    /// Read a translated PO catalogue back into a message table.
    MessagePo(Convert),
    /// Read script text back into its script table.
    Script(Convert),
    /// Read strings JSON back into its payload.
    Strings(Convert),
    /// Read character JSON back into ETC/START.EMI entry 8.
    Characters(Convert),
    /// Read palette JSON back into character sprites.
    #[command(alias = "character-bank")]
    CharacterSprites(Convert),
    /// Read a PNG sheet and Aseprite JSON back into character sprites.
    SpriteSheet(ImportSpriteSheet),
}

pub(crate) fn run(cli: AssetsCli) -> Result<i32> {
    let Some(command) = cli.command else {
        let _ = AssetsCli::command().print_help();
        println!();
        return Ok(EXIT_OK);
    };
    match command {
        AssetsCommand::Types => {
            for asset_type in AssetType::ALL {
                println!("{:<17} {:<9} {}", asset_type.name(), asset_type.handling().label(), asset_type.about());
            }
            Ok(EXIT_OK)
        }
        AssetsCommand::Extract(args) => extract_command(args),
        AssetsCommand::ExtractAll(args) => crate::extract_all::run(args).map_err(|error| Error::Usage(error.to_string())),
        AssetsCommand::Coverage(args) => coverage_command(args),
        AssetsCommand::Terrain(args) => terrain_command(args),
        AssetsCommand::Soundfont(args) => soundfont_command(args),
        AssetsCommand::Tables(args) => tables_command(args),
        AssetsCommand::Encounters(args) => encounters_command(args),
        AssetsCommand::Export(cli) => run_export(cli),
        AssetsCommand::Import(cli) => run_import(cli),
    }
}

fn run_export(cli: ExportCli) -> Result<i32> {
    let Some(command) = cli.command else {
        let _ = ExportCli::command().print_help();
        println!();
        return Ok(EXIT_OK);
    };
    match command {
        ExportCommand::Texture(args) => export_texture(args),
        ExportCommand::Tim(args) => psyq::export_tim(args),
        ExportCommand::Terrain(args) => terrain_command(args),
        ExportCommand::SpriteSheet(args) => export_sprite_sheet(args),
        ExportCommand::Font(args) => font::export_font(args),
        ExportCommand::Palette(args) => run_codec_op(Direction::Export, "palette", args),
        ExportCommand::Vag(args) => run_codec_op(Direction::Export, "vag", args),
        ExportCommand::Vab(args) => run_codec_op(Direction::Export, "vab", args),
        ExportCommand::Sequence(args) => run_codec_op(Direction::Export, "sequence", args),
        ExportCommand::Seq(args) => run_codec_op(Direction::Export, "seq", args),
        ExportCommand::Sep(args) => run_codec_op(Direction::Export, "sep", args),
        ExportCommand::Message(args) => run_codec_op(Direction::Export, "message", args),
        ExportCommand::MessagePo(args) => run_codec_op(Direction::Export, "message-po", args),
        ExportCommand::Script(args) => run_codec_op(Direction::Export, "script", args),
        ExportCommand::Strings(args) => run_codec_op(Direction::Export, "strings", args),
        ExportCommand::Characters(args) => run_codec_op(Direction::Export, "characters", args),
        ExportCommand::CharacterSprites(args) => run_codec_op(Direction::Export, "character-sprites", args),
    }
}

fn run_import(cli: ImportCli) -> Result<i32> {
    let Some(command) = cli.command else {
        let _ = ImportCli::command().print_help();
        println!();
        return Ok(EXIT_OK);
    };
    match command {
        ImportCommand::Texture(args) => import_texture(args),
        ImportCommand::Tim(args) => psyq::import_tim(args),
        ImportCommand::Vab(args) => psyq::import_vab(args),
        ImportCommand::Seq(args) => psyq::import_seq(args),
        ImportCommand::SpriteSheet(args) => import_sprite_sheet(args),
        ImportCommand::Emi(args) => import_emi(args),
        ImportCommand::Sequence(args) => import_sequence(args),
        ImportCommand::Disc(args) => import_disc(args),
        ImportCommand::Soundfont(args) => import_soundfont(args),
        ImportCommand::Palette(args) => run_codec_op(Direction::Import, "palette", args),
        ImportCommand::Terrain(args) => run_codec_op(Direction::Import, "terrain", args),
        ImportCommand::Vag(args) => run_codec_op(Direction::Import, "vag", args),
        ImportCommand::Sep(args) => run_codec_op(Direction::Import, "sep", args),
        ImportCommand::Table(args) => run_codec_op(Direction::Import, "table", args),
        ImportCommand::Encounters(args) => run_codec_op(Direction::Import, "encounters", args),
        ImportCommand::Layout(args) => run_codec_op(Direction::Import, "layout", args),
        ImportCommand::Message(args) => run_codec_op(Direction::Import, "message", args),
        ImportCommand::MessagePo(args) => run_codec_op(Direction::Import, "message-po", args),
        ImportCommand::Script(args) => run_codec_op(Direction::Import, "script", args),
        ImportCommand::Strings(args) => run_codec_op(Direction::Import, "strings", args),
        ImportCommand::Characters(args) => run_codec_op(Direction::Import, "characters", args),
        ImportCommand::CharacterSprites(args) => run_codec_op(Direction::Import, "character-sprites", args),
    }
}

/// The one file a command takes, or `missing` if there is none.
fn single(mut files: Vec<PathBuf>, missing: &str) -> Result<PathBuf> {
    if files.len() > 1 {
        return Err(Error::Usage(format!("unexpected argument {:?}", files[1].to_string_lossy())));
    }
    files.pop().ok_or_else(|| Error::Usage(missing.into()))
}

/// The `-o` option every conversion command takes.
fn with_extension_of(out: Option<PathBuf>, input: &Path, extension: &str) -> PathBuf {
    out.unwrap_or_else(|| input.with_extension(extension))
}

/// Reads a number written in decimal or with a `0x` prefix.
fn number(text: &str, flag: &str) -> Result<u32> {
    let parsed = match text.strip_prefix("0x") {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => text.parse(),
    };
    parsed.map_err(|_| Error::Usage(format!("{flag} needs a number, not {text:?}")))
}

fn optional_number(text: Option<&str>, flag: &str) -> Result<Option<u32>> {
    text.map(|text| number(text, flag)).transpose()
}

/// Reads a file and names it when the read fails.
fn read_file(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    fs::read(path).map_err(|error| Error::Usage(format!("cannot read {}: {error}", path.display())))
}

/// Creates the directory that holds `out`, if it has one.
fn create_parent(out: &Path) -> Result<()> {
    if let Some(parent) = out.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// Writes `bytes` to `out`, creating its directory, and reports the file.
fn write_output(out: &Path, bytes: &[u8]) -> Result<()> {
    create_parent(out)?;
    fs::write(out, bytes)?;
    println!("wrote {}", out.display());
    Ok(())
}

/// The little-endian color words of a palette file.
fn color_words(bytes: &[u8]) -> Result<Vec<u16>> {
    if !bytes.len().is_multiple_of(2) {
        return Err(Error::Usage("a palette file is whole 16-bit color words".into()));
    }
    Ok(bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect())
}

/// Splits `INDEX=FILE` or `PATH=FILE` for `flag`.
fn pair<'a>(value: &'a str, flag: &str, shape: &str) -> Result<(&'a str, &'a str)> {
    value.split_once('=').ok_or_else(|| Error::Usage(format!("{flag} needs {shape}, not {value:?}")))
}

/// The arguments of the table-driven conversions (`export` and `import` of a type in
/// [`codec::CODECS`]): files, `-o`, and the options an op may take.
#[derive(Args)]
struct Convert {
    /// Input files (and table name for `import table`).
    files: Vec<String>,
    /// Output path.
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
    /// Stored payload the open form came from.
    #[arg(long)]
    payload: Option<PathBuf>,
    /// Stored base block (for `import encounters`).
    #[arg(long)]
    base: Option<PathBuf>,
    /// Sample or sequence index.
    #[arg(long)]
    index: Option<String>,
    /// Entry load address in hex or decimal.
    #[arg(long = "load-arg")]
    load_arg: Option<String>,
}

/// Converts one file through the codec op of `asset_type`.
fn run_codec_op(direction: Direction, asset_type: &str, args: Convert) -> Result<i32> {
    let Some(op) = codec::find(asset_type).and_then(|codec| codec.op(direction)) else {
        return Err(Error::Usage(format!("{asset_type:?} has no codec op")));
    };
    reject_unused_options(op, &args)?;
    let wanted = op.files + usize::from(op.named);
    if args.files.len() < wanted {
        return Err(Error::Usage(op.needs_input.into()));
    }
    if let Some(extra) = args.files.get(wanted) {
        return Err(Error::Usage(format!("unexpected argument {extra:?}")));
    }
    let index = optional_number(args.index.as_deref(), "--index")?;
    if let Index::Required(missing) = op.index
        && index.is_none()
    {
        return Err(Error::Usage(missing.into()));
    }
    let flagged = match op.companion_flag {
        Some(flag) => {
            let path = if flag.flag == "--base" { &args.base } else { &args.payload };
            Some(path.as_ref().ok_or_else(|| Error::Usage(flag.missing.into()))?)
        }
        None => None,
    };
    let (name, files) = if op.named { (args.files.first().map(String::as_str), &args.files[1..]) } else { (None, &args.files[..]) };
    let input_path = Path::new(&files[0]);
    let input = read_file(input_path)?;
    let second = match (op.files, flagged) {
        (2, _) => Some(read_file(&files[1])?),
        (_, Some(path)) => Some(read_file(path)?),
        _ => None,
    };
    let job = Job { name, input: &input, companion: second.as_deref(), index, load_arg: optional_number(args.load_arg.as_deref(), "--load-arg")? };
    let bytes = (op.run)(&job)?;
    write_output(&with_extension_of(args.output, input_path, &op.extension_for(index)), &bytes)?;
    Ok(EXIT_OK)
}

/// An option the op does not take is an unexpected argument, as it was before the table.
fn reject_unused_options(op: &codec::Op, args: &Convert) -> Result<()> {
    let flag = op.companion_flag.map(|flag| flag.flag);
    let unused = [
        ("--payload", args.payload.is_some() && flag != Some("--payload")),
        ("--base", args.base.is_some() && flag != Some("--base")),
        ("--index", args.index.is_some() && op.index == Index::No),
        ("--load-arg", args.load_arg.is_some() && !op.load_arg),
    ];
    match unused.into_iter().find(|(_, used)| *used) {
        Some((name, _)) => Err(Error::Usage(format!("unexpected argument {name:?}"))),
        None => Ok(()),
    }
}

/// `bof3 assets export texture PAYLOAD --load-arg HEX [--depth 4|8 --palette CLUT_BLOCK [--palette-offset WORDS]] [-o OUT]`:
/// writes a texture's stored payload as a PNG. Without `--depth` the PNG is the 16 bpp view. With it, the
/// payload is drawn with the palette row that starts at word WORDS of CLUT_BLOCK, a file of raw color words.
#[derive(Args)]
struct ExportTexture {
    /// Stored texture payload.
    files: Vec<PathBuf>,
    /// Entry's load address (required).
    #[arg(long = "load-arg")]
    load_arg: Option<String>,
    /// Draw an indexed PNG at this depth (4 or 8; default: 16 bpp view).
    #[arg(long)]
    depth: Option<String>,
    /// Color-word CLUT block file for --depth.
    #[arg(long)]
    palette: Option<PathBuf>,
    /// First word of the palette row (default: 0).
    #[arg(long = "palette-offset")]
    palette_offset: Option<String>,
    /// PNG to write (default: PAYLOAD.png).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn export_texture(args: ExportTexture) -> Result<i32> {
    let load_arg = optional_number(args.load_arg.as_deref(), "--load-arg")?;
    let depth = optional_number(args.depth.as_deref(), "--depth")?;
    let offset = optional_number(args.palette_offset.as_deref(), "--palette-offset")?.unwrap_or(0) as usize;
    let payload_path = single(args.files, "export texture needs a payload file")?;
    let load_arg = load_arg.ok_or_else(|| Error::Usage("export texture needs --load-arg, the entry's load address".into()))?;
    let bytes = read_file(&payload_path)?;
    let (png, what) = match depth {
        None => (bof3_formats::vram::texture_view_png(load_arg, &bytes)?, "16 bpp view".to_string()),
        Some(bits) => {
            let Some(bank) = args.palette else {
                return Err(Error::Usage("--depth needs --palette, the CLUT block that holds the row".into()));
            };
            let count = match bits {
                4 => 16,
                8 => 256,
                other => return Err(Error::Usage(format!("--depth is 4 or 8, not {other}"))),
            };
            let words = color_words(&read_file(&bank)?)?;
            let row = words.get(offset..offset + count).ok_or_else(|| Error::Usage(format!("{} has no {count}-color row at word {offset}", bank.display())))?;
            let png = bof3_formats::vram::texture_row_png(load_arg, &bytes, bits, row)?;
            (png, format!("{bits}-bit indexed row at word {offset}"))
        }
    };
    let out = with_extension_of(args.output, &payload_path, "png");
    create_parent(&out)?;
    fs::write(&out, png)?;
    println!("wrote {} ({what})", out.display());
    Ok(EXIT_OK)
}

/// `bof3 assets export sprite-sheet PAYLOAD --exe EXE [--section N] [--palette N] [-o OUT]`: writes one
/// section of a stored character sprites as an indexed PNG and, next to it, the Aseprite JSON that names it.
#[derive(Args)]
struct ExportSpriteSheet {
    /// Stored character sprites payload, raw or LZ77.
    files: Vec<PathBuf>,
    /// Executable SLUS_004.22, which holds the cell sizes (required).
    #[arg(long)]
    exe: Option<PathBuf>,
    /// Container section (default: 0).
    #[arg(long)]
    section: Option<String>,
    /// Section palette to draw with (default: 0).
    #[arg(long)]
    palette: Option<String>,
    /// PNG to write; the JSON goes next to it (default: PAYLOAD.png).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn export_sprite_sheet(args: ExportSpriteSheet) -> Result<i32> {
    let payload_path = single(args.files, "export sprite-sheet needs a character sprites payload")?;
    let sizes = sprite_sizes(args.exe.as_deref(), "export sprite-sheet")?;
    let section = optional_number(args.section.as_deref(), "--section")?.unwrap_or(0) as usize;
    let palette = optional_number(args.palette.as_deref(), "--palette")?.unwrap_or(0) as usize;

    let png_path = with_extension_of(args.output, &payload_path, "png");
    let image = png_path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let sheet = sprites::sprite_sheet(&read_file(&payload_path)?, section, palette, &sizes, &image)?;
    write_output(&png_path, &sheet.png)?;
    write_output(&png_path.with_extension("json"), &sheet.json)?;
    Ok(EXIT_OK)
}

/// `bof3 assets import sprite-sheet JSON --payload PAYLOAD --exe EXE [-o OUT]`: reads a sheet that
/// `export sprite-sheet` wrote back into the stored payload, raw or LZ77 as the payload was.
#[derive(Args)]
struct ImportSpriteSheet {
    /// Aseprite JSON from export sprite-sheet.
    files: Vec<PathBuf>,
    /// Stored payload it was exported from (required).
    #[arg(long)]
    payload: Option<PathBuf>,
    /// Executable SLUS_004.22, which holds the cell sizes (required).
    #[arg(long)]
    exe: Option<PathBuf>,
    /// Payload to write (default: JSON.bin).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn import_sprite_sheet(args: ImportSpriteSheet) -> Result<i32> {
    let json_path = single(args.files, "import sprite-sheet needs the sheet's JSON file")?;
    let payload = args.payload.ok_or_else(|| Error::Usage("import sprite-sheet needs --payload, the payload it was exported from".into()))?;
    let sizes = sprite_sizes(args.exe.as_deref(), "import sprite-sheet")?;

    let json = read_file(&json_path)?;
    let image = sprites::image_name(&json)?;
    let png = read_file(json_path.with_file_name(image))?;
    let bytes = sprites::import_sprite_sheet(&json, &png, &read_file(&payload)?, &sizes)?;
    write_output(&with_extension_of(args.output, &json_path, "bin"), &bytes)?;
    Ok(EXIT_OK)
}

/// The cell sizes from the executable `--exe` names.
fn sprite_sizes(exe: Option<&Path>, verb: &str) -> Result<sprites::Sizes> {
    let exe = exe.ok_or_else(|| Error::Usage(format!("{verb} needs --exe, the executable SLUS_004.22")))?;
    Ok(sprites::sprite_sizes(&read_file(exe)?)?)
}

/// `bof3 assets import texture PNG [-o OUT] [--palette OUT]`: reads a texture PNG that `export` wrote back
/// into its stored payload (default: the PNG with a `.img` extension). An indexed PNG also has color words,
/// which `--palette` writes as raw little-endian words.
#[derive(Args)]
struct ImportTexture {
    /// PNG that export texture wrote.
    files: Vec<PathBuf>,
    /// Payload to write (default: PNG.img).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
    /// Also write an indexed PNG's color words.
    #[arg(long)]
    palette: Option<PathBuf>,
}

fn import_texture(args: ImportTexture) -> Result<i32> {
    let input = single(args.files, "import texture needs a PNG file")?;
    let out = with_extension_of(args.output, &input, "img");
    create_parent(&out)?;
    match bof3_formats::vram::import(&read_file(&input)?)? {
        TextureImport::Words(payload) => {
            fs::write(&out, payload)?;
            println!("wrote {} (16 bpp view)", out.display());
        }
        TextureImport::Indexed(texture) => {
            fs::write(&out, &texture.payload)?;
            println!("wrote {} ({}-bit indexed row)", out.display(), texture.depth.bits());
            if let Some(path) = args.palette {
                let bytes: Vec<u8> = texture.palette.iter().flat_map(|word| word.to_le_bytes()).collect();
                fs::write(&path, bytes)?;
                println!("wrote {} ({} color words)", path.display(), texture.palette.len());
            }
        }
    }
    Ok(EXIT_OK)
}

/// `bof3 assets import sequence FILE.mid:ID... [-o OUT]`: writes a sequence package (`.seq`) from Standard MIDI
/// Files, one sequence per argument and in order. ID is the sequence's id in the package. The output defaults to
/// the first file's name with a `.seq` extension.
#[derive(Args)]
pub(super) struct ImportPackage {
    /// One FILE:ID per sequence, in order.
    parts: Vec<String>,
    /// Package to write.
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn import_package(args: ImportPackage, verb: &str, extension: &str, pack: impl FnOnce(&[(&[u8], u16)]) -> Result<Vec<u8>>) -> Result<i32> {
    let parts = args
        .parts
        .iter()
        .map(|part| {
            let (path, id) = part.rsplit_once(':').ok_or_else(|| Error::Usage(format!("{part:?} needs FILE:ID")))?;
            let id: u16 = id.parse().map_err(|_| Error::Usage(format!("{part:?} needs a numeric ID")))?;
            Ok((PathBuf::from(path), id))
        })
        .collect::<Result<Vec<_>>>()?;
    let Some((first, _)) = parts.first() else {
        return Err(Error::Usage(format!("import {verb} needs at least one FILE:ID")));
    };
    let default = first.with_extension(extension);
    let files = parts.iter().map(|(path, id)| -> Result<(Vec<u8>, u16)> { Ok((read_file(path)?, *id)) }).collect::<Result<Vec<_>>>()?;
    let borrowed: Vec<(&[u8], u16)> = files.iter().map(|(bytes, id)| (bytes.as_slice(), *id)).collect();
    write_output(&args.output.unwrap_or(default), &pack(&borrowed)?)?;
    Ok(EXIT_OK)
}

fn import_sequence(args: ImportPackage) -> Result<i32> {
    import_package(args, "sequence", "seq", |parts| Ok(bof3_formats::sep::midi::import(parts)?))
}

/// `bof3 assets import emi CONTAINER [--entry INDEX=FILE]... [-o OUT]`: rebuilds an EMI container with the entries
/// named by `--entry` replaced by the files' bytes. Without `--entry` the output is the container as its entries
/// pack. The output defaults to CONTAINER with a `.rebuilt.EMI` extension.
#[derive(Args)]
struct ImportEmi {
    /// Original .EMI container bytes.
    files: Vec<PathBuf>,
    /// Replace entry INDEX with FILE (repeatable).
    #[arg(long)]
    entry: Vec<String>,
    /// Archive to write (default: CONTAINER.rebuilt.EMI).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn import_emi(args: ImportEmi) -> Result<i32> {
    let replacements = args
        .entry
        .iter()
        .map(|value| {
            let (index, file) = pair(value, "--entry", "INDEX=FILE")?;
            Ok((number(index, "--entry")? as usize, PathBuf::from(file)))
        })
        .collect::<Result<Vec<_>>>()?;
    let container = single(args.files, "import emi needs the container file")?;
    let payloads = replacements.iter().map(|(index, file)| -> Result<(usize, Vec<u8>)> { Ok((*index, read_file(file)?)) }).collect::<Result<Vec<_>>>()?;
    let replace: Vec<(usize, &[u8])> = payloads.iter().map(|(index, bytes)| (*index, bytes.as_slice())).collect();
    let bytes = import::emi(&read_file(&container)?, &replace)?;
    write_output(&with_extension_of(args.output, &container, "rebuilt.EMI"), &bytes)?;
    Ok(EXIT_OK)
}

/// `bof3 assets import disc CUE [--file PATH=FILE]... -o DIR`: writes a patched copy of the disc into the new directory
/// DIR. Each `--file` replaces the disc file PATH with the bytes of FILE, keeping its sectors. The copy keeps the cue
/// sheet and every track file under its own name.
#[derive(Args)]
struct ImportDisc {
    /// Disc cue sheet.
    files: Vec<PathBuf>,
    /// Replace disc file PATH with FILE (repeatable).
    #[arg(long)]
    file: Vec<String>,
    /// Folder for the patched disc (required).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn import_disc(args: ImportDisc) -> Result<i32> {
    let replacements = args
        .file
        .iter()
        .map(|value| {
            let (path, file) = pair(value, "--file", "PATH=FILE")?;
            Ok((PathBuf::from(path), PathBuf::from(file)))
        })
        .collect::<Result<Vec<_>>>()?;
    let cue = single(args.files, "import disc needs the cue sheet of the disc")?;
    let out = args.output.ok_or_else(|| Error::Usage("import disc needs -o DIR, a new directory for the patched disc".into()))?;
    let replacements = replacements.into_iter().map(|(path, file)| -> Result<disc::Replacement> { Ok(disc::Replacement { path, bytes: read_file(file)? }) }).collect::<Result<Vec<_>>>()?;
    let summary = disc::patch(&cue, &out, &replacements)?;
    println!("patched {} files and sealed {} sectors in {}", summary.files, summary.sealed, out.display());
    Ok(EXIT_OK)
}

/// `bof3 assets import soundfont BANK.sf2 [-o PREFIX]`: writes the VAB bank a SoundFont 2 file describes as
/// PREFIX.vh and PREFIX.vb. The default prefix is the SoundFont's path without its extension.
#[derive(Args)]
struct OneFile {
    /// Input file(s).
    files: Vec<PathBuf>,
    /// Output file or folder.
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

fn import_soundfont(args: OneFile) -> Result<i32> {
    let input = single(args.files, "import soundfont needs a SoundFont 2 file")?;
    let (header, body) = soundfont::import(&read_file(&input)?)?;
    let prefix = args.output.unwrap_or_else(|| input.with_extension(""));
    write_output(&PathBuf::from(format!("{}.vh", prefix.display())), &header)?;
    write_output(&PathBuf::from(format!("{}.vb", prefix.display())), &body)?;
    Ok(EXIT_OK)
}

/// `bof3 assets soundfont HEADER BODY [-o OUT]`: writes one VAB bank as a SoundFont 2 file. HEADER is
/// the `.vh` and BODY the `.vb`. The output defaults to HEADER with a `.sf2` extension.
fn soundfont_command(args: OneFile) -> Result<i32> {
    let [header, body] = args.files.as_slice() else {
        return Err(Error::Usage("soundfont needs a header (.vh) and a body (.vb) file".into()));
    };
    let out = with_extension_of(args.output, header, "sf2");
    create_parent(&out)?;
    let title = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let data = soundfont::export(&read_file(header)?, &read_file(body)?, &title)?;
    fs::write(&out, data)?;
    println!("wrote {}", out.display());
    Ok(EXIT_OK)
}

/// `bof3 assets terrain BUNDLE [-o OUT]`: writes one map bundle's terrain. A `.glb` output is a
/// binary glTF. Any other output is an OBJ, and its MTL goes beside it.
fn terrain_command(args: OneFile) -> Result<i32> {
    let bundle = single(args.files, "terrain needs a map bundle file")?;
    let out = with_extension_of(args.output, &bundle, "glb");
    create_parent(&out)?;
    let mesh = terrain::mesh_from_payload(&read_file(&bundle)?)?;
    let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if out.extension().is_some_and(|extension| extension == "glb") {
        let glb = terrain::glb_of_mesh(&mesh, &stem).ok_or_else(|| Error::Usage(format!("{} has no cell to draw", bundle.display())))?;
        fs::write(&out, glb)?;
    } else {
        let mtl = out.with_extension("mtl");
        let mtl_name = mtl.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = terrain::of_mesh(&mesh, &mtl_name);
        fs::write(&out, text.obj)?;
        fs::write(&mtl, text.mtl)?;
    }
    println!("wrote {}", out.display());
    Ok(EXIT_OK)
}

/// `bof3 assets encounters PAYLOAD [-o OUT]`: writes one area's encounter block as JSON. PAYLOAD is the
/// stored bytes of an `area-encounters` entry. The output defaults to PAYLOAD with a `.json` extension.
fn encounters_command(args: OneFile) -> Result<i32> {
    let payload = single(args.files, "encounters needs an area encounter block file")?;
    let out = with_extension_of(args.output, &payload, "json");
    create_parent(&out)?;
    fs::write(&out, bof3_formats::encounter::open::export(&read_file(&payload)?)?)?;
    println!("wrote {}", out.display());
    Ok(EXIT_OK)
}

/// `bof3 assets tables PAYLOAD [-o DIR]`: writes the fixed game tables of `ETC/GAME.EMI` entry 0 as one
/// JSON file per table. PAYLOAD is the stored bytes of that entry.
fn tables_command(args: OneFile) -> Result<i32> {
    let payload = single(args.files, "tables needs the stored bytes of GAME.EMI entry 0")?;
    let out = args.output.unwrap_or_else(|| PathBuf::from("game-tables"));
    let files = bof3_formats::game_tables::open::files(&read_file(&payload)?)?;
    fs::create_dir_all(&out)?;
    for (name, data) in &files {
        fs::write(out.join(format!("{name}.json")), data)?;
    }
    println!("wrote {} tables to {}", files.len(), out.display());
    Ok(EXIT_OK)
}

#[derive(Args)]
struct CoverageArgs {
    /// Write JSON coverage of every EMI entry under an extracted disc root.
    #[arg(long, value_name = "DIR", conflicts_with = "image")]
    ledger: Option<PathBuf>,
    /// Verify every file and archive span against the original disc.
    #[arg(long, value_name = "IMAGE", requires = "ledger")]
    reconcile: Option<PathBuf>,
    /// CUE sheet or image (default: the one in inputs/external, then ./disk).
    #[arg(short = 'i', long = "input", alias = "image")]
    image: Option<PathBuf>,
}

/// `bof3 assets coverage [-i IMAGE]`: reads every EMI entry of the disc and prints, per type, the entries and bytes that
/// export and import to their own bytes, against the type's total. Types without a round trip report zero.
fn coverage_command(args: CoverageArgs) -> Result<i32> {
    if let Some(root) = args.ledger {
        let source = coverage::source::Directory(&root);
        let report = coverage::ledger(&source)?;
        let output = std::io::stdout().lock();
        if let Some(image) = args.reconcile {
            let inventory = coverage::reconcile::run(&source, &image, &report)?;
            serde_json::to_writer(output, &inventory).map_err(std::io::Error::other)?;
        } else {
            serde_json::to_writer(output, &report).map_err(std::io::Error::other)?;
        }
        return Ok(EXIT_OK);
    }
    let image = args.image;
    let current = env::current_dir()?;
    let image = match image {
        Some(image) => image,
        None => find_disc_image(&current).map_err(|error| Error::Usage(error.to_string()))?,
    };
    let report = coverage::run(&image)?;
    println!("{:<17} {:>8} {:>10} {:>13} {:>13}  note", "type", "entries", "both ways", "bytes", "both ways");
    let (mut entries, mut bytes, mut both_entries, mut both_bytes) = (0, 0, 0, 0);
    for asset_type in AssetType::ALL {
        let Some(line) = report.types.get(asset_type) else { continue };
        if *asset_type != AssetType::DataTable {
            entries += line.entries;
            bytes += line.bytes;
            both_entries += line.both_entries;
            both_bytes += line.both_bytes;
        }
        let note = if coverage::has_round_trip(*asset_type) { "" } else { "no round trip yet" };
        let note = if *asset_type == AssetType::DataTable { "game tables of ETC/GAME.EMI entry 0 and START.EMI's characters" } else { note };
        println!("{:<17} {:>8} {:>10} {:>13} {:>13}  {note}", asset_type.name(), line.entries, line.both_entries, line.bytes, line.both_bytes);
    }
    let text = report.text;
    println!("{:<17} {:>8} {:>10} {:>13} {:>13}  strings and message tables", "text", text.entries, text.both_entries, text.bytes, text.both_bytes);
    let palettes = report.palettes;
    println!(
        "{:<17} {:>8} {:>10} {:>13} {:>13}  palette tables of the character sprites, against their decoded bytes",
        "sprite palettes", palettes.entries, palettes.both_entries, palettes.bytes, palettes.both_bytes
    );
    println!("total EMI entries (data tables not counted): {both_entries} of {entries} entries, {both_bytes} of {bytes} bytes");
    Ok(EXIT_OK)
}

struct Arguments {
    image: Option<PathBuf>,
    out: Option<PathBuf>,
    selection: Selection,
    list: bool,
    jobs: Option<usize>,
    text_disc: Option<PathBuf>,
    quiet: bool,
}

/// The switches of `bof3 assets extract`.
#[derive(Args)]
pub(crate) struct ExtractArgs {
    /// CUE sheet or image (default: the one in inputs/external, then ./disk).
    #[arg(short = 'i', long = "input", alias = "image")]
    pub(crate) image: Option<PathBuf>,
    /// Output folder (default: build/game-assets).
    #[arg(short = 'o', long = "output", alias = "out")]
    pub(crate) out: Option<PathBuf>,
    /// Comma-separated types, for example texture,palette (default: every type).
    #[arg(long)]
    pub(crate) only: Option<String>,
    /// raw, modern or both (default: both).
    #[arg(long)]
    pub(crate) mode: Option<String>,
    /// wav, flac or ogg (default: wav).
    #[arg(long = "audio-format")]
    pub(crate) audio: Option<String>,
    /// Classify everything and write nothing.
    #[arg(long)]
    pub(crate) list: bool,
    /// Worker threads (default: every core).
    #[arg(long)]
    pub(crate) jobs: Option<String>,
    /// Extracted disc the text asset_type reads (default: build/disc).
    #[arg(long = "text-disc")]
    pub(crate) text_disc: Option<PathBuf>,
    /// Skip the summary on stdout.
    #[arg(short = 'q', long)]
    pub(crate) quiet: bool,
}

fn extract_arguments(args: ExtractArgs) -> Result<Arguments> {
    let mode = args.mode.as_deref().map(Mode::parse).transpose()?.unwrap_or_default();
    let audio = args.audio.as_deref().map(AudioFormat::parse).transpose()?.unwrap_or(AudioFormat::Wav);
    let selection = args.only.as_deref().map(Selection::parse).transpose()?.unwrap_or_else(Selection::all);
    let jobs = args.jobs.map(|jobs| jobs.parse::<usize>().ok().filter(|jobs| *jobs > 0).ok_or_else(|| Error::Usage("--jobs needs a positive number".into()))).transpose()?;
    Ok(Arguments { image: args.image, out: args.out, selection: selection.with_mode(mode).with_audio(audio), list: args.list, jobs, text_disc: args.text_disc, quiet: args.quiet })
}

pub(crate) fn extract_command(args: ExtractArgs) -> Result<i32> {
    let arguments = extract_arguments(args)?;
    let base = env::current_dir()?;
    let out = arguments.out.clone().unwrap_or_else(|| base.join(DEFAULT_OUT));
    let write = !arguments.list;
    let only_text = arguments.selection.is_only(AssetType::Text);

    let started = Instant::now();
    if write {
        fs::create_dir_all(&out)?;
    }
    let image = match arguments.image.clone() {
        Some(image) => Some(image),
        None if !only_text => Some(find_disc_image(&base).map_err(|error| Error::Usage(error.to_string()))?),
        // The text type can read an extracted disc without the image; it only loses the LBA.
        None => find_disc_image(&base).ok(),
    };
    let mut report = if only_text {
        Default::default()
    } else {
        let options = Options {
            image: image.clone().expect("a non-text run resolves its image"),
            out: out.clone(),
            selection: arguments.selection.clone(),
            write,
            jobs: arguments.jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get)),
        };
        extract::run(&options)?
    };
    if arguments.selection.contains(AssetType::Text) {
        add_text(&mut report, &arguments, &base, &out, image.as_deref(), write)?;
    }
    report.sort();
    if write {
        fs::write(out.join(TABLE_FILE), report.jsonl())?;
    }
    let summary = report.summary();
    if write {
        fs::write(out.join(SUMMARY_FILE), &summary)?;
    }
    if !arguments.quiet {
        print!("{summary}");
        let target = if write { out.display().to_string() } else { "(plan only)".into() };
        println!("{} rows in {:.1}s -> {target}", report.rows.len(), started.elapsed().as_secs_f64());
    }
    Ok(if report.failures.is_empty() { EXIT_OK } else { EXIT_FAILURES })
}

/// Extracts the `text` type from the extracted disc, or notes why it did not run.
fn add_text(report: &mut bof3_assets::report::Report, arguments: &Arguments, base: &Path, out: &Path, image: Option<&Path>, write: bool) -> Result<()> {
    let mode = arguments.selection.mode();
    let raw = mode.writes("raw", true);
    let modern = mode.writes("json", true);
    if !raw && !modern {
        report.notes.push("text: this mode writes no text files".into());
        return Ok(());
    }
    let only_text = arguments.selection.is_only(AssetType::Text);
    let disc = arguments.text_disc.clone().unwrap_or_else(|| base.join(DEFAULT_DISC));
    let options = text::Options { disc, out: out.to_path_buf(), image: image.map(Path::to_path_buf), raw, modern, write, list: arguments.list };
    match text::extract_with(&options) {
        Ok(text) => {
            report.rows.extend(text.rows);
            report.failures.extend(text.failures);
            report.notes.extend(text.notes);
            Ok(())
        }
        Err(error) if only_text => Err(error.into()),
        Err(error) => {
            report.notes.push(format!("text skipped: {error}"));
            Ok(())
        }
    }
}
