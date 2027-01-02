// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The area message table (`0x80010000`): the strings a scene shows (`wiki: formats/area`).

pub mod po;
pub mod table;

use crate::registry::{Description, EMI_EXTENSION, Format, RoundTrip, Selector, State};
use crate::text::tokens::Form;

/// The load address of the table.
const LOAD_ADDRESS: u32 = 0x8001_0000;

/// The table as a format-registry row.
pub static TABLE: Description = Description {
    format: Format::AreaMessageTable,
    name: "area message table (0x80010000)",
    state: State::Codec,
    spec_state: "documented",
    codec_state: "decode+encode",
    evidence: "wiki: formats/area (`0x80010000`)",
    extension: EMI_EXTENSION,
    selector: Selector::Load(&[LOAD_ADDRESS]),
    round_trip: RoundTrip::Payload(round_trip),
    derive: None,
    open: None,
    asset_type: "area-message",
};

fn round_trip(_: &bof3_emi::Entry, payload: &[u8]) -> crate::error::Result<()> {
    let encoded = crate::text::offsets::rebuild(payload, Form::Dialogue).map_err(|error| crate::error::Error::RoundTrip(error.to_string()))?;
    crate::identity::difference(&encoded, payload)
}
