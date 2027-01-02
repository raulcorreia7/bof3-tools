// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The game's text as the format modules share it: where the strings sit in a payload, the strings
//! of a payload as JSON, the strings a documented table places, and the source of a string.
//!
//! The byte encodings themselves are `bof3_emi::text::codec`, a primitive the game tables and
//! enemy records share. A message table is the `message` module; any other payload goes through
//! [`strings`]. [`discover`] holds the scan rules (`wiki: data/text`).

pub mod check;
pub mod discover;
pub mod font;
pub mod fonts;
pub mod known;
pub mod layout;
pub(crate) mod offsets;
pub mod render;
pub mod source;
pub mod strings;
pub mod tokens;

/// Serializes an inline fixed-width game name as its decoded text.
pub(crate) fn serialize_name<const N: usize, S: serde::Serializer>(name: &[u8; N], serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(&bof3_emi::text::codec::name_text(name))
}

/// Deserializes a fixed-width inline game name from its JSON text.
pub(crate) fn deserialize_name<'de, const N: usize, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<[u8; N], D::Error> {
    let text = <String as serde::Deserialize>::deserialize(deserializer)?;
    let bytes = bof3_emi::text::codec::name_field(&text, N).map_err(<D::Error as serde::de::Error>::custom)?;
    Ok(bytes.try_into().expect("a name field has its fixed width"))
}
