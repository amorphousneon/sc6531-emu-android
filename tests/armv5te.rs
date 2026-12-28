//! Targeted ARMv5TE + Thumb-1 verification tests.

use sc6531e_emu::bus::Bus;
use sc6531e_emu::cpu::{Cpu, Cpsr, Mode};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
struct MemBus {
    bytes: HashMap<u32, u8>,
    cache: bool,
    code_epoch: u32,
    code_pages: HashSet<u32>,
    irq_line: bool,
    fiq_line: bool,
}

impl MemBus {
    fn with_cache() -> Self {
        Self {
            cache: true,
            ..Default::default()
        }
    }
    fn put_arm(&mut self, addr: u32, instr: u32) {
        self.write32(addr, instr);
    }
    fn put_thumb(&mut self, addr: u32, instr: u16) {
        self.write16(addr, instr);
    }
}

impl Bus for MemBus {
    fn read8(&mut self, addr: u32) -> u8 {
        *self.bytes.get(&addr).unwrap_or(&0)
    }
    fn read16(&mut self, addr: u32) -> u16 {
        let lo = self.read8(addr) as u16;
        let hi = self.read8(addr.wrapping_add(1)) as u16;
        lo | (hi << 8)
    }
    fn read32(&mut self, addr: u32) -> u32 {
        let lo = self.read16(addr) as u32;
        let hi = self.read16(addr.wrapping_add(2)) as u32;
        lo | (hi << 16)
    }
    fn write8(&mut self, addr: u32, val: u8) {
        if self.cache && self.code_pages.contains(&(addr & !0xFFF)) {
            self.code_epoch = self.code_epoch.wrapping_add(1);
        }
        self.bytes.insert(addr, val);
    }
    fn write16(&mut self, addr: u32, val: u16) {
        self.write8(addr, val as u8);
        self.write8(addr.wrapping_add(1), (val >> 8) as u8);
    }
    fn write32(&mut self, addr: u32, val: u32) {
        self.write16(addr, val as u16);
        self.write16(addr.wrapping_add(2), (val >> 16) as u16);
    }
    fn irq_pending(&self) -> bool {
        self.irq_line
    }
    fn fiq_pending(&self) -> bool {
        self.fiq_line
    }
    fn code_cache_supported(&self) -> bool {
        self.cache
    }
    fn code_epoch(&self) -> u32 {
        self.code_epoch
    }
    fn mark_code_page(&mut self, addr: u32) {
        if self.cache {
            self.code_pages.insert(addr & !0xFFF);
        }
    }
}

fn run_until_pc(cpu: &mut Cpu, bus: &mut MemBus, target: u32, block: bool) -> u64 {
    let mut executed = 0u64;
    while cpu.pc() != target && !cpu.halted && executed < 1_000_000 {
        if block {
            let (n, _) = cpu.step_block(bus);
            assert!(n > 0, "step_block must make progress");
            executed += n as u64;
        } else {
            cpu.step(bus);
            executed += 1;
        }
    }
    assert_eq!(cpu.pc(), target, "program did not reach stop PC");
    executed
}

fn assert_cpu_state_eq(a: &Cpu, b: &Cpu, context: &str) {
    assert_eq!(a.regs, b.regs, "{context}: registers");
    assert_eq!(a.cpsr.raw(), b.cpsr.raw(), "{context}: CPSR");
    assert_eq!(a.cycles, b.cycles, "{context}: cycles");
    assert_eq!(a.halted, b.halted, "{context}: halted");
}

#[test]
fn armv5_clz() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    // CLZ r0, r1  (cond=AL, 0001_0110_1111_0000_1111_0001_0001 = 0xE16F0F11)
    bus.put_arm(0x1000, 0xE16F_0F11);
    cpu.set_reg(1, 0x0000_8000);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(0), 16);

    cpu.set_pc(0x1000);
    cpu.set_reg(1, 0);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(0), 32);

    cpu.set_pc(0x1000);
    cpu.set_reg(1, 0x8000_0000);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(0), 0);
}

