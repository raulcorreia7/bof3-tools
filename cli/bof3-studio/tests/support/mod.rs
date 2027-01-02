// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Retail-input discovery for the editor's tests.
//!
//! `tests/retail.rs` and the unit tests in `src/` (through `main.rs`) share this module.

#![allow(dead_code)]

use std::path::PathBuf;

include!("../../../../tests-common/retail.rs");

/// A clean temporary folder for one editor test.
pub fn scratch(prefix: &str, name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("bof3-edit-{prefix}-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}
