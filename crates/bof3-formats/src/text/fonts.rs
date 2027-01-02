// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The game's bitmap fonts as reusable assets: each face of the font page as an atlas, a BMFont `.fnt`, a BDF, a C
//! header and the raw game data (`wiki: data/text#fonts`).
//!
//! Four faces read the one 256 by 256 texel page of `ETC/FIRST.EMI` entry 3. Each draws a byte from a cell of
//! the page, so the glyph of a byte is `Encoding::glyph` of the face's encoding, the same table `export message`
//! writes. The cells keep the texel indices: index 0 is transparent, the other indices are the ink and the
//! baked shadow, coloured by a text palette cell.

use std::fmt::Write as _;

use bof3_emi::text::codec::Encoding;
use bof3_emi::upload;
use psx_formats::gfx::clut::word_to_view;
use psx_formats::gfx::png;
use psx_formats::gfx::texture::{Depth, texel_indices};
use psx_formats::gfx::vram::word_grid;
use serde_json::{Value, json};

use super::font::{CELL_HEIGHT, CELL_WIDTH};
use super::layout::{GLYPH_ADVANCE, GLYPH_DROP, LINE_STEP};

/// Atlas glyphs per row.
const ATLAS_COLUMNS: usize = 16;
/// Colour words of a text palette cell.
pub const PALETTE_CELL: usize = 16;

/// Where a face reads the page and how the game advances the pen.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub cell: (usize, usize),
    pub columns: usize,
    pub first: u8,
    pub origin: (usize, usize),
    pub encoding: Encoding,
    pub bytes: &'static [(u8, u8)],
    pub space: u8,
    pub advance: usize,
    pub line_height: usize,
    pub drop: usize,
    pub source: &'static str,
}

/// The faces: the message font (`UI_TextDrawGlyphs`), the 8 by 8 menu font (`UI_TextDrawString`), the interface
/// ASCII font (`UI_TextDrawGlyphString`) and the battle digits (`Battle_DrawNumber`).
pub const SPECS: [Spec; 4] = [
    Spec {
        name: "message",
        cell: (CELL_WIDTH, CELL_HEIGHT),
        columns: 31,
        first: 0x30,
        origin: (0, 0x48),
        encoding: Encoding::Message,
        bytes: &[(0x30, 0xFE)],
        space: 0xFF,
        advance: GLYPH_ADVANCE as usize,
        line_height: LINE_STEP as usize,
        drop: GLYPH_DROP as usize,
        source: "UI_TextDrawGlyphs (exe/slus_004_22@0x8014F84C)",
    },
    Spec {
        name: "small",
        cell: (8, 8),
        columns: 31,
        first: 0x30,
        origin: (0, 0x78),
        encoding: Encoding::Message,
        bytes: &[(0x30, 0xFE)],
        space: 0xFF,
        advance: 8,
        line_height: 9,
        drop: 0,
        source: "UI_TextDrawString (exe/slus_004_22@0x8014FC90)",
    },
    Spec {
        name: "ascii",
        cell: (8, 8),
        columns: 32,
        first: 0x20,
        origin: (0, 0),
        encoding: Encoding::Ascii,
        bytes: &[(0x21, 0x21), (0x28, 0x29), (0x2B, 0x39), (0x3F, 0x3F), (0x41, 0x5A)],
        space: 0x20,
        advance: 8,
        line_height: 8,
        drop: 0,
        source: "UI_TextDrawGlyphString (exe/slus_004_22@0x80150098)",
    },
    Spec {
        name: "digits",
        cell: (8, 8),
        columns: 10,
        first: 0x30,
        origin: (176, 208),
        encoding: Encoding::Ascii,
        bytes: &[(0x30, 0x39)],
        space: 0x20,
        advance: 8,
        line_height: 8,
        drop: 0,
        source: "Battle_DrawNumber (emi/battle/battle/03@0x801D9684)",
    },
];

/// One glyph: the byte that draws it, its character and its cell on the page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Glyph {
    pub byte: u8,
    pub ch: char,
    pub u: usize,
    pub v: usize,
    /// Position in the atlas.
    pub x: usize,
    pub y: usize,
    /// The space draws nothing and only advances the pen.
    pub blank: bool,
}