#[test]
fn armv5_blx_imm_and_reg_interworking() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    // BLX imm (H=1, imm24=2): target = 0x1000 + 8 + (2<<2) + 2 = 0x1012 (Thumb!)
    bus.put_arm(0x1000, 0xFB00_0002);
    cpu.step(&mut bus);
    assert!(cpu.cpsr.t(), "BLX imm must switch to Thumb");
    assert_eq!(cpu.pc(), 0x1012);
    assert_eq!(cpu.lr(), 0x1004);

    // Thumb BLX r2 (0100_01_11_1_0010_000 = 0x4790) -> switch back to ARM at 0x2000.
    cpu.set_reg(2, 0x2000);
    bus.put_thumb(0x1012, 0x4790);
    cpu.step(&mut bus);
    assert!(!cpu.cpsr.t(), "Thumb BLX reg with bit0=0 must switch to ARM");
    assert_eq!(cpu.pc(), 0x2000);
    assert_eq!(cpu.lr(), 0x1015, "Thumb BLX sets LR = (pc+2)|1");

    // ARM BLX r3 (0xE12FFF33) -> switch to Thumb at 0x3004.
    cpu.set_reg(3, 0x3005);
    bus.put_arm(0x2000, 0xE12F_FF33);
    cpu.step(&mut bus);
    assert!(cpu.cpsr.t());
    assert_eq!(cpu.pc(), 0x3004);
    assert_eq!(cpu.lr(), 0x2004);
}

#[test]
fn armv5_ldrd_strd_and_writeback() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    cpu.set_reg(0, 0x1122_3344);
    cpu.set_reg(1, 0xAABB_CCDD);
    cpu.set_reg(4, 0x2000);

    // STRD r0, [r4, #8]!  (P=1,U=1,I=1,W=1,L=0,Rn=4,Rd=0,imm=8,S=1,H=1 = 0xE1E400F8)
    bus.put_arm(0x1000, 0xE1E4_00F8);
    // LDRD r2, [r4], #-8  (P=0,U=0,I=1,W=0,L=0,Rn=4,Rd=2,imm=8,S=1,H=0 = 0xE04420D8)
    bus.put_arm(0x1004, 0xE044_20D8);

    cpu.step(&mut bus);
    assert_eq!(cpu.reg(4), 0x2008);
    assert_eq!(bus.read32(0x2008), 0x1122_3344);
    assert_eq!(bus.read32(0x200C), 0xAABB_CCDD);

    cpu.step(&mut bus);
    assert_eq!(cpu.reg(2), 0x1122_3344);
    assert_eq!(cpu.reg(3), 0xAABB_CCDD);
    assert_eq!(cpu.reg(4), 0x2000);
}

#[test]
fn armv5_dsp_smulxy_smlaxy_and_q_flag() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    // SMULBT r0, r1, r2  (Rd=0, Rn=0, Rs=2, y=1, x=0, Rm=1 -> 0xE16002C1)
    // r1 low = -3 (0xFFFD), r2 high = 7 (0x0007) -> -21
    cpu.set_reg(1, 0x1234_FFFD);
    cpu.set_reg(2, 0x0007_5678);
    bus.put_arm(0x1000, 0xE160_02C1);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(0) as i32, -21);
    assert!(!cpu.cpsr.q());

    // SMLABB r3, r1, r2, r4  (Rd=3, Rn=4, Rs=2, y=0, x=0, Rm=1 -> 0xE1034281)
    // 0x7FFF * 0x7FFF + 0x7FFF_0000 overflows signed i32 -> wraps and sets sticky Q!
    cpu.set_reg(1, 0x0000_7FFF);
    cpu.set_reg(2, 0x0000_7FFF);
    cpu.set_reg(4, 0x7FFF_0000);
    bus.put_arm(0x1004, 0xE103_4281);
    cpu.step(&mut bus);
    let expected = (0x7FFFi32 * 0x7FFFi32).wrapping_add(0x7FFF_0000) as u32;
    assert_eq!(cpu.reg(3), expected);
    assert!(cpu.cpsr.q(), "SMLAxy overflow must set sticky Q flag");

    // QADD r5, r6, r7  (Rn=7, Rd=5, Rm=6 -> 0xE1075056) saturates to i32::MAX
    cpu.cpsr.set_q(false);
    cpu.set_reg(6, 0x7000_0000);
    cpu.set_reg(7, 0x2000_0000);
    bus.put_arm(0x1008, 0xE107_5056);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(5), i32::MAX as u32);
    assert!(cpu.cpsr.q());
}

