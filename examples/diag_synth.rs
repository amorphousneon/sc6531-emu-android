use sc6531e_emu::bus::Sc6531eBus;
use sc6531e_emu::cpu::Cpu;
use std::time::Instant;

fn run(name: &str, code: &[u8], thumb: bool, regs: &[(usize, u32)], steps: u64, do_tick: bool) {
    let mut bus = Sc6531eBus::new();
    bus.load_bytes(0x1400_0000, code).unwrap();
    let mut cpu = Cpu::new();
    cpu.reset(0x1400_0000, 0x4000_2000);
    if thumb { cpu.cpsr.set_t(true); }
    for &(r, v) in regs { cpu.regs[r] = v; }
    let mut cache_enabled = true;
    if std::env::var("NOCACHE").is_ok() { bus.disable_code_cache = true; cache_enabled = false; }
    let _ = cache_enabled;
    let start = Instant::now();
    let mut n = 0u64;
    while n < steps && !cpu.halted {
        let c = cpu.step(&mut bus);
        if do_tick { bus.tick_deferred(c); }
        n += 1;
        if cpu.cp15.take_wfi() { break; }
    }
    bus.flush_pending_ticks();
    let dt = start.elapsed().as_secs_f64();
    println!("{name} tick={do_tick}: steps={n} elapsed={dt:.4}s mips={:.2} endpc=0x{:08x}", n as f64 / dt / 1e6, cpu.pc());
}

fn main() {
    // ARM: loop: subs r0,r0,#1 ; bne loop
    let arm = [0x01u8,0x00,0x50,0xe2, 0xfd,0xff,0xff,0x1a];
    // Thumb: loop: subs r0,#1 ; bne loop
    let thumb = [0x01u8,0x38, 0xfd,0xd1];
    // Thumb 10-instr loop: 9 ops + subs + bne
    let mut tbytes = Vec::new();
    for raw in [0x1840u16, 0x1c40, 0x0040, 0x1840, 0x4008, 0x4308, 0x1c80, 0x4288, 0x3001, 0x3801] {
        tbytes.extend_from_slice(&raw.to_le_bytes());
    }
    // bne back to 0: at pc=20, pc+4=24, offset=(0-24)/2=-12 => imm8=0xF4 => 0xD1F4
    tbytes.extend_from_slice(&[0xF4, 0xD1]);
    // ARM 10-instr loop
    let arm10: [u32; 10] = [
        0xe2801001, // add r1,r0,#1
        0xe2811001, // add r1,r1,#1
        0xe1a02001, // mov r2,r1
        0xe0822001, // add r2,r2,r1
        0xe0023001, // and r3,r2,r1
        0xe1833002, // orr r3,r3,r2
        0xe2500001, // subs r0,r0,#1
        0xe1a04002, // mov r4,r2
        0x01a05003, // moveq r5,r3 (skip slot)
        0x1afffff8, // bne loop (pc=36+8=44, diff -44 => -11 words => 0xfffff5? let's just avoid)
    ];
    let mut abytes = Vec::new();
    for raw in arm10 { abytes.extend_from_slice(&raw.to_le_bytes()); }
    for tick in [true, false] {
        run("arm2", &arm, false, &[(0, 50_000_000)], 100_000_000, tick);
        run("thumb2", &thumb, true, &[(0, 50_000_000)], 100_000_000, tick);
        run("thumb10", &tbytes, true, &[(0, 10_000_000)], 100_000_000, tick);
        run("arm10", &abytes, false, &[(0, 10_000_000)], 100_000_000, tick);
    }
}
