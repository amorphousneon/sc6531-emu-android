//! ARM926EJ-S (ARMv5TE + Thumb) CPU state, register banking, exceptions, and step loop.

pub mod arm;
pub mod barrel;
pub mod cp15;
pub mod cpsr;
pub mod thumb;

pub use barrel::{ShiftResult, ShiftType, decode_imm12, shift_imm, shift_reg};
pub use cp15::Cp15;
pub use cpsr::{Condition, Cpsr, Mode};

use crate::bus::{AccessType, Bus, TranslationFault};

/// Default SC6531E internal SRAM SVC stack pointer on reset.
pub const DEFAULT_SVC_SP: u32 = 0x4000_2000;

/// Exception vector offsets (relative to `0x0000_0000`, or `0xFFFF_0000` with Hivecs).
pub const VEC_RESET: u32 = 0x00;
pub const VEC_UNDEF: u32 = 0x04;
pub const VEC_SWI: u32 = 0x08;
pub const VEC_PREFETCH_ABORT: u32 = 0x0C;
pub const VEC_DATA_ABORT: u32 = 0x10;
pub const VEC_IRQ: u32 = 0x18;
pub const VEC_FIQ: u32 = 0x1C;

/// ARM926EJ-S exception types.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Exception {
    Reset,
    Undefined,
    Swi,
    PrefetchAbort,
    DataAbort,
    Irq,
    Fiq,
}

/// ARM926EJ-S architectural state.
///
/// Between calls to [`Cpu::step`], `regs[15]` holds the address of the next
/// instruction to fetch. During execution of an instruction, `regs[15]` is set
/// to `instr_pc + 8` (ARM) or `instr_pc + 4` (Thumb) to match pipeline visibility.
#[derive(Clone, Debug)]
pub struct Cpu {
    /// Active register file (`r0..=r15`, where `r13 = SP`, `r14 = LR`, `r15 = PC`).
    pub regs: [u32; 16],
    /// Current Program Status Register.
    pub cpsr: Cpsr,
    /// Saved `r8..=r12` for User/System/IRQ/SVC/ABT/UND when FIQ is active.
    bank_usr_r8_r12: [u32; 5],
    /// Saved `r8..=r12` for FIQ when a non-FIQ mode is active.
    bank_fiq_r8_r12: [u32; 5],
    /// Saved `[r13, r14]` indexed by `Mode::bank_index()`.
    bank_r13_r14: [[u32; 2]; 6],
    /// Saved `SPSR` indexed by `Mode::spsr_index()`.
    spsr: [Cpsr; 5],
    /// CP15 system control coprocessor stub.
    pub cp15: Cp15,
    /// Total executed instruction count.
    pub cycles: u64,
    /// Halted flag (e.g. wait-for-interrupt or fatal trap).
    pub halted: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

/// Ephemeral `Bus` wrapper active only when `CP15 c1.M == 1`.
///
/// Translates data accesses via `cp15` while reading page tables directly from `inner`.
struct MmuBus<'a, B: Bus> {
    inner: &'a mut B,
    cp15: &'a mut Cp15,
    privileged: bool,
    fault: Option<TranslationFault>,
}

impl<B: Bus> MmuBus<'_, B> {
    #[inline]
    fn translate(&mut self, vaddr: u32, access: AccessType) -> Option<u32> {
        if self.fault.is_some() {
            return None;
        }
        match self.cp15.translate_va(self.inner, vaddr, access, self.privileged) {
            Ok(paddr) => Some(paddr),
            Err(f) => {
                self.cp15.record_fault(f);
                self.fault = Some(f);
                None
            }
        }
    }
}

impl<B: Bus> Bus for MmuBus<'_, B> {
    fn read8(&mut self, addr: u32) -> u8 {
        self.translate(addr, AccessType::Read)
            .map(|p| self.inner.read8(p))
            .unwrap_or(0)
    }
    fn read16(&mut self, addr: u32) -> u16 {
        self.translate(addr, AccessType::Read)
            .map(|p| self.inner.read16(p))
            .unwrap_or(0)
    }
    fn read32(&mut self, addr: u32) -> u32 {
        self.translate(addr, AccessType::Read)
            .map(|p| self.inner.read32(p))
            .unwrap_or(0)
    }
    fn write8(&mut self, addr: u32, val: u8) {
        if let Some(p) = self.translate(addr, AccessType::Write) {
            self.inner.write8(p, val);
        }
    }
    fn write16(&mut self, addr: u32, val: u16) {
        if let Some(p) = self.translate(addr, AccessType::Write) {
            self.inner.write16(p, val);
        }
    }
    fn write32(&mut self, addr: u32, val: u32) {
        if let Some(p) = self.translate(addr, AccessType::Write) {
            self.inner.write32(p, val);
        }
    }
}

