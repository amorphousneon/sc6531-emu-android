//! Thumb-1 (16-bit) instruction decoder and executor with ARMv5TE extensions
//! (`BLX` reg/imm, `POP {pc}` interworking, unaligned `LDR` rotation).

use crate::bus::Bus;
use crate::cpu::barrel::{ShiftType, shift_imm, shift_reg};
use crate::cpu::cpsr::Condition;
use crate::cpu::{Cpu, Exception, add_with_carry, sub_with_borrow};

/// Execute a single 16-bit Thumb instruction fetched at `instr_pc`.
///
/// On entry, `cpu.regs[15]` equals `instr_pc + 4`.
/// Returns `(cycles, branched)`.
pub fn execute(cpu: &mut Cpu, bus: &mut impl Bus, instr_pc: u32, instr: u16) -> (u32, bool) {
    let top3 = instr >> 13;
    match top3 {
        0b000 => {
            if (instr & 0x1800) == 0x1800 {
                // Format 2: Add/subtract
                exec_add_sub(cpu, instr)
            } else {
                // Format 1: Move shifted register
                exec_move_shifted(cpu, instr)
            }
        }
        // Format 3: Move/compare/add/subtract immediate
        0b001 => exec_imm_alu(cpu, instr),
        0b010 => match (instr >> 10) & 0b111 {
            // Format 4: ALU operations
            0b000 => exec_alu(cpu, instr),
            // Format 5: Hi register operations / BX / BLX reg
            0b001 => exec_hi_reg_or_bx(cpu, instr_pc, instr),
            // Format 6: PC-relative load
            0b010 | 0b011 => exec_pc_rel_load(cpu, bus, instr_pc, instr),
            // Format 7 & 8: Load/store with register offset or sign-extended halfword/byte
            _ => {
                if (instr & (1 << 9)) == 0 {
                    exec_ls_reg_offset(cpu, bus, instr)
                } else {
                    exec_ls_sign_ext(cpu, bus, instr)
                }
            }
        },
        // Format 9: Load/store with immediate offset
        0b011 => exec_ls_imm_offset(cpu, bus, instr),
        0b100 => {
            if (instr & (1 << 12)) == 0 {
                // Format 10: Load/store halfword immediate
                exec_ls_half_imm(cpu, bus, instr)
            } else {
                // Format 11: SP-relative load/store
                exec_sp_rel_ls(cpu, bus, instr)
            }
        }
        0b101 => {
            if (instr & (1 << 12)) == 0 {
                // Format 12: Load address
                exec_load_addr(cpu, instr_pc, instr)
            } else if (instr & 0x0F00) == 0x0000 {
                // Format 13: Add offset to SP
                exec_add_sp(cpu, instr)
            } else if (instr & 0x0F00) == 0x0E00 {
                // BKPT imm8
                cpu.raise_exception(Exception::PrefetchAbort, instr_pc);
                (3, true)
            } else if (instr & 0x0600) == 0x0400 {
                // Format 14: PUSH / POP
                exec_push_pop(cpu, bus, instr)
            } else {
                cpu.raise_exception(Exception::Undefined, instr_pc);
                (3, true)
            }
        }
        0b110 => {
            if (instr & (1 << 12)) == 0 {
                // Format 15: Multiple load/store (STMIA / LDMIA)
                exec_multi_ls(cpu, bus, instr)
            } else {
                let cond = (instr >> 8) & 0xF;
                if cond == 0xF {
                    // Format 17: SWI
                    cpu.raise_exception(Exception::Swi, instr_pc);
                    (3, true)
                } else if cond == 0xE {
                    // Permanently undefined
                    cpu.raise_exception(Exception::Undefined, instr_pc);
                    (3, true)
                } else {
                    // Format 16: Conditional branch
                    exec_cond_branch(cpu, instr_pc, instr, cond as u32)
                }
            }
        }
        _ => {
            let h = (instr >> 11) & 0b11;
            match h {
                // Format 18: Unconditional branch
                0b00 => exec_uncond_branch(cpu, instr_pc, instr),
                // Format 19: Paired 32-bit BL / BLX (imm)
                0b10 => {
                    // First half: LR = PC + (sext11(imm) << 12)
                    let off = ((((instr & 0x07FF) as i32) << 21) >> 9) as u32;
                    cpu.regs[14] = instr_pc.wrapping_add(4).wrapping_add(off);
                    (1, false)
                }
                0b11 => {
                    // Second half: BL
                    let off = ((instr & 0x07FF) as u32) << 1;
                    let target = cpu.regs[14].wrapping_add(off) & !1;
                    cpu.regs[14] = instr_pc.wrapping_add(2) | 1;
                    cpu.regs[15] = target;
                    (3, true)
                }
                _ => {
                    // 0b01: Second half: BLX imm (ARMv5TE, switches to ARM state)
                    let off = ((instr & 0x07FF) as u32) << 1;
                    let target = cpu.regs[14].wrapping_add(off) & !3;
                    cpu.regs[14] = instr_pc.wrapping_add(2) | 1;
                    cpu.cpsr.set_t(false);
                    cpu.regs[15] = target;
                    (3, true)
                }
            }
        }
    }
}

