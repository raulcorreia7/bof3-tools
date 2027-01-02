// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Typed errors returned across `bof3-studio-core`.

use thiserror::Error;

/// Domain error returned by headless Studio subsystems and `EngineHost` backends.
#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    TomlDe(#[from] toml::de::Error),
    #[error(transparent)]
    TomlSer(#[from] toml::ser::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error(transparent)]
    Zip(#[from] bof3_emi::stored_zip::Error),
    #[error(transparent)]
    Emi(#[from] bof3_emi::Error),
    #[error(transparent)]
    Catalog(#[from] bof3_catalog::Error),
    #[error(transparent)]
    Formats(#[from] bof3_formats::Error),
    #[cfg(feature = "editor-ffi")]
    #[error(transparent)]
    EditorFfi(#[from] bof3_openbof_ffi::editor_host::Error),
    #[error("{0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("lock poisoned: {0}")]
    LockPoisoned(&'static str),
    #[error("engine host: {0}")]
    EngineHost(String),
}

/// Result alias using [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;
