// SPDX-License-Identifier: MIT
//! PlayStation 128 KiB memory card images and the BIOS backup-unit filesystem
//! (psx-spx "Memory Card Data Format", "BIOS File Functions", "BIOS Memory Card Functions").

use std::fmt;

/// Bytes on one PlayStation memory card (16 blocks of 8 KiB).
pub const CARD_SIZE: usize = 128 * 1024;
/// Bytes in one memory card sector (frame).
pub const SECTOR_SIZE: usize = 128;
/// Sectors on one memory card.
pub const SECTOR_COUNT: usize = CARD_SIZE / SECTOR_SIZE;
/// Bytes in one save block (64 sectors).
pub const BLOCK_SIZE: usize = 8 * 1024;
/// Usable save blocks on one memory card (blocks 1 through 15).
pub const SLOT_COUNT: usize = 15;
/// Memory card controller ports (`bu00:` and `bu10:`).
pub const PORT_COUNT: usize = 2;

/// Hardware memory card event class (`HwCARD`).
pub(crate) const HW_CARD: u32 = 0xF000_0011;
/// Software memory card event class (`SwCARD`).
pub(crate) const SW_CARD: u32 = 0xF400_0001;
/// End of I/O (`EvSpIOE`).
pub(crate) const EV_SP_IOE: u32 = 0x0004;
/// No card / timeout (`EvSpTIMOUT`).
pub(crate) const EV_SP_TIMOUT: u32 = 0x0100;
/// New or unformatted card (`EvSpNEW`).
pub(crate) const EV_SP_NEW: u32 = 0x2000;

const BLOCK_STATE_FIRST: u32 = 0x51;
const BLOCK_STATE_MID: u32 = 0x52;
const BLOCK_STATE_LAST: u32 = 0x53;
const BLOCK_STATE_FREE: u32 = 0xA0;
const BLOCK_STATE_MASK: u32 = 0xF0;
const NEXT_BLOCK_END: u16 = 0xFFFF;

const BROKEN_FRAMES_BEGIN: usize = 16;
const BROKEN_FRAMES_END: usize = 36;
const TEST_SECTOR_FRAME: usize = 63;
const DIR_NAME_OFFSET: usize = 0x0A;
const DIR_NAME_CAPACITY: usize = 20;
const MAX_FILENAME_LEN: usize = 19;

const FLAG_CREAT: u32 = 0x0200;
const FLAG_TRUNC: u32 = 0x0400;
const FLAG_ASYNC: u32 = 0x8000;

const MAX_OPEN_FILES: usize = 16;
const FD_BASE: u32 = 2;

/// XOR checksum over bytes `0..127` of a 128-byte memory card frame (psx-spx "Memory Card Data Format").
#[must_use]
pub fn frame_checksum(frame: &[u8; SECTOR_SIZE]) -> u8 {
    frame[..SECTOR_SIZE - 1].iter().fold(0u8, |acc, &byte| acc ^ byte)
}

/// Whether sector 0 starts with `"MC"` and carries a valid XOR checksum.
#[must_use]
pub fn verify_header(image: &[u8; CARD_SIZE]) -> bool {
    let header: &[u8; SECTOR_SIZE] = image[..SECTOR_SIZE].try_into().expect("sector 0 is 128 bytes");
    header[0] == b'M' && header[1] == b'C' && header[SECTOR_SIZE - 1] == frame_checksum(header)
}

/// Formats `image` as an empty 128 KiB PlayStation memory card.
pub fn format_image(image: &mut [u8; CARD_SIZE]) {
    image.fill(0);
    {
        let header = frame_mut(image, 0);
        header[0] = b'M';
        header[1] = b'C';
        update_checksum(header);
    }
    for slot in 0..SLOT_COUNT {
        let entry = frame_mut(image, slot + 1);
        write_u32(entry, 0, BLOCK_STATE_FREE);
        write_u16(entry, 8, NEXT_BLOCK_END);
        update_checksum(entry);
    }
    for sector in BROKEN_FRAMES_BEGIN..BROKEN_FRAMES_END {
        let entry = frame_mut(image, sector);
        write_u32(entry, 0, u32::MAX);
        write_u16(entry, 8, NEXT_BLOCK_END);
        update_checksum(entry);
    }
    let header_copy = *frame(image, 0);
    *frame_mut(image, TEST_SECTOR_FRAME) = header_copy;
}

