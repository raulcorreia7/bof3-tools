// SPDX-License-Identifier: LicenseRef-MITNC-1.0
//! Type-1 LZ77 payload codec.
//!
//! A type-1 EMI entry is `[u32 LE decoded size][u16 0xFFFF][control stream]`.
//! The control stream is the codec the game decompresses in
//! `src/engine/slus/LZ77_DecodeStep.c`; a frame is either a literal run or a
//! back-reference into the last [`WINDOW`] decoded bytes:
//!
//! - `ctrl & 0x10` set: literal run of `0x20 - (ctrl & 0x1F)` bytes; a count of
//!   16 adds one length byte; `0xFF` ends the stream.
//! - otherwise: distance `0x800 - (((ctrl & 0xE0) << 3) | byte)`, length
//!   `(ctrl & 0x0F) + 3`, extended by one byte when the low nibble is 15.

use crate::error::{Error, Result};

/// Distance origin used by the back-reference code.
pub const WINDOW: usize = 0x800;
const WINDOW_MASK: usize = WINDOW - 1;
/// Maximum candidate distance considered by the encoder.
const MAX_SEARCH_DISTANCE: usize = WINDOW - 1;
const HASH_BITS: usize = 15;
const HASH_SIZE: usize = 1 << HASH_BITS;
const HASH_MULTIPLIER: u32 = 0x1e35_a7bd;
const NO_POS: u32 = u32::MAX;
const DECODED_SIZE_SIZE: usize = 4;
const HEADER_MARKER_SIZE: usize = 2;
/// Payload header: `[u32 decoded size][u16 0xFFFF]`.
pub const HEADER: usize = DECODED_SIZE_SIZE + HEADER_MARKER_SIZE;
const HEADER_MARKER: u16 = 0xffff;
const END_MARKER: u8 = 0xff;
const LITERAL_CONTROL_FLAG: u8 = 0x10;
const LITERAL_COUNT_MASK: u8 = 0x1f;
const LITERAL_COUNT_BASE: usize = 0x20;
const LITERAL_EXTENDED_COUNT: usize = 16;
const BACK_REFERENCE_DISTANCE_MASK: u8 = 0xe0;
const BACK_REFERENCE_DISTANCE_SHIFT: usize = 3;
const BACK_REFERENCE_LENGTH_MASK: u8 = 0x0f;
const MAX_EXTENSION: u32 = 0xff;
/// Longest literal run: the 16 base count plus the 255-byte extension.
pub const MAX_LITERAL: u32 = LITERAL_EXTENDED_COUNT as u32 + MAX_EXTENSION;
/// Shortest back-reference; a 3-byte match still costs two bytes.
pub const MIN_MATCH: u32 = 3;
/// Longest back-reference: the base length plus the length code and extension.
pub const MAX_MATCH: u32 = MIN_MATCH + BACK_REFERENCE_LENGTH_MASK as u32 + MAX_EXTENSION;

