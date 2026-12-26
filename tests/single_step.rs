//! Harness for the `SingleStepTests/ARM7TDMI` JSON test suite.
//!
//! To run these tests, clone or download the v1 JSON files from:
//!   https://github.com/SingleStepTests/ARM7TDMI
//! into `tests/fixtures/arm7tdmi/` (or set `SST_ARM7TDMI_DIR=/path/to/v1`).
//!
//! When the directory is absent, the test skips cleanly so `cargo test` passes
//! offline.

use sc6531e_emu::bus::Bus;
use sc6531e_emu::cpu::{Cpu, Cpsr, Mode};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct TestCase {
    initial: CpuState,
    #[serde(rename = "final")]
    expected: CpuState,
    transactions: Vec<Transaction>,
    opcode: u32,
}

#[derive(Debug, Deserialize)]
struct CpuState {
    #[serde(rename = "R")]
    r: [u32; 16],
    #[serde(rename = "R_fiq")]
    r_fiq: [u32; 7],
    #[serde(rename = "R_svc")]
    r_svc: [u32; 2],
    #[serde(rename = "R_abt")]
    r_abt: [u32; 2],
    #[serde(rename = "R_irq")]
    r_irq: [u32; 2],
    #[serde(rename = "R_und")]
    r_und: [u32; 2],
    #[serde(rename = "CPSR")]
    cpsr: u32,
    #[serde(rename = "SPSR")]
    spsr: [u32; 5], // [fiq, svc, abt, irq, und]
}

#[derive(Debug, Deserialize)]
struct Transaction {
    kind: u8, // 0 = opcode fetch, 1 = read, 2 = write
    size: u8, // 1, 2, or 4
    addr: u32,
    data: u32,
}

#[derive(Default)]
struct TraceMem {
    bytes: HashMap<u32, u8>,
}

impl TraceMem {
    fn seed(&mut self, addr: u32, size: u8, data: u32) {
        let le = data.to_le_bytes();
        for i in 0..size as usize {
            self.bytes.insert(addr.wrapping_add(i as u32), le[i]);
        }
    }
}