impl Cpu {
    /// Construct a CPU in its post-reset Supervisor state.
    pub fn new() -> Self {
        let mut cpu = Self {
            regs: [0; 16],
            cpsr: Cpsr::reset(),
            bank_usr_r8_r12: [0; 5],
            bank_fiq_r8_r12: [0; 5],
            bank_r13_r14: [[0; 2]; 6],
            spsr: [Cpsr(0); 5],
            cp15: Cp15::new(),
            cycles: 0,
            halted: false,
        };
        cpu.regs[13] = DEFAULT_SVC_SP;
        cpu
    }

    /// Reset CPU state and jump to `entry_pc` in Supervisor/ARM mode.
    pub fn reset(&mut self, entry_pc: u32, svc_sp: u32) {
        *self = Self::new();
        self.regs[13] = svc_sp;
        self.regs[15] = entry_pc;
    }

    /// Fetch, decode, and execute a single ARM or Thumb instruction.
    ///
    /// Returns an approximate cycle count for the executed instruction.
    pub fn step(&mut self, bus: &mut impl Bus) -> u32 {
        if self.halted {
            return 1;
        }

        // Check pending unmasked FIQ/IRQ lines before fetching the next instruction.
        if !self.cpsr.f() && bus.fiq_pending() {
            let pc = if self.cpsr.t() {
                self.regs[15] & !1
            } else {
                self.regs[15] & !3
            };
            self.raise_exception(Exception::Fiq, pc);
            self.cycles = self.cycles.wrapping_add(3);
            return 3;
        }
        if !self.cpsr.i() && bus.irq_pending() {
            let pc = if self.cpsr.t() {
                self.regs[15] & !1
            } else {
                self.regs[15] & !3
            };
            self.raise_exception(Exception::Irq, pc);
            self.cycles = self.cycles.wrapping_add(3);
            return 3;
        }

        let mmu_on = self.cp15.mmu_enabled();
        // Only the MMU bus needs the privilege bit; on Stage 1 (MMU off) avoid
        // decoding CPSR mode on every instruction.
        let priv_mode = mmu_on && (self.cpsr.raw() & Cpsr::MODE_MASK) != Mode::User.bits();

        let (cycles, branched, instr_pc, step_size) = if self.cpsr.t() {
            let pc = self.regs[15] & !1;
            let instr = if mmu_on {
                match self.cp15.translate_va(bus, pc, AccessType::Fetch, priv_mode) {
                    Ok(p) => bus.read16(p),
                    Err(f) => {
                        self.cp15.record_fault(f);
                        self.raise_exception(Exception::PrefetchAbort, pc);
                        self.cycles = self.cycles.wrapping_add(3);
                        return 3;
                    }
                }
            } else {
                bus.read16(pc)
            };
            // Thumb pipeline visibility: PC reads as instr_pc + 4.
            self.regs[15] = pc.wrapping_add(4);
            let (cyc, br) = if mmu_on {
                let saved_regs = self.regs;
                let saved_cpsr = self.cpsr;
                let mut cp15 = std::mem::take(&mut self.cp15);
                let mut mbus = MmuBus {
                    inner: bus,
                    cp15: &mut cp15,
                    privileged: priv_mode,
                    fault: None,
                };
                let res = thumb::execute(self, &mut mbus, pc, instr);
                let fault = mbus.fault;
                self.cp15 = cp15;
                if fault.is_some() {
                    // ARM926EJ-S Base Restored Abort Model: undo base writeback / partial updates.
                    self.set_cpsr(saved_cpsr);
                    self.regs = saved_regs;
                    self.raise_exception(Exception::DataAbort, pc);
                    self.cycles = self.cycles.wrapping_add(3);
                    return 3;
                }
                res
            } else {
                thumb::execute(self, bus, pc, instr)
            };
            (cyc, br, pc, 2u32)
        } else {
            let pc = self.regs[15] & !3;
            let instr = if mmu_on {
                match self.cp15.translate_va(bus, pc, AccessType::Fetch, priv_mode) {
                    Ok(p) => bus.read32(p),
                    Err(f) => {
                        self.cp15.record_fault(f);
                        self.raise_exception(Exception::PrefetchAbort, pc);
                        self.cycles = self.cycles.wrapping_add(3);
                        return 3;
                    }
                }
            } else {
                bus.read32(pc)
            };
            // ARM pipeline visibility: PC reads as instr_pc + 8.
            self.regs[15] = pc.wrapping_add(8);
            // CP15 MRC/MCR instructions never access memory, so execute them directly
            // against `self.cp15` without swapping through `MmuBus`.
            let is_cp15_reg = (instr & 0x0F00_0F10) == 0x0E00_0F10;
            let (cyc, br) = if mmu_on && !is_cp15_reg {
                let saved_regs = self.regs;
                let saved_cpsr = self.cpsr;
                let mut cp15 = std::mem::take(&mut self.cp15);
                let mut mbus = MmuBus {
                    inner: bus,
                    cp15: &mut cp15,
                    privileged: priv_mode,
                    fault: None,
                };
                let res = arm::execute(self, &mut mbus, pc, instr);
                let fault = mbus.fault;
                self.cp15 = cp15;
                if fault.is_some() {
                    // ARM926EJ-S Base Restored Abort Model: undo base writeback / partial updates.
                    self.set_cpsr(saved_cpsr);
                    self.regs = saved_regs;
                    self.raise_exception(Exception::DataAbort, pc);
                    self.cycles = self.cycles.wrapping_add(3);
                    return 3;
                }
                res
            } else {
                arm::execute(self, bus, pc, instr)
            };
            (cyc, br, pc, 4u32)
        };

        if !branched {
            self.regs[15] = instr_pc.wrapping_add(step_size);
        }
        self.cycles = self.cycles.wrapping_add(cycles as u64);
        cycles
    }