/// Format 1: Move shifted register (`LSL`/`LSR`/`ASR` by 5-bit immediate).
fn exec_move_shifted(cpu: &mut Cpu, instr: u16) -> (u32, bool) {
    let shift_type = ShiftType::from_bits(((instr >> 11) & 0b11) as u32);
    let imm5 = ((instr >> 6) & 0x1F) as u8;
    let rs = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;

    let res = shift_imm(cpu.regs[rs], shift_type, imm5, cpu.cpsr.c());
    cpu.regs[rd] = res.value;
    cpu.cpsr.set_nzc(res.value, res.carry);
    (1, false)
}

/// Format 2: Add/subtract (register or 3-bit immediate).
fn exec_add_sub(cpu: &mut Cpu, instr: u16) -> (u32, bool) {
    let is_imm = (instr & (1 << 10)) != 0;
    let is_sub = (instr & (1 << 9)) != 0;
    let rn_or_imm = ((instr >> 6) & 0x7) as u32;
    let rs = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;

    let lhs = cpu.regs[rs];
    let rhs = if is_imm {
        rn_or_imm
    } else {
        cpu.regs[rn_or_imm as usize]
    };

    let (res, c, v) = if is_sub {
        sub_with_borrow(lhs, rhs, true)
    } else {
        add_with_carry(lhs, rhs, false)
    };
    cpu.regs[rd] = res;
    cpu.cpsr.set_nzcv(res, c, v);
    (1, false)
}

/// Format 3: Move/compare/add/subtract 8-bit immediate.
fn exec_imm_alu(cpu: &mut Cpu, instr: u16) -> (u32, bool) {
    let op = (instr >> 11) & 0b11;
    let rd = ((instr >> 8) & 0x7) as usize;
    let imm8 = (instr & 0xFF) as u32;

    match op {
        0b00 => {
            // MOV
            cpu.regs[rd] = imm8;
            cpu.cpsr.set_nz(imm8);
        }
        0b01 => {
            // CMP
            let (res, c, v) = sub_with_borrow(cpu.regs[rd], imm8, true);
            cpu.cpsr.set_nzcv(res, c, v);
        }
        0b10 => {
            // ADD
            let (res, c, v) = add_with_carry(cpu.regs[rd], imm8, false);
            cpu.regs[rd] = res;
            cpu.cpsr.set_nzcv(res, c, v);
        }
        _ => {
            // SUB
            let (res, c, v) = sub_with_borrow(cpu.regs[rd], imm8, true);
            cpu.regs[rd] = res;
            cpu.cpsr.set_nzcv(res, c, v);
        }
    }
    (1, false)
}

