//! `export font`: the faces of the font page of `ETC/FIRST.EMI`. The files are built in
//! `rebof3_formats::text::fonts`; this file reads the archive and writes them.

use std::path::PathBuf;

use clap::Parser;
use rebof3_emi::Archive;
use rebof3_formats::text::fonts::{PALETTE_CELL, Sheet};
use rebof3_formats::vram;

use super::{EXIT_OK, Error, Result, color_words, number, parse, read_file, single, write_output};

/// `FIRST.EMI` entries: the font page and the text palette.
const SHEET: usize = 3;
const TEXT_PALETTE: usize = 8;
const FORMATS: [&str; 5] = ["sheet", "bmfont", "bdf", "c", "json"];

pub(super) const EXPORT_FONT_HELP: &str = "\
bof3 assets export font: write the game's bitmap fonts as atlases, BMFont, BDF, C headers and JSON.

Usage: bof3 assets export font FIRST.EMI [-o DIR] [--palette-cell N] [--format LIST]

  FIRST.EMI           the archive ETC/FIRST.EMI, which holds the font page (entry 3) and the text palette (entry 8)
  -o, --output DIR    folder to write (default: font next to the archive)
      --palette-cell N  text palette cell 0 to 15 that colours the atlases (default: 0)
      --format LIST   comma-separated: sheet, bmfont, bdf, c, json (default: all)

Faces: message (8 by 12), small (8 by 8), ascii (8 by 8) and digits (8 by 8, 0 to 9).
Per face: FACE.png and FACE.fnt (BMFont text), FACE.bdf, FACE.h and FACE.json.
sheet.png is the whole page as an indexed PNG; edit it and run `bof3 assets import texture`.

Example:
  bof3 assets export font BIN/ETC/FIRST.EMI -o build/font
";

#[derive(Parser)]
struct ExportFont {
    files: Vec<PathBuf>,
    #[arg(short = 'o', long = "output", alias = "out")]
    output: Option<PathBuf>,
    #[arg(long = "palette-cell")]
    palette_cell: Option<String>,
    #[arg(long)]
    format: Option<String>,
}

pub(super) fn export_font(args: &[String]) -> Result<i32> {
    let args: ExportFont = parse(args)?;
    let archive_path = single(args.files, "export font needs ETC/FIRST.EMI")?;
    let cell = args.palette_cell.as_deref().map(|text| number(text, "--palette-cell")).transpose()?.unwrap_or(0) as usize;
    if cell >= 16 {
        return Err(Error::Usage(format!("--palette-cell is 0 to 15, not {cell}")));
    }
    let formats: Vec<String> = match args.format.as_deref() {
        None => FORMATS.iter().map(ToString::to_string).collect(),
        Some(list) => list.split(',').map(str::to_string).collect(),
    };
    if let Some(unknown) = formats.iter().find(|name| !FORMATS.contains(&name.as_str())) {
        return Err(Error::Usage(format!("--format knows sheet, bmfont, bdf, c and json, not {unknown:?}")));
    }
    let wants = |name: &str| formats.iter().any(|format| format == name);

    let bytes = read_file(&archive_path)?;
    let broken = |what: &str| Error::Usage(format!("{} {what}", archive_path.display()));
    let archive = Archive::parse(&bytes).map_err(|error| broken(&format!("is not an EMI archive: {error}")))?;
    if archive.entries().len() <= TEXT_PALETTE {
        return Err(broken("has no font page and text palette; export font takes ETC/FIRST.EMI"));
    }
    let payload = |index: usize| archive.payload(&bytes, index).map(<[u8]>::to_vec).map_err(|error| broken(&format!("entry {index}: {error}")));
    let (page, palette) = (payload(SHEET)?, payload(TEXT_PALETTE)?);
    let load_arg = archive.entries()[SHEET].ram_ptr;
    let sheet = Sheet::new(&page, load_arg).ok_or_else(|| broken("entry 3 is not a font page"))?;
    let words = color_words(&palette)?;
    let row = words.get(cell * PALETTE_CELL..(cell + 1) * PALETTE_CELL).ok_or_else(|| broken("has a text palette shorter than 16 cells"))?;

    let out = args.output.unwrap_or_else(|| archive_path.with_file_name("font"));
    if wants("sheet") {
        write_output(&out.join("sheet.png"), &vram::texture_row_png(load_arg, &page, 4, row)?)?;
    }
    for face in sheet.faces() {
        let name = face.spec.name;
        if wants("bmfont") {
            write_output(&out.join(format!("{name}.png")), &face.png(row))?;
            write_output(&out.join(format!("{name}.fnt")), face.bmfont(&format!("{name}.png")).as_bytes())?;
        }
        if wants("bdf") {
            write_output(&out.join(format!("{name}.bdf")), face.bdf().as_bytes())?;
        }
        if wants("c") {
            write_output(&out.join(format!("{name}.h")), face.c_header(row).as_bytes())?;
        }
        if wants("json") {
            write_output(&out.join(format!("{name}.json")), face.json().as_bytes())?;
        }
    }
    Ok(EXIT_OK)
}