    /// Enter an ARM exception vector, saving `LR` and `SPSR`, switching mode,
    /// forcing ARM state (`T=0`), disabling IRQs (and FIQs on Reset/FIQ), and
    /// jumping to `vector_base() + offset`.
    pub fn raise_exception(&mut self, kind: Exception, instr_pc: u32) {
        let old_cpsr = self.cpsr;
        let thumb = old_cpsr.t();

        let (new_mode, vec_offset, lr, disable_fiq) = match kind {
            Exception::Reset => (Mode::Supervisor, VEC_RESET, 0, true),
            Exception::Undefined => {
                let ret = if thumb {
                    instr_pc.wrapping_add(2)
                } else {
                    instr_pc.wrapping_add(4)
                };
                (Mode::Undefined, VEC_UNDEF, ret, false)
            }
            Exception::Swi => {
                let ret = if thumb {
                    instr_pc.wrapping_add(2)
                } else {
                    instr_pc.wrapping_add(4)
                };
                (Mode::Supervisor, VEC_SWI, ret, false)
            }
            Exception::PrefetchAbort => {
                (Mode::Abort, VEC_PREFETCH_ABORT, instr_pc.wrapping_add(4), false)
            }
            Exception::DataAbort => {
                (Mode::Abort, VEC_DATA_ABORT, instr_pc.wrapping_add(8), false)
            }
            Exception::Irq => (Mode::Irq, VEC_IRQ, instr_pc.wrapping_add(4), false),
            Exception::Fiq => (Mode::Fiq, VEC_FIQ, instr_pc.wrapping_add(4), true),
        };

        self.switch_mode(new_mode);
        if kind != Exception::Reset {
            self.set_spsr(old_cpsr);
        }
        self.regs[14] = lr;
        self.cpsr.set_t(false);
        self.cpsr.set_i(true);
        if disable_fiq {
            self.cpsr.set_f(true);
        }
        self.regs[15] = self.vector_base().wrapping_add(vec_offset);
    }

    /// Perform an interworking branch (`BX` / `BLX` / `BXJ` / ARMv5 `LDR pc` / `POP {pc}`).
    #[inline]
    pub fn bx_to(&mut self, target: u32) {
        if (target & 1) != 0 {
            self.cpsr.set_t(true);
            self.regs[15] = target & !1;
        } else {
            self.cpsr.set_t(false);
            self.regs[15] = target & !3;
        }
    }

