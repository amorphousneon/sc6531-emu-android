//! Temporary diagnostic: boot a payload with injected keys and log the exact
//! keypad contract at runtime: set_key bytes, INT_RAW/MASK/CLR, INTC0 bit 12,
//! KEY_STATUS reads, and (for MOCOR) the keycode lookup at flash 0x27ae0.

use sc6531e_emu::bus::{Bus, Sc6531eBus, mem_map};
use sc6531e_emu::cpu::Cpu;
use sc6531e_emu::periph::key_code;
use std::collections::HashSet;
use std::fs;

fn fb_stats(bus: &Sc6531eBus) -> (usize, usize) {
    let mut nonblack = 0usize;
    let mut colors = HashSet::new();
    for &p in &bus.display.gc9106.framebuffer {
        if p != 0 {
            nonblack += 1;
        }
        colors.insert(p);
    }
    (nonblack, colors.len())
}

fn main() {
    let mode = std::env::var("DIAG_MODE").unwrap_or_else(|_| "fpmenu".to_string());
    let flash = fs::read("/home/amorphn/original_firmware_backup/flash.bin").expect("read flash");
    let mut bus = Sc6531eBus::new();
    bus.load_flash(&flash);
    if mode == "fpmenu" {
        if let Ok(img) = fs::read("/tmp/fpdoom_sd.img") {
            bus.sdio.load_image(img);
        }
        let payload = fs::read("/home/amorphn/Downloads/prebuilt/sdboot1.bin").expect("sdboot1");
        bus.load_bytes(mem_map::NOR_FDL1_BASE, &payload).unwrap();
        bus.adi.set_power_key(false);
        // Cycle-driven SYST (headless Stage 1 mode): realtime SYST would freeze
        // sys_delay_ms without a GUI frame loop calling sync_realtime().
    } else {
        bus.print_unhandled = false;
        bus.timer.syst_cycles_per_ms = 208_000;
    }

    let mut cpu = Cpu::new();
    if mode == "fpmenu" {
        cpu.reset(mem_map::NOR_FDL1_BASE, mem_map::SRAM_RESET_SP);
    } else {
        cpu.reset(mem_map::NOR_BASE, mem_map::SRAM_RESET_SP);
    }

    // Key sequence: "DOWN DOWN CENTER" style names, injected at fixed intervals.
    let seq = std::env::var("DIAG_KEYS").unwrap_or_else(|_| "DOWN".to_string());
    // MOCOR: home reached ~81.5M steps; then hold 2M / wait 5M per key.
    // fpmenu: frame-granularity taps.
    let (boot, hold, wait): (u64, u64, u64) = if mode == "fpmenu" {
        (8_000_000, 2_000_000, 3_000_000)
    } else {
        (81_500_000, 2_000_000, 5_000_000)
    };
    let total = std::env::var("DIAG_TOTAL")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(if mode == "fpmenu" { 60_000_000 } else { 130_000_000 });

    let mut plan: Vec<(u64, u8, bool)> = Vec::new();
    let mut t = boot;
    for name in seq.split_whitespace() {
        let code = match name {
            "LSOFT" => key_code::LSOFT,
            "RSOFT" => key_code::RSOFT,
            "UP" => key_code::UP,
            "DOWN" => key_code::DOWN,
            "LEFT" => key_code::LEFT,
            "RIGHT" => key_code::RIGHT,
            "CENTER" => key_code::CENTER,
            "DIAL" => key_code::DIAL,
            other => panic!("unknown key {other}"),
        };
        plan.push((t, code, true));
        t += hold;
        plan.push((t, code, false));
        t += wait;
    }

    let mut steps = 0u64;
    let mut kpd_state = (0u32, 0u32, 0u32, false);
    let mut refreshes = 0usize;
    let mut last_keycode_log = 0u64;
    let mut keycode_hits: Vec<u32> = Vec::new();
    let mut dumped_fpm = false;
    let mut trace_left = 0u32;

    while steps < total {
        while let Some(&(at, code, down)) = plan.first()
            && steps >= at
        {
            eprintln!(
                "=== {code:#04x} {} at step={steps} raw=0x{:x} status=0x{:x} ===",
                if down { "down" } else { "up" },
                bus.keypad.read32(0x08),
                bus.keypad.read32(0x2C)
            );
            bus.set_key(code, down);
            plan.remove(0);
        }

        let pc = cpu.pc();
        // MOCOR keycode lookup result: ldrh r0,[r4,r0] at 0x27ae0 (r0=index, r4=table).
        if mode == "mocor" && pc == 0x27ae0 {
            let r4 = cpu.regs[4];
            let r0 = cpu.regs[0];
            if steps.saturating_sub(last_keycode_log) > 100_000 {
                let kc = { use sc6531e_emu::bus::Bus as _; bus.read16(r4.wrapping_add(r0 * 2)) };
                eprintln!(
                    "[KEYCODE] step={steps} slot_byte=0x{:02x} idx={} table=0x{:08x} -> key=0x{:04x}",
                    bus.keypad.read32(0x2C) & 0xFF,
                    r0,
                    r4,
                    kc
                );
                keycode_hits.push(kc as u32);
                last_keycode_log = steps;
            }
        }
        if mode == "fpmenu" && pc == 0x14002674 {
            if !dumped_fpm {
                use sc6531e_emu::bus::Bus as _;
                eprint!("[FPM CODE 2600..2700]");
                for addr in (0x14002600u32..0x14002700).step_by(4) {
                    eprint!(" {:08x}", bus.read32(addr));
                }
                eprintln!();
                eprint!("[FPM 7918..7958]");
                for addr in (0x14007918u32..0x14007958).step_by(4) {
                    eprint!(" {:08x}", bus.read32(addr));
                }
                eprint!("[FPM KEYTRN +0x10 (140077cc..784c)]");
                for addr in (0x140077ccu32..0x1400784c).step_by(2) {
                    eprint!(" {:04x}", bus.read16(addr));
                }
                eprintln!();
                eprint!("[FPM KEYTRN +0x90 (1400784c..78cc)]");
                for addr in (0x1400784cu32..0x140078cc).step_by(2) {
                    eprint!(" {:04x}", bus.read16(addr));
                }
                eprintln!();
                eprintln!();
                dumped_fpm = true;
            }
            if trace_left == 0 && steps < 9_000_000 {
                trace_left = 200;
            }
        }
        if trace_left > 0 {
            eprintln!(
                "[T] step={steps} pc={pc:#010x} r0={:#x} r1={:#x} r2={:#x} r3={:#x} r4={:#x} r5={:#x} r6={:#x} r7={:#x}",
                cpu.regs[0], cpu.regs[1], cpu.regs[2], cpu.regs[3],
                cpu.regs[4], cpu.regs[5], cpu.regs[6], cpu.regs[7],
            );
            trace_left -= 1;
            if pc == 0x140044a2 {
                trace_left = 0;
            }
        }
        bus.current_pc = pc;
        let cyc = cpu.step(&mut bus);
        bus.tick(cyc);
        if cpu.cp15.take_wfi() {
            if mode != "fpmenu" && bus.timer.syst_cycles_per_ms != 208_000 {
                bus.timer.syst_cycles_per_ms = 208_000;
            }
            if !bus.irq_pending() && !bus.fiq_pending() {
                let skip = bus.idle_skip_cycles();
                bus.tick(skip);
                cpu.cycles = cpu.cycles.wrapping_add(skip as u64);
            }
        }
        steps += 1;

        let raw = bus.keypad.read32(0x08);
        let mask = bus.keypad.read32(0x0C);
        let status = bus.keypad.read32(0x2C);
        let b12 = (bus.intc0.irq_raw & (1 << 12)) != 0;
        let st = (raw, mask, status, b12);
        if st != kpd_state {
            eprintln!(
                "[step={steps}] pc=0x{pc:08x} raw=0x{raw:03x} mask=0x{mask:03x} status=0x{status:08x} b12={b12} en=0x{:x}",
                bus.keypad.read32(0x04)
            );
            kpd_state = st;
        }
        if bus.display.refreshed {
            bus.display.refreshed = false;
            refreshes += 1;
            if refreshes % 50 == 0 {
                let (nb, nc) = fb_stats(&bus);
                eprintln!("[REFRESH #{refreshes}] step={steps} nb={nb} colors={nc}");
            }
        }
        if cpu.halted {
            eprintln!("HALTED step={steps} pc=0x{pc:08x}");
            break;
        }
    }
    let (nb, nc) = fb_stats(&bus);
    eprintln!("DONE step={steps} pc=0x{:08x} nb={nb} colors={nc} refreshes={refreshes}", cpu.pc());
    if mode == "mocor" {
        eprintln!("KEYCODES: {:x?}", keycode_hits);
    }
    let out = std::env::var("DIAG_DUMP").unwrap_or_else(|_| "/tmp/opencode/diag_fb.ppm".to_string());
    bus.display.gc9106.write_ppm(std::path::Path::new(&out)).unwrap();
}
