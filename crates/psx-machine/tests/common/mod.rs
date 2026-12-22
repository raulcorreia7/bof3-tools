// SPDX-License-Identifier: MIT
//! An encoder for the MIPS I instructions the synthetic test programs use.
#![allow(dead_code)]

use psx_machine::Machine;

fn r(rs: u32, rt: u32, rd: u32, shamt: u32, funct: u32) -> u32 {
    (rs << 21) | (rt << 16) | (rd << 11) | (shamt << 6) | funct
}

fn i(op: u32, rs: u32, rt: u32, imm: i32) -> u32 {
    (op << 26) | (rs << 21) | (rt << 16) | (imm as u32 & 0xFFFF)
}

pub fn nop() -> u32 {
    0
}
pub fn sll(rd: u32, rt: u32, sa: u32) -> u32 {
    r(0, rt, rd, sa, 0x00)
}
pub fn srl(rd: u32, rt: u32, sa: u32) -> u32 {
    r(0, rt, rd, sa, 0x02)
}
pub fn sra(rd: u32, rt: u32, sa: u32) -> u32 {
    r(0, rt, rd, sa, 0x03)
}
pub fn jr(rs: u32) -> u32 {
    r(rs, 0, 0, 0, 0x08)
}
pub fn jalr(rd: u32, rs: u32) -> u32 {
    r(rs, 0, rd, 0, 0x09)
}
pub fn brk() -> u32 {
    0x0D
}
pub fn mfhi(rd: u32) -> u32 {
    r(0, 0, rd, 0, 0x10)
}
pub fn mflo(rd: u32) -> u32 {
    r(0, 0, rd, 0, 0x12)
}
pub fn mult(rs: u32, rt: u32) -> u32 {
    r(rs, rt, 0, 0, 0x18)
}
pub fn multu(rs: u32, rt: u32) -> u32 {
    r(rs, rt, 0, 0, 0x19)
}
pub fn div(rs: u32, rt: u32) -> u32 {
    r(rs, rt, 0, 0, 0x1A)
}
pub fn divu(rs: u32, rt: u32) -> u32 {
    r(rs, rt, 0, 0, 0x1B)
}
pub fn add(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x20)
}
pub fn addu(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x21)
}
pub fn sub(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x22)
}
pub fn subu(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x23)
}
pub fn and(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x24)
}
pub fn or(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x25)
}
pub fn xor(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x26)
}
pub fn nor(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x27)
}
pub fn slt(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x2A)
}
pub fn sltu(rd: u32, rs: u32, rt: u32) -> u32 {
    r(rs, rt, rd, 0, 0x2B)
}
pub fn bltzal(rs: u32, offset: i32) -> u32 {
    i(1, rs, 0x10, offset)
}
pub fn j(target: u32) -> u32 {
    (2 << 26) | ((target >> 2) & 0x03FF_FFFF)
}
pub fn jal(target: u32) -> u32 {
    (3 << 26) | ((target >> 2) & 0x03FF_FFFF)
}
pub fn beq(rs: u32, rt: u32, offset: i32) -> u32 {
    i(4, rs, rt, offset)
}
pub fn bne(rs: u32, rt: u32, offset: i32) -> u32 {
    i(5, rs, rt, offset)
}
pub fn addi(rt: u32, rs: u32, imm: i32) -> u32 {
    i(8, rs, rt, imm)
}
pub fn addiu(rt: u32, rs: u32, imm: i32) -> u32 {
    i(9, rs, rt, imm)
}
pub fn slti(rt: u32, rs: u32, imm: i32) -> u32 {
    i(0x0A, rs, rt, imm)
}
pub fn sltiu(rt: u32, rs: u32, imm: i32) -> u32 {
    i(0x0B, rs, rt, imm)
}
pub fn andi(rt: u32, rs: u32, imm: u32) -> u32 {
    i(0x0C, rs, rt, imm as i32)
}
pub fn ori(rt: u32, rs: u32, imm: u32) -> u32 {
    i(0x0D, rs, rt, imm as i32)
}
pub fn xori(rt: u32, rs: u32, imm: u32) -> u32 {
    i(0x0E, rs, rt, imm as i32)
}
pub fn lui(rt: u32, imm: u32) -> u32 {
    i(0x0F, 0, rt, imm as i32)
}
pub fn mfc0(rt: u32, rd: u32) -> u32 {
    (0x10 << 26) | (rt << 16) | (rd << 11)
}
pub fn mtc0(rt: u32, rd: u32) -> u32 {
    (0x10 << 26) | (4 << 21) | (rt << 16) | (rd << 11)
}
pub fn rfe() -> u32 {
    0x4200_0010
}
pub fn lw(rt: u32, offset: i32, base: u32) -> u32 {
    i(0x23, base, rt, offset)
}
pub fn sh(rt: u32, offset: i32, base: u32) -> u32 {
    i(0x29, base, rt, offset)
}
pub fn sw(rt: u32, offset: i32, base: u32) -> u32 {
    i(0x2B, base, rt, offset)
}

/// Loads a 32-bit constant into `rt` with `lui` and `ori`.
pub fn li(rt: u32, value: u32) -> [u32; 2] {
    [lui(rt, value >> 16), ori(rt, rt, value & 0xFFFF)]
}

/// Where test programs start.
pub const CODE: u32 = 0x8001_0000;

/// A machine with `program` at [`CODE`], exception vectors in RAM, followed by an endless loop
/// whose address it returns; the run stops there.
pub fn machine_with(program: &[u32]) -> (Machine, u32) {
    let mut machine = Machine::new();
    let mut words = program.to_vec();
    let end = CODE + 4 * words.len() as u32;
    words.push(j(end));
    words.push(nop());
    machine.write_words(CODE, &words);
    machine.cpu_mut().set_cop0(psx_machine::cpu::cop0::SR, 0);
    machine.cpu_mut().set_pc(CODE);
    (machine, end)
}

/// Runs `program` to its end and returns the machine.
pub fn run(program: &[u32]) -> Machine {
    let (mut machine, end) = machine_with(program);
    assert_eq!(machine.run_until_pc(end, 100_000), Ok(psx_machine::Stop::Pc));
    machine
}

/// Calls kernel function `function` of table `table` (0xA0, 0xB0 or 0xC0): the three-instruction
/// sequence the libraries use.
pub fn bios(table: u32, function: u32) -> [u32; 3] {
    [addiu(10, 0, table as i32), jalr(31, 10), addiu(9, 0, function as i32)]
}

/// A machine with the stand-in kernel, `program` at [`CODE`] and a stack; returns the end address.
pub fn kernel_with(program: &[u32]) -> (Machine, u32) {
    let mut machine = Machine::with_kernel();
    let mut words = program.to_vec();
    let end = CODE + 4 * words.len() as u32;
    words.push(j(end));
    words.push(nop());
    machine.write_words(CODE, &words);
    machine.cpu_mut().set_reg(29, 0x801F_FF00);
    machine.cpu_mut().set_pc(CODE);
    (machine, end)
}

/// The bytes of a PS-X EXE that loads `words` at `address` and starts there.
pub fn exe(address: u32, words: &[u32]) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x800];
    bytes[..8].copy_from_slice(b"PS-X EXE");
    bytes[0x10..0x14].copy_from_slice(&address.to_le_bytes());
    bytes[0x18..0x1C].copy_from_slice(&address.to_le_bytes());
    bytes[0x1C..0x20].copy_from_slice(&(4 * words.len() as u32).to_le_bytes());
    bytes.extend(words.iter().flat_map(|word| word.to_le_bytes()));
    bytes
}