/// A newly formatted 128 KiB PlayStation memory card image.
#[must_use]
pub fn formatted_image() -> Box<[u8; CARD_SIZE]> {
    let mut image = Box::new([0u8; CARD_SIZE]);
    format_image(&mut image);
    image
}

/// One directory entry returned by `firstfile` and `nextfile`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DirEntry {
    pub(crate) name: [u8; DIR_NAME_CAPACITY],
    pub(crate) attr: u32,
    pub(crate) size: u32,
    pub(crate) head: u32,
}

#[derive(Clone, Copy, Debug)]
struct OpenFile {
    port: usize,
    first_slot: usize,
    size: u32,
    offset: u32,
    flags: u32,
}

#[derive(Clone, Debug)]
struct SearchState {
    port: usize,
    next_slot: usize,
    pattern: Vec<u8>,
}

/// Memory card slots and open BIOS file handles owned by the stand-in kernel.
#[derive(Clone, Default)]
pub(crate) struct MemCards {
    slots: [Option<Box<[u8; CARD_SIZE]>>; PORT_COUNT],
    files: [Option<OpenFile>; MAX_OPEN_FILES],
    search: Option<SearchState>,
    last_chan: u32,
}

impl fmt::Debug for MemCards {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemCards").field("inserted", &self.slots.each_ref().map(Option::is_some)).field("last_chan", &self.last_chan).finish_non_exhaustive()
    }
}

impl MemCards {
    /// Inserts a 128 KiB memory card image into `port` (0 or 1).
    pub(crate) fn insert(&mut self, port: usize, image: &[u8; CARD_SIZE]) {
        assert!(port < PORT_COUNT, "memory card port {port} out of range (0..{PORT_COUNT})");
        self.close_port_handles(port);
        self.slots[port] = Some(Box::new(*image));
    }

    /// Removes any memory card from `port` (0 or 1).
    pub(crate) fn remove(&mut self, port: usize) {
        assert!(port < PORT_COUNT, "memory card port {port} out of range (0..{PORT_COUNT})");
        self.close_port_handles(port);
        self.slots[port] = None;
    }

    /// The 128 KiB image inserted in `port`, if any.
    #[must_use]
    pub(crate) fn image(&self, port: usize) -> Option<&[u8; CARD_SIZE]> {
        self.slots.get(port)?.as_deref()
    }

    /// Most recent valid channel passed to a card BIOS call.
    #[must_use]
    pub(crate) fn last_chan(&self) -> u32 {
        self.last_chan
    }

    /// `_card_info(chan)` / `_card_info_subfunc(chan)`: event spec, or `None` when `chan` is invalid.
    pub(crate) fn card_info(&mut self, chan: u32) -> Option<u32> {
        let (port, slot_zero) = validate_chan(chan)?;
        self.last_chan = chan;
        let present = slot_zero && self.slots[port].is_some();
        Some(if present { EV_SP_IOE } else { EV_SP_TIMOUT })
    }

    /// `_card_load(chan)`: `(sw_spec, hw_spec)`, or `None` when `chan` is invalid.
    pub(crate) fn card_load(&mut self, chan: u32) -> Option<(u32, u32)> {
        let (port, slot_zero) = validate_chan(chan)?;
        self.last_chan = chan;
        if !slot_zero {
            return Some((EV_SP_TIMOUT, EV_SP_TIMOUT));
        }
        let Some(card) = self.slots[port].as_deref() else {
            return Some((EV_SP_TIMOUT, EV_SP_TIMOUT));
        };
        let sw = if verify_header(card) { EV_SP_IOE } else { EV_SP_NEW };
        Some((sw, EV_SP_IOE))
    }

