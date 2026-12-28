//! Temporary fpdoom profiling harness (delete before finishing).
use sc6531e_emu::bus::{Bus, Sc6531eBus, mem_map};
use sc6531e_emu::cpu::Cpu;
use sc6531e_emu::periph::key_code;
use std::time::Instant;

fn main() {
    let steps_total: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(100_000_000);
    let profile = std::env::var("PROFILE").is_ok();
    let mut bus = Sc6531eBus::new();
    if std::env::var("NOCACHE").is_ok() {
        bus.disable_code_cache = true;
    }
    if let Ok(flash) = std::fs::read("/home/amorphn/original_firmware_backup/flash.bin") {
        bus.load_flash(&flash);
    }
    let sd = std::fs::read("/home/amorphn/.local/share/sc6531e-emu/sd2.img").unwrap();
    bus.sdio.load_image(sd);
    let payload =
        std::fs::read("/home/amorphn/Downloads/prebuilt/sdboot1.bin").expect("sdboot1.bin");
    bus.load_bytes(mem_map::NOR_FDL1_BASE, &payload).unwrap();
    bus.adi.set_power_key(false);
    let mut cpu = Cpu::new();
    cpu.reset(mem_map::NOR_FDL1_BASE, mem_map::SRAM_RESET_SP);

    // Plan: wait for fpmenu, DOWN, CENTER (DOOM 1 = fpdoom.bin).
    let mut plan: Vec<(u64, u8, bool)> = Vec::new();
    let mut t = 8_000_000u64;
    for code in [key_code::DOWN, key_code::CENTER] {
        plan.push((t, code, true));
        t += 200_000;
        plan.push((t, code, false));
        t += 600_000;
    }
    if std::env::var("GAME").is_ok() {
        // Title screen is up by ~45M steps: ESC -> menu, ENTER x3 to start E1M1.
        t = 45_000_000;
        for code in [
            key_code::RSOFT,
            key_code::LSOFT,
            key_code::LSOFT,
            key_code::LSOFT,
        ] {
            plan.push((t, code, true));
            t += 1_500_000;
            plan.push((t, code, false));
            t += 1_500_000;
        }
    }

    let measure_start: u64 = std::env::var("MEASURE_START")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(15_000_000);
    let notick = std::env::var("NOTICK").is_ok();
    let noblock = std::env::var("NOBLOCK").is_ok();
    let start = Instant::now();
    let mut measured_start: Option<Instant> = None;
    let mut measured_steps_start = 0u64;
    let mut executed = 0u64;
    let mut refreshes = 0u64;
    let mut measure_refreshes = 0u64;
    let mut last_log = 0u64;
    let mut hot = if profile { vec![0u32; 0x40000] } else { Vec::new() };

    while executed < steps_total && !cpu.halted {
        while let Some(&(at, code, down)) = plan.first()
            && executed >= at
        {
            println!(
                "KEY {code:#04x} {} at steps={executed} pc=0x{:08x}",
                if down { "down" } else { "up" },
                cpu.pc()
            );
            bus.set_key(code, down);
            plan.remove(0);
        }
        if measured_start.is_none() && executed >= measure_start {
            println!("--- measure start pc=0x{:08x} ---", cpu.pc());
            measured_start = Some(Instant::now());
            measured_steps_start = executed;
            cpu.dbg_hits = 0; cpu.dbg_misses = 0; cpu.dbg_slow = 0; bus.reset_dbg();
            cpu.cp15.dbg_tlb_hit = 0; cpu.cp15.dbg_tlb_miss = 0;
        }
        let measuring = measured_start.is_some();
        if profile && measuring {
            let off = cpu.pc().wrapping_sub(0x1400_0000);
            if off < 0x80000 && (off & 1) == 0 {
                let idx = (off >> 1) as usize;
                hot[idx] = hot[idx].wrapping_add(1);
            }
        }
        let (n, cyc) = if noblock || profile {
            (1u32, cpu.step(&mut bus))
        } else {
            cpu.step_block(&mut bus)
        };
        if !notick { bus.tick_deferred(cyc); }
        executed += n as u64;
        if cpu.cp15.take_wfi() {
            bus.flush_pending_ticks();
            if !bus.irq_pending() && !bus.fiq_pending() {
                let skip = bus.idle_skip_cycles();
                bus.tick(skip);
                cpu.cycles = cpu.cycles.wrapping_add(skip as u64);
            }
        }
        if bus.display.refreshed {
            bus.display.refreshed = false;
            refreshes += 1;
            if measuring {
                measure_refreshes += 1;
            }
        }
        if executed - last_log >= 5_000_000 {
            last_log = executed;
            let pc = cpu.pc();
            let nonblack = bus
                .display
                .gc9106
                .framebuffer
                .iter()
                .filter(|&&p| p != 0)
                .count();
            println!(
                "steps={executed} pc=0x{pc:08x} T={} mmu={} refreshes={refreshes} nb={nonblack} elapsed={:.3}s mips={:.2}",
                cpu.cpsr.t() as u8,
                cpu.cp15.mmu_enabled() as u8,
                start.elapsed().as_secs_f64(),
                executed as f64 / start.elapsed().as_secs_f64() / 1e6
            );
        }
    }
    bus.flush_pending_ticks();
    let total_elapsed = start.elapsed().as_secs_f64();
    let meas_steps = executed.saturating_sub(measured_steps_start).max(1);
    let meas_elapsed = measured_start
        .map(|s: Instant| s.elapsed().as_secs_f64())
        .unwrap_or(0.0)
        .max(1e-9);
    println!(
        "DONE steps={} cycles={} end_pc=0x{:08x} refreshes={refreshes} elapsed={:.3}s mips={:.2}",
        executed,
        cpu.cycles,
        cpu.pc(),
        total_elapsed,
        executed as f64 / total_elapsed / 1e6
    );
    println!(
        "MEASURE steps={meas_steps} elapsed={meas_elapsed:.4}s mips={:.2} refreshes={measure_refreshes} frame_ms={:.2}",
        meas_steps as f64 / meas_elapsed / 1e6,
        meas_elapsed * 1000.0 / measure_refreshes.max(1) as f64
    );
    if profile {
        println!("TLB hit={} miss={}", cpu.cp15.dbg_tlb_hit, cpu.cp15.dbg_tlb_miss);
    }
    if profile {
        let mut hot_list: Vec<(u32, u32)> = hot
            .iter()
            .enumerate()
            .filter(|&(_, &c)| c > 0)
            .map(|(i, &c)| (0x1400_0000 + (i as u32) * 2, c))
            .collect();
        hot_list.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
        println!("HOT total_different={} top={}", hot_list.len(), hot_list.len().min(60));
        for (pc, count) in hot_list.into_iter().take(60) {
            println!("  {pc:#010x} {count}");
        }
    }
    println!("DBG hits={} misses={} slow={} epoch={} end_epoch={} mmio_r={} mmio_w={} lcdc={} win_w={} win_r={} ticks={} sdio={} zip={} mmu={} T={}", cpu.dbg_hits, cpu.dbg_misses, cpu.dbg_slow, cpu.dbg_epoch, bus.debug_epoch(), bus.dbg_mmio_r, bus.dbg_mmio_w, bus.dbg_lcdc_copies, bus.dbg_window_w, bus.dbg_window_r, bus.dbg_timer_flushes, bus.dbg_sdio, bus.dbg_zip, cpu.cp15.mmu_enabled(), cpu.cpsr.t());
    let out = "/tmp/opencode/fpdoom_probe.ppm";
    bus.display.gc9106.write_ppm(std::path::Path::new(out)).unwrap();
    println!("wrote {out}");
    if std::env::var("DUMP").is_ok() {
        std::fs::write("/tmp/opencode/psram_dump.bin", &bus.psram).unwrap();
        std::fs::write("/tmp/opencode/sram_dump.bin", &bus.sram).unwrap();
    }
}