/// Decode a type-1 payload, validating the header and the declared size.
pub fn decode(payload: &[u8]) -> Result<Vec<u8>> {
    if payload.len() < HEADER {
        return Err(Error::Lz77Truncated);
    }
    let declared = u32::from_le_bytes(payload[..DECODED_SIZE_SIZE].try_into().unwrap()) as usize;
    let marker = u16::from_le_bytes(payload[DECODED_SIZE_SIZE..HEADER].try_into().unwrap());
    if marker != HEADER_MARKER {
        return Err(Error::Lz77BadMarker(marker));
    }

    const MAX_PREALLOC: usize = 0x20_0000;
    let stream = &payload[HEADER..];
    let mut out = Vec::with_capacity(declared.min(MAX_PREALLOC));
    let mut pos = 0;
    while let Some(&ctrl) = stream.get(pos) {
        pos += 1;
        if ctrl == END_MARKER {
            break;
        }
        if ctrl & LITERAL_CONTROL_FLAG != 0 {
            let mut len = LITERAL_COUNT_BASE - (ctrl as usize & LITERAL_COUNT_MASK as usize);
            if len == LITERAL_EXTENDED_COUNT {
                len += *stream.get(pos).ok_or(Error::Lz77TruncatedStream)? as usize;
                pos += 1;
            }
            let run = stream.get(pos..pos + len).ok_or(Error::Lz77TruncatedStream)?;
            out.extend_from_slice(run);
            pos += len;
        } else {
            let low = (((ctrl & BACK_REFERENCE_DISTANCE_MASK) as usize) << BACK_REFERENCE_DISTANCE_SHIFT) | *stream.get(pos).ok_or(Error::Lz77TruncatedStream)? as usize;
            pos += 1;
            let distance = WINDOW - low;
            let length_code = ctrl & BACK_REFERENCE_LENGTH_MASK;
            let mut len = length_code as usize + MIN_MATCH as usize;
            if length_code == BACK_REFERENCE_LENGTH_MASK {
                len += *stream.get(pos).ok_or(Error::Lz77TruncatedStream)? as usize;
                pos += 1;
            }
            if distance > out.len() {
                return Err(Error::Lz77DistanceUnderflow { distance, produced: out.len() });
            }
            copy_backref(&mut out, distance, len);
        }
    }
    if out.len() != declared {
        return Err(Error::Lz77SizeMismatch { declared, decoded: out.len() });
    }
    Ok(out)
}

#[inline]
fn copy_backref(out: &mut Vec<u8>, distance: usize, len: usize) {
    out.reserve(len);
    if distance == 1 {
        let byte = out[out.len() - 1];
        out.resize(out.len() + len, byte);
        return;
    }
    if distance >= len {
        let start = out.len() - distance;
        out.extend_from_within(start..start + len);
        return;
    }
    // Overlapping copy: copy `distance` bytes, then double the span each step.
    let mut remaining = len;
    let mut span = distance;
    while remaining > 0 {
        let step = remaining.min(span);
        let start = out.len() - span;
        out.extend_from_within(start..start + step);
        remaining -= step;
        span = (span << 1).min(out.len());
    }
}

/// Search key: the first `KEY_LENGTH` input bytes at `pos`.
const KEY_LENGTH: usize = 3;

#[inline(always)]
fn key(input: &[u8], pos: usize) -> Option<u32> {
    let b = input.get(pos..pos + KEY_LENGTH)?;
    Some((b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16))
}

#[inline(always)]
fn hash_key(k: u32) -> usize {
    (k.wrapping_mul(HASH_MULTIPLIER) >> (32 - HASH_BITS)) as usize
}

#[inline(always)]
fn common_prefix_len(a: &[u8], b: &[u8], start: usize) -> usize {
    let max_len = a.len().min(b.len());
    let mut len = start;
    while len + 8 <= max_len {
        let wa = u64::from_ne_bytes(a[len..len + 8].try_into().unwrap());
        let wb = u64::from_ne_bytes(b[len..len + 8].try_into().unwrap());
        let diff = wa ^ wb;
        if diff != 0 {
            #[cfg(target_endian = "little")]
            let delta = (diff.trailing_zeros() >> 3) as usize;
            #[cfg(target_endian = "big")]
            let delta = (diff.leading_zeros() >> 3) as usize;
            return len + delta;
        }
        len += 8;
    }
    while len < max_len && a[len] == b[len] {
        len += 1;
    }
    len
}

/// One frame of a type-1 control stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Frame {
    /// Bytes this frame produces.
    pub length: u32,
    /// Back-reference distance; `None` for a literal run.
    pub distance: Option<usize>,
}