/// Format 4: Register ALU operations.
fn exec_alu(cpu: &mut Cpu, instr: u16) -> (u32, bool) {
    let op = (instr >> 6) & 0xF;
    let rs = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;
    let a = cpu.regs[rd];
    let b = cpu.regs[rs];

    match op {
        0x0 => {
            let r = a & b;
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
        }
        0x1 => {
            let r = a ^ b;
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
        }
        0x2 => {
            let res = shift_reg(a, ShiftType::Lsl, b, cpu.cpsr.c());
            cpu.regs[rd] = res.value;
            cpu.cpsr.set_nzc(res.value, res.carry);
            return (2, false);
        }
        0x3 => {
            let res = shift_reg(a, ShiftType::Lsr, b, cpu.cpsr.c());
            cpu.regs[rd] = res.value;
            cpu.cpsr.set_nzc(res.value, res.carry);
            return (2, false);
        }
        0x4 => {
            let res = shift_reg(a, ShiftType::Asr, b, cpu.cpsr.c());
            cpu.regs[rd] = res.value;
            cpu.cpsr.set_nzc(res.value, res.carry);
            return (2, false);
        }
        0x5 => {
            let (r, c, v) = add_with_carry(a, b, cpu.cpsr.c());
            cpu.regs[rd] = r;
            cpu.cpsr.set_nzcv(r, c, v);
        }
        0x6 => {
            let (r, c, v) = sub_with_borrow(a, b, cpu.cpsr.c());
            cpu.regs[rd] = r;
            cpu.cpsr.set_nzcv(r, c, v);
        }
        0x7 => {
            let res = shift_reg(a, ShiftType::Ror, b, cpu.cpsr.c());
            cpu.regs[rd] = res.value;
            cpu.cpsr.set_nzc(res.value, res.carry);
            return (2, false);
        }
        0x8 => cpu.cpsr.set_nz(a & b), // TST
        0x9 => {
            // NEG
            let (r, c, v) = sub_with_borrow(0, b, true);
            cpu.regs[rd] = r;
            cpu.cpsr.set_nzcv(r, c, v);
        }
        0xA => {
            // CMP
            let (r, c, v) = sub_with_borrow(a, b, true);
            cpu.cpsr.set_nzcv(r, c, v);
        }
        0xB => {
            // CMN
            let (r, c, v) = add_with_carry(a, b, false);
            cpu.cpsr.set_nzcv(r, c, v);
        }
        0xC => {
            let r = a | b;
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
        }
        0xD => {
            // MUL
            let r = a.wrapping_mul(b);
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
            return (2, false);
        }
        0xE => {
            let r = a & !b;
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
        }
        _ => {
            // MVN
            let r = !b;
            cpu.regs[rd] = r;
            cpu.cpsr.set_nz(r);
        }
    }
    (1, false)
}

/// Format 5: Hi register operations (`ADD`, `CMP`, `MOV`) and `BX`/`BLX` reg.
fn exec_hi_reg_or_bx(cpu: &mut Cpu, instr_pc: u32, instr: u16) -> (u32, bool) {
    let op = (instr >> 8) & 0b11;
    let h1 = (instr >> 7) & 1;
    let h2 = (instr >> 6) & 1;
    let rs = ((h2 << 3) | ((instr >> 3) & 0x7)) as usize;
    let rd = ((h1 << 3) | (instr & 0x7)) as usize;

    match op {
        0b00 => {
            // ADD Rd, Rs (no flags)
            let res = cpu.regs[rd].wrapping_add(cpu.regs[rs]);
            if rd == 15 {
                cpu.write_pc_aligned(res);
                (3, true)
            } else {
                cpu.regs[rd] = res;
                (1, false)
            }
        }
        0b01 => {
            // CMP Rd, Rs
            let (res, c, v) = sub_with_borrow(cpu.regs[rd], cpu.regs[rs], true);
            cpu.cpsr.set_nzcv(res, c, v);
            (1, false)
        }
        0b10 => {
            // MOV Rd, Rs (no flags)
            let val = cpu.regs[rs];
            if rd == 15 {
                cpu.write_pc_aligned(val);
                (3, true)
            } else {
                cpu.regs[rd] = val;
                (1, false)
            }
        }
        _ => {
            // BX (h1 == 0) / BLX reg (h1 == 1, ARMv5TE)
            let target = cpu.regs[rs];
            if h1 == 1 {
                cpu.regs[14] = instr_pc.wrapping_add(2) | 1;
            }
            cpu.bx_to(target);
            (3, true)
        }
    }
}

/// Format 6: PC-relative load (`LDR Rd, [PC, #imm*4]`).
fn exec_pc_rel_load(cpu: &mut Cpu, bus: &mut impl Bus, instr_pc: u32, instr: u16) -> (u32, bool) {
    let rd = ((instr >> 8) & 0x7) as usize;
    let imm = ((instr & 0xFF) as u32) << 2;
    let base = instr_pc.wrapping_add(4) & !3;
    cpu.regs[rd] = bus.read32(base.wrapping_add(imm));
    (3, false)
}

/// Format 7: Load/store with register offset (`STR`, `STRB`, `LDR`, `LDRB`).
fn exec_ls_reg_offset(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let op = (instr >> 10) & 0b11;
    let ro = ((instr >> 6) & 0x7) as usize;
    let rb = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;
    let addr = cpu.regs[rb].wrapping_add(cpu.regs[ro]);

    match op {
        0b00 => {
            bus.write32(addr & !3, cpu.regs[rd]);
            (2, false)
        }
        0b01 => {
            bus.write8(addr, cpu.regs[rd] as u8);
            (2, false)
        }
        0b10 => {
            let val = bus.read32(addr & !3).rotate_right((addr & 3) * 8);
            cpu.regs[rd] = val;
            (3, false)
        }
        _ => {
            cpu.regs[rd] = bus.read8(addr) as u32;
            (3, false)
        }
    }
}

