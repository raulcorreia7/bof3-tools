// SPDX-License-Identifier: MIT
//! Timers and the beam, the CD-ROM controller and the SPU, driven through their ports.

mod common;

use psx_machine::Machine;
use psx_machine::disc::MemoryDisc;
use psx_machine::irq::Line;

const CDROM: u32 = 0x1F80_1800;

fn idle(machine: &mut Machine, instructions: u64) {
    // A tight loop in RAM keeps the CPU busy while the devices run.
    machine.write_words(0x8001_0000, &[common::j(0x8001_0000), common::nop()]);
    machine.cpu_mut().set_cop0(12, 0);
    machine.cpu_mut().set_pc(0x8001_0000);
    machine.run_until(|_| false, instructions).unwrap();
}

#[test]
fn polling_a_timer_preserves_vblank_timing_and_device_frames() {
    let mut bus = psx_machine::Bus::new();
    // First CPU cycle at the start of NTSC lines 240 and 240 + 263.
    for (frame, line) in [(1, 240_u64), (2, 503)] {
        let edge = (line * 3413 * 33_868_800).div_ceil(53_693_175);
        while bus.cycles + 64 < edge {
            bus.cycles += 64;
            bus.sync();
        }
        bus.cycles = edge - 1;
        bus.sync();
        assert_eq!(bus.timers.frame, frame - 1);
        bus.cycles = edge;
        if frame == 1 {
            bus.read32(0x1F80_1100);
        } else {
            bus.write32(0x1F80_1100, 0);
        }
        assert_eq!(bus.timers.frame, frame);
        assert_eq!((bus.gpu.frame, bus.spu.frame, bus.cdrom.frame), (frame, frame, frame));
    }
}

#[test]
fn a_late_spu_read_keeps_the_next_sample_in_the_next_frame() {
    let mut bus = psx_machine::Bus::new();
    bus.spu.set_audio_render(true);
    // The sixth NTSC VBlank starts at cycle 3,347,707. The next 64-cycle poll
    // falls on the first sample of frame seven, five cycles later.
    bus.cycles = 2_781_504;
    bus.sync();
    bus.cycles = 3_347_712;
    bus.read16(0x1F80_1DAE);
    bus.sync();
    assert_eq!(bus.spu.last_vblank_pcm().len(), 737 * 2);
    bus.cycles = 3_913_920;
    bus.sync();
    assert_eq!(bus.spu.last_vblank_pcm().len(), 738 * 2);
}

#[test]
fn timer_two_interrupts_on_its_target() {
    let mut machine = Machine::new();
    idle(&mut machine, 0);
    let bus = machine.bus_mut();
    bus.write32(0x1F80_1128, 1000); // target
    bus.write32(0x1F80_1124, (1 << 3) | (1 << 4) | (1 << 6)); // reset at target, IRQ, repeat
    idle(&mut machine, 2_000);
    assert_ne!(machine.bus().irq.status() & Line::Timer2 as u16, 0);
    let value = machine.bus_mut().read32(0x1F80_1120);
    assert!(value <= 1000, "the counter wrapped at its target: {value}");
    let mode = machine.bus_mut().read32(0x1F80_1124);
    assert_ne!(mode & (1 << 11), 0, "reached-target flag");
    assert_eq!(machine.bus_mut().read32(0x1F80_1124) & (1 << 11), 0, "reading clears it");
}

fn cd_command(machine: &mut Machine, command: u8, parameters: &[u8]) {
    let bus = machine.bus_mut();
    bus.write8(CDROM, 0);
    for &parameter in parameters {
        bus.write8(CDROM + 2, parameter);
    }
    bus.write8(CDROM + 1, command);
}

/// Waits for the controller's next interrupt; returns its type and response.
fn cd_wait(machine: &mut Machine) -> (u8, Vec<u8>) {
    machine.run_until(|m| m.bus().irq.status() & Line::Cdrom as u16 != 0, 50_000_000).unwrap();
    let bus = machine.bus_mut();
    bus.write8(CDROM, 1);
    let interrupt = bus.read8(CDROM + 3) & 7;
    let mut response = Vec::new();
    while bus.read8(CDROM) & 0x20 != 0 {
        response.push(bus.read8(CDROM + 1));
    }
    bus.write8(CDROM + 3, 0x1F);
    bus.irq.acknowledge(!(Line::Cdrom as u16));
    (interrupt, response)
}

