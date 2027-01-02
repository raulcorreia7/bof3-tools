// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The verbs for the files a 1990s PlayStation studio exchanged: TIM, VAB (VH and VB) and SEQ. The
//! conversions are in `bof3_formats`; this file reads the arguments and writes the files.

use std::fs;
use std::path::PathBuf;

use super::{Error, ImportPackage, Result};
use bof3_formats::vram;
use clap::Args;
use psx_formats::vram::Placement;

use super::write_output;
use super::{EXIT_OK, color_words, create_parent, number, optional_number, read_file, single, with_extension_of};

/// Write a texture as a PlayStation TIM file.
#[derive(Args)]
pub(super) struct ExportTim {
    /// Stored texture payload.
    files: Vec<PathBuf>,
    /// Entry's load address (required); gives the image's VRAM place.
    #[arg(long = "load-arg")]
    load_arg: Option<String>,
    /// Write an indexed TIM with a CLUT block (4 or 8; default: 15-bit TIM).
    #[arg(long)]
    depth: Option<String>,
    /// Color-word file for --depth.
    #[arg(long)]
    palette: Option<PathBuf>,
    /// First word of the palette row (default: 0).
    #[arg(long = "palette-offset")]
    palette_offset: Option<String>,
    /// CLUT row's VRAM place as X,Y (required with --depth).
    #[arg(long)]
    clut: Option<String>,
    /// TIM to write (default: PAYLOAD.tim).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
}

pub(super) fn export_tim(args: ExportTim) -> Result<i32> {
    let payload_path = single(args.files, "export tim needs a payload file")?;
    let load_arg = optional_number(args.load_arg.as_deref(), "--load-arg")?.ok_or_else(|| Error::Usage("export tim needs --load-arg, the entry's load address".into()))?;
    let payload = read_file(&payload_path)?;
    let (tim, what) = match optional_number(args.depth.as_deref(), "--depth")? {
        None => {
            if args.palette.is_some() || args.clut.is_some() {
                return Err(Error::Usage("--palette and --clut need --depth, the CLUT row's depth".into()));
            }
            (vram::texture_tim_direct(load_arg, &payload)?, "15-bit, no CLUT".to_string())
        }
        Some(bits @ (4 | 8)) => {
            let bank = args.palette.ok_or_else(|| Error::Usage("--depth needs --palette, the CLUT block that holds the row".into()))?;
            let clut = args.clut.ok_or_else(|| Error::Usage("--depth needs --clut X,Y, the CLUT row's VRAM place; none is guessed".into()))?;
            let (x, y) = clut.split_once(',').ok_or_else(|| Error::Usage(format!("--clut needs X,Y, not {clut:?}")))?;
            let (x, y) = (clut_part(x, "--clut")?, clut_part(y, "--clut")?);
            let count = if bits == 4 { 16 } else { 256 };
            let offset = optional_number(args.palette_offset.as_deref(), "--palette-offset")?.unwrap_or(0) as usize;
            let words = color_words(&read_file(&bank)?)?;
            let row = words.get(offset..offset + count).ok_or_else(|| Error::Usage(format!("{} has no {count}-color row at word {offset}", bank.display())))?;
            (vram::texture_tim_of(load_arg, &payload, vram::ClutRow { bits, words: row, x, y })?, format!("{bits}-bit, CLUT at ({x}, {y})"))
        }
        Some(other) => return Err(Error::Usage(format!("--depth is 4 or 8, not {other}"))),
    };
    let out = with_extension_of(args.output, &payload_path, "tim");
    write_output(&out, &tim)?;
    println!("  {what}");
    Ok(EXIT_OK)
}

fn clut_part(text: &str, flag: &str) -> Result<u16> {
    u16::try_from(number(text.trim(), flag)?).map_err(|_| Error::Usage(format!("{flag} needs 16-bit numbers")))
}

/// Read a TIM file back into a texture payload and its palette.
#[derive(Args)]
pub(super) struct ImportTim {
    /// TIM file on a 32-by-32-word grid.
    files: Vec<PathBuf>,
    /// Payload to write (default: FILE.img).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
    /// Stored load address whose other bits are kept in the printed value.
    #[arg(long = "load-arg")]
    load_arg: Option<String>,
    /// Write the CLUT block's color words.
    #[arg(long)]
    palette: Option<PathBuf>,
    /// With --palette: splice the CLUT words into this CLUT block.
    #[arg(long = "clut-block", alias = "bank")]
    clut_block: Option<PathBuf>,
    /// First word of the row in CLUT_BLOCK (default: 0).
    #[arg(long = "palette-offset")]
    palette_offset: Option<String>,
}

pub(super) fn import_tim(args: ImportTim) -> Result<i32> {
    let input = single(args.files, "import tim needs a TIM file")?;
    let base = optional_number(args.load_arg.as_deref(), "--load-arg")?;
    if args.clut_block.is_some() && args.palette.is_none() {
        return Err(Error::Usage("--clut-block needs --palette, the file to write the spliced CLUT block to".into()));
    }
    let texture = vram::import_tim(&read_file(&input)?)?;
    let out = with_extension_of(args.output, &input, "img");
    create_parent(&out)?;
    fs::write(&out, &texture.payload)?;
    let Placement { column, row, chunks_per_row } = texture.placement;
    let depth = texture.depth.map_or("15-bit".to_string(), |depth| format!("{}-bit", depth.bits()));
    println!("wrote {} ({depth} image)", out.display());
    println!(
        "  image at ({}, {}), {chunks_per_row} rectangles per row: load argument {:#010x}",
        texture.placement.x(),
        texture.placement.y(),
        bof3_emi::upload::load_argument(texture.placement, base.unwrap_or(0))
    );
    println!("  column {column}, row {row}");
    if let Some(path) = args.palette {
        let clut = texture.clut.ok_or_else(|| Error::Usage("--palette needs a TIM with a CLUT block; this one has none".into()))?;
        println!("  CLUT at ({}, {}), {} rows of {} words", clut.x, clut.y, clut.height, clut.width);
        let bytes = match args.clut_block {
            Some(block) => {
                let offset = optional_number(args.palette_offset.as_deref(), "--palette-offset")?.unwrap_or(0) as usize;
                bof3_formats::clut::splice(&read_file(&block)?, offset, &clut.words)?
            }
            None => clut.words.iter().flat_map(|word| word.to_le_bytes()).collect(),
        };
        create_parent(&path)?;
        fs::write(&path, bytes)?;
        println!("wrote {} ({} color words)", path.display(), clut.words.len());
    }
    Ok(EXIT_OK)
}

/// Split a VAB file into its header (VH) and body (VB).
#[derive(Args)]
pub(super) struct ImportVab {
    /// VAB file: the header followed by the body.
    files: Vec<PathBuf>,
    /// Header to write (default: FILE.vh).
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
    /// Body to write (default: FILE.vb).
    #[arg(long)]
    body: Option<PathBuf>,
}

pub(super) fn import_vab(args: ImportVab) -> Result<i32> {
    let input = single(args.files, "import vab needs a VAB file")?;
    let (header, body) = bof3_formats::vab::split_file(&read_file(&input)?)?;
    write_output(&with_extension_of(args.output, &input, "vh"), &header)?;
    write_output(&args.body.unwrap_or_else(|| input.with_extension("vb")), &body)?;
    Ok(EXIT_OK)
}

/// `bof3 assets import seq FILE.seq:ID... [-o OUT]`.
pub(super) fn import_seq(args: ImportPackage) -> Result<i32> {
    super::import_package(args, "seq", "bin", |parts| Ok(psx_formats::sep::seq::package(parts)?.encode()))
}
