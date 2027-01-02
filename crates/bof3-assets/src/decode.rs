// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The files a format's decoder adds to the stored bytes of an asset.

use bof3_formats::Format;

pub use bof3_formats::registry::Derived;

/// The files a format's decoder adds to the stored bytes.
pub fn derive(format: Format, load_arg: u32, payload: &[u8]) -> bof3_formats::Result<Vec<Derived>> {
    match format.describe().derive {
        Some(derive) => derive(load_arg, payload),
        None => Ok(Vec::new()),
    }
}
