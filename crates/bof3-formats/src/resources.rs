// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The shared resource table (`0x8001A000`): references the text refers to
//! (`wiki: data/text#references`).

use crate::registry::{Description, EMI_EXTENSION, Format, RoundTrip, Selector, State};

/// The load address of the table.
const LOAD_ADDRESS: u32 = 0x8001_a000;

/// The table as a format-registry row.
pub static SHARED: Description = Description {
    format: Format::SharedResourceTable,
    name: "shared resource table (0x8001A000)",
    state: State::Codec,
    spec_state: "documented",
    codec_state: "decode+encode",
    evidence: "wiki: data/text#references",
    extension: EMI_EXTENSION,
    selector: Selector::Load(&[LOAD_ADDRESS]),
    round_trip: RoundTrip::Payload(round_trip),
    derive: None,
    open: None,
    asset_type: "resource-table",
};

/// The two offsets of the message and description tables relative to the payload.
pub fn offsets(payload: &[u8]) -> crate::Result<[usize; 2]> {
    let invalid = || crate::Error::Import("invalid shared text table offsets".into());
    let header = payload.get(..8).ok_or_else(invalid)?;
    let first = psx_formats::bytes::u32_le(header, 0) as usize;
    let second = psx_formats::bytes::u32_le(header, 4) as usize;
    if first != 8 || second <= first || second >= payload.len() || !second.is_multiple_of(4) {
        return Err(invalid());
    }
    Ok([first, second])
}

fn round_trip(_: &bof3_emi::Entry, payload: &[u8]) -> crate::error::Result<()> {
    let [first, second] = offsets(payload).map_err(|error| crate::error::Error::RoundTrip(error.to_string()))?;
    let mut encoded = payload[..first].to_vec();
    for section in [&payload[first..second], &payload[second..]] {
        encoded.extend(crate::text::offsets::rebuild(section, crate::text::tokens::Form::Message).map_err(|error| crate::error::Error::RoundTrip(error.to_string()))?);
    }
    crate::identity::difference(&encoded, payload)
}
