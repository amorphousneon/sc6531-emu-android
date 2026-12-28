use sc6531e_emu::bus::{Bus, Sc6531eBus};
use sc6531e_emu::cpu::Cpu;
use std::time::Instant;

fn run(mmu: bool, tick: bool, block: bool) {
    let data = std::fs::read("/tmp/opencode/psram_dump.bin").unwrap();
    let off = 0x9b62usize;
    let code = &data[off..off + 0x18];
    let mut bus = Sc6531eBus::new();
    bus.load_bytes(0x1400_9b62, code).unwrap();
    bus.write32(0x4000_8d04, 0x143c_7000);
    let mut cpu = Cpu::new();
    cpu.reset(0x1400_9b62, 0x4000_8d00);
    if mmu {
        let table = 0x0404_0000u32;
        for i in 0..4096u32 { bus.write32(table + i * 4, 0); }
        for i in 0..0x20u32 {
            let pa = 0x0400_0000 + ((i % 4) << 20);
            bus.write32(table + (0x140 + i) * 4, pa | 0x0C02);
        }
        bus.write32(table + 0x400 * 4, 0x4000_0C02);
        cpu.cp15.write(0, 3, 0, 0, 0xFFFF_FFFF);
        cpu.cp15.write(0, 2, 0, 0, table);
        cpu.cp15.write(0, 8, 7, 0, 0);
        cpu.cp15.write(0, 1, 0, 0, 0x0005_0079);
    }
    cpu.cpsr.set_t(true);
    cpu.regs[0] = 100_000_000;
    cpu.regs[2] = 0x1438_ab2a - 0x10000;
    cpu.regs[3] = 0x143c_7000;
    cpu.regs[6] = 0;
    let start = Instant::now();
    let mut n = 0u64;
    while n < 60_000_000 && !cpu.halted {
        let (ni, c) = if block {
            cpu.step_block(&mut bus)
        } else {
            (1, cpu.step(&mut bus))
        };
        if tick { bus.tick_deferred(c); }
        if cpu.cp15.take_wfi() { bus.flush_pending_ticks(); }
        n += ni as u64;
    }
    let dt = start.elapsed().as_secs_f64();
    println!("mmu={mmu} tick={tick} block={block} steps={n} elapsed={dt:.4}s mips={:.2} pc=0x{:08x} mmu_en={}",
        n as f64 / dt / 1e6, cpu.pc(), cpu.cp15.mmu_enabled());
}

fn main() {
    for _ in 0..3 {
        run(false, false, true);
        run(true, false, true);
        run(true, true, true);
    }
    run(true, true, false);
}
