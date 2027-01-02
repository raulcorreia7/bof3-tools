// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The crate's one error type.

use core::fmt;

#[cfg(feature = "std")]
use crate::lz77;

/// Everything a parser, codec or archive operation in this crate can report.
#[derive(Debug)]
pub enum Error {
    /// A file could not be read or written.
    #[cfg(feature = "std")]
    Io(std::io::Error),
    /// A PlayStation format inside an entry is malformed.
    Format(psx_formats::Error),
    /// The container table is malformed.
    InvalidArchive(&'static str),
    EntryOutOfRange {
        index: usize,
        count: usize,
    },
    /// The container table or a cue table is malformed.
    Container(::emi::Error),
    /// A type-1 payload is shorter than its header.
    #[cfg(feature = "std")]
    Lz77Truncated,
    /// The type-1 marker word is not `0xFFFF`.
    #[cfg(feature = "std")]
    Lz77BadMarker(u16),
    /// A type-1 control stream ended inside a frame.
    #[cfg(feature = "std")]
    Lz77TruncatedStream,
    /// A type-1 stream decoded to a different size than its header declares.
    #[cfg(feature = "std")]
    Lz77SizeMismatch {
        declared: usize,
        decoded: usize,
    },
    /// A back-reference reaches before the start of the output.
    #[cfg(feature = "std")]
    Lz77DistanceUnderflow {
        distance: usize,
        produced: usize,
    },
    /// A manifest input is unusable: an absolute or parent-relative name, an
    /// entry that is missing or not a regular file, or a name whose resolved
    /// path leaves the input folder. The message names the entry and the file.
    #[cfg(feature = "std")]
    Input(String),
    /// A game text cannot be encoded: a character or tag the encoding does not have, or an operand that does not fit.
    #[cfg(feature = "std")]
    Text(String),
    /// A transfer-queue LZSS stream does not decode: it ends early or reads a ring byte it never wrote.
    #[cfg(feature = "std")]
    Lzss(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(feature = "std")]
            Self::Io(error) => write!(f, "{error}"),
            Self::Format(error) => write!(f, "{error}"),
            Self::InvalidArchive(message) => write!(f, "invalid EMI archive: {message}"),
            Self::EntryOutOfRange { index, count } => {
                write!(f, "entry index {index} is out of range (archive has {count} entries)")
            }
            Self::Container(error) => write!(f, "{error}"),
            #[cfg(feature = "std")]
            Self::Lz77Truncated => write!(f, "payload is shorter than the {}-byte type-1 header", lz77::HEADER),
            #[cfg(feature = "std")]
            Self::Lz77BadMarker(marker) => {
                write!(f, "marker word at offset 4 is {marker:#06x}, not 0xffff")
            }
            #[cfg(feature = "std")]
            Self::Lz77TruncatedStream => f.write_str("stream ended inside a frame"),
            #[cfg(feature = "std")]
            Self::Lz77SizeMismatch { declared, decoded } => {
                write!(f, "header declares {declared} bytes, stream decoded {decoded}")
            }
            #[cfg(feature = "std")]
            Self::Lz77DistanceUnderflow { distance, produced } => {
                write!(f, "distance {distance} needs {produced} produced bytes")
            }
            #[cfg(feature = "std")]
            Self::Input(message) => write!(f, "{message}"),
            #[cfg(feature = "std")]
            Self::Text(message) => write!(f, "{message}"),
            #[cfg(feature = "std")]
            Self::Lzss(message) => write!(f, "LZSS stream: {message}"),
        }
    }
}

#[cfg(feature = "std")]
impl core::error::Error for Error {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Format(error) => Some(error),
            Self::Container(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(not(feature = "std"))]
impl core::error::Error for Error {}

#[cfg(feature = "std")]
impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<psx_formats::Error> for Error {
    fn from(error: psx_formats::Error) -> Self {
        Self::Format(error)
    }
}

impl From<::emi::Error> for Error {
    fn from(error: ::emi::Error) -> Self {
        Self::Container(error)
    }
}

/// The crate's result type.
pub type Result<T, E = Error> = core::result::Result<T, E>;
