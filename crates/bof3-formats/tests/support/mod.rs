// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Retail-archive discovery for the integration tests.
//!
//! Each integration test compiles its own copy of this module and uses a subset of it.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Appends every `.EMI` container under `root` to `found`, through subdirectories.
pub fn collect_archives(root: &Path, found: &mut Vec<PathBuf>) {
    found.extend(bof3_emi::archives_under(root));
}

include!("../../../../tests-common/output.rs");

include!("../../../../tests-common/retail.rs");
