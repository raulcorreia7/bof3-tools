// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Shared output folders for the integration tests.

#![allow(dead_code)]

use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};

include!("../../../../tests-common/output.rs");

/// A folder for a tree of retail files. It is emptied when the test starts and removed when
/// the test ends, so a run keeps no copy of the disc.
pub struct Scratch(PathBuf);

/// An empty `target/tmp/<test>` that the returned value removes on drop.
pub fn scratch_dir(test: &str) -> Scratch {
    Scratch(out_dir(test))
}

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

include!("../../../../tests-common/retail.rs");