#[test]
fn armv5_unaligned_ldr_rotation() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    bus.write32(0x2000, 0x1122_3344);
    // LDR r0, [r1, #0]  (0xE5910000)
    bus.put_arm(0x1000, 0xE591_0000);

    for (off, expected) in [
        (0u32, 0x1122_3344u32),
        (1, 0x4411_2233),
        (2, 0x3344_1122),
        (3, 0x2233_4411),
    ] {
        cpu.set_pc(0x1000);
        cpu.set_reg(1, 0x2000 + off);
        cpu.step(&mut bus);
        assert_eq!(cpu.reg(0), expected, "rotation mismatch at offset {off}");
    }
}

#[test]
fn thumb_bl_and_pop_pc_interworking() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);
    cpu.cpsr.set_t(true);

    // Paired Thumb BL forward to 0x1020:
    // pc=0x1000 -> instr1+4=0x1004; diff = 0x1C -> hi=0, lo=0x0E -> 0xF000, 0xF80E
    bus.put_thumb(0x1000, 0xF000);
    bus.put_thumb(0x1002, 0xF80E);
    cpu.step(&mut bus);
    cpu.step(&mut bus);
    assert!(cpu.cpsr.t());
    assert_eq!(cpu.pc(), 0x1020);
    assert_eq!(cpu.lr(), 0x1005);

    // PUSH {r0, lr} (0xB501) then POP {r0, pc} (0xBD01) returning to ARM address 0x3000.
    cpu.set_reg(0, 0xCAFE_BABE);
    cpu.set_lr(0x3000); // bit 0 == 0 -> ARM state on ARMv5 POP {pc}!
    bus.put_thumb(0x1020, 0xB501);
    bus.put_thumb(0x1022, 0xBD01);
    cpu.step(&mut bus);
    assert_eq!(cpu.sp(), 0x3FF8);
    cpu.set_reg(0, 0);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(0), 0xCAFE_BABE);
    assert_eq!(cpu.sp(), 0x4000);
    assert!(!cpu.cpsr.t(), "ARMv5 POP {{pc}} with bit0=0 must enter ARM");
    assert_eq!(cpu.pc(), 0x3000);
}

