// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Typed errors returned by `bof3` CLI subcommands.

use thiserror::Error;

/// Unified error type across `bof3` subcommands.
#[derive(Debug, Error)]
pub(crate) enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    TomlDe(#[from] toml::de::Error),
    #[error(transparent)]
    TomlSer(#[from] toml::ser::Error),
    #[error(transparent)]
    Utf8(#[from] std::str::Utf8Error),
    #[error(transparent)]
    Zip(#[from] bof3_emi::stored_zip::Error),
    #[error(transparent)]
    Emi(#[from] bof3_emi::Error),
    #[error(transparent)]
    Container(#[from] bof3_emi::ContainerError),
    #[error(transparent)]
    Disc(#[from] bof3_emi::disc::Error),
    #[error(transparent)]
    Cd(#[from] psx_cd::Error),
    #[cfg(feature = "assets")]
    #[error(transparent)]
    Formats(#[from] bof3_formats::Error),
    #[cfg(feature = "assets")]
    #[error(transparent)]
    Assets(#[from] bof3_assets::Error),
    #[error("{0}")]
    Invalid(String),
}

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;