/// Format 8: Load/store sign-extended byte/halfword (`STRH`, `LDSB`, `LDRH`, `LDSH`).
fn exec_ls_sign_ext(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let op = (instr >> 10) & 0b11;
    let ro = ((instr >> 6) & 0x7) as usize;
    let rb = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;
    let addr = cpu.regs[rb].wrapping_add(cpu.regs[ro]);

    match op {
        0b00 => {
            bus.write16(addr & !1, cpu.regs[rd] as u16);
            (2, false)
        }
        0b01 => {
            cpu.regs[rd] = bus.read8(addr) as i8 as i32 as u32;
            (3, false)
        }
        0b10 => {
            let raw = bus.read16(addr & !1) as u32;
            cpu.regs[rd] = if (addr & 1) != 0 {
                raw.rotate_right(8)
            } else {
                raw
            };
            (3, false)
        }
        _ => {
            cpu.regs[rd] = if (addr & 1) != 0 {
                bus.read8(addr) as i8 as i32 as u32
            } else {
                bus.read16(addr) as i16 as i32 as u32
            };
            (3, false)
        }
    }
}

/// Format 9: Load/store with immediate offset (`STR`, `LDR`, `STRB`, `LDRB`).
fn exec_ls_imm_offset(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let byte = (instr & (1 << 12)) != 0;
    let load = (instr & (1 << 11)) != 0;
    let imm5 = ((instr >> 6) & 0x1F) as u32;
    let rb = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;
    let addr = cpu.regs[rb].wrapping_add(if byte { imm5 } else { imm5 << 2 });

    match (byte, load) {
        (false, false) => {
            bus.write32(addr & !3, cpu.regs[rd]);
            (2, false)
        }
        (false, true) => {
            let val = bus.read32(addr & !3).rotate_right((addr & 3) * 8);
            cpu.regs[rd] = val;
            (3, false)
        }
        (true, false) => {
            bus.write8(addr, cpu.regs[rd] as u8);
            (2, false)
        }
        (true, true) => {
            cpu.regs[rd] = bus.read8(addr) as u32;
            (3, false)
        }
    }
}

/// Format 10: Load/store halfword with immediate offset (`STRH`, `LDRH`).
fn exec_ls_half_imm(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let load = (instr & (1 << 11)) != 0;
    let imm = (((instr >> 6) & 0x1F) as u32) << 1;
    let rb = ((instr >> 3) & 0x7) as usize;
    let rd = (instr & 0x7) as usize;
    let addr = cpu.regs[rb].wrapping_add(imm);

    if load {
        let raw = bus.read16(addr & !1) as u32;
        cpu.regs[rd] = if (addr & 1) != 0 {
            raw.rotate_right(8)
        } else {
            raw
        };
        (3, false)
    } else {
        bus.write16(addr & !1, cpu.regs[rd] as u16);
        (2, false)
    }
}

/// Format 11: SP-relative load/store (`STR`, `LDR`).
fn exec_sp_rel_ls(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let load = (instr & (1 << 11)) != 0;
    let rd = ((instr >> 8) & 0x7) as usize;
    let imm = ((instr & 0xFF) as u32) << 2;
    let addr = cpu.regs[13].wrapping_add(imm);

    if load {
        cpu.regs[rd] = bus.read32(addr & !3).rotate_right((addr & 3) * 8);
        (3, false)
    } else {
        bus.write32(addr & !3, cpu.regs[rd]);
        (2, false)
    }
}

/// Format 12: Load address (`ADD Rd, PC/SP, #imm*4`).
fn exec_load_addr(cpu: &mut Cpu, instr_pc: u32, instr: u16) -> (u32, bool) {
    let use_sp = (instr & (1 << 11)) != 0;
    let rd = ((instr >> 8) & 0x7) as usize;
    let imm = ((instr & 0xFF) as u32) << 2;
    let base = if use_sp {
        cpu.regs[13]
    } else {
        instr_pc.wrapping_add(4) & !3
    };
    cpu.regs[rd] = base.wrapping_add(imm);
    (1, false)
}