impl Bus for TraceMem {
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

fn load_state(cpu: &mut Cpu, st: &CpuState) {
    // Seed banked registers via mode switches first, then restore active bank + CPSR.
    cpu.set_cpsr(Cpsr(Mode::User.bits()));
    cpu.regs = st.r;

    cpu.switch_mode(Mode::Fiq);
    for i in 0..7 {
        cpu.regs[8 + i] = st.r_fiq[i];
    }
    cpu.set_spsr(Cpsr(st.spsr[0]));

    cpu.switch_mode(Mode::Supervisor);
    cpu.regs[13] = st.r_svc[0];
    cpu.regs[14] = st.r_svc[1];
    cpu.set_spsr(Cpsr(st.spsr[1]));

    cpu.switch_mode(Mode::Abort);
    cpu.regs[13] = st.r_abt[0];
    cpu.regs[14] = st.r_abt[1];
    cpu.set_spsr(Cpsr(st.spsr[2]));

    cpu.switch_mode(Mode::Irq);
    cpu.regs[13] = st.r_irq[0];
    cpu.regs[14] = st.r_irq[1];
    cpu.set_spsr(Cpsr(st.spsr[3]));

    cpu.switch_mode(Mode::Undefined);
    cpu.regs[13] = st.r_und[0];
    cpu.regs[14] = st.r_und[1];
    cpu.set_spsr(Cpsr(st.spsr[4]));

    cpu.set_cpsr(Cpsr(st.cpsr));
    cpu.regs = st.r;
}

fn verify_case(file: &Path, idx: usize, tc: &TestCase) -> Result<(), String> {
    let mut cpu = Cpu::new();
    load_state(&mut cpu, &tc.initial);

    let thumb = (tc.initial.cpsr & Cpsr::T_BIT) != 0;
    let instr_pc = if thumb {
        tc.initial.r[15].wrapping_sub(4) & !1
    } else {
        tc.initial.r[15].wrapping_sub(8) & !3
    };
    cpu.set_pc(instr_pc);

    let mut bus = TraceMem::default();
    if thumb {
        bus.seed(instr_pc, 2, tc.opcode);
    } else {
        bus.seed(instr_pc, 4, tc.opcode);
    }
    for tx in &tc.transactions {
        if tx.kind == 1 {
            bus.seed(tx.addr, tx.size, tx.data);
        }
    }

    cpu.step(&mut bus);

    let exp_thumb = (tc.expected.cpsr & Cpsr::T_BIT) != 0;
    let exp_next_pc = if exp_thumb {
        tc.expected.r[15].wrapping_sub(4) & !1
    } else {
        tc.expected.r[15].wrapping_sub(8) & !3
    };

    for r in 0..15 {
        if cpu.reg(r) != tc.expected.r[r] {
            return Err(format!(
                "{} #{idx} (op=0x{:08X}): r{r} got 0x{:08X}, expected 0x{:08X}",
                file.display(),
                tc.opcode,
                cpu.reg(r),
                tc.expected.r[r]
            ));
        }
    }
    if cpu.pc() != exp_next_pc {
        return Err(format!(
            "{} #{idx} (op=0x{:08X}): pc got 0x{:08X}, expected 0x{:08X}",
            file.display(),
            tc.opcode,
            cpu.pc(),
            exp_next_pc
        ));
    }
    if cpu.cpsr.raw() != tc.expected.cpsr {
        return Err(format!(
            "{} #{idx} (op=0x{:08X}): cpsr got 0x{:08X}, expected 0x{:08X}",
            file.display(),
            tc.opcode,
            cpu.cpsr.raw(),
            tc.expected.cpsr
        ));
    }
    for tx in &tc.transactions {
        if tx.kind == 2 {
            let got = match tx.size {
                1 => bus.read8(tx.addr) as u32,
                2 => bus.read16(tx.addr) as u32,
                _ => bus.read32(tx.addr),
            };
            if got != tx.data {
                return Err(format!(
                    "{} #{idx} (op=0x{:08X}): mem[0x{:08X}] (size {}) got 0x{:08X}, expected 0x{:08X}",
                    file.display(),
                    tc.opcode,
                    tx.addr,
                    tx.size,
                    got,
                    tx.data
                ));
            }
        }
    }
    Ok(())
}

fn fixture_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("SST_ARM7TDMI_DIR") {
        return PathBuf::from(custom);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/arm7tdmi")
}

#[test]
fn single_step_arm7tdmi_suite() {
    let dir = fixture_dir();
    if !dir.is_dir() {
        eprintln!(
            "Skipping SingleStepTests/ARM7TDMI: {} not found. \
             Download v1 JSON files there or set SST_ARM7TDMI_DIR.",
            dir.display()
        );
        return;
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .expect("read fixture dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();

    if files.is_empty() {
        eprintln!("Skipping SingleStepTests/ARM7TDMI: no .json files in {}", dir.display());
        return;
    }

    let mut total = 0usize;
    let mut failures = Vec::new();
    for file in &files {
        let content = fs::read_to_string(file).expect("read json test file");
        let cases: Vec<TestCase> = serde_json::from_str(&content).expect("parse json test cases");
        for (idx, tc) in cases.iter().enumerate() {
            total += 1;
            if let Err(msg) = verify_case(file, idx, tc) {
                failures.push(msg);
                if failures.len() >= 20 {
                    break;
                }
            }
        }
        if failures.len() >= 20 {
            break;
        }
    }

    assert!(
        failures.is_empty(),
        "SingleStepTests failures ({}/{} checked):\n{}",
        failures.len(),
        total,
        failures.join("\n")
    );
    eprintln!("SingleStepTests/ARM7TDMI: {total} test cases passed.");
}
