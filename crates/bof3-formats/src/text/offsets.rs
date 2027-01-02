// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! The offset table shared by area messages and resource banks.

use super::tokens::Form;
use crate::error::{Error, Result};
use psx_formats::bytes::u16_le;
use std::collections::BTreeMap;

/// The messages of a table, and the slot map.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Table {
    /// Each message's bytes, in offset order.
    pub messages: Vec<Vec<u8>>,
    /// For every slot, the index of its message, or `None` for a slot past the last message.
    pub slots: Vec<Option<usize>>,
}

/// Reads a message table's table and messages.
pub fn parse(payload: &[u8]) -> Result<Table> {
    let invalid = |why: &str| Error::Import(format!("not a message table: {why}"));
    if payload.len() < 2 {
        return Err(invalid("shorter than its offset table"));
    }
    let table_len = usize::from(u16_le(payload, 0));
    if table_len < 2 || table_len % 2 != 0 || table_len > payload.len() {
        return Err(invalid("the table length is zero, odd, or longer than the table"));
    }
    let offsets: Vec<usize> = (0..table_len / 2).map(|slot| usize::from(u16_le(payload, 2 * slot))).collect();
    let mut starts = offsets.clone();
    starts.sort_unstable();
    starts.dedup();
    let end = payload.len();
    if starts.first() != Some(&table_len) || starts.last().is_some_and(|&last| last > end) {
        return Err(invalid("a slot points into the table or past the table"));
    }
    let mut messages = Vec::with_capacity(starts.len());
    let mut message_at = BTreeMap::new();
    for (index, &start) in starts.iter().enumerate().filter(|(_, start)| **start < end) {
        let stop = starts.get(index + 1).copied().unwrap_or(end);
        message_at.insert(start, messages.len());
        messages.push(payload[start..stop].to_vec());
    }
    // A slot at the end of the table has no message, so `get` gives `None` for it.
    let slots = offsets.iter().map(|offset| message_at.get(offset).copied()).collect();
    Ok(Table { messages, slots })
}

/// Lays a table out again: the table, then the messages in order. The result is the bytes [`parse`] read.
pub fn build(table: &Table) -> Result<Vec<u8>> {
    if table.slots.is_empty() {
        return Err(Error::Import("a message table has no slots".into()));
    }
    let table_len = 2 * table.slots.len();
    let mut starts = Vec::with_capacity(table.messages.len());
    let mut at = table_len;
    for (index, message) in table.messages.iter().enumerate() {
        if message.is_empty() {
            return Err(Error::Import(format!("message {index} is empty; an empty message has no offset")));
        }
        starts.push(at);
        at += message.len();
    }
    let end = at;
    if end > usize::from(u16::MAX) {
        return Err(Error::Import(format!("a table of {end} bytes is past the 64 KiB an offset can name")));
    }
    let mut out = Vec::with_capacity(end);
    for slot in &table.slots {
        let offset = match slot {
            Some(index) => *starts.get(*index).ok_or_else(|| Error::Import(format!("a slot names message {index}, and the table has {}", starts.len())))?,
            None => end,
        };
        out.extend_from_slice(&(offset as u16).to_le_bytes());
    }
    for message in &table.messages {
        out.extend_from_slice(message);
    }
    Ok(out)
}

pub(crate) fn rebuild(payload: &[u8], form: Form) -> crate::Result<Vec<u8>> {
    let mut parsed = parse(payload)?;
    for message in &mut parsed.messages {
        *message = form.encode(&form.decode(message)?)?;
    }
    build(&parsed)
}
