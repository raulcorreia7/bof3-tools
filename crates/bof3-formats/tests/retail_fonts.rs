// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The exported faces against the retail font page: every atlas glyph is the cell the game draws for its byte.

mod support;

use bof3_emi::Archive;
use bof3_formats::text::font::{Font, message_cell};
use bof3_formats::text::fonts::{PALETTE_CELL, Sheet};
use psx_formats::gfx::clut::word_to_view;

#[test]
fn every_message_glyph_is_the_cell_the_game_draws() {
    let Some(root) = support::retail_root() else { return };
    let bytes = std::fs::read(root.join("ETC/FIRST.EMI")).expect("FIRST.EMI");
    let archive = Archive::parse(&bytes).expect("archive");
    let payload = |index: usize| archive.payload(&bytes, index).expect("payload").to_vec();
    let (sheet, text, frame) = (payload(3), payload(8), payload(9));
    let load_arg = archive.entries()[3].ram_ptr;
    let font = Font::new(&sheet, load_arg, &text, &frame).expect("the font decodes");
    let faces = Sheet::new(&sheet, load_arg).expect("the page decodes").faces();
    let row: Vec<u16> = text.as_chunks::<2>().0.iter().take(PALETTE_CELL).map(|pair| u16::from_le_bytes(*pair)).collect();
    let message = &faces[0];
    let rgba = message.rgba(&row);
    let mut drawn = 0;
    for glyph in message.glyphs.iter().filter(|glyph| !glyph.blank) {
        let (u, v) = message_cell(glyph.byte);
        assert_eq!((glyph.u, glyph.v), (u, v), "byte {:#04x}", glyph.byte);
        for y in 0..12 {
            for x in 0..8 {
                let expected = word_to_view(font.text_word(0, font.texel(u + x, v + y)));
                let at = ((glyph.y + y) * message.width + glyph.x + x) * 4;
                assert_eq!(rgba[at..at + 4], expected, "byte {:#04x} at ({x}, {y})", glyph.byte);
            }
        }
        drawn += 1;
    }
    assert_eq!(drawn, 73);
    assert_eq!(message.glyphs.len(), 74);
    assert_eq!(faces[1].glyphs.len(), 72);
    assert_eq!(faces[2].glyphs.len(), 46);
    assert_eq!(faces[3].glyphs.len(), 11);
}