#[test]
fn ldm_stm_writeback_edge_cases() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1000, 0x4000);

    // STMIA r1!, {r1, r2} -> r1 is LOWEST, so OLD r1 is stored.
    cpu.set_reg(1, 0x2000);
    cpu.set_reg(2, 0xAAAA_BBBB);
    bus.put_arm(0x1000, 0xE8A1_0006);
    cpu.step(&mut bus);
    assert_eq!(bus.read32(0x2000), 0x2000, "lowest Rn must store old base");
    assert_eq!(bus.read32(0x2004), 0xAAAA_BBBB);
    assert_eq!(cpu.reg(1), 0x2008);

    // STMIA r2!, {r1, r2} -> r2 is NOT lowest, so NEW r2 is stored.
    cpu.set_reg(1, 0x1111_2222);
    cpu.set_reg(2, 0x2100);
    bus.put_arm(0x1004, 0xE8A2_0006);
    cpu.step(&mut bus);
    assert_eq!(bus.read32(0x2100), 0x1111_2222);
    assert_eq!(bus.read32(0x2104), 0x2108, "non-lowest Rn must store written-back base");
    assert_eq!(cpu.reg(2), 0x2108);

    // LDMIA r1!, {r1, r2} -> ARMv5 skips writeback because r1 is in reg_list.
    bus.write32(0x2200, 0xDEAD_BEEF);
    bus.write32(0x2204, 0x5566_7788);
    cpu.set_reg(1, 0x2200);
    bus.put_arm(0x1008, 0xE8B1_0006);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(1), 0xDEAD_BEEF, "LDM with Rn in list must keep loaded value");
    assert_eq!(cpu.reg(2), 0x5566_7788);

    // Pipeline PC visibility: STR r15, [r0] stores instr_pc + 12 (0x100C + 12 = 0x1018).
    cpu.set_reg(0, 0x2300);
    bus.put_arm(0x100C, 0xE580_F000);
    cpu.step(&mut bus);
    assert_eq!(bus.read32(0x2300), 0x1018);

    // MRS/MSR privilege check: User mode cannot modify mode/I/F bits.
    cpu.set_cpsr(Cpsr(Mode::User.bits()));
    cpu.set_reg(0, Mode::Supervisor.bits() | Cpsr::I_BIT | Cpsr::Z_BIT);
    bus.put_arm(0x1010, 0xE129_F000); // MSR CPSR_fc, r0
    cpu.step(&mut bus);
    assert_eq!(cpu.mode(), Mode::User, "User MSR must not escalate privilege");
    assert!(!cpu.cpsr.i(), "User MSR must not set I bit");
    assert!(cpu.cpsr.z(), "User MSR may update NZCVQ flags");
}

#[test]
fn cp15_dcache_clean_loop_sets_z_without_overwriting_pc() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();
    cpu.reset(0x1400_5224, 0x4000_2000);
    cpu.cpsr.set_z(false);

    // mrc 15, 0, APSR_nzcv, cr7, cr14, {3}  (0xEE17FF7E)
    bus.put_arm(0x1400_5224, 0xEE17_FF7E);
    // bne 0x14005224                        (0x1AFFFFFD)
    bus.put_arm(0x1400_5228, 0x1AFF_FFFD);

    cpu.step(&mut bus);
    assert!(cpu.cpsr.z(), "MRC p15 c7,c14,3 must set CPSR.Z = 1");
    assert_eq!(cpu.pc(), 0x1400_5228, "MRC p15 with Rd=15 must not overwrite PC");

    cpu.step(&mut bus);
    assert_eq!(cpu.pc(), 0x1400_522C, "BNE must exit loop when Z = 1");
}