#[test]
fn cd_read_delivers_sectors_through_dma() {
    let data: Vec<u8> = (0..3 * 2048).map(|index| (index * 7 % 251) as u8).collect();
    let mut machine = Machine::new();
    machine.insert_disc(Box::new(MemoryDisc::from_data(&data)));
    idle(&mut machine, 0);
    cd_command(&mut machine, 0x0E, &[0x80]); // double speed, 2048-byte sectors
    assert_eq!(cd_wait(&mut machine).0, 3);
    cd_command(&mut machine, 0x02, &[0x00, 0x02, 0x01]); // 00:02:01 = sector 1
    assert_eq!(cd_wait(&mut machine).0, 3);
    cd_command(&mut machine, 0x06, &[]);
    assert_eq!(cd_wait(&mut machine), (3, vec![0x22]), "motor on, reading");
    assert_eq!(cd_wait(&mut machine), (1, vec![0x22]));
    // Request the sector, then pull it with DMA channel 3.
    let bus = machine.bus_mut();
    bus.write8(CDROM, 0);
    bus.write8(CDROM + 3, 0x80);
    bus.write32(0x1F80_10F0, 0x8000);
    bus.write32(0x1F80_10B0, 0x0003_0000);
    bus.write32(0x1F80_10B4, 0x0001_0200);
    bus.write32(0x1F80_10B8, 0x1100_0000);
    let at = 0x3_0000;
    assert_eq!(&machine.ram()[at..at + 2048], &data[2048..4096]);
    assert_eq!(cd_wait(&mut machine), (1, vec![0x22]), "the next sector follows");
    cd_command(&mut machine, 0x09, &[]);
    let (_, first) = cd_wait(&mut machine);
    let (interrupt, second) = loop {
        let reply = cd_wait(&mut machine);
        if reply.0 != 1 {
            break reply;
        }
    };
    assert_eq!(first, vec![0x22]);
    assert_eq!((interrupt, second), (2, vec![0x02]), "paused: no longer reading");
}

