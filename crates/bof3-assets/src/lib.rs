// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Extracts every game asset from the Breath of Fire III disc.
//!
//! [`extract::run`] reads the disc through `psx-cd`, classifies each file and
//! each EMI slot with `bof3-emi`, and writes one tree of assets plus
//! `assets.jsonl`. [`types`] lists the types, [`report`] the table and summary,
//! [`bof3_formats::map::terrain`] the area meshes, [`bof3_formats::gltf`] the binary glTF writer, [`tables`] the
//! fixed data tables, [`text`] the game's text (the codec, the message tables and the
//! strings of the extracted disc), [`sprites`] the character sprites' palettes,
//! and [`disc`] the patched disc image, whose writer is `psx_cd::patch`.

pub mod codec;
pub mod cook;
pub mod coverage;
pub mod decode;
pub mod disc;
pub mod error;
pub mod extract;
pub mod import;
pub mod report;
pub mod sound;
pub mod sprites;
pub mod tables;
pub mod text;
pub mod types;

pub use error::{Error, Result};