#[test]
fn cp15_mmu_section_and_small_page_translation() {
    use sc6531e_emu::bus::AccessType;
    use sc6531e_emu::cpu::Cpu;

    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();

    // L1 translation table base at 0x0001_0000 (16 KiB aligned).
    let l1_base = 0x0001_0000u32;
    // L2 coarse page table base at 0x0001_4000 (1 KiB aligned).
    let l2_base = 0x0001_4000u32;

    // Section 0 (0x0000_0000..0x000F_FFFF): identity mapped, domain 0, AP=3 (RW all).
    bus.write32(l1_base, 0x0000_0000 | (3 << 10) | 0b10);
    // Section 0x200 (VA 0x2000_0000..0x200F_FFFF): maps to PA 0x0020_0000 (1 MiB aligned), domain 0, AP=3.
    bus.write32(l1_base + (0x200 * 4), 0x0020_0000 | (3 << 10) | 0b10);
    // Section 0x300 (VA 0x3000_0000): coarse page table pointer -> l2_base, domain 0.
    bus.write32(l1_base + (0x300 * 4), l2_base | 0b01);
    // Small page entry 1 (VA 0x3000_1000): maps to PA 0x0003_5000, all 4 subpage APs = 3.
    bus.write32(l2_base + (1 * 4), 0x0003_5000 | (0xFF << 4) | 0b10);

    // Enable domain 0 as Client (0b01), set TTBR, flush TLB, enable MMU + high vectors (V=1).
    cpu.cp15.write(0, 2, 0, 0, l1_base);
    cpu.cp15.write(0, 3, 0, 0, 0b01);
    cpu.cp15.write(0, 8, 7, 0, 0);
    let cr = cpu.cp15.read(0, 1, 0, 0);
    cpu.cp15.write(0, 1, 0, 0, cr | 1 | (1 << 13));
    assert!(cpu.cp15.mmu_enabled());
    assert!(cpu.cp15.high_vectors());
    assert_eq!(cpu.vector_base(), 0xFFFF_0000);

    // Direct translation checks.
    assert_eq!(
        cpu.cp15
            .translate_va(&mut bus, 0x2000_1234, AccessType::Read, true),
        Ok(0x0020_1234)
    );
    assert_eq!(
        cpu.cp15
            .translate_va(&mut bus, 0x3000_1456, AccessType::Write, false),
        Ok(0x0003_5456)
    );

    // Execute an ARM LDR through MmuBus from VA 0x2000_0008 -> PA 0x0020_0008.
    bus.write32(0x0020_0008, 0xDEAD_BEEF);
    bus.write32(0x0003_500C, 0xCAFE_BABE);
    cpu.reset(0x0000_1000, 0x0000_8000);
    cpu.cp15.write(0, 2, 0, 0, l1_base);
    cpu.cp15.write(0, 3, 0, 0, 0b01);
    cpu.cp15.write(0, 1, 0, 0, cr | 1 | (1 << 13));
    cpu.set_reg(0, 0x2000_0008);
    cpu.set_reg(1, 0x3000_100C);
    bus.put_arm(0x0000_1000, 0xE590_2000); // LDR r2, [r0]
    bus.put_arm(0x0000_1004, 0xE591_3000); // LDR r3, [r1]
    bus.put_arm(0x0000_1008, 0xE594_5000); // LDR r5, [r4] (r4 = 0x5000_0000 unmapped)
    cpu.set_reg(4, 0x5000_0000);

    cpu.step(&mut bus);
    assert_eq!(cpu.reg(2), 0xDEAD_BEEF);
    cpu.step(&mut bus);
    assert_eq!(cpu.reg(3), 0xCAFE_BABE);

    // Update the L2 entry and verify TLB flush picks up the new mapping.
    bus.write32(l2_base + (1 * 4), 0x0003_6000 | (0xFF << 4) | 0b10);
    assert_eq!(
        cpu.cp15
            .translate_va(&mut bus, 0x3000_1000, AccessType::Read, true),
        Ok(0x0003_5000),
        "cached TLB entry should stay until flushed"
    );
    cpu.cp15.write(0, 8, 7, 0, 0); // invalidate TLB
    assert_eq!(
        cpu.cp15
            .translate_va(&mut bus, 0x3000_1000, AccessType::Read, true),
        Ok(0x0003_6000),
        "TLB flush must reload updated L2 descriptor"
    );

    // Unmapped section access raises DataAbort to high vector 0xFFFF_0010 and sets DFSR/FAR.
    cpu.step(&mut bus);
    assert_eq!(cpu.pc(), 0xFFFF_0010);
    assert_eq!(cpu.cp15.far, 0x5000_0000);
    assert_eq!(cpu.cp15.dfsr & 0xF, 0b0101, "section translation fault");
}

