// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The identity check every codec is held to: encoding what was decoded gives the stored bytes.

use bof3_emi::verify::first_difference;

use crate::error::{Error, Result};

/// `Err` with the first difference when a codec's output is not its input.
pub fn difference(encoded: &[u8], payload: &[u8]) -> Result<()> {
    match first_difference(encoded, payload) {
        None => Ok(()),
        Some(offset) => Err(Error::RoundTrip(format!(
            "the encoded payload is not the payload ({} bytes against {}, first difference at \
             0x{offset:X})",
            encoded.len(),
            payload.len()
        ))),
    }
}