    /// Write `PC` without changing the `T` state bit, aligning to the current ISA width.
    #[inline]
    pub fn write_pc_aligned(&mut self, target: u32) {
        if self.cpsr.t() {
            self.regs[15] = target & !1;
        } else {
            self.regs[15] = target & !3;
        }
    }

    #[inline]
    pub fn mode(&self) -> Mode {
        self.cpsr
            .mode()
            .expect("CPSR must contain a valid ARM926EJ-S mode")
    }

    #[inline]
    pub fn reg(&self, n: usize) -> u32 {
        self.regs[n]
    }

    #[inline]
    pub fn set_reg(&mut self, n: usize, val: u32) {
        self.regs[n] = val;
    }

    #[inline]
    pub fn sp(&self) -> u32 {
        self.regs[13]
    }
    #[inline]
    pub fn set_sp(&mut self, val: u32) {
        self.regs[13] = val;
    }

    #[inline]
    pub fn lr(&self) -> u32 {
        self.regs[14]
    }
    #[inline]
    pub fn set_lr(&mut self, val: u32) {
        self.regs[14] = val;
    }

    #[inline]
    pub fn pc(&self) -> u32 {
        self.regs[15]
    }
    #[inline]
    pub fn set_pc(&mut self, val: u32) {
        self.regs[15] = val;
    }

    /// Read a register from the User/System bank (used by `LDM`/`STM` with `^`).
    pub fn read_user_reg(&self, n: usize) -> u32 {
        let mode = self.mode();
        match n {
            8..=12 if mode == Mode::Fiq => self.bank_usr_r8_r12[n - 8],
            13 | 14 if mode.bank_index() != 0 => self.bank_r13_r14[0][n - 13],
            _ => self.regs[n],
        }
    }

    /// Write a register in the User/System bank (used by `LDM`/`STM` with `^`).
    pub fn write_user_reg(&mut self, n: usize, val: u32) {
        let mode = self.mode();
        match n {
            8..=12 if mode == Mode::Fiq => self.bank_usr_r8_r12[n - 8] = val,
            13 | 14 if mode.bank_index() != 0 => self.bank_r13_r14[0][n - 13] = val,
            _ => self.regs[n] = val,
        }
    }

    /// Read the active mode's `SPSR`, or `None` in User/System mode.
    #[inline]
    pub fn spsr(&self) -> Option<Cpsr> {
        self.spsr_for_mode(self.mode())
    }

    /// Write the active mode's `SPSR` (ignored in User/System mode).
    #[inline]
    pub fn set_spsr(&mut self, val: Cpsr) {
        self.set_spsr_for_mode(self.mode(), val);
    }

    #[inline]
    pub fn spsr_for_mode(&self, mode: Mode) -> Option<Cpsr> {
        mode.spsr_index().map(|idx| self.spsr[idx])
    }

    #[inline]
    pub fn set_spsr_for_mode(&mut self, mode: Mode, val: Cpsr) {
        if let Some(idx) = mode.spsr_index() {
            self.spsr[idx] = val;
        }
    }

    /// Switch processor mode, swapping banked `r8..=r12` and `r13..=r14` registers.
    pub fn switch_mode(&mut self, new_mode: Mode) {
        let old_mode = self.mode();
        let old_bank = old_mode.bank_index();
        let new_bank = new_mode.bank_index();

        if old_bank != new_bank {
            // Save outgoing r13/r14.
            self.bank_r13_r14[old_bank][0] = self.regs[13];
            self.bank_r13_r14[old_bank][1] = self.regs[14];

            // Swap r8..r12 when entering or leaving FIQ.
            if old_mode == Mode::Fiq {
                self.bank_fiq_r8_r12.copy_from_slice(&self.regs[8..13]);
                self.regs[8..13].copy_from_slice(&self.bank_usr_r8_r12);
            } else if new_mode == Mode::Fiq {
                self.bank_usr_r8_r12.copy_from_slice(&self.regs[8..13]);
                self.regs[8..13].copy_from_slice(&self.bank_fiq_r8_r12);
            }

            // Load incoming r13/r14.
            self.regs[13] = self.bank_r13_r14[new_bank][0];
            self.regs[14] = self.bank_r13_r14[new_bank][1];
        }

        self.cpsr.set_mode(new_mode);
    }