    /// `_card_write(chan, sector, data)`: event spec, or `None` when `chan` or `sector` is invalid.
    pub(crate) fn write_sector(&mut self, chan: u32, sector: u32, data: &[u8; SECTOR_SIZE]) -> Option<u32> {
        let (port, slot_zero) = validate_chan(chan)?;
        let sector = usize::try_from(sector).ok()?;
        if sector >= SECTOR_COUNT {
            return None;
        }
        self.last_chan = chan;
        if slot_zero && let Some(card) = self.slots[port].as_deref_mut() {
            *frame_mut(card, sector) = *data;
            return Some(EV_SP_IOE);
        }
        Some(EV_SP_TIMOUT)
    }

    /// `_card_read(chan, sector)`: `(spec, bytes)`, or `None` when `chan` or `sector` is invalid.
    pub(crate) fn read_sector(&mut self, chan: u32, sector: u32) -> Option<(u32, Option<[u8; SECTOR_SIZE]>)> {
        let (port, slot_zero) = validate_chan(chan)?;
        let sector = usize::try_from(sector).ok()?;
        if sector >= SECTOR_COUNT {
            return None;
        }
        self.last_chan = chan;
        if slot_zero && let Some(card) = self.slots[port].as_deref() {
            return Some((EV_SP_IOE, Some(*frame(card, sector))));
        }
        Some((EV_SP_TIMOUT, None))
    }

    /// `format(dev)`: formats an inserted card on `"bu00:"` or `"bu10:"`.
    pub(crate) fn format(&mut self, dev: &[u8]) -> bool {
        let Some((port, _)) = parse_bu_path(dev, true) else {
            return false;
        };
        self.close_port_handles(port);
        let Some(card) = self.slots[port].as_deref_mut() else {
            return false;
        };
        format_image(card);
        true
    }

    /// `open(path, flags)`: opens or creates a save file, returning a BIOS file descriptor.
    pub(crate) fn open(&mut self, path: &[u8], flags: u32) -> Option<u32> {
        let (port, raw_name) = parse_bu_path(path, false)?;
        if raw_name.is_empty() {
            return None;
        }
        let name = &raw_name[..raw_name.len().min(MAX_FILENAME_LEN)];
        let card = self.slots[port].as_deref_mut()?;
        if !verify_header(card) {
            return None;
        }
        let mut slot = find_file_slot(card, name);
        if flags & FLAG_CREAT != 0 {
            if let Some(existing) = slot {
                if flags & FLAG_TRUNC == 0 {
                    return None;
                }
                erase_file(card, existing);
            }
            let requested = ((flags >> 16) & 0xFFFF) as usize;
            let blocks = if requested == 0 { 1 } else { requested };
            slot = allocate_file(card, name, blocks);
        }
        let first_slot = slot?;
        let size = read_u32(frame(card, first_slot + 1), 4);
        let fd_index = self.files.iter().position(Option::is_none)?;
        self.files[fd_index] = Some(OpenFile { port, first_slot, size, offset: 0, flags });
        Some(FD_BASE + fd_index as u32)
    }

    /// `lseek(fd, offset, whence)`.
    pub(crate) fn lseek(&mut self, fd: u32, offset: i32, whence: u32) -> Option<u32> {
        let file = self.lookup_fd_mut(fd)?;
        let target = match whence {
            0 => i64::from(offset),
            1 => i64::from(file.offset) + i64::from(offset),
            2 => i64::from(file.size) + i64::from(offset),
            _ => return None,
        };
        if target < 0 || target > i64::from(file.size) {
            return None;
        }
        file.offset = target as u32;
        Some(file.offset)
    }