/// The font page: 4-bit texel indices, row by row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sheet {
    width: usize,
    texels: Vec<u8>,
}

impl Sheet {
    /// The page `payload` uploads with `load_arg`, or `None` when it is not a 4-bit page.
    pub fn new(payload: &[u8], load_arg: u32) -> Option<Self> {
        let grid = word_grid(payload, upload::descriptor(load_arg)).ok()?;
        Some(Self::from_texels(grid.width * Depth::Four.texels_per_word(), texel_indices(&grid.words, Depth::Four)))
    }

    pub fn from_texels(width: usize, texels: Vec<u8>) -> Self {
        Self { width, texels }
    }

    fn texel(&self, u: usize, v: usize) -> u8 {
        if u >= self.width { 0 } else { self.texels.get(v * self.width + u).copied().unwrap_or(0) }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.texels.len() / self.width
    }

    /// Every face of the page.
    pub fn faces(&self) -> Vec<Face> {
        SPECS.iter().map(|spec| Face::new(*spec, self)).collect()
    }
}

/// One face: its glyphs by code point and the atlas that holds them.
#[derive(Clone, Debug)]
pub struct Face {
    pub spec: Spec,
    pub glyphs: Vec<Glyph>,
    pub width: usize,
    pub height: usize,
    pub indices: Vec<u8>,
}

impl Face {
    fn new(spec: Spec, sheet: &Sheet) -> Self {
        let (cell_w, cell_h) = spec.cell;
        let mut found: Vec<Glyph> = Vec::new();
        for byte in 0..=u8::MAX {
            let listed = spec.bytes.iter().any(|&(low, high)| (low..=high).contains(&byte));
            let blank = byte == spec.space;
            if !listed && !blank {
                continue;
            }
            let Some(ch) = spec.encoding.glyph(byte) else { continue };
            let index = usize::from(byte.wrapping_sub(spec.first));
            let (u, v) = (spec.origin.0 + index % spec.columns * cell_w, spec.origin.1 + index / spec.columns * cell_h);
            let inked = (0..cell_h).any(|row| (0..cell_w).any(|column| sheet.texel(u + column, v + row) != 0));
            if blank || inked {
                found.push(Glyph { byte, ch, u, v, x: 0, y: 0, blank });
            }
        }
        found.sort_by_key(|glyph| glyph.ch);
        let drawn = found.iter().filter(|glyph| !glyph.blank).count();
        let rows = drawn.div_ceil(ATLAS_COLUMNS).max(1);
        let (width, height) = (ATLAS_COLUMNS * cell_w, (rows * cell_h).next_power_of_two());
        let mut indices = vec![0u8; width * height];
        for (slot, glyph) in found.iter_mut().filter(|glyph| !glyph.blank).enumerate() {
            glyph.x = slot % ATLAS_COLUMNS * cell_w;
            glyph.y = slot / ATLAS_COLUMNS * cell_h;
            for row in 0..cell_h {
                for column in 0..cell_w {
                    indices[(glyph.y + row) * width + glyph.x + column] = sheet.texel(glyph.u + column, glyph.v + row);
                }
            }
        }
        Self { spec, glyphs: found, width, height, indices }
    }

    /// Rows from the top of a line to the baseline: the bottom of the glyph cell.
    pub fn base(&self) -> usize {
        self.spec.drop + self.spec.cell.1
    }

    fn size(&self, glyph: &Glyph) -> (usize, usize) {
        if glyph.blank { (0, 0) } else { self.spec.cell }
    }

    fn yoffset(&self, glyph: &Glyph) -> usize {
        if glyph.blank { 0 } else { self.spec.drop }
    }

    /// The atlas as RGBA, coloured by `row`, the 16 colour words of a text palette cell.
    pub fn rgba(&self, row: &[u16]) -> Vec<u8> {
        self.indices.iter().flat_map(|&index| word_to_view(row.get(usize::from(index)).copied().unwrap_or(0))).collect()
    }

    pub fn png(&self, row: &[u16]) -> Vec<u8> {
        png::rgba(self.width as u32, self.height as u32, &self.rgba(row))
    }