#[test]
fn data_abort_restores_ldmia_base_register() {
    let mut cpu = Cpu::new();
    let mut bus = MemBus::default();

    let l1_base = 0x0001_0000u32;
    // Identity-map section 0 (0x0000_0000..0x000F_FFFF), domain 0, AP=3.
    bus.write32(l1_base, 0x0000_0000 | (3 << 10) | 0b10);
    // Leave VA 0x0850_0000 unmapped so LDMIA r1!, {r3-r6} triggers DataAbort.
    cpu.cp15.write(0, 2, 0, 0, l1_base);
    cpu.cp15.write(0, 3, 0, 0, 0b01); // domain 0 Client
    cpu.cp15.write(0, 8, 7, 0, 0); // flush TLB
    cpu.cp15.write(0, 1, 0, 0, 1); // enable MMU (low vectors)

    cpu.set_reg(1, 0x0850_0000);
    cpu.set_reg(3, 0x1111_1111);
    bus.put_arm(0x0000_1000, 0xE8B1_0078); // LDMIA r1!, {r3-r6}
    cpu.set_reg(15, 0x0000_1000);

    cpu.step(&mut bus);
    assert_eq!(cpu.pc(), 0x0000_0010, "must take DataAbort vector");
    assert_eq!(cpu.cp15.far, 0x0850_0000);
    assert_eq!(
        cpu.reg(1),
        0x0850_0000,
        "ARM926EJ-S Base Restored Abort Model must preserve r1 on LDMIA fault"
    );
    assert_eq!(cpu.reg(3), 0x1111_1111, "destination register must remain unchanged on fault");
}

#[test]
fn block_cache_matches_single_step_thumb_loop() {
    // Thumb program: r0=0, r1=3, r2=5, then loop { r0 += r1; r2 -= 1; BNE loop },
    // followed by a slow SWI sentinel so block execution stops exactly at 0x100E.
    let build = || {
        let mut bus = MemBus::with_cache();
        bus.put_thumb(0x1000, 0x2000); // MOVS r0, #0
        bus.put_thumb(0x1002, 0x2103); // MOVS r1, #3
        bus.put_thumb(0x1004, 0x2205); // MOVS r2, #5
        bus.put_thumb(0x1006, 0x1840); // ADDS r0, r0, r1
        bus.put_thumb(0x1008, 0x3A01); // SUBS r2, #1
        bus.put_thumb(0x100A, 0xD1FC); // BNE 0x1006
        bus.put_thumb(0x100C, 0x3001); // ADDS r0, #1 (post-loop)
        bus.put_thumb(0x100E, 0xDF00); // SWI sentinel (slow)
        let mut cpu = Cpu::new();
        cpu.reset(0x1000, 0x2000);
        cpu.set_cpsr(Cpsr(Cpsr::T_BIT | Mode::System.bits()));
        (cpu, bus)
    };

    let (mut cpu_single, mut bus_single) = build();
    let n_single = run_until_pc(&mut cpu_single, &mut bus_single, 0x100E, false);

    let (mut cpu_block, mut bus_block) = build();
    let n_block = run_until_pc(&mut cpu_block, &mut bus_block, 0x100E, true);

    assert_eq!(n_single, n_block, "block mode must execute the same instructions");
    assert_eq!(n_single, 3 + 5 * 3 + 1);
    assert_cpu_state_eq(&cpu_single, &cpu_block, "thumb loop");
    assert_eq!(cpu_block.reg(0), 5 * 3 + 1);
}

#[test]
fn block_cache_matches_single_step_arm_loop_and_conditional() {
    // ARM program: r0=0, r1=3, loop { r0 += r1; r1 -= 1; CMP r1,#0; BNE loop },
    // then an unconditional branch target that is a slow SWI sentinel.
    let build = || {
        let mut bus = MemBus::with_cache();
        bus.put_arm(0x2000, 0xE3A0_0000); // MOV r0, #0
        bus.put_arm(0x2004, 0xE3A0_1003); // MOV r1, #3
        bus.put_arm(0x2008, 0xE080_0001); // ADD r0, r0, r1
        bus.put_arm(0x200C, 0xE241_1001); // SUB r1, r1, #1
        bus.put_arm(0x2010, 0xE351_0000); // CMP r1, #0
        bus.put_arm(0x2014, 0x1AFF_FFFB); // BNE 0x2008
        bus.put_arm(0x2018, 0xEF00_0000); // SWI sentinel (slow)
        let mut cpu = Cpu::new();
        cpu.reset(0x2000, 0x2000);
        cpu.set_cpsr(Cpsr(Mode::System.bits()));
        (cpu, bus)
    };

    let (mut cpu_single, mut bus_single) = build();
    let n_single = run_until_pc(&mut cpu_single, &mut bus_single, 0x2018, false);

    let (mut cpu_block, mut bus_block) = build();
    let n_block = run_until_pc(&mut cpu_block, &mut bus_block, 0x2018, true);

    assert_eq!(n_single, n_block, "block mode must execute the same instructions");
    assert_eq!(n_single, 2 + 3 * 4);
    assert_cpu_state_eq(&cpu_single, &cpu_block, "arm loop");
    assert_eq!(cpu_block.reg(0), 6);
}