/// Format 13: Add offset to stack pointer (`ADD SP, #±imm*4`).
fn exec_add_sp(cpu: &mut Cpu, instr: u16) -> (u32, bool) {
    let neg = (instr & (1 << 7)) != 0;
    let imm = ((instr & 0x7F) as u32) << 2;
    cpu.regs[13] = if neg {
        cpu.regs[13].wrapping_sub(imm)
    } else {
        cpu.regs[13].wrapping_add(imm)
    };
    (1, false)
}

/// Format 14: `PUSH {rlist, lr}` / `POP {rlist, pc}` (ARMv5 `POP {pc}` interworks).
fn exec_push_pop(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let load = (instr & (1 << 11)) != 0;
    let pclr = (instr & (1 << 8)) != 0;
    let rlist = (instr & 0xFF) as u32;
    let count = rlist.count_ones() + (pclr as u32);

    if load {
        let mut addr = cpu.regs[13] & !3;
        for r in 0..8 {
            if (rlist & (1 << r)) != 0 {
                cpu.regs[r] = bus.read32(addr);
                addr = addr.wrapping_add(4);
            }
        }
        let mut branched = false;
        if pclr {
            let target = bus.read32(addr);
            // ARMv5TE: POP {pc} switches to ARM if bit 0 == 0.
            cpu.bx_to(target);
            branched = true;
        }
        cpu.regs[13] = cpu.regs[13].wrapping_add(count * 4);
        (2 + count, branched)
    } else {
        let new_sp = cpu.regs[13].wrapping_sub(count * 4);
        let mut addr = new_sp & !3;
        for r in 0..8 {
            if (rlist & (1 << r)) != 0 {
                bus.write32(addr, cpu.regs[r]);
                addr = addr.wrapping_add(4);
            }
        }
        if pclr {
            bus.write32(addr, cpu.regs[14]);
        }
        cpu.regs[13] = new_sp;
        (1 + count, false)
    }
}

/// Format 15: Multiple load/store (`STMIA` / `LDMIA`).
fn exec_multi_ls(cpu: &mut Cpu, bus: &mut impl Bus, instr: u16) -> (u32, bool) {
    let load = (instr & (1 << 11)) != 0;
    let rb = ((instr >> 8) & 0x7) as usize;
    let rlist = (instr & 0xFF) as u32;

    let base = cpu.regs[rb];
    let empty = rlist == 0;
    let count = if empty { 16u32 } else { rlist.count_ones() };
    let final_base = base.wrapping_add(count * 4);
    let effective = if empty { 1u32 << 15 } else { rlist };
    let rb_in_list = (rlist & (1 << rb)) != 0;
    let mut addr = base & !3;

    if load {
        let mut branched = false;
        for r in 0..16 {
            if (effective & (1 << r)) == 0 {
                continue;
            }
            let val = bus.read32(addr);
            addr = addr.wrapping_add(4);
            if r == 15 {
                cpu.write_pc_aligned(val);
                branched = true;
            } else {
                cpu.regs[r] = val;
            }
        }
        if !rb_in_list {
            cpu.regs[rb] = final_base;
        }
        (2 + count, branched)
    } else {
        let lowest = effective.trailing_zeros() as usize;
        for r in 0..16 {
            if (effective & (1 << r)) == 0 {
                continue;
            }
            let val = if r == 15 {
                cpu.regs[15].wrapping_add(2)
            } else if r == rb && rb_in_list && r != lowest {
                final_base
            } else {
                cpu.regs[r]
            };
            bus.write32(addr, val);
            addr = addr.wrapping_add(4);
        }
        cpu.regs[rb] = final_base;
        (1 + count, false)
    }
}

/// Format 16: Conditional branch (`B<cond> label`).
fn exec_cond_branch(cpu: &mut Cpu, instr_pc: u32, instr: u16, cond: u32) -> (u32, bool) {
    if !cpu.cpsr.cond_passed(Condition::from_bits(cond)) {
        return (1, false);
    }
    let off = ((instr & 0xFF) as i8 as i32) << 1;
    cpu.regs[15] = instr_pc.wrapping_add(4).wrapping_add(off as u32) & !1;
    (3, true)
}

/// Format 18: Unconditional branch (`B label`).
fn exec_uncond_branch(cpu: &mut Cpu, instr_pc: u32, instr: u16) -> (u32, bool) {
    let off = ((((instr & 0x07FF) as i32) << 21) >> 20) as u32;
    cpu.regs[15] = instr_pc.wrapping_add(4).wrapping_add(off) & !1;
    (3, true)
}
