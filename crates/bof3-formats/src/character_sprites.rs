// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The character sprites stored as a type-1 LZ77 blob (`wiki: formats/character#container`); the
//! raw type-0 form is a row of the `sprite` module.

use bof3_emi::{TYPE_LZ77, lz77};

use crate::error::Result;
use crate::registry::{Derived, Description, Format, RoundTrip, Selector, State};

/// The LZ77-packed sprites as a format-registry row.
pub static LZ77: Description = Description {
    format: Format::CharacterSpritesLz77,
    name: "character sprites, LZ77 (type 1)",
    state: State::Specified,
    spec_state: "partial",
    codec_state: "decode-only (in the game's own decoder)",
    evidence: "src/engine/slus/LZ77_DecodeStep.c decodes 65/65; no encoder in the repo",
    extension: "lz77",
    selector: Selector::Type(TYPE_LZ77),
    round_trip: RoundTrip::None,
    derive: Some(derive),
    open: None,
    asset_type: "character-sprites",
};

/// The LZ77-decoded blob, as the game's own decoder produces it.
fn derive(_load_arg: u32, payload: &[u8]) -> Result<Vec<Derived>> {
    Ok(vec![Derived { role: "decoded", extension: "bin", data: lz77::decode(payload)? }])
}