/// Split a type-1 control stream without its header into frames.
pub fn frames(stream: &[u8]) -> Vec<Frame> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(&ctrl) = stream.get(pos) {
        pos += 1;
        if ctrl == END_MARKER {
            break;
        }
        if ctrl & LITERAL_CONTROL_FLAG != 0 {
            let mut length = LITERAL_COUNT_BASE as u32 - (ctrl as u32 & LITERAL_COUNT_MASK as u32);
            if length == LITERAL_EXTENDED_COUNT as u32 {
                length += stream[pos] as u32;
                pos += 1;
            }
            pos += length as usize;
            out.push(Frame { length, distance: None });
        } else {
            let low = (((ctrl & BACK_REFERENCE_DISTANCE_MASK) as usize) << BACK_REFERENCE_DISTANCE_SHIFT) | stream[pos] as usize;
            pos += 1;
            let length_code = ctrl & BACK_REFERENCE_LENGTH_MASK;
            let mut length = length_code as u32 + MIN_MATCH;
            if length_code == BACK_REFERENCE_LENGTH_MASK {
                length += stream[pos] as u32;
                pos += 1;
            }
            out.push(Frame { length, distance: Some(WINDOW - low) });
        }
    }
    out
}

/// Stateful type-1 encoder.
///
/// Search rule: the longest match in the window wins, the nearest candidate
/// wins a length tie, and a match shorter than the one starting at the next
/// byte is deferred (lazy matching). The position is in the search structure
/// before the lookahead runs, and every consumed byte is indexed.
///
/// This is the closest measured approximation of the retail encoder, not a
/// reproduction; `wiki: formats/lz77` records the residual. The
/// 65-entry gate in `tests/lz77.rs` reports each first-token divergence.
pub struct Encoder<'a> {
    input: &'a [u8],
    head: Box<[u32; HASH_SIZE]>,
    prev: [u32; WINDOW],
    literals: Vec<u8>,
    stream: Vec<u8>,
    pos: usize,
}