    /// Replace `CPSR` and switch register banks if the mode bits changed to a valid mode.
    ///
    /// Invalid mode encodings leave the existing bank active while updating non-mode bits.
    pub fn set_cpsr(&mut self, new_cpsr: Cpsr) {
        if let Some(new_mode) = new_cpsr.mode() {
            if new_mode != self.mode() {
                self.switch_mode(new_mode);
            }
            self.cpsr = new_cpsr;
        } else {
            let keep_mode = self.cpsr.raw() & Cpsr::MODE_MASK;
            self.cpsr = Cpsr((new_cpsr.raw() & !Cpsr::MODE_MASK) | keep_mode);
        }
    }

    /// Compute the base address of the exception vector table.
    #[inline]
    pub fn vector_base(&self) -> u32 {
        if self.cp15.high_vectors() {
            0xFFFF_0000
        } else {
            0x0000_0000
        }
    }
}

/// 32-bit addition with carry-in, returning `(result, carry_out, signed_overflow)`.
///
/// Use with `carry_in = false` for `ADD`/`CMN` and `carry_in = cpsr.c()` for `ADC`.
#[inline]
pub fn add_with_carry(lhs: u32, rhs: u32, carry_in: bool) -> (u32, bool, bool) {
    let sum = (lhs as u64) + (rhs as u64) + (carry_in as u64);
    let result = sum as u32;
    let carry = (sum >> 32) != 0;
    let overflow = (!(lhs ^ rhs) & (lhs ^ result) & 0x8000_0000) != 0;
    (result, carry, overflow)
}