#[test]
fn spu_dma_fills_sound_ram_at_the_transfer_address() {
    let mut machine = Machine::new();
    machine.write_words(0x8003_0000, &[0x4433_2211, 0x8877_6655]);
    let bus = machine.bus_mut();
    bus.write16(0x1F80_1DA6, 0x0100); // byte 0x800
    bus.write16(0x1F80_1DAA, 0x0020); // DMA write
    assert_eq!(bus.read16(0x1F80_1DAE) & 0x3F, 0x20, "SPUSTAT follows SPUCNT");
    bus.write32(0x1F80_10F0, 0x8_0000);
    bus.write32(0x1F80_10C0, 0x0003_0000);
    bus.write32(0x1F80_10C4, 0x0001_0002);
    bus.write32(0x1F80_10C8, 0x0100_0201);
    let spu = &machine.bus().spu;
    assert_eq!(&spu.ram()[0x800..0x808], &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    assert_eq!(spu.uploads().len(), 1);
    assert_eq!((spu.uploads()[0].address, spu.uploads()[0].bytes), (0x800, 8));
}

#[test]
fn spu_envx_progresses_across_frames_on_key_on_and_key_off() {
    let mut machine = Machine::new();
    machine.enable_audio_render(true);
    idle(&mut machine, 0);

    // Upload a looping non-zero ADPCM block at 0x1000 and configure voice 0.
    let bus = machine.bus_mut();
    bus.write16(0x1F80_1DA6, 0x0200);
    bus.write16(0x1F80_1DA8, 0x0700); // FLAG_END | FLAG_REPEAT | FLAG_LOOP_START
    for _ in 0..7 {
        bus.write16(0x1F80_1DA8, 0x2222);
    }
    bus.write16(0x1F80_1D80, 0x3FFF); // MVOLL
    bus.write16(0x1F80_1D82, 0x3FFF); // MVOLR
    bus.write16(0x1F80_1C00, 0x3FFF); // V0VOLL
    bus.write16(0x1F80_1C02, 0x3FFF); // V0VOLR
    bus.write16(0x1F80_1C04, 0x1000); // V0PITCH
    bus.write16(0x1F80_1C06, 0x0200); // V0START = 0x1000
    bus.write16(0x1F80_1C08, (7 << 10) | (5 << 4) | 7); // attack -> decay to 0x4000
    bus.write16(0x1F80_1C0A, (1 << 14) | (31 << 8) | 8); // flat sustain, release shift 8
    bus.write16(0x1F80_1D88, 1); // KON voice 0
    assert_eq!(bus.read16(0x1F80_1C0C), 0);

    // Run two NTSC frames (frame 0 starts at line 0; frame 2 spans a full 263-line frame):
    // ENVX reaches sustain near 0x4000 and PCM is captured for the VBlank.
    machine.run_frames(2, 1_000_000).unwrap();
    let sustained = machine.bus_mut().read16(0x1F80_1C0C);
    assert!(sustained > 0x3800 && sustained <= 0x4800, "ENVX reached sustain: {sustained:#x}");
    assert!(machine.last_vblank_pcm().len() >= 735 * 2);
    assert!(machine.last_vblank_pcm().iter().any(|&s| s != 0));

    // Key off and run two frames: ENVX releases down to zero.
    machine.bus_mut().write16(0x1F80_1D8C, 1); // KOFF voice 0
    machine.run_frames(2, 1_000_000).unwrap();
    assert_eq!(machine.bus_mut().read16(0x1F80_1C0C), 0, "ENVX returned to zero after key-off");
}

const MDEC_DATA: u32 = 0x1F80_1820;
const MDEC_STATUS: u32 = 0x1F80_1824;

/// Loads a luma quantization table whose DC step is 2 and a scale table whose first row is the
/// DC basis, 0x5A82, so a DC-only block decodes to one flat value.
fn mdec_tables(machine: &mut Machine) {
    let bus = machine.bus_mut();
    bus.write32(MDEC_STATUS, 0x8000_0000);
    bus.write32(MDEC_DATA, 0x4000_0000);
    bus.write32(MDEC_DATA, 2);
    for _ in 1..16 {
        bus.write32(MDEC_DATA, 0);
    }
    bus.write32(MDEC_DATA, 0x6000_0000);
    for word in 0..32 {
        bus.write32(MDEC_DATA, if word < 4 { 0x5A82_5A82 } else { 0 });
    }
}

#[test]
fn mdec_rounds_colour_at_the_requested_depth() {
    for (command, expected) in [(0x3000_0006, 0x9B7E_8E9B), (0x3800_0006, 0x4253_4253)] {
        let mut machine = Machine::new();
        mdec_tables(&mut machine);
        let bus = machine.bus_mut();
        bus.write32(MDEC_DATA, 0x4000_0001);
        for _ in 0..32 {
            bus.write32(MDEC_DATA, 0x0202_0202);
        }
        // DC levels 32, -40 and 64 give Cr = 8, Cb = -10 and Y = 16.
        bus.write32(MDEC_DATA, command);
        bus.write32(MDEC_DATA, 0xFE00_0420);
        bus.write32(MDEC_DATA, 0xFE00_07D8);
        for _ in 0..4 {
            bus.write32(MDEC_DATA, 0xFE00_0440);
        }
        assert_eq!(bus.read32(MDEC_DATA), expected);
    }
}

#[test]
fn mdec_decodes_a_flat_monochrome_block() {
    let mut machine = Machine::new();
    mdec_tables(&mut machine);
    let bus = machine.bus_mut();
    assert_eq!(bus.read32(MDEC_STATUS) >> 29, 0b100, "idle: output empty, not busy");
    // Decode, 8-bit unsigned, one parameter word: DC 64 at quantizer scale 1, then end of block.
    bus.write32(MDEC_DATA, (1 << 29) | (1 << 27) | 1);
    assert_ne!(bus.read32(MDEC_STATUS) & (1 << 29), 0, "busy while parameters remain");
    bus.write32(MDEC_DATA, 0xFE00_0440);
    let output: Vec<u32> = (0..16).map(|_| bus.read32(MDEC_DATA)).collect();
    // 64 × (2 × 0x5A82 >> 3) >> 13, twice, is 16; unsigned output adds 0x80.
    assert_eq!(output, vec![0x9090_9090; 16]);
    assert_eq!(bus.read32(MDEC_STATUS) >> 29, 0b100);
}

#[test]
fn xa_filter_and_spu_cd_input_control_movie_audio() {
    for (channel, control, expected) in [(1, 0xc001, true), (2, 0xc001, false), (1, 0xc000, false)] {
        let mut machine = Machine::new();
        let mut disc = MemoryDisc::from_data(&[0; 2048]);
        let raw = &mut disc.sectors[0];
        raw[16..24].copy_from_slice(&[1, 1, 0x64, 1, 1, 1, 0x64, 1]);
        for group in raw[24..].as_chunks_mut::<128>().0 {
            group[16..].fill(0xf1);
        }
        machine.insert_disc(Box::new(disc));
        idle(&mut machine, 0);
        let bus = machine.bus_mut();
        bus.spu.set_audio_render(true);
        for address in [0x1F80_1D80, 0x1F80_1D82, 0x1F80_1DB0, 0x1F80_1DB2] {
            bus.write16(address, 0x3fff);
        }
        bus.write16(0x1F80_1DAA, control);
        for (command, params) in [(0x0d, &[1, channel][..]), (0x0e, &[0xc8][..]), (0x1b, &[][..])] {
            cd_command(&mut machine, command, params);
            assert_eq!(cd_wait(&mut machine).0, 3);
        }
        let bus = machine.bus_mut();
        bus.cycles += 230_000;
        bus.sync();
        assert_eq!(bus.cdrom.xa_sectors, u64::from(channel == 1));
        bus.cycles = 530_000;
        bus.sync();
        // The capture buffers precede the SPU mixer enable bit.
        assert_eq!(bus.spu.ram()[..2048].iter().any(|&b| b != 0), channel == 1);
        let pcm = bus.spu.last_vblank_pcm();
        assert!(!pcm.is_empty());
        if expected {
            assert!(pcm.as_chunks::<2>().0.iter().any(|s| s[0] > 0 && s[1] < 0));
            cd_command(&mut machine, 0x09, &[]); // Pause disc playback mid-sector.
            let bus = machine.bus_mut();
            bus.cycles = 1_700_000;
            bus.sync();
            assert!(bus.spu.last_vblank_pcm().iter().all(|&s| s == 0));
            assert!(bus.spu.ram()[..2048].iter().all(|&b| b == 0));
        } else {
            assert!(pcm.iter().all(|&s| s == 0));
        }
    }
}