    /// The AngelCode BMFont text descriptor; `image` is the atlas PNG's file name.
    pub fn bmfont(&self, image: &str) -> String {
        let spec = &self.spec;
        let mut out = String::new();
        let _ = writeln!(out, "info face=\"bof3-{}\" size={} bold=0 italic=0 charset=\"\" unicode=1 stretchH=100 smooth=0 aa=1 padding=0,0,0,0 spacing=0,0 outline=0", spec.name, spec.cell.1);
        let _ = writeln!(out, "common lineHeight={} base={} scaleW={} scaleH={} pages=1 packed=0 alphaChnl=0 redChnl=0 greenChnl=0 blueChnl=0", spec.line_height, self.base(), self.width, self.height);
        let _ = writeln!(out, "page id=0 file=\"{image}\"");
        let _ = writeln!(out, "chars count={}", self.glyphs.len());
        for glyph in &self.glyphs {
            let (width, height) = self.size(glyph);
            let _ = writeln!(
                out,
                "char id={} x={} y={} width={width} height={height} xoffset=0 yoffset={} xadvance={} page=0 chnl=15",
                u32::from(glyph.ch),
                glyph.x,
                glyph.y,
                self.yoffset(glyph),
                spec.advance
            );
        }
        out
    }

    /// The BDF 2.1 font: one strike, a pixel set wherever the glyph has any ink level.
    pub fn bdf(&self) -> String {
        let spec = &self.spec;
        let (cell_w, cell_h) = spec.cell;
        let (ascent, descent) = (self.base(), spec.line_height.saturating_sub(self.base()));
        let mut out = String::new();
        let _ = writeln!(out, "STARTFONT 2.1");
        let _ = writeln!(out, "COMMENT The Breath of Fire III {} font ({})", spec.name, spec.source);
        let _ = writeln!(out, "FONT -bof3-{}-Medium-R-Normal--{cell_h}-{}-72-72-C-{}-ISO10646-1", spec.name, cell_h * 10, spec.advance * 10);
        let _ = writeln!(out, "SIZE {cell_h} 72 72");
        let _ = writeln!(out, "FONTBOUNDINGBOX {cell_w} {cell_h} 0 0");
        let _ = writeln!(out, "STARTPROPERTIES 16");
        let _ = writeln!(out, "FOUNDRY \"bof3\"");
        let _ = writeln!(out, "FAMILY_NAME \"{}\"", spec.name);
        let _ = writeln!(out, "WEIGHT_NAME \"Medium\"");
        let _ = writeln!(out, "SLANT \"R\"");
        let _ = writeln!(out, "SETWIDTH_NAME \"Normal\"");
        let _ = writeln!(out, "PIXEL_SIZE {cell_h}");
        let _ = writeln!(out, "POINT_SIZE {}", cell_h * 10);
        let _ = writeln!(out, "RESOLUTION_X 72");
        let _ = writeln!(out, "RESOLUTION_Y 72");
        let _ = writeln!(out, "SPACING \"C\"");
        let _ = writeln!(out, "AVERAGE_WIDTH {}", spec.advance * 10);
        let _ = writeln!(out, "CHARSET_REGISTRY \"ISO10646\"");
        let _ = writeln!(out, "CHARSET_ENCODING \"1\"");
        let _ = writeln!(out, "FONT_ASCENT {ascent}");
        let _ = writeln!(out, "FONT_DESCENT {descent}");
        let _ = writeln!(out, "DEFAULT_CHAR {}", u32::from(' '));
        let _ = writeln!(out, "ENDPROPERTIES");
        let _ = writeln!(out, "CHARS {}", self.glyphs.len());
        for glyph in &self.glyphs {
            let (width, height) = self.size(glyph);
            let code = u32::from(glyph.ch);
            let _ = writeln!(out, "STARTCHAR uni{code:04X}");
            let _ = writeln!(out, "ENCODING {code}");
            let _ = writeln!(out, "SWIDTH {} 0", spec.advance * 1000 / cell_h);
            let _ = writeln!(out, "DWIDTH {} 0", spec.advance);
            let _ = writeln!(out, "BBX {width} {height} 0 0");
            let _ = writeln!(out, "BITMAP");
            for row in 0..height {
                let mut bits = 0u32;
                for column in 0..width.div_ceil(8) * 8 {
                    let set = column < width && self.indices[(glyph.y + row) * self.width + glyph.x + column] != 0;
                    bits = bits << 1 | u32::from(set);
                }
                let _ = writeln!(out, "{bits:0digits$X}", digits = width.div_ceil(8) * 2);
            }
            let _ = writeln!(out, "ENDCHAR");
        }
        let _ = writeln!(out, "ENDFONT");
        out
    }