/// 32-bit subtraction with ARM **inverted borrow** convention, returning
/// `(result, carry_out, signed_overflow)`.
///
/// - For `SUB`/`CMP`/`RSB`: call with `carry_in = true`.
/// - For `SBC`/`RSC`: call with `carry_in = cpsr.c()`.
/// - `carry_out == true` means **no borrow** occurred (`lhs >= rhs` for `SUB`).
#[inline]
pub fn sub_with_borrow(lhs: u32, rhs: u32, carry_in: bool) -> (u32, bool, bool) {
    add_with_carry(lhs, !rhs, carry_in)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_banking_r8_r14_and_spsr() {
        let mut cpu = Cpu::new();
        assert_eq!(cpu.mode(), Mode::Supervisor);
        assert_eq!(cpu.sp(), DEFAULT_SVC_SP);

        for i in 8..=12 {
            cpu.set_reg(i, 0x100 + i as u32);
        }
        cpu.set_lr(0xAAAA_0001);
        cpu.set_spsr(Cpsr(0x6000_0010));

        cpu.switch_mode(Mode::User);
        assert_eq!(cpu.sp(), 0);
        assert_eq!(cpu.lr(), 0);
        assert_eq!(cpu.spsr(), None);
        for i in 8..=12 {
            assert_eq!(cpu.reg(i), 0x100 + i as u32);
        }
        cpu.set_sp(0x0400_1000);
        cpu.set_lr(0x0400_2000);

        cpu.switch_mode(Mode::System);
        assert_eq!(cpu.sp(), 0x0400_1000);
        assert_eq!(cpu.lr(), 0x0400_2000);
        assert_eq!(cpu.spsr(), None);

        cpu.switch_mode(Mode::Fiq);
        for i in 8..=14 {
            assert_eq!(cpu.reg(i), 0);
            cpu.set_reg(i, 0xF00 + i as u32);
        }
        cpu.set_spsr(Cpsr(0x8000_001F));

        for i in 8..=12 {
            assert_eq!(cpu.read_user_reg(i), 0x100 + i as u32);
        }
        assert_eq!(cpu.read_user_reg(13), 0x0400_1000);
        assert_eq!(cpu.read_user_reg(14), 0x0400_2000);
        cpu.write_user_reg(8, 0xDEAD_BEEF);
        cpu.write_user_reg(13, 0x0400_9000);
        assert_eq!(cpu.reg(8), 0xF08, "FIQ r8 must stay isolated");

        cpu.switch_mode(Mode::Irq);
        assert_eq!(cpu.reg(8), 0xDEAD_BEEF);
        assert_eq!(cpu.reg(9), 0x109);
        assert_eq!(cpu.sp(), 0);
        cpu.set_sp(0x4000_3000);
        cpu.set_spsr(Cpsr(0x2000_0013));

        cpu.set_cpsr(Cpsr(Mode::Supervisor.bits()));
        assert_eq!(cpu.sp(), DEFAULT_SVC_SP);
        assert_eq!(cpu.lr(), 0xAAAA_0001);
        assert_eq!(cpu.spsr(), Some(Cpsr(0x6000_0010)));
        assert_eq!(cpu.spsr_for_mode(Mode::Fiq), Some(Cpsr(0x8000_001F)));
        assert_eq!(cpu.spsr_for_mode(Mode::Irq), Some(Cpsr(0x2000_0013)));

        cpu.switch_mode(Mode::Fiq);
        for i in 8..=14 {
            assert_eq!(cpu.reg(i), 0xF00 + i as u32);
        }
    }

    #[test]
    fn add_and_sub_inverted_borrow() {
        assert_eq!(add_with_carry(10, 20, false), (30, false, false));
        assert_eq!(add_with_carry(u32::MAX, 1, false), (0, true, false));
        assert_eq!(
            add_with_carry(0x7FFF_FFFF, 1, false),
            (0x8000_0000, false, true)
        );
        assert_eq!(
            add_with_carry(0x7FFF_FFFF, 0, true),
            (0x8000_0000, false, true)
        );
        assert_eq!(
            add_with_carry(0x8000_0000, 0x8000_0000, false),
            (0, true, true)
        );

        assert_eq!(sub_with_borrow(10, 10, true), (0, true, false));
        assert_eq!(sub_with_borrow(10, 3, true), (7, true, false));
        assert_eq!(sub_with_borrow(3, 10, true), (0xFFFF_FFF9, false, false));
        assert_eq!(sub_with_borrow(0, 1, true), (0xFFFF_FFFF, false, false));

        assert_eq!(
            sub_with_borrow(0x8000_0000, 1, true),
            (0x7FFF_FFFF, true, true)
        );
        assert_eq!(
            sub_with_borrow(0, 0x8000_0000, true),
            (0x8000_0000, false, true)
        );
        assert_eq!(
            sub_with_borrow(0, 0x8000_0000, false),
            (0x7FFF_FFFF, false, false)
        );

        assert_eq!(sub_with_borrow(10, 10, false), (0xFFFF_FFFF, false, false));
        assert_eq!(sub_with_borrow(10, 9, false), (0, true, false));
    }

    #[test]
    fn cp15_main_id_and_hivecs() {
        let mut cpu = Cpu::new();
        assert_eq!(cpu.cp15.read(0, 0, 0, 0), 0x4106_9265);
        assert!(!cpu.cp15.mmu_enabled());
        assert_eq!(cpu.vector_base(), 0x0000_0000);

        let cr = cpu.cp15.read(0, 1, 0, 0);
        cpu.cp15.write(0, 1, 0, 0, cr | (1 << 13) | 1);
        assert!(cpu.cp15.mmu_enabled());
        assert_eq!(cpu.vector_base(), 0xFFFF_0000);
    }

    #[test]
    fn exception_entry_and_hivecs() {
        let mut cpu = Cpu::new();
        cpu.set_cpsr(Cpsr(Mode::User.bits() | Cpsr::T_BIT | Cpsr::Z_BIT));
        cpu.raise_exception(Exception::Swi, 0x0400_0010);
        assert_eq!(cpu.mode(), Mode::Supervisor);
        assert!(!cpu.cpsr.t());
        assert!(cpu.cpsr.i());
        assert!(!cpu.cpsr.f());
        assert_eq!(cpu.lr(), 0x0400_0012);
        assert_eq!(cpu.pc(), VEC_SWI);
        assert_eq!(
            cpu.spsr(),
            Some(Cpsr(Mode::User.bits() | Cpsr::T_BIT | Cpsr::Z_BIT))
        );

        let cr = cpu.cp15.read(0, 1, 0, 0);
        cpu.cp15.write(0, 1, 0, 0, cr | (1 << 13));
        cpu.raise_exception(Exception::Fiq, 0x0000_0100);
        assert_eq!(cpu.mode(), Mode::Fiq);
        assert!(cpu.cpsr.f());
        assert_eq!(cpu.lr(), 0x0000_0104);
        assert_eq!(cpu.pc(), 0xFFFF_001C);
    }
}
