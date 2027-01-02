// SPDX-License-Identifier: MIT
//! PlayStation ADPCM: the 16-byte SPU block and the CD-ROM XA predictor.
//!
//! Sources: psx-spx "SPU ADPCM Samples" (block layout, flag bits, "same
//! algorithm as XA-ADPCM") and "CDROM XA Audio ADPCM Compression" (filter
//! tables, shift rule, `(old*f0 + older*f1 + 32) / 64`).

use alloc::vec::Vec;

/// Bytes in one SPU ADPCM block (psx-spx, SPU ADPCM Samples).
pub const BLOCK_BYTES: usize = 16;
/// Samples one block decodes to.
pub const BLOCK_SAMPLES: usize = 28;

/// Block flag bit 0: loop end (set ENDX, jump to the repeat address).
pub const FLAG_END: u8 = 0x01;
/// Block flag bit 1: with `FLAG_END`, repeat instead of muting.
pub const FLAG_REPEAT: u8 = 0x02;
/// Block flag bit 2: loop start (copy the current address to the repeat address).
pub const FLAG_LOOP_START: u8 = 0x04;

/// Filter coefficients applied to the previous sample (psx-spx, XA-ADPCM `pos` table).
pub const FILTER_POS: [i32; 5] = [0, 60, 115, 98, 122];
/// Filter coefficients applied to the sample before that (psx-spx, XA-ADPCM `neg` table).
pub const FILTER_NEG: [i32; 5] = [0, 0, -52, -55, -60];

/// Highest shift value that is not reserved; 13..=15 act as [`RESERVED_SHIFT`].
const MAX_SHIFT: u8 = 12;
/// Shift used for the reserved values 13..=15 (psx-spx: "Same as 9").
const RESERVED_SHIFT: u8 = 9;
/// Fractional bits of the filter coefficients: they are 1/64 steps.
const COEFFICIENT_BITS: u32 = 6;
/// Rounding term of the XA predictor, half of 1/64 (psx-spx: `+32`).
const XA_ROUNDING: i32 = 32;
/// Nibbles are left-aligned to bit 15 before the shift (psx-spx: "left-shifting them by 12").
const NIBBLE_ALIGN: u32 = 12;

/// The two previous output samples of a decode chain.
///
/// # Examples
///
/// A chain starts silent; each decoded sample becomes `prev1`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// Most recent sample.
    pub prev1: i16,
    /// The sample before `prev1`.
    pub prev2: i16,
}

/// How the prediction term is rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// SPU voices: each term is shifted right on its own, no rounding.
    TruncateEachTerm,
    /// CD-ROM XA: the two terms are summed, `+32`, then shifted.
    RoundSum,
}

