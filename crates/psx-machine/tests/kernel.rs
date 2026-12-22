// SPDX-License-Identifier: MIT
//! The stand-in kernel: function calls, events, interrupts, threads and `Exec`.

mod common;

use std::path::Path;

use common::*;
use psx_machine::irq::Line;
use psx_machine::{Halt, Machine, Stop, memcard};

const AT: u32 = 1;
const V0: u32 = 2;
const A0: u32 = 4;
const A1: u32 = 5;
const A2: u32 = 6;
const A3: u32 = 7;
const T0: u32 = 8;
const S0: u32 = 16;
const S1: u32 = 17;
const S2: u32 = 18;
const S3: u32 = 19;
const S4: u32 = 20;
const S5: u32 = 21;
const S6: u32 = 22;
const S7: u32 = 23;
const SP: u32 = 29;
const RA: u32 = 31;

const DATA: u32 = 0x8002_0000;

fn reg(machine: &Machine, index: u32) -> u32 {
    machine.cpu().reg(index as usize)
}

fn finish(machine: &mut Machine, end: u32) {
    assert_eq!(machine.run_until_pc(end, 1_000_000), Ok(Stop::Pc));
}

/// An interrupt runs the priority chain, then the HookEntryInt buffer, whose handler returns
/// through ReturnFromException to the interrupted loop.
#[test]
fn interrupt_runs_chain_hook_and_returns() {
    const CHAIN: u32 = DATA + 0x100;
    const JMPBUF: u32 = DATA + 0x200;
    const FIRST: u32 = CODE + 0x400;
    const HANDLER: u32 = CODE + 0x500;
    let mut program = Vec::new();
    program.extend(li(A0, JMPBUF));
    program.extend(bios(0xB0, 0x19)); // HookEntryInt
    program.push(addiu(A0, 0, 2));
    program.extend(li(A1, CHAIN));
    program.extend(bios(0xC0, 0x02)); // SysEnqIntRP(2, chain)
    program.extend(li(AT, 0x1F80_0000));
    program.push(addiu(T0, 0, 1));
    program.push(sw(T0, 0x1074, AT)); // I_MASK: VBlank
    program.push(addiu(T0, 0, 0x401));
    program.push(mtc0(T0, 12));
    // Spin until the hook handler has counted one interrupt in s2.
    let spin = CODE + 4 * program.len() as u32;
    program.push(beq(S2, 0, -1));
    program.push(addiu(S1, S1, 1));
    let (mut machine, _) = kernel_with(&program);
    // The chain node: next, second function, first function.
    machine.write_words(CHAIN, &[0, 0, FIRST, 0]);
    machine.write_words(FIRST, &[jr(RA), addiu(S0, S0, 1)]);
    // The hook buffer: ra = HANDLER, sp, fp, s0..s7, gp.
    machine.write_words(JMPBUF, &[HANDLER, 0x801F_E000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut handler = Vec::new();
    handler.extend(li(AT, 0x1F80_0000));
    handler.push(sw(0, 0x1070, AT)); // acknowledge
    handler.extend(bios(0xB0, 0x17)); // ReturnFromException
    machine.write_words(HANDLER, &handler);
    machine.run_until_pc(spin, 100).unwrap();
    machine.bus_mut().irq.raise(Line::VBlank);
    // ReturnFromException restores every register the handler touched, so stop on the call.
    machine.run_until(|m| m.kernel().calls.get(&(0xB0, 0x17)).copied() == Some(1), 10_000).unwrap();
    assert_eq!(machine.cpu().pc(), spin, "back in the interrupted loop");
    assert_eq!(reg(&machine, S0), 0, "the chain ran with saved registers, restored after");
}

#[test]
fn threads_switch_and_come_back() {
    const THREAD: u32 = CODE + 0x400;
    let mut program = Vec::new();
    program.extend(li(A0, THREAD));
    program.extend(li(A1, 0x801F_0000));
    program.push(addiu(A2, 0, 0));
    program.extend(bios(0xB0, 0x0E)); // OpenTh
    program.push(or(S0, V0, 0));
    program.push(addiu(S1, 0, 7));
    program.push(or(A0, S0, 0));
    program.extend(bios(0xB0, 0x10)); // ChangeTh: runs the thread, which switches back
    program.push(or(S2, V0, 0));
    let (mut machine, end) = kernel_with(&program);
    let mut thread = Vec::new();
    thread.push(addiu(S1, 0, 99));
    thread.push(or(T0, SP, 0));
    thread.extend(li(AT, DATA));
    thread.push(sw(T0, 0, AT));
    thread.extend(li(A0, 0xFF00_0000));
    thread.extend(bios(0xB0, 0x10)); // back to the main thread
    machine.write_words(THREAD, &thread);
    finish(&mut machine, end);
    assert_eq!(reg(&machine, S0), 0xFF00_0001);
    assert_eq!(reg(&machine, S1), 7, "the main thread's registers came back");
    assert_eq!(reg(&machine, S2), 1);
    assert_eq!(machine.bus().peek32(DATA), Some(0x801F_0000), "the thread ran on its own stack");
}

#[test]
fn missing_function_halts_with_its_number() {
    let (mut machine, end) = kernel_with(&bios(0xA0, 0x99));
    let result = machine.run_until_pc(end, 100);
    assert!(matches!(result, Err(Halt::Bios { table: 0xA0, function: 0x99, .. })), "{result:?}");
}

#[test]
fn boot_executable_starts_at_its_entry() {
    let mut machine = Machine::with_kernel();
    let image = exe(0x8001_0000, &[addiu(S0, 0, 42), jr(RA), nop()]);
    machine.load_executable(&image, Some(0x801F_FF00)).unwrap();
    assert_eq!(machine.cpu().pc(), 0x8001_0000);
    assert_eq!(reg(&machine, SP), 0x801F_FF00);
    assert_eq!(machine.run_until_pc(0, 100), Err(Halt::Returned));
    assert_eq!(reg(&machine, S0), 42);
}

fn open_and_enable_event(program: &mut Vec<u32>, class: u32, spec: u32, dst: u32) {
    program.extend(li(A0, class));
    program.extend(li(A1, spec));
    program.extend(li(A2, 0x2000)); // EvMdNOINTR
    program.push(addiu(A3, 0, 0));
    program.extend(bios(0xB0, 0x08)); // OpenEvent
    program.push(or(dst, V0, 0));
    program.push(or(A0, dst, 0));
    program.extend(bios(0xB0, 0x0C)); // EnableEvent
}

#[test]
fn memcard_absent_fires_timeout_and_rejects_file_ops() {
    const PATH_BU: u32 = DATA;
    const PATH_PATTERN: u32 = DATA + 0x20;
    const PATH_FILE: u32 = DATA + 0x40;
    const DIR_BUF: u32 = DATA + 0x100;
    const SECTOR_BUF: u32 = DATA + 0x200;

    let mut program = Vec::new();
    open_and_enable_event(&mut program, 0xF400_0001, 0x0004, S0); // SwCARD EvSpIOE
    open_and_enable_event(&mut program, 0xF400_0001, 0x0100, S1); // SwCARD EvSpTIMOUT
    open_and_enable_event(&mut program, 0xF000_0011, 0x0100, S2); // HwCARD EvSpTIMOUT

    program.push(addiu(A0, 0, 0));
    program.extend(bios(0xA0, 0xAB)); // _card_info(0)
    program.push(or(A0, S0, 0));
    program.extend(bios(0xB0, 0x0B)); // TestEvent(sw_ioe) -> s3 = 0
    program.push(or(S3, V0, 0));
    program.push(or(A0, S1, 0));
    program.extend(bios(0xB0, 0x0B)); // TestEvent(sw_timeout) -> s4 = 1
    program.push(or(S4, V0, 0));

    program.push(addiu(A0, 0, 0));
    program.push(addiu(A1, 0, 0));
    program.extend(li(A2, SECTOR_BUF));
    program.extend(bios(0xB0, 0x4F)); // _card_read(0, 0, buf)
    program.push(or(A0, S2, 0));
    program.extend(bios(0xB0, 0x0B)); // TestEvent(hw_timeout) -> s5 = 1
    program.push(or(S5, V0, 0));

    program.extend(li(A0, PATH_BU));
    program.extend(bios(0xB0, 0x41)); // format("bu00:") -> 0
    program.push(or(S6, V0, 0));

    program.extend(li(A0, PATH_PATTERN));
    program.extend(li(A1, DIR_BUF));
    program.extend(bios(0xB0, 0x42)); // firstfile("bu00:*", &dir) -> 0
    program.push(or(S6, S6, V0));

    program.extend(li(A0, PATH_FILE));
    program.extend(li(A1, 0x0001_0200)); // 1 block | O_CREAT
    program.extend(bios(0xB0, 0x32)); // open -> -1
    program.push(or(S7, V0, 0));

    let (mut machine, end) = kernel_with(&program);
    machine.write_ram(PATH_BU, b"bu00:\0");
    machine.write_ram(PATH_PATTERN, b"bu00:*\0");
    machine.write_ram(PATH_FILE, b"bu00:SAVE00\0");
    finish(&mut machine, end);

    assert_eq!(reg(&machine, S3), 0, "no SwCARD EvSpIOE without a card");
    assert_eq!(reg(&machine, S4), 1, "SwCARD EvSpTIMOUT fires without a card");
    assert_eq!(reg(&machine, S5), 1, "HwCARD EvSpTIMOUT fires on _card_read without a card");
    assert_eq!(reg(&machine, S6), 0, "format and firstfile return 0 without a card");
    assert_eq!(reg(&machine, S7), u32::MAX, "open returns -1 without a card");
}

#[test]
fn memcard_bios_sector_and_file_round_trip() {
    const SRC_SECTOR: u32 = DATA;
    const DST_SECTOR: u32 = DATA + 0x0100;
    const PATH_FILE: u32 = DATA + 0x0200;
    const PATH_RENAMED: u32 = DATA + 0x0220;
    const PATH_PATTERN: u32 = DATA + 0x0240;
    const DIR_BUF: u32 = DATA + 0x0280;
    const NEXT_RES: u32 = DATA + 0x0300;
    const WRITE_BUF: u32 = DATA + 0x1000;
    const READ_BUF: u32 = DATA + 0x4000;
    const PAYLOAD_LEN: usize = 9000; // crosses the 8 KiB block boundary

    let mut program = Vec::new();
    open_and_enable_event(&mut program, 0xF400_0001, 0x0004, S0); // SwCARD EvSpIOE
    open_and_enable_event(&mut program, 0xF400_0001, 0x0100, S1); // SwCARD EvSpTIMOUT
    open_and_enable_event(&mut program, 0xF000_0011, 0x0004, S2); // HwCARD EvSpIOE

    // Port 0 info + load succeed with SwCARD EvSpIOE.
    program.push(addiu(A0, 0, 0x00));
    program.extend(bios(0xA0, 0xAB)); // _card_info(0)
    program.push(or(A0, S0, 0));
    program.extend(bios(0xB0, 0x0B)); // TestEvent(sw_ioe) -> s3 = 1
    program.push(or(S3, V0, 0));

    program.push(addiu(A0, 0, 0x00));
    program.extend(bios(0xA0, 0xAC)); // _card_load(0)
    program.push(or(A0, S0, 0));
    program.extend(bios(0xB0, 0x0B));
    program.push(addu(S3, S3, V0)); // s3 = 2

    // Port 1 (empty) fires SwCARD EvSpTIMOUT.
    program.push(addiu(A0, 0, 0x10));
    program.extend(bios(0xA0, 0xAB)); // _card_info(0x10)
    program.push(or(A0, S1, 0));
    program.extend(bios(0xB0, 0x0B));
    program.push(or(S4, V0, 0)); // s4 = 1

    // Raw 128-byte sector write + read on sector 900.
    program.push(addiu(A0, 0, 0x00));
    program.push(addiu(A1, 0, 900));
    program.extend(li(A2, SRC_SECTOR));
    program.extend(bios(0xB0, 0x4E)); // _card_write
    program.push(or(A0, S2, 0));
    program.extend(bios(0xB0, 0x0B)); // hw_ioe = 1
    program.push(or(S5, V0, 0));

    program.push(addiu(A0, 0, 0x00));
    program.push(addiu(A1, 0, 900));
    program.extend(li(A2, DST_SECTOR));
    program.extend(bios(0xB0, 0x4F)); // _card_read
    program.push(or(A0, S2, 0));
    program.extend(bios(0xB0, 0x0B)); // hw_ioe = 1 -> s5 = 2
    program.push(addu(S5, S5, V0));

    // Create a 2-block (16 KiB) save file, write 9000 bytes, seek back, read back, close.
    program.extend(li(A0, PATH_FILE));
    program.extend(li(A1, 0x0002_0200)); // 2 blocks | O_CREAT
    program.extend(bios(0xB0, 0x32)); // open -> fd in s6
    program.push(or(S6, V0, 0));

    program.push(or(A0, S6, 0));
    program.extend(li(A1, WRITE_BUF));
    program.extend(li(A2, PAYLOAD_LEN as u32));
    program.extend(bios(0xB0, 0x35)); // write

    program.push(or(A0, S6, 0));
    program.push(addiu(A1, 0, 0));
    program.push(addiu(A2, 0, 0)); // SEEK_SET
    program.extend(bios(0xB0, 0x33)); // lseek

    program.push(or(A0, S6, 0));
    program.extend(li(A1, READ_BUF));
    program.extend(li(A2, PAYLOAD_LEN as u32));
    program.extend(bios(0xB0, 0x34)); // read -> s7 = PAYLOAD_LEN
    program.push(or(S7, V0, 0));

    program.push(or(A0, S6, 0));
    program.extend(bios(0xB0, 0x36)); // close

    // Enumerate the file via firstfile + nextfile, then rename and erase it.
    program.extend(li(A0, PATH_PATTERN));
    program.extend(li(A1, DIR_BUF));
    program.extend(bios(0xB0, 0x42)); // firstfile -> DIR_BUF
    program.push(or(S6, V0, 0));

    program.extend(li(A0, DIR_BUF));
    program.extend(bios(0xB0, 0x43)); // nextfile -> 0 (only one file)
    program.extend(li(AT, NEXT_RES));
    program.push(sw(V0, 0, AT));

    program.extend(li(A0, PATH_FILE));
    program.extend(li(A1, PATH_RENAMED));
    program.extend(bios(0xB0, 0x44)); // rename -> 1
    program.push(sw(V0, 4, AT));

    program.extend(li(A0, PATH_RENAMED));
    program.extend(bios(0xB0, 0x45)); // erase -> 1
    program.push(sw(V0, 8, AT));

    program.extend(li(A0, PATH_PATTERN));
    program.extend(li(A1, DIR_BUF + 0x40));
    program.extend(bios(0xB0, 0x42)); // firstfile after erase -> 0
    program.push(sw(V0, 12, AT));

    let (mut machine, end) = kernel_with(&program);
    let tmp_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("memcard_round_trip");
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let card_path = tmp_dir.join("card0.mcr");
    std::fs::write(&card_path, memcard::formatted_image().as_slice()).unwrap();
    machine.load_memcard(0, &card_path).unwrap();

    // Wrong-sized file is rejected cleanly.
    let bad_path = tmp_dir.join("short.mcr");
    std::fs::write(&bad_path, [0u8; 64]).unwrap();
    assert!(machine.load_memcard(1, &bad_path).is_err());

    let sector_data: Vec<u8> = (0..memcard::SECTOR_SIZE).map(|i| (i * 5 + 3) as u8).collect();
    let payload: Vec<u8> = (0..PAYLOAD_LEN).map(|i| ((i * 31 + 7) & 0xFF) as u8).collect();
    machine.write_ram(SRC_SECTOR, &sector_data);
    machine.write_ram(PATH_FILE, b"bu00:BASLUS-00422BOF3_00\0");
    machine.write_ram(PATH_RENAMED, b"bu00:BASLUS-00422BOF3_01\0");
    machine.write_ram(PATH_PATTERN, b"bu00:*\0");
    machine.write_ram(WRITE_BUF, &payload);
    finish(&mut machine, end);

    assert_eq!(reg(&machine, S3), 2, "port 0 _card_info and _card_load delivered SwCARD EvSpIOE");
    assert_eq!(reg(&machine, S4), 1, "empty port 1 _card_info delivered SwCARD EvSpTIMOUT");
    assert_eq!(reg(&machine, S5), 2, "_card_write and _card_read delivered HwCARD EvSpIOE");
    assert_eq!(reg(&machine, S6), DIR_BUF, "firstfile found the created save");
    assert_eq!(reg(&machine, S7), PAYLOAD_LEN as u32, "read returned full 2-block payload");

    let dst_sector = (DST_SECTOR & 0x1F_FFFF) as usize;
    assert_eq!(&machine.ram()[dst_sector..dst_sector + memcard::SECTOR_SIZE], sector_data.as_slice());

    let read_at = (READ_BUF & 0x1F_FFFF) as usize;
    assert_eq!(&machine.ram()[read_at..read_at + PAYLOAD_LEN], payload.as_slice());

    let dir_at = (DIR_BUF & 0x1F_FFFF) as usize;
    assert_eq!(&machine.ram()[dir_at..dir_at + 19], b"BASLUS-00422BOF3_00");
    let dir_size = u32::from_le_bytes(machine.ram()[dir_at + 24..dir_at + 28].try_into().unwrap());
    assert_eq!(dir_size, 2 * memcard::BLOCK_SIZE as u32);
    assert_eq!(machine.bus().peek32(NEXT_RES), Some(0), "nextfile ends after the single entry");
    assert_eq!(machine.bus().peek32(NEXT_RES + 4), Some(1), "rename succeeded");
    assert_eq!(machine.bus().peek32(NEXT_RES + 8), Some(1), "erase succeeded");
    assert_eq!(machine.bus().peek32(NEXT_RES + 12), Some(0), "firstfile returns 0 after erase");

    // Persisted card image carries valid header + directory frame checksums.
    let card = machine.memcard(0).expect("port 0 card stays inserted");
    assert!(memcard::verify_header(card));
    let dir_frame: &[u8; memcard::SECTOR_SIZE] = card[128..256].try_into().unwrap();
    assert_eq!(dir_frame[127], memcard::frame_checksum(dir_frame));
    assert_eq!(&card[900 * 128..901 * 128], sector_data.as_slice());
}

#[test]
fn unformatted_memcard_reports_new_until_formatted() {
    let mut program = Vec::new();
    open_and_enable_event(&mut program, 0xF400_0001, 0x2000, S0); // SwCARD EvSpNEW
    open_and_enable_event(&mut program, 0xF400_0001, 0x0004, S1); // SwCARD EvSpIOE

    program.push(addiu(A0, 0, 0));
    program.extend(bios(0xA0, 0xAC)); // _card_load(0) -> EvSpNEW
    program.push(or(A0, S0, 0));
    program.extend(bios(0xB0, 0x0B));
    program.push(or(S2, V0, 0));

    program.extend(li(A0, DATA));
    program.extend(bios(0xB0, 0x41)); // format("bu00:") -> 1
    program.push(or(S3, V0, 0));

    program.push(addiu(A0, 0, 0));
    program.extend(bios(0xA0, 0xAC)); // _card_load(0) -> EvSpIOE
    program.push(or(A0, S1, 0));
    program.extend(bios(0xB0, 0x0B));
    program.push(or(S4, V0, 0));

    let (mut machine, end) = kernel_with(&program);
    machine.insert_memcard(0, &[0xFF; memcard::CARD_SIZE]);
    machine.write_ram(DATA, b"bu00:\0");
    finish(&mut machine, end);

    assert_eq!(reg(&machine, S2), 1, "unformatted card raises EvSpNEW on _card_load");
    assert_eq!(reg(&machine, S3), 1, "format succeeds on inserted card");
    assert_eq!(reg(&machine, S4), 1, "formatted card raises EvSpIOE on _card_load");
    assert!(memcard::verify_header(machine.memcard(0).unwrap()));
}
