use sc6531e_emu::bus::{Sc6531eBus, mem_map};
use sc6531e_emu::cpu::Cpu;
use std::path::PathBuf;
use std::{env, fs, process};

struct CliArgs {
    bin: PathBuf,
    load_addr: u32,
    entry: u32,
    flash: Option<PathBuf>,
    sd: Option<PathBuf>,
    headless: bool,
    steps: u64,
    stop_pc: Option<u32>,
    dump_fb: Option<PathBuf>,
}

fn parse_hex_u32(s: &str) -> Result<u32, String> {
    let trimmed = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(trimmed, 16).map_err(|e| format!("invalid hex value '{s}': {e}"))
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = env::args().skip(1);
    let mut bin: Option<PathBuf> = None;
    let mut load_addr: u32 = mem_map::PSRAM_ALIAS_BASE;
    let mut entry: Option<u32> = None;
    let mut flash: Option<PathBuf> = None;
    let mut sd: Option<PathBuf> = None;
    let mut headless = false;
    let mut steps: u64 = 100_000;
    let mut stop_pc: Option<u32> = None;
    let mut dump_fb: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bin" => {
                bin = Some(PathBuf::from(
                    args.next().ok_or("missing path after --bin")?,
                ));
            }
            "--load-addr" => {
                load_addr = parse_hex_u32(&args.next().ok_or("missing hex after --load-addr")?)?;
            }
            "--entry" => {
                entry = Some(parse_hex_u32(
                    &args.next().ok_or("missing hex after --entry")?,
                )?);
            }
            "--flash" => {
                flash = Some(PathBuf::from(
                    args.next().ok_or("missing path after --flash")?,
                ));
            }
            "--sd" => {
                sd = Some(PathBuf::from(
                    args.next().ok_or("missing path after --sd")?,
                ));
            }
            "--headless" => headless = true,
            "--steps" => {
                let s = args.next().ok_or("missing count after --steps")?;
                steps = s
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --steps value '{s}': {e}"))?;
            }
            "--stop-pc" => {
                stop_pc = Some(parse_hex_u32(
                    &args.next().ok_or("missing hex after --stop-pc")?,
                )?);
            }
            "--dump-fb" => {
                dump_fb = Some(PathBuf::from(
                    args.next().ok_or("missing path after --dump-fb")?,
                ));
            }
            "--help" | "-h" => {
                eprintln!(
                    "Usage: sc6531e-emu --bin <path> [--load-addr 0x14000000] [--entry <hex>] \
                     [--flash <path>] [--sd <path>] [--headless --steps <N>] [--stop-pc <hex>] \
                     [--dump-fb <out.ppm>]"
                );
                process::exit(0);
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }

    let bin = bin.ok_or("missing required --bin <path> (try --help)")?;
    Ok(CliArgs {
        bin,
        load_addr,
        entry: entry.unwrap_or(load_addr),
        flash,
        sd,
        headless,
        steps,
        stop_pc,
        dump_fb,
    })
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}");
            process::exit(1);
        }
    };

    let mut bus = Sc6531eBus::new();

    if let Some(flash_path) = &args.flash {
        let data = fs::read(flash_path).unwrap_or_else(|e| {
            eprintln!("error reading --flash {}: {e}", flash_path.display());
            process::exit(1);
        });
        bus.load_flash(&data);
    }

    if let Some(sd_path) = &args.sd {
        if let Err(e) = bus.sdio.load_image_file(sd_path) {
            eprintln!("error reading --sd {}: {e}", sd_path.display());
            process::exit(1);
        }
    }

    let payload = fs::read(&args.bin).unwrap_or_else(|e| {
        eprintln!("error reading --bin {}: {e}", args.bin.display());
        process::exit(1);
    });
    if let Err(e) = bus.load_bytes(args.load_addr, &payload) {
        eprintln!("error loading payload: {e}");
        process::exit(1);
    }

    let mut cpu = Cpu::new();
    cpu.reset(args.entry, mem_map::SRAM_RESET_SP);

    if args.headless {
        let mut executed = 0u64;
        for _ in 0..args.steps {
            if let Some(target) = args.stop_pc
                && cpu.pc() == target
            {
                println!(
                    "Hit --stop-pc 0x{target:08X} at step={executed}: \
                     LR=0x{:08X} SP=0x{:08X} r0=0x{:08X} r1=0x{:08X} r2=0x{:08X} r3=0x{:08X} \
                     CPSR=0x{:08X} T={}",
                    cpu.lr(),
                    cpu.sp(),
                    cpu.reg(0),
                    cpu.reg(1),
                    cpu.reg(2),
                    cpu.reg(3),
                    cpu.cpsr.raw(),
                    cpu.cpsr.t() as u8
                );
                break;
            }
            bus.current_pc = cpu.pc();
            let cyc = cpu.step(&mut bus);
            bus.tick(cyc);
            executed += 1;
            if cpu.halted {
                break;
            }
        }
        println!(
            "Headless done: steps={executed} cycles={} PC=0x{:08X} CPSR=0x{:08X} T={} unhandled_mmio={}",
            cpu.cycles,
            cpu.pc(),
            cpu.cpsr.raw(),
            cpu.cpsr.t() as u8,
            bus.unhandled_count(),
        );
        if let Some(out) = &args.dump_fb {
            if let Err(e) = bus.display.gc9106.write_ppm(out) {
                eprintln!("error writing framebuffer {}: {e}", out.display());
                process::exit(1);
            }
            println!("Saved framebuffer to {}", out.display());
        }
    } else if let Err(e) = sc6531e_emu::ui::run(cpu, bus) {
        eprintln!("UI error: {e}");
        process::exit(1);
    }
}