    /// `read(fd, count)`: returns the read bytes and whether `O_ASYNC` was set.
    pub(crate) fn read(&mut self, fd: u32, count: usize) -> Option<(Vec<u8>, bool)> {
        let index = fd_index(fd)?;
        let mut file = self.files[index]?;
        let card = self.slots[file.port].as_deref()?;
        let chain = collect_block_chain(card, file.first_slot);
        let max_bytes = (file.size as usize).min(chain.len() * BLOCK_SIZE);
        let mut out = Vec::with_capacity(count.min(max_bytes.saturating_sub(file.offset as usize)));
        while out.len() < count && (file.offset as usize) < max_bytes {
            let block_idx = file.offset as usize / BLOCK_SIZE;
            let in_block = file.offset as usize % BLOCK_SIZE;
            let chunk = (count - out.len()).min(max_bytes - file.offset as usize).min(BLOCK_SIZE - in_block);
            let card_offset = (chain[block_idx] + 1) * BLOCK_SIZE + in_block;
            out.extend_from_slice(&card[card_offset..card_offset + chunk]);
            file.offset += chunk as u32;
        }
        self.files[index] = Some(file);
        Some((out, file.flags & FLAG_ASYNC != 0))
    }

    /// `write(fd, data)`: returns bytes written and whether `O_ASYNC` was set.
    pub(crate) fn write(&mut self, fd: u32, data: &[u8]) -> Option<(usize, bool)> {
        let index = fd_index(fd)?;
        let mut file = self.files[index]?;
        let card = self.slots[file.port].as_deref_mut()?;
        let chain = collect_block_chain(card, file.first_slot);
        let max_bytes = (file.size as usize).min(chain.len() * BLOCK_SIZE);
        let mut done = 0;
        while done < data.len() && (file.offset as usize) < max_bytes {
            let block_idx = file.offset as usize / BLOCK_SIZE;
            let in_block = file.offset as usize % BLOCK_SIZE;
            let chunk = (data.len() - done).min(max_bytes - file.offset as usize).min(BLOCK_SIZE - in_block);
            let card_offset = (chain[block_idx] + 1) * BLOCK_SIZE + in_block;
            card[card_offset..card_offset + chunk].copy_from_slice(&data[done..done + chunk]);
            done += chunk;
            file.offset += chunk as u32;
        }
        self.files[index] = Some(file);
        Some((done, file.flags & FLAG_ASYNC != 0))
    }

    /// `close(fd)`.
    pub(crate) fn close(&mut self, fd: u32) -> bool {
        let Some(index) = fd_index(fd) else {
            return false;
        };
        self.files[index].take().is_some()
    }

    /// `firstfile(pattern)`: starts a directory search and returns the first matching entry.
    pub(crate) fn firstfile(&mut self, pattern: &[u8]) -> Option<DirEntry> {
        let (port, name_pattern) = parse_bu_path(pattern, true)?;
        self.search = Some(SearchState { port, next_slot: 0, pattern: name_pattern.to_vec() });
        self.nextfile()
    }

    /// `nextfile()`: continues the active directory search.
    pub(crate) fn nextfile(&mut self) -> Option<DirEntry> {
        let search = self.search.as_mut()?;
        let Some(card) = self.slots[search.port].as_deref() else {
            self.search = None;
            return None;
        };
        if !verify_header(card) {
            self.search = None;
            return None;
        }
        while search.next_slot < SLOT_COUNT {
            let slot = search.next_slot;
            search.next_slot += 1;
            let entry = frame(card, slot + 1);
            if read_u32(entry, 0) != BLOCK_STATE_FIRST {
                continue;
            }
            let name = slot_name(entry);
            if !wildcard_match(&search.pattern, name) {
                continue;
            }
            let mut name_buf = [0u8; DIR_NAME_CAPACITY];
            let copy_len = name.len().min(MAX_FILENAME_LEN);
            name_buf[..copy_len].copy_from_slice(&name[..copy_len]);
            return Some(DirEntry { name: name_buf, attr: BLOCK_STATE_FIRST, size: read_u32(entry, 4), head: (slot + 1) as u32 });
        }
        self.search = None;
        None
    }