impl<'a> Encoder<'a> {
    pub fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            head: vec![NO_POS; HASH_SIZE].into_boxed_slice().try_into().unwrap(),
            prev: [NO_POS; WINDOW],
            literals: Vec::with_capacity(MAX_LITERAL as usize),
            stream: Vec::with_capacity(input.len() / 2 + 16),
            pos: 0,
        }
    }

    /// Encode the whole input; call once.
    pub fn run(mut self) -> Vec<u8> {
        while self.pos < self.input.len() {
            let current = self.best(self.pos);
            let linked = self.pos;
            self.insert(linked);
            if current.0 >= MIN_MATCH && current.0 < MAX_MATCH && self.pos + 1 < self.input.len() {
                let next = self.best(self.pos + 1);
                if next.0 > current.0 {
                    self.push_literal();
                    continue;
                }
            }
            if current.0 >= MIN_MATCH {
                self.emit(current);
                continue;
            }
            self.push_literal();
        }
        self.flush_literals();
        let mut payload = Vec::with_capacity(HEADER + self.stream.len() + 1);
        payload.extend_from_slice(&(self.input.len() as u32).to_le_bytes());
        payload.extend_from_slice(&HEADER_MARKER.to_le_bytes());
        payload.extend_from_slice(&self.stream);
        payload.push(END_MARKER);
        payload
    }

    fn push_literal(&mut self) {
        self.literals.push(self.input[self.pos]);
        self.pos += 1;
        if self.literals.len() == MAX_LITERAL as usize {
            self.flush_literals();
        }
    }

    fn emit(&mut self, candidate: (u32, usize)) {
        let (length, distance) = candidate;
        self.flush_literals();
        let low = WINDOW - distance;
        let extra = length - MIN_MATCH;
        self.stream.push((((low >> BACK_REFERENCE_DISTANCE_SHIFT) as u8) & BACK_REFERENCE_DISTANCE_MASK) | extra.min(BACK_REFERENCE_LENGTH_MASK as u32) as u8);
        self.stream.push(low as u8);
        if extra >= BACK_REFERENCE_LENGTH_MASK as u32 {
            self.stream.push((extra - BACK_REFERENCE_LENGTH_MASK as u32) as u8);
        }
        // The frame start was indexed before lookahead; index the remaining bytes.
        for offset in self.pos + 1..self.pos + length as usize {
            self.insert(offset);
        }
        self.pos += length as usize;
    }

    fn flush_literals(&mut self) {
        if self.literals.is_empty() {
            return;
        }
        let length = self.literals.len();
        if length < LITERAL_EXTENDED_COUNT {
            self.stream.push(((LITERAL_COUNT_BASE - length) as u8) | LITERAL_CONTROL_FLAG);
        } else {
            self.stream.push(LITERAL_CONTROL_FLAG);
            self.stream.push((length - LITERAL_EXTENDED_COUNT) as u8);
        }
        self.stream.extend_from_slice(&self.literals);
        self.literals.clear();
    }

    #[inline(always)]
    fn insert(&mut self, pos: usize) {
        if let Some(k) = key(self.input, pos) {
            let h = hash_key(k);
            self.prev[pos & WINDOW_MASK] = self.head[h];
            self.head[h] = pos as u32;
        }
    }

    #[inline(always)]
    fn try_candidate(&self, pos: usize, candidate: usize, target: &[u8], best_len: usize) -> Option<usize> {
        if candidate >= pos {
            return None;
        }
        let max_len = target.len();
        if best_len > 0 && (best_len >= max_len || self.input[candidate + best_len] != target[best_len]) {
            return None;
        }
        if self.input[candidate] != target[0] || self.input[candidate + 1] != target[1] || self.input[candidate + 2] != target[2] {
            return None;
        }
        Some(common_prefix_len(&self.input[candidate..candidate + max_len], target, KEY_LENGTH))
    }

    #[inline(always)]
    fn end_trigram_jump(&self, pos: usize, candidate: usize, target: &[u8], best_len: usize, chain_key: u32) -> Option<(usize, u32, u32)> {
        if best_len < KEY_LENGTH || best_len >= target.len() {
            return None;
        }
        let next_shift = best_len - (KEY_LENGTH - 1);
        if candidate + next_shift > pos {
            return None;
        }
        let end_key = (target[next_shift] as u32) | ((target[next_shift + 1] as u32) << 8) | ((target[next_shift + 2] as u32) << 16);
        (end_key != chain_key).then(|| (next_shift, end_key, self.head[hash_key(end_key)]))
    }

    /// Longest match in the window, nearest distance on a length tie;
    /// `(0, 0)` when no candidate reaches [`MIN_MATCH`].
    fn best(&self, pos: usize) -> (u32, usize) {
        let Some(start_key) = key(self.input, pos) else {
            return (0, 0);
        };
        let mut cur = self.head[hash_key(start_key)];
        if cur == NO_POS {
            return (0, 0);
        }
        let max_len = (self.input.len() - pos).min(MAX_MATCH as usize);
        let oldest = pos.saturating_sub(MAX_SEARCH_DISTANCE);
        let target = &self.input[pos..pos + max_len];
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        let mut chain_shift = 0usize;
        let mut chain_key = start_key;
        let mut min_cand_limit = oldest;

        while cur != NO_POS {
            let chain_pos = cur as usize;
            if chain_pos < min_cand_limit {
                break;
            }
            cur = self.prev[chain_pos & WINDOW_MASK];
            let candidate = chain_pos - chain_shift;
            if let Some(length) = self.try_candidate(pos, candidate, target, best_len) {
                let dist = pos - candidate;
                if length > best_len || (length == best_len && dist < best_dist) {
                    best_len = length;
                    best_dist = dist;
                    if best_len == max_len {
                        break;
                    }
                }
            }
            if let Some((next_shift, end_key, head_pos)) = self.end_trigram_jump(pos, candidate, target, best_len, chain_key) {
                chain_shift = next_shift;
                chain_key = end_key;
                min_cand_limit = oldest + chain_shift;
                cur = head_pos;
            }
        }
        (best_len as u32, best_dist)
    }
}

/// Encode `input` as a type-1 payload.
pub fn encode(input: &[u8]) -> Vec<u8> {
    Encoder::new(input).run()
}