#[test]
fn block_cache_observes_self_modifying_thumb_store() {
    // STRH r0, [r1, r2] rewrites the following instruction (MOVS r3,#1 -> MOVS r3,#7).
    let build = || {
        let mut bus = MemBus::with_cache();
        bus.put_thumb(0x1000, 0x5288); // STRH r0, [r1, r2]
        bus.put_thumb(0x1002, 0x2301); // MOVS r3, #1 (patched at runtime)
        bus.put_thumb(0x1004, 0xDF00); // SWI sentinel (slow)
        let mut cpu = Cpu::new();
        cpu.reset(0x1000, 0x2000);
        cpu.set_cpsr(Cpsr(Cpsr::T_BIT | Mode::System.bits()));
        cpu.set_reg(0, 0x2307); // MOVS r3, #7
        cpu.set_reg(1, 0x1002);
        cpu.set_reg(2, 0);
        cpu.set_reg(3, 0);
        (cpu, bus)
    };

    let (mut cpu_single, mut bus_single) = build();
    let n_single = run_until_pc(&mut cpu_single, &mut bus_single, 0x1004, false);

    let (mut cpu_block, mut bus_block) = build();
    let n_block = run_until_pc(&mut cpu_block, &mut bus_block, 0x1004, true);

    assert_eq!(n_single, n_block);
    assert_eq!(n_single, 2, "store plus patched instruction");
    assert_eq!(cpu_block.reg(3), 7, "must execute newly stored instruction");
    assert_cpu_state_eq(&cpu_single, &cpu_block, "self-modifying store");
}

#[test]
fn block_cache_takes_pending_irq_like_single_step() {
    let build = || {
        let mut bus = MemBus::with_cache();
        bus.put_arm(0x1000, 0xE3A0_0001); // MOV r0, #1
        bus.put_arm(0x1004, 0xE3A0_1002); // MOV r1, #2
        bus.put_arm(0x1008, 0xEF00_0000); // SWI sentinel (slow)
        let mut cpu = Cpu::new();
        cpu.reset(0x1000, 0x2000);
        cpu.set_cpsr(Cpsr(Mode::System.bits())); // I=0
        (cpu, bus)
    };

    // Single-step and block execution must both enter the IRQ vector at 0x18
    // before executing the instruction at 0x1000.
    let (mut cpu_single, mut bus_single) = build();
    bus_single.irq_line = true;
    let cyc_single = cpu_single.step(&mut bus_single);
    let (mut cpu_block, mut bus_block) = build();
    bus_block.irq_line = true;
    let (n_block, cyc_block) = cpu_block.step_block(&mut bus_block);

    assert_eq!(n_block, 1);
    assert_eq!(cyc_single, cyc_block);
    assert_eq!(cpu_single.pc(), 0x18);
    assert_cpu_state_eq(&cpu_single, &cpu_block, "pending IRQ");

    // With I=1 the pending line must not be taken.
    let (mut cpu_masked, mut bus_masked) = build();
    bus_masked.irq_line = true;
    cpu_masked.set_cpsr(Cpsr(Mode::System.bits() | Cpsr::I_BIT));
    let (n, _) = cpu_masked.step_block(&mut bus_masked);
    assert_eq!(n, 2, "masked IRQ executes the whole straight-line block");
    assert_eq!(cpu_masked.pc(), 0x1008);
    assert_eq!(cpu_masked.reg(0), 1);
}

