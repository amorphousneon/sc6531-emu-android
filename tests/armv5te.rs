//! Targeted ARMv5TE + Thumb-1 verification tests.

use sc6531e_emu::bus::Bus;
use sc6531e_emu::cpu::{Cpu, Cpsr, Mode};
use std::collections::HashMap;

#[derive(Default)]
struct MemBus {
    bytes: HashMap<u32, u8>,
}

impl MemBus {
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