#[inline(always)]
fn clamp16(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// Decode one 4-bit `nibble` with the given `shift` and `filter` (0..=4).
///
/// `shift` above 12 acts as 9. The caller guarantees `filter <= 4`.
#[must_use]
#[inline(always)]
pub fn step(nibble: u8, shift: u8, filter: usize, state: &mut State, rounding: Rounding) -> i16 {
    let shift = if shift > MAX_SHIFT { RESERVED_SHIFT } else { shift };
    let raw = (i32::from(nibble & 0x0F) << NIBBLE_ALIGN) as i16;
    let mut sample = i32::from(raw >> shift);
    let p1 = i32::from(state.prev1);
    let p2 = i32::from(state.prev2);
    match rounding {
        Rounding::TruncateEachTerm => {
            sample += (p1 * FILTER_POS[filter]) >> COEFFICIENT_BITS;
            sample += (p2 * FILTER_NEG[filter]) >> COEFFICIENT_BITS;
        }
        Rounding::RoundSum => {
            sample += (p1 * FILTER_POS[filter] + p2 * FILTER_NEG[filter] + XA_ROUNDING) >> COEFFICIENT_BITS;
        }
    }
    let out = clamp16(sample);
    state.prev2 = state.prev1;
    state.prev1 = out;
    out
}

/// Decode one 16-byte SPU block into 28 samples, advancing `state`.
///
/// Byte 0 holds shift (low nibble) and filter (high nibble; above 4 acts as 0),
/// byte 1 the flags, bytes 2..16 the nibbles, low nibble first.
pub fn decode_block(block: &[u8; BLOCK_BYTES], out: &mut [i16; BLOCK_SAMPLES], state: &mut State) {
    let raw_shift = block[0] & 0x0F;
    let shift = if raw_shift > MAX_SHIFT { RESERVED_SHIFT } else { raw_shift };
    let raw_filter = usize::from(block[0] >> 4);
    let filter = if raw_filter > 4 { 0 } else { raw_filter };
    let f0 = FILTER_POS[filter];
    let f1 = FILTER_NEG[filter];
    let mut p1 = i32::from(state.prev1);
    let mut p2 = i32::from(state.prev2);
    let payload = &block[2..BLOCK_BYTES];
    if filter == 0 {
        for (pair, &byte) in payload.iter().enumerate() {
            let lo = ((i32::from(byte & 0x0F) << NIBBLE_ALIGN) as i16) >> shift;
            let hi = ((i32::from(byte >> 4) << NIBBLE_ALIGN) as i16) >> shift;
            out[pair * 2] = lo;
            out[pair * 2 + 1] = hi;
        }
        state.prev2 = out[BLOCK_SAMPLES - 2];
        state.prev1 = out[BLOCK_SAMPLES - 1];
        return;
    }
    for (pair, &byte) in payload.iter().enumerate() {
        let lo_raw = ((i32::from(byte & 0x0F) << NIBBLE_ALIGN) as i16) >> shift;
        let s0 = clamp16(i32::from(lo_raw) + ((p1 * f0) >> COEFFICIENT_BITS) + ((p2 * f1) >> COEFFICIENT_BITS));
        p2 = p1;
        p1 = i32::from(s0);
        out[pair * 2] = s0;

        let hi_raw = ((i32::from(byte >> 4) << NIBBLE_ALIGN) as i16) >> shift;
        let s1 = clamp16(i32::from(hi_raw) + ((p1 * f0) >> COEFFICIENT_BITS) + ((p2 * f1) >> COEFFICIENT_BITS));
        p2 = p1;
        p1 = i32::from(s1);
        out[pair * 2 + 1] = s1;
    }
    state.prev2 = p2 as i16;
    state.prev1 = p1 as i16;
}

/// Largest magnitude a nibble holds: a nibble is two's complement, -8 to 7.
const NIBBLE_LOW: i32 = -8;
const NIBBLE_HIGH: i32 = 7;

/// The nibble that decodes nearest `target`, with the sample it decodes to.
#[inline(always)]
fn nearest(target: i16, inv_shift: u32, prediction: i32) -> (i32, i16) {
    let target_i = i32::from(target);
    // Arithmetic right shift equals Euclidean division for positive power-of-two `1 << inv_shift`.
    let below = (target_i - prediction) >> inv_shift;
    let n0 = below.clamp(NIBBLE_LOW, NIBBLE_HIGH);
    let s0 = clamp16((n0 << inv_shift) + prediction);
    let n1 = (below + 1).clamp(NIBBLE_LOW, NIBBLE_HIGH);
    if n1 == n0 {
        return (n0, s0);
    }
    let s1 = clamp16((n1 << inv_shift) + prediction);
    let e0 = (i32::from(s0) - target_i).abs();
    let e1 = (i32::from(s1) - target_i).abs();
    if e1 < e0 { (n1, s1) } else { (n0, s0) }
}

/// Quantizes one block for `(filter, shift)` from `state`. When `EXACT` is true, aborts on the
/// first mismatched sample; otherwise aborts once squared error reaches `error_limit`.
#[inline]
fn quantize<const EXACT: bool>(samples: &[i16; BLOCK_SAMPLES], state: State, choice: (usize, u8), error_limit: i64, nibbles: &mut [u8; BLOCK_SAMPLES]) -> Option<(i64, State)> {
    let (filter, shift) = choice;
    let inv_shift = NIBBLE_ALIGN - u32::from(shift);
    let f0 = FILTER_POS[filter];
    let f1 = FILTER_NEG[filter];
    let mut p1 = i32::from(state.prev1);
    let mut p2 = i32::from(state.prev2);
    let mut error = 0i64;
    for (index, &target) in samples.iter().enumerate() {
        let pred = ((p1 * f0) >> COEFFICIENT_BITS) + ((p2 * f1) >> COEFFICIENT_BITS);
        let (n, decoded) = nearest(target, inv_shift, pred);
        if EXACT {
            if decoded != target {
                return None;
            }
        } else {
            let diff = i64::from(decoded) - i64::from(target);
            error += diff * diff;
            if error >= error_limit {
                return None;
            }
        }
        nibbles[index] = (n & 0x0F) as u8;
        p2 = p1;
        p1 = i32::from(decoded);
    }
    Some((error, State { prev1: p1 as i16, prev2: p2 as i16 }))
}

fn pack_block(filter: usize, shift: u8, nibbles: &[u8; BLOCK_SAMPLES]) -> [u8; BLOCK_BYTES] {
    let mut bytes = [0u8; BLOCK_BYTES];
    bytes[0] = ((filter as u8) << 4) | shift;
    for pair in 0..(BLOCK_SAMPLES / 2) {
        bytes[2 + pair] = nibbles[pair * 2] | (nibbles[pair * 2 + 1] << 4);
    }
    bytes
}

/// Encodes 28 samples as one SPU block and advances `state` by the samples the decoder produces from it.
///
/// The block takes the first filter and shift that decode every sample exactly. A block that no filter and
/// shift reproduces takes the one with the least squared error. Byte 1, the flags, is left zero.
pub fn encode_block(samples: &[i16; BLOCK_SAMPLES], state: &mut State) -> [u8; BLOCK_BYTES] {
    let mut cand_nibbles = [0u8; BLOCK_SAMPLES];
    for filter in 0..FILTER_POS.len() {
        for shift in 0..=MAX_SHIFT {
            if let Some((_, next_state)) = quantize::<true>(samples, *state, (filter, shift), 1, &mut cand_nibbles) {
                *state = next_state;
                return pack_block(filter, shift, &cand_nibbles);
            }
        }
    }

    let mut best_error = i64::MAX;
    let mut best_choice = (0usize, 0u8);
    let mut best_state = *state;
    let mut best_nibbles = [0u8; BLOCK_SAMPLES];
    for filter in 0..FILTER_POS.len() {
        for shift in 0..=MAX_SHIFT {
            if let Some((err, next_state)) = quantize::<false>(samples, *state, (filter, shift), best_error, &mut cand_nibbles) {
                best_error = err;
                best_choice = (filter, shift);
                best_state = next_state;
                best_nibbles = cand_nibbles;
            }
        }
    }
    *state = best_state;
    pack_block(best_choice.0, best_choice.1, &best_nibbles)
}

/// Encodes PCM as SPU blocks, padding the last block with zeros. The last block carries [`FLAG_END`]; loop
/// flags are not set. [`decode_stream`] reads the result back.
pub fn encode_stream(samples: &[i16]) -> Vec<u8> {
    let mut state = State::default();
    let mut bytes = Vec::with_capacity(samples.len().div_ceil(BLOCK_SAMPLES) * BLOCK_BYTES);
    for chunk in samples.chunks(BLOCK_SAMPLES) {
        let mut block = [0i16; BLOCK_SAMPLES];
        block[..chunk.len()].copy_from_slice(chunk);
        bytes.extend_from_slice(&encode_block(&block, &mut state));
    }
    if let Some(last) = bytes.len().checked_sub(BLOCK_BYTES) {
        bytes[last + 1] = FLAG_END;
    }
    bytes
}

/// Decodes a whole SPU stream to PCM, 28 samples per block. A trailing partial block is ignored.
pub fn decode_stream(bytes: &[u8]) -> Vec<i16> {
    let mut state = State::default();
    let mut pcm = Vec::with_capacity(bytes.len() / BLOCK_BYTES * BLOCK_SAMPLES);
    for block in bytes.as_chunks::<BLOCK_BYTES>().0 {
        let mut out = [0i16; BLOCK_SAMPLES];
        decode_block(block, &mut out, &mut state);
        pcm.extend_from_slice(&out);
    }
    pcm
}

#[cfg(test)]
mod encode_tests {
    use super::*;

    /// A stream whose blocks are arbitrary, so the decoded PCM is an ADPCM image.
    fn arbitrary_stream(blocks: usize) -> Vec<u8> {
        (0..blocks * BLOCK_BYTES).map(|index| (index as u32).wrapping_mul(2_654_435_761).to_le_bytes()[3]).collect()
    }

    #[test]
    fn decoded_adpcm_encodes_back_to_the_same_pcm() {
        let stream = arbitrary_stream(200);
        let pcm = decode_stream(&stream);
        let again = encode_stream(&pcm);
        assert_eq!(decode_stream(&again), pcm);
    }

    #[test]
    fn arbitrary_pcm_takes_a_stable_second_round_trip() {
        let pcm: Vec<i16> = (0..1000).map(|index| ((index as f64 * 0.07).sin() * 20_000.0) as i16).collect();
        let first = decode_stream(&encode_stream(&pcm));
        let second = decode_stream(&encode_stream(&first));
        assert_eq!(second, first);
        assert_eq!(first.len(), pcm.len().div_ceil(BLOCK_SAMPLES) * BLOCK_SAMPLES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Golden vector for the filter path: shift 8, filter 1 (60/64 of the last sample).
    #[test]
    fn filter_one_golden_vector() {
        let mut block = [0u8; BLOCK_BYTES];
        block[0] = 0x18; // shift 8, filter 1
        block[2] = 0x77; // 7, 7
        block[3] = 0x00;
        let mut out = [0i16; BLOCK_SAMPLES];
        decode_block(&block, &mut out, &mut State::default());
        // 7 << 12 >> 8 = 112; then 112 + (112*60 >> 6) = 217; then 0 + (217*60 >> 6) = 203.
        assert_eq!(&out[..3], &[112, 217, 203]);
    }
}