#[test]
fn block_cache_preserves_base_restored_data_abort() {
    let build = || {
        let mut bus = MemBus::with_cache();
        // Identity-map section 0 (code + exception vectors), leave 0x5000_0000 unmapped.
        let l1_base = 0x0001_0000u32;
        bus.write32(l1_base, 0x0000_0000 | (3 << 10) | 0b10);
        bus.put_arm(0x1000, 0xE5B0_1004); // LDR r1, [r0, #4]! (writeback)
        bus.put_arm(0x1004, 0xE282_2004); // ADD r2, r2, #4 (must not run)
        bus.put_arm(0x0000_0010, 0xE3A0_3009); // DataAbort handler: MOV r3,#9
        bus.put_arm(0x0000_0014, 0xEAFF_FFFE); // B .
        let mut cpu = Cpu::new();
        cpu.reset(0x1000, 0x2000);
        cpu.set_cpsr(Cpsr(Mode::System.bits()));
        cpu.set_reg(0, 0x5000_0000);
        cpu.set_reg(1, 0x1234_5678);
        cpu.set_reg(2, 0);
        cpu.set_reg(3, 0);
        cpu.cp15.write(0, 2, 0, 0, l1_base);
        cpu.cp15.write(0, 3, 0, 0, 0b01);
        cpu.cp15.write(0, 8, 7, 0, 0);
        let cr = cpu.cp15.read(0, 1, 0, 0);
        cpu.cp15.write(0, 1, 0, 0, cr | 1); // enable MMU, low vectors
        (cpu, bus)
    };

    let (mut cpu_single, mut bus_single) = build();
    let n_single = run_until_pc(&mut cpu_single, &mut bus_single, 0x10, false);

    let (mut cpu_block, mut bus_block) = build();
    let n_block = run_until_pc(&mut cpu_block, &mut bus_block, 0x10, true);

    assert_eq!(n_single, 1);
    assert_eq!(n_block, 1);
    assert_eq!(cpu_block.reg(0), 0x5000_0000, "base writeback must be undone");
    assert_eq!(cpu_block.reg(1), 0x1234_5678, "destination must be unchanged");
    assert_eq!(cpu_block.cp15.far, 0x5000_0004);
    assert_eq!(cpu_block.cp15.dfsr & 0xF, 0b0101);
    assert_cpu_state_eq(&cpu_single, &cpu_block, "data abort");
}

#[test]
fn cached_single_and_block_match_uncached_mul_pc_operand() {
    // ARM `MUL r0, r15, r1` uses PC as Rm and must route to the slow path so
    // cached execution sees the same PC+8 operand as uncached execution.
    let build = |cache: bool| {
        let mut bus = if cache { MemBus::with_cache() } else { MemBus::default() };
        bus.put_arm(0x1000, 0xE000_019F); // MUL r0, r15, r1 (Rd=0, Rs=1, Rm=15)
        bus.put_arm(0x1004, 0xEF00_0000); // SWI sentinel
        let mut cpu = Cpu::new();
        cpu.reset(0x1000, 0x2000);
        cpu.set_cpsr(Cpsr(Mode::System.bits()));
        cpu.set_reg(0, 0xAAAA_AAAA);
        cpu.set_reg(1, 3);
        (cpu, bus)
    };

    let (mut cpu_uncached, mut bus_uncached) = build(false);
    run_until_pc(&mut cpu_uncached, &mut bus_uncached, 0x1004, false);

    let (mut cpu_cached, mut bus_cached) = build(true);
    run_until_pc(&mut cpu_cached, &mut bus_cached, 0x1004, false);

    let (mut cpu_block, mut bus_block) = build(true);
    run_until_pc(&mut cpu_block, &mut bus_block, 0x1004, true);

    assert_cpu_state_eq(&cpu_uncached, &cpu_cached, "cached MUL PC");
    assert_cpu_state_eq(&cpu_uncached, &cpu_block, "block MUL PC");
}