    /// `rename(old, new)`: renames a file on the same memory card.
    pub(crate) fn rename(&mut self, old: &[u8], new: &[u8]) -> bool {
        let (Some((old_port, old_name)), Some((new_port, new_name))) = (parse_bu_path(old, false), parse_bu_path(new, false)) else {
            return false;
        };
        if old_port != new_port || old_name.is_empty() || new_name.is_empty() {
            return false;
        }
        let Some(card) = self.slots[old_port].as_deref_mut() else {
            return false;
        };
        if !verify_header(card) {
            return false;
        }
        let old_name = &old_name[..old_name.len().min(MAX_FILENAME_LEN)];
        let new_name = &new_name[..new_name.len().min(MAX_FILENAME_LEN)];
        let Some(slot) = find_file_slot(card, old_name) else {
            return false;
        };
        if find_file_slot(card, new_name).is_some() {
            return false;
        }
        let entry = frame_mut(card, slot + 1);
        entry[DIR_NAME_OFFSET..DIR_NAME_OFFSET + DIR_NAME_CAPACITY].fill(0);
        entry[DIR_NAME_OFFSET..DIR_NAME_OFFSET + new_name.len()].copy_from_slice(new_name);
        update_checksum(entry);
        true
    }

    /// `erase(path)`: frees every block in the file's directory chain.
    pub(crate) fn erase(&mut self, path: &[u8]) -> bool {
        let Some((port, name)) = parse_bu_path(path, false) else {
            return false;
        };
        if name.is_empty() {
            return false;
        }
        let Some(card) = self.slots[port].as_deref_mut() else {
            return false;
        };
        if !verify_header(card) {
            return false;
        }
        let Some(slot) = find_file_slot(card, &name[..name.len().min(MAX_FILENAME_LEN)]) else {
            return false;
        };
        erase_file(card, slot);
        true
    }

    fn close_port_handles(&mut self, port: usize) {
        for slot in &mut self.files {
            if slot.is_some_and(|file| file.port == port) {
                *slot = None;
            }
        }
        if self.search.as_ref().is_some_and(|search| search.port == port) {
            self.search = None;
        }
    }

    fn lookup_fd_mut(&mut self, fd: u32) -> Option<&mut OpenFile> {
        self.files[fd_index(fd)?].as_mut()
    }
}

fn validate_chan(chan: u32) -> Option<(usize, bool)> {
    let subslot = chan & 0xF;
    let port = (chan >> 4) as usize;
    if subslot < 4 && port < PORT_COUNT { Some((port, subslot == 0)) } else { None }
}

fn fd_index(fd: u32) -> Option<usize> {
    let index = fd.checked_sub(FD_BASE)? as usize;
    (index < MAX_OPEN_FILES).then_some(index)
}

fn parse_bu_path(path: &[u8], allow_no_colon: bool) -> Option<(usize, &[u8])> {
    let (port, rest) = if path.len() >= 5 && path[..5].eq_ignore_ascii_case(b"bu00:") {
        (0, &path[5..])
    } else if path.len() >= 5 && path[..5].eq_ignore_ascii_case(b"bu10:") {
        (1, &path[5..])
    } else if allow_no_colon && path.eq_ignore_ascii_case(b"bu00") {
        return Some((0, b""));
    } else if allow_no_colon && path.eq_ignore_ascii_case(b"bu10") {
        return Some((1, b""));
    } else {
        return None;
    };
    let trimmed = rest.iter().position(|&b| b != b'/' && b != b'\\').map_or(&[][..], |i| &rest[i..]);
    Some((port, trimmed))
}

fn wildcard_match(pattern: &[u8], text: &[u8]) -> bool {
    if pattern.is_empty() {
        return true;
    }
    let (mut p, mut t) = (0, 0);
    let mut star = None;
    let mut matched = 0;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            matched = t;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            matched += 1;
            t = matched;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }
    p == pattern.len()
}

fn frame(card: &[u8; CARD_SIZE], index: usize) -> &[u8; SECTOR_SIZE] {
    let start = index * SECTOR_SIZE;
    card[start..start + SECTOR_SIZE].try_into().expect("sector slice is 128 bytes")
}

fn frame_mut(card: &mut [u8; CARD_SIZE], index: usize) -> &mut [u8; SECTOR_SIZE] {
    let start = index * SECTOR_SIZE;
    (&mut card[start..start + SECTOR_SIZE]).try_into().expect("sector slice is 128 bytes")
}

fn update_checksum(frame: &mut [u8; SECTOR_SIZE]) {
    frame[SECTOR_SIZE - 1] = frame_checksum(frame);
}

