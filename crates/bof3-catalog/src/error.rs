// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Typed errors returned by catalog ledger, edit rebuild, and span reconciliation operations.

use thiserror::Error;

/// Errors emitted by `bof3-catalog`.
#[derive(Debug, Error)]
pub enum Error {
    #[error("{archive}#{index}: {source}")]
    Entry {
        archive: String,
        index: usize,
        #[source]
        source: bof3_emi::Error,
    },
    #[error("{archive}: {source}")]
    Archive {
        archive: String,
        #[source]
        source: bof3_emi::Error,
    },
    #[error("{0}")]
    Verify(String),
}

/// Result alias using [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;
