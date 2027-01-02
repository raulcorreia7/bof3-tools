// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The type-8 cue table: one record per sound cue of a bank
//! (`wiki: formats/audio#emi-type-8-cue-records`). The records are read by the `emi` crate, which
//! the audio library also uses; this module binds them to the registry.

use bof3_emi::cue::Table;
use bof3_emi::{Entry, TYPE_CUE};

use crate::error::Result;
use crate::identity::difference;
use crate::registry::{Derived, Description, Format, RoundTrip, Selector, State};

/// The table as a format-registry row.
pub static TABLE: Description = Description {
    format: Format::CueTable,
    name: "type-8 cue records (type 8)",
    state: State::Codec,
    spec_state: "documented",
    codec_state: "decode+encode",
    evidence: "wiki: formats/audio#emi-type-8-cue-records",
    extension: "emi8",
    selector: Selector::Type(TYPE_CUE),
    round_trip: RoundTrip::Payload(round_trip),
    derive: Some(derive),
    open: None,
    asset_type: "audio-cues",
};

/// Decodes the table and encodes it again; `Err` names the first difference.
fn round_trip(_entry: &Entry, payload: &[u8]) -> crate::error::Result<()> {
    let table = Table::decode(payload).map_err(|error| crate::error::Error::RoundTrip(error.to_string()))?;
    difference(&table.encode(), payload)
}

/// The cue records as JSON. The record is `EmiCue` in `decomp/include/audio/cue.h`, the one C
/// definition of a cue record; its format is `wiki: formats/audio#emi-type-8-cue-records`.
fn derive(_load_arg: u32, payload: &[u8]) -> Result<Vec<Derived>> {
    let data = Table::decode(payload).map_err(bof3_emi::Error::from)?.json().into_bytes();
    Ok(vec![Derived { role: "json", extension: "json", data }])
}