    /// A self-contained C header: the glyph table and the RGBA atlas, with no includes.
    pub fn c_header(&self, row: &[u16]) -> String {
        let (name, upper) = (format!("bof3_font_{}", self.spec.name), format!("BOF3_FONT_{}", self.spec.name.to_uppercase()));
        let mut out = String::new();
        let _ = writeln!(out, "/* The Breath of Fire III {} font ({}). Generated by `bof3 assets export font`. */", self.spec.name, self.spec.source);
        let _ = writeln!(out, "#ifndef {upper}_H\n#define {upper}_H\n");
        let _ = writeln!(out, "#define {upper}_ATLAS_WIDTH {}", self.width);
        let _ = writeln!(out, "#define {upper}_ATLAS_HEIGHT {}", self.height);
        let _ = writeln!(out, "#define {upper}_LINE_HEIGHT {}", self.spec.line_height);
        let _ = writeln!(out, "#define {upper}_BASE {}", self.base());
        let _ = writeln!(out, "#define {upper}_GLYPH_COUNT {}\n", self.glyphs.len());
        let _ = writeln!(out, "/* code is the Unicode code point; x, y, w and h are the glyph's rectangle in the atlas. */");
        let _ = writeln!(out, "typedef struct {name}_glyph {{\n    unsigned int code;\n    unsigned short x, y, w, h;\n    short xoffset, yoffset, xadvance;\n}} {name}_glyph;\n");
        let _ = writeln!(out, "static const {name}_glyph {name}_glyphs[{upper}_GLYPH_COUNT] = {{");
        for glyph in &self.glyphs {
            let (width, height) = self.size(glyph);
            let _ = writeln!(out, "    {{{}, {}, {}, {width}, {height}, 0, {}, {}}},", u32::from(glyph.ch), glyph.x, glyph.y, self.yoffset(glyph), self.spec.advance);
        }
        let _ = writeln!(out, "}};\n");
        let _ = writeln!(out, "/* RGBA8, straight alpha, row by row, {upper}_ATLAS_WIDTH by {upper}_ATLAS_HEIGHT pixels. */");
        let _ = writeln!(out, "static const unsigned char {name}_atlas[{upper}_ATLAS_WIDTH * {upper}_ATLAS_HEIGHT * 4] = {{");
        for line in self.rgba(row).chunks(32) {
            let bytes: Vec<String> = line.iter().map(|byte| format!("0x{byte:02X}")).collect();
            let _ = writeln!(out, "    {},", bytes.join(","));
        }
        let _ = writeln!(out, "}};\n\n#endif");
        out
    }