fn read_u16(frame: &[u8; SECTOR_SIZE], offset: usize) -> u16 {
    u16::from_le_bytes([frame[offset], frame[offset + 1]])
}

fn write_u16(frame: &mut [u8; SECTOR_SIZE], offset: usize, value: u16) {
    frame[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn read_u32(frame: &[u8; SECTOR_SIZE], offset: usize) -> u32 {
    u32::from_le_bytes([frame[offset], frame[offset + 1], frame[offset + 2], frame[offset + 3]])
}

fn write_u32(frame: &mut [u8; SECTOR_SIZE], offset: usize, value: u32) {
    frame[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn is_slot_free(entry: &[u8; SECTOR_SIZE]) -> bool {
    read_u32(entry, 0) & BLOCK_STATE_MASK == BLOCK_STATE_FREE
}

fn slot_name(entry: &[u8; SECTOR_SIZE]) -> &[u8] {
    let raw = &entry[DIR_NAME_OFFSET..DIR_NAME_OFFSET + DIR_NAME_CAPACITY];
    let len = raw.iter().position(|&b| b == 0).unwrap_or(DIR_NAME_CAPACITY);
    &raw[..len]
}

fn find_file_slot(card: &[u8; CARD_SIZE], name: &[u8]) -> Option<usize> {
    (0..SLOT_COUNT).find(|&slot| {
        let entry = frame(card, slot + 1);
        read_u32(entry, 0) == BLOCK_STATE_FIRST && slot_name(entry) == name
    })
}

fn collect_block_chain(card: &[u8; CARD_SIZE], first_slot: usize) -> Vec<usize> {
    let mut chain = Vec::new();
    let mut visited = 0u32;
    let mut slot = first_slot;
    while slot < SLOT_COUNT {
        let bit = 1u32 << slot;
        if visited & bit != 0 || chain.len() >= SLOT_COUNT {
            break;
        }
        visited |= bit;
        chain.push(slot);
        let next = read_u16(frame(card, slot + 1), 8);
        if next == NEXT_BLOCK_END {
            break;
        }
        slot = usize::from(next);
    }
    chain
}

fn allocate_file(card: &mut [u8; CARD_SIZE], name: &[u8], blocks: usize) -> Option<usize> {
    if name.is_empty() || blocks == 0 || blocks > SLOT_COUNT {
        return None;
    }
    let free: Vec<usize> = (0..SLOT_COUNT).filter(|&slot| is_slot_free(frame(card, slot + 1))).take(blocks).collect();
    if free.len() < blocks {
        return None;
    }
    for (idx, &slot) in free.iter().enumerate() {
        let data_start = (slot + 1) * BLOCK_SIZE;
        card[data_start..data_start + BLOCK_SIZE].fill(0);
        let entry = frame_mut(card, slot + 1);
        entry.fill(0);
        let state = if idx == 0 {
            BLOCK_STATE_FIRST
        } else if idx + 1 == blocks {
            BLOCK_STATE_LAST
        } else {
            BLOCK_STATE_MID
        };
        write_u32(entry, 0, state);
        if idx == 0 {
            write_u32(entry, 4, (blocks * BLOCK_SIZE) as u32);
            let copy_len = name.len().min(MAX_FILENAME_LEN);
            entry[DIR_NAME_OFFSET..DIR_NAME_OFFSET + copy_len].copy_from_slice(&name[..copy_len]);
        }
        let next = if idx + 1 == blocks { NEXT_BLOCK_END } else { free[idx + 1] as u16 };
        write_u16(entry, 8, next);
        update_checksum(entry);
    }
    Some(free[0])
}

fn erase_file(card: &mut [u8; CARD_SIZE], first_slot: usize) {
    for slot in collect_block_chain(card, first_slot) {
        let entry = frame_mut(card, slot + 1);
        entry.fill(0);
        write_u32(entry, 0, BLOCK_STATE_FREE);
        write_u16(entry, 8, NEXT_BLOCK_END);
        update_checksum(entry);
    }
}
