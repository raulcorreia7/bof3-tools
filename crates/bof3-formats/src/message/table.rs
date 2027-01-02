// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Message tables: a `u16` offset table, then the messages it points at.
//!
//! `offset[0]` is the table's length in bytes, so the table holds `offset[0] / 2` slots. A slot holds the offset of
//! its message, and a message runs to the next distinct offset. The slots past the last message point at the end of
//! the table. The table is the table, then the messages in offset order, so the messages and the slot map rebuild it
//! exactly. [`parse`] refuses a layout that this rule does not describe.

pub use crate::text::offsets::{Table, build, parse};

use psx_formats::bytes::u16_le;
use serde::{Deserialize, Serialize};

use bof3_emi::text::codec::{self, Encoding};

use crate::error::{Error, Result};
use crate::text::source::{Origin, Payload};

/// One exported message: its place, the slots that reach it, its bytes and its text.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Message {
    #[serde(flatten)]
    pub origin: Origin,
    /// A stable id: `message[<first slot>]`.
    pub id: String,
    /// Every slot that points at this message, lowest first.
    #[serde(default)]
    pub slots: Vec<usize>,
    /// Message length in bytes.
    pub length: usize,
    /// The stored bytes, as hex.
    #[serde(default)]
    pub bytes: String,
    /// The decoded text.
    pub text: String,
    /// How the message was found: `table header`.
    #[serde(default)]
    pub found: String,
    /// The string's type: `message`.
    #[serde(default)]
    pub string_type: String,
}

/// The JSON form: the payload size, one row per message, and the slot map. A slot is `null` when it
/// points past the last message.
#[derive(Debug, Deserialize, Serialize)]
struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<usize>,
    messages: Vec<WireMessage>,
    slots: Vec<Option<usize>>,
}

/// A message row, or a bare string from an older export.
#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum WireMessage {
    Text(String),
    Row(Box<Message>),
}

impl WireMessage {
    fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Row(row) => &row.text,
        }
    }
}

/// The most bytes a table may hold: it loads at `0x8001_0000` and the resource table starts at `0x8001_A000`
/// (`Message_GetText (exe/slus_004_22@0x801502D0)` reads the table and the table from those addresses), so the
/// table has `0xA000` bytes before it runs into the table.
pub const LIMIT: usize = 0xA000;

/// [`build`], refusing a table that no longer fits the space the game gives it, with the reason.
pub fn build_within_limit(table: &Table) -> Result<Vec<u8>> {
    let bytes = build(table)?;
    if bytes.len() > LIMIT {
        return Err(Error::Import(format!(
            "the table would be {} bytes, {} past the {LIMIT} bytes between its load address 0x80010000 and the \
             resource table at 0x8001A000",
            bytes.len(),
            bytes.len() - LIMIT
        )));
    }
    Ok(bytes)
}

/// The table as JSON: each message decoded with its control codes kept, and the slot map. Refuses a table that
/// [`build`] would not lay out to the same bytes.
pub fn export(payload: &[u8]) -> Result<Vec<u8>> {
    export_counted(payload, None).map(|(json, _, _)| json)
}

/// The table as JSON, how many messages it lists, and the rows it wrote.
pub fn export_counted(payload: &[u8], source: Option<&Payload>) -> Result<(Vec<u8>, usize, Vec<Message>)> {
    let table = parse(payload)?;
    if build(&table)? != payload {
        return Err(Error::Import("the table does not lay out to its own bytes; it is not exported".into()));
    }
    let table_len = usize::from(u16_le(payload, 0));
    let mut starts: Vec<usize> = (0..table_len / 2).map(|slot| usize::from(u16_le(payload, 2 * slot))).collect();
    starts.sort_unstable();
    starts.dedup();
    starts.retain(|&start| start < payload.len());
    let mut rows = Vec::with_capacity(table.messages.len());
    for (index, raw) in table.messages.iter().enumerate() {
        let start = starts[index];
        let slots: Vec<usize> = table.slots.iter().enumerate().filter_map(|(slot, at)| (*at == Some(index)).then_some(slot)).collect();
        let id = match slots.first() {
            Some(slot) => format!("message[{slot}]"),
            None => "message[?]".to_string(),
        };
        rows.push(Message {
            origin: source.map_or_else(|| Origin::plain(start), |source| source.origin(start)),
            id,
            slots,
            length: raw.len(),
            bytes: hex(raw),
            text: codec::decode(Encoding::Message, raw),
            found: "table header".into(),
            string_type: "message".into(),
        });
    }
    let document = Document { size: Some(payload.len()), messages: rows.iter().cloned().map(|row| WireMessage::Row(Box::new(row))).collect(), slots: table.slots };
    let count = rows.len();
    Ok((serde_json::to_vec_pretty(&document).expect("a message table serializes"), count, rows))
}

/// The table bytes that a JSON document from [`export`] stands for, with each message encoded again.
pub fn import(json: &[u8]) -> Result<Vec<u8>> {
    let document: Document = serde_json::from_slice(json).map_err(|error| Error::Import(format!("the message table JSON does not read: {error}")))?;
    let mut messages = Vec::with_capacity(document.messages.len());
    for (index, message) in document.messages.iter().enumerate() {
        let bytes = codec::encode(Encoding::Message, message.text()).map_err(|error| Error::Import(format!("message {index}: {error}")))?;
        messages.push(bytes);
    }
    build(&Table { messages, slots: document.slots })
}

/// The bytes as lowercase hex.
fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}