    /// The game data of the face: each glyph's byte, its cell on the page and its advance.
    pub fn json(&self) -> String {
        let spec = &self.spec;
        let glyphs: Vec<Value> = self
            .glyphs
            .iter()
            .map(|glyph| {
                let mut value = json!({"byte": glyph.byte, "char": glyph.ch.to_string(), "code_point": u32::from(glyph.ch), "advance": spec.advance});
                if glyph.blank {
                    value["flags"] = json!(["space"]);
                } else {
                    value["cell"] = json!({"u": glyph.u, "v": glyph.v, "width": spec.cell.0, "height": spec.cell.1});
                    value["atlas"] = json!({"x": glyph.x, "y": glyph.y});
                }
                value
            })
            .collect();
        let face = json!({
            "face": spec.name,
            "source": spec.source,
            "page": {"depth": 4, "width": 256, "height": 256},
            "cell": {"width": spec.cell.0, "height": spec.cell.1},
            "pen": {"advance": spec.advance, "line_height": spec.line_height, "glyph_drop": spec.drop, "base": self.base()},
            "atlas": {"width": self.width, "height": self.height},
            "palette": "text palette cell (FIRST.EMI entry 8): index 0 is transparent, 16 colour words per cell",
            "glyphs": glyphs,
        });
        let mut text = serde_json::to_string_pretty(&face).unwrap_or_default();
        text.push('\n');
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page with a message-font `A` (slot 17) as two ink levels and the digit `7` of the battle digits.
    fn page() -> Sheet {
        let mut texels = vec![0u8; 256 * 256];
        let (u, v) = (17 * 8, 0x48);
        for row in 0..12 {
            texels[(v + row) * 256 + u] = 1;
            texels[(v + row) * 256 + u + 7] = 7;
        }
        for row in 0..8 {
            texels[(208 + row) * 256 + 176 + 7 * 8 + 3] = 2;
        }
        Sheet::from_texels(256, texels)
    }

    fn palette() -> [u16; 16] {
        let mut row = [0u16; 16];
        row[1] = 0x7FFF;
        row[7] = 0x001F;
        row
    }

    #[test]
    fn a_face_lists_the_glyphs_that_have_ink_and_the_space() {
        let faces = page().faces();
        let message = &faces[0];
        let chars: String = message.glyphs.iter().map(|glyph| glyph.ch).collect();
        assert_eq!(chars, " A");
        assert!(message.glyphs[0].blank);
        assert_eq!((message.glyphs[1].byte, message.glyphs[1].u, message.glyphs[1].v), (0x41, 136, 72));
        assert_eq!(faces[3].glyphs.iter().map(|glyph| glyph.ch).collect::<String>(), " 7");
        assert_eq!((message.width, message.height), (128, 16));
    }

    #[test]
    fn the_bmfont_names_each_glyph_by_code_point() {
        let text = page().faces()[0].bmfont("message.png");
        assert!(text.contains("common lineHeight=14 base=13 scaleW=128 scaleH=16"));
        assert!(text.contains("char id=32 x=0 y=0 width=0 height=0 xoffset=0 yoffset=0 xadvance=8"));
        assert!(text.contains("char id=65 x=0 y=0 width=8 height=12 xoffset=0 yoffset=1 xadvance=8 page=0 chnl=15"));
    }

    #[test]
    fn the_bdf_sets_every_inked_pixel() {
        let text = page().faces()[0].bdf();
        assert!(text.starts_with("STARTFONT 2.1\n"));
        assert!(text.contains("FONT_ASCENT 13\nFONT_DESCENT 1\n"));
        assert!(text.contains("STARTCHAR uni0041\nENCODING 65\nSWIDTH 666 0\nDWIDTH 8 0\nBBX 8 12 0 0\nBITMAP\n81\n"));
        assert!(text.contains("STARTCHAR uni0020\nENCODING 32\nSWIDTH 666 0\nDWIDTH 8 0\nBBX 0 0 0 0\nBITMAP\nENDCHAR\n"));
        assert!(text.ends_with("ENDFONT\n"));
    }

    #[test]
    fn the_atlas_takes_its_colours_from_the_palette_row() {
        let face = &page().faces()[0];
        let rgba = face.rgba(&palette());
        assert_eq!(&rgba[..4], &word_to_view(0x7FFF));
        assert_eq!(&rgba[7 * 4..8 * 4], &word_to_view(0x001F));
        assert_eq!(&rgba[8 * 4..9 * 4], &word_to_view(0));
    }

    #[test]
    fn the_header_holds_the_table_and_the_pixels() {
        let text = page().faces()[0].c_header(&palette());
        assert!(text.contains("#define BOF3_FONT_MESSAGE_GLYPH_COUNT 2"));
        assert!(text.contains("{65, 0, 0, 8, 12, 0, 1, 8},"));
        assert!(text.contains("bof3_font_message_atlas[BOF3_FONT_MESSAGE_ATLAS_WIDTH * BOF3_FONT_MESSAGE_ATLAS_HEIGHT * 4]"));
        assert!(!text.contains("#include"));
    }

    #[test]
    fn the_json_keeps_the_game_byte_and_cell() {
        let value: Value = serde_json::from_str(&page().faces()[0].json()).unwrap();
        assert_eq!(value["glyphs"][1]["byte"], 0x41);
        assert_eq!(value["glyphs"][1]["cell"]["u"], 136);
        assert_eq!(value["glyphs"][0]["flags"][0], "space");
        assert_eq!(value["pen"]["line_height"], 14);
    }
}
