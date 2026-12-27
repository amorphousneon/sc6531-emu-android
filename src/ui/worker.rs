//! Dedicated background emulation worker.
//!
//! The worker owns the ARM926EJ-S CPU and SC6531E bus, receives commands from
//! the UI over `std::sync::mpsc`, and publishes double-buffered `FramePacket`s
//! back through an `Arc<Mutex<FramePacket>>`.

use super::{Orientation, auto_dpad_rotation};
use crate::bus::{Bus, Sc6531eBus, mem_map};
use crate::config::{BootMode, Profile};
use crate::cpu::Cpu;
use crate::periph::adi::PMIC_INTC1_BIT;
use crate::periph::{FB_HEIGHT, FB_WIDTH, PanelLayout};
use eframe::egui;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const STEP_CHUNK: usize = 4_096;
const FRAME_BUDGET: Duration = Duration::from_millis(12);
const FRAME_PERIOD: Duration = Duration::from_millis(16);
const HUD_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);

/// Booted emulator machine owned exclusively by the worker thread.
pub struct Machine {
    pub cpu: Cpu,
    pub bus: Sc6531eBus,
    pub realtime_syst: bool,
    pub profile_name: String,
}

impl Machine {
    pub fn new(cpu: Cpu, mut bus: Sc6531eBus, realtime_syst: bool, profile_name: impl Into<String>) -> Self {
        bus.timer.set_realtime_syst(realtime_syst);
        Self {
            cpu,
            bus,
            realtime_syst,
            profile_name: profile_name.into(),
        }
    }
}

/// Boot a profile with optional CLI overrides for the Stage-1 load address and entry PC.
#[derive(Clone, Debug)]
pub struct BootRequest {
    pub profile: Profile,
    pub load_addr: Option<u32>,
    pub entry: Option<u32>,
}

impl BootRequest {
    pub fn from_profile(profile: Profile) -> Self {
        Self {
            profile,
            load_addr: None,
            entry: None,
        }
    }
}

/// Initial task handed to the worker when it starts.
pub enum WorkerStart {
    Machine(Machine),
    Request(BootRequest),
}

/// Frame + HUD snapshot shared from worker to UI.
#[derive(Clone, Debug)]
pub struct FramePacket {
    /// RGBA8888 framebuffer (`fb_w * fb_h * 4`).
    pub pixels: Vec<u8>,
    pub fb_w: usize,
    pub fb_h: usize,
    pub madctl: u8,
    /// Automatic D-pad orientation derived from `fb_w/fb_h/madctl`.
    pub auto_dpad: Orientation,
    pub mips: f64,
    pub fps: f64,
    pub pc: u32,
    pub key_code: u8,
    pub paused: bool,
    pub halted: bool,
    pub booted: bool,
    pub error: Option<String>,
    pub profile_name: String,
    pub generation: u64,
    /// Incremented on every publish (pixel refresh or metadata heartbeat).
    pub frame_seq: u64,
    /// Incremented only when `pixels`/`fb_w`/`fb_h` were refreshed.
    pub pixel_seq: u64,
}

impl Default for FramePacket {
    fn default() -> Self {
        let mut pixels = vec![0u8; FB_WIDTH * FB_HEIGHT * 4];
        for px in pixels.chunks_exact_mut(4) {
            px[3] = 0xFF;
        }
        Self {
            pixels,
            fb_w: FB_WIDTH,
            fb_h: FB_HEIGHT,
            madctl: 0,
            auto_dpad: Orientation::Deg0,
            mips: 0.0,
            fps: 0.0,
            pc: 0,
            key_code: 0x08,
            paused: false,
            halted: false,
            booted: false,
            error: None,
            profile_name: String::new(),
            generation: 0,
            frame_seq: 0,
            pixel_seq: 0,
        }
    }
}

/// Commands sent from UI to the worker.
#[derive(Clone, Debug)]
pub enum WorkerCommand {
    KeyEvent { code: u8, pressed: bool },
    SetPaused(bool),
    Reboot(Profile),
    /// Reboot with explicit load-address/entry overrides (CLI startup flags).
    RebootRequest(BootRequest),
    SetPanelLayout(PanelLayout),
    Shutdown,
}

/// Boot a [`Profile`] using default addresses for its mode.
pub fn boot_profile(profile: &Profile) -> Result<Machine, String> {
    boot_request(&BootRequest::from_profile(profile.clone()))
}

/// Boot a [`BootRequest`] strictly read-only from disk.
pub fn boot_request(req: &BootRequest) -> Result<Machine, String> {
    let profile = &req.profile;
    let mut bus = Sc6531eBus::new();
    match profile.mode {
        BootMode::Stage1BareMetal => {
            if let Some(flash) = &profile.flash_bin {
                let data = read_readonly(flash)?;
                bus.load_flash(&data);
            }
            load_extras(&mut bus, &profile.extra_bins)?;

            // Validate an optional second-stage payload so missing/unreadable
            // files are reported even when sdboot1 chain-boots fpmenu from SD.
            if profile.sdboot1.is_some()
                && let Some(second) = &profile.fpmenu_or_fpdoom
            {
                std::fs::File::open(second).map_err(|e| {
                    format!("Cannot open {} (read-only): {e}", second.display())
                })?;
            }
            let primary = match (&profile.sdboot1, &profile.fpmenu_or_fpdoom) {
                (Some(p), _) => p,
                (None, Some(p)) => p,
                (None, None) => {
                    return Err(
                        "Stage 1: no boot payload configured (choose sdboot1 or fpmenu/fpdoom in Edit Paths)"
                            .to_string(),
                    );
                }
            };
            let payload = read_readonly(primary)?;
            let load_addr = req.load_addr.unwrap_or(mem_map::PSRAM_ALIAS_BASE);
            bus.load_bytes(load_addr, &payload)
                .map_err(|e| format!("loading {}: {e}", primary.display()))?;
            // Stage 1 payloads treat PBINT as a modifier that routes keypad
            // lookups into an empty table; start with it released.
            bus.adi.set_power_key(false);
            let mut cpu = Cpu::new();
            cpu.reset(req.entry.unwrap_or(load_addr), mem_map::SRAM_RESET_SP);
            Ok(Machine::new(cpu, bus, profile.realtime_syst, profile.name.clone()))
        }
        BootMode::Stage2Mocor => {
            let flash = profile
                .flash_bin
                .as_ref()
                .ok_or_else(|| "Stage 2 (MOCOR): flash_bin path is not set".to_string())?;
            let data = read_readonly(flash)?;
            bus.load_flash(&data);
            load_extras(&mut bus, &profile.extra_bins)?;
            let mut cpu = Cpu::new();
            cpu.reset(req.entry.unwrap_or(mem_map::NOR_BASE), mem_map::SRAM_RESET_SP);
            Ok(Machine::new(cpu, bus, profile.realtime_syst, profile.name.clone()))
        }
    }
}

fn read_readonly(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("Cannot read {} (read-only): {e}", path.display()))
}

fn load_extras(bus: &mut Sc6531eBus, extras: &[(String, std::path::PathBuf)]) -> Result<(), String> {
    for (name, path) in extras {
        if path.as_os_str().is_empty() {
            continue;
        }
        let key = name.trim().to_ascii_lowercase();
        let is_img = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("img"));
        if matches!(key.as_str(), "sd" | "sd_image" | "sdio" | "sdcard") || (key.is_empty() && is_img) {
            bus.sdio
                .load_image_file(path)
                .map_err(|e| format!("SD image {}: {e}", path.display()))?;
            continue;
        }
        if key == "nv" {
            // Optional NV asset: verify readability strictly read-only. The
            // emulator's NV/flash storage remains the in-memory NOR image.
            std::fs::File::open(path)
                .map_err(|e| format!("Cannot open NV file {}: {e}", path.display()))?;
            continue;
        }
        let data = read_readonly(path)?;
        match key.as_str() {
            "" | "psram" | "psram_alias" | "psram_preset" | "preset" => {
                bus.load_bytes(mem_map::PSRAM_ALIAS_BASE, &data)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            "psram_phys" | "psram_base" => {
                bus.load_bytes(mem_map::PSRAM_BASE, &data)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            "sram" => {
                bus.load_bytes(mem_map::SRAM_BASE, &data)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            "flash" | "nor" => bus.load_flash(&data),
            other => {
                if let Some(addr) = other
                    .strip_prefix("0x")
                    .and_then(|s| u32::from_str_radix(s, 16).ok())
                {
                    bus.load_bytes(addr, &data)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                } else {
                    return Err(format!(
                        "Unknown extra bin slot '{name}' for {} (use sd, psram, sram, nv, flash, or 0xADDR)",
                        path.display()
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Spawn the dedicated emulation worker thread.
pub fn spawn_worker(
    ctx: egui::Context,
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    start: WorkerStart,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("sc6531e-emu-worker".to_string())
        .spawn(move || {
            let mut worker = Worker::new(ctx, rx, shared);
            worker.run(start);
        })
}

struct Worker {
    ctx: egui::Context,
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    machine: Option<Machine>,
    paused: bool,
    error: Option<String>,
    profile_name: String,
    back: FramePacket,
    src_rgba: Vec<u8>,
    stat_steps: u64,
    stat_frames: u32,
    display_mips: f64,
    display_fps: f64,
    last_stat_time: Instant,
    last_publish: Instant,
    generation: u64,
    dirty: bool,
    force_pixels: bool,
}

impl Worker {
    fn new(ctx: egui::Context, rx: Receiver<WorkerCommand>, shared: Arc<Mutex<FramePacket>>) -> Self {
        Self {
            ctx,
            rx,
            shared,
            machine: None,
            paused: false,
            error: None,
            profile_name: String::new(),
            back: FramePacket::default(),
            src_rgba: vec![0u8; FB_WIDTH * FB_HEIGHT * 4],
            stat_steps: 0,
            stat_frames: 0,
            display_mips: 0.0,
            display_fps: 0.0,
            last_stat_time: Instant::now(),
            last_publish: Instant::now(),
            generation: 0,
            dirty: true,
            force_pixels: true,
        }
    }

    fn run(&mut self, start: WorkerStart) {
        match start {
            WorkerStart::Machine(machine) => {
                self.profile_name = machine.profile_name.clone();
                self.machine = Some(machine);
                self.generation = self.generation.wrapping_add(1);
                self.dirty = true;
                self.force_pixels = true;
            }
            WorkerStart::Request(req) => {
                self.try_boot(&req);
            }
        }

        loop {
            let mut shutdown = false;
            loop {
                match self.rx.try_recv() {
                    Ok(cmd) => {
                        if self.handle_command(cmd) {
                            shutdown = true;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        shutdown = true;
                        break;
                    }
                }
            }
            if shutdown {
                break;
            }
            if self.dirty {
                let refresh = self.force_pixels;
                self.publish(refresh);
                self.last_publish = Instant::now();
                self.dirty = false;
                self.force_pixels = false;
            }

            let running = !self.paused
                && self
                    .machine
                    .as_ref()
                    .is_some_and(|m| !m.cpu.halted);
            if !running {
                match self.rx.recv() {
                    Ok(cmd) => {
                        if self.handle_command(cmd) {
                            break;
                        }
                    }
                    Err(_) => break,
                }
                continue;
            }

            let frame_start = Instant::now();
            let mut refreshed = false;
            let mut steps: u64 = 0;
            let mut frames: u32 = 0;
            let mut frame_skip_left: u32 = 3_328_000; // ~16 ms @ 208 MHz
            {
                let machine = match self.machine.as_mut() {
                    Some(m) => m,
                    None => continue,
                };
                let realtime = machine.realtime_syst;
                'frame: while frame_start.elapsed() < FRAME_BUDGET && !machine.cpu.halted {
                    if realtime {
                        machine.bus.timer.sync_realtime();
                    }
                    for _ in 0..STEP_CHUNK {
                        machine.bus.current_pc = machine.cpu.pc();
                        let cyc = machine.cpu.step(&mut machine.bus);
                        machine.bus.tick(cyc);
                        steps += 1;
                        if machine.cpu.cp15.take_wfi() {
                            if !realtime && machine.bus.timer.syst_cycles_per_ms != 208_000 {
                                machine.bus.timer.syst_cycles_per_ms = 208_000;
                            }
                            if !machine.bus.irq_pending() && !machine.bus.fiq_pending() {
                                let skip = machine.bus.idle_skip_cycles().min(frame_skip_left);
                                machine.bus.tick(skip);
                                machine.cpu.cycles = machine.cpu.cycles.wrapping_add(skip as u64);
                                frame_skip_left = frame_skip_left.saturating_sub(skip);
                                if frame_skip_left == 0 {
                                    break 'frame;
                                }
                                break;
                            }
                        }
                        if machine.cpu.halted {
                            break 'frame;
                        }
                    }
                    if machine.bus.display.refreshed {
                        machine.bus.display.refreshed = false;
                        frames += 1;
                        refreshed = true;
                        break 'frame;
                    }
                }
            }

            self.stat_steps += steps;
            self.stat_frames += frames;
            let elapsed = self.last_stat_time.elapsed().as_secs_f64();
            let mut stats_updated = false;
            if elapsed >= 0.5 {
                self.display_mips = (self.stat_steps as f64) / elapsed / 1_000_000.0;
                self.display_fps = (self.stat_frames as f64) / elapsed;
                self.stat_steps = 0;
                self.stat_frames = 0;
                self.last_stat_time = Instant::now();
                stats_updated = true;
            }

            if refreshed {
                self.publish(true);
                self.last_publish = Instant::now();
                self.dirty = false;
                self.force_pixels = false;
            } else if stats_updated || self.dirty || self.last_publish.elapsed() >= HUD_PUBLISH_INTERVAL {
                let refresh = self.force_pixels;
                self.publish(refresh);
                self.last_publish = Instant::now();
                self.dirty = false;
                self.force_pixels = false;
            }

            // Pace slices to ~60 Hz while staying responsive to UI commands.
            let target = frame_start + FRAME_PERIOD;
            loop {
                let Some(rem) = target.checked_duration_since(Instant::now()) else {
                    break;
                };
                match self.rx.recv_timeout(rem) {
                    Ok(cmd) => {
                        if self.handle_command(cmd) {
                            shutdown = true;
                        }
                        loop {
                            match self.rx.try_recv() {
                                Ok(cmd) => {
                                    if self.handle_command(cmd) {
                                        shutdown = true;
                                    }
                                }
                                Err(TryRecvError::Empty) => break,
                                Err(TryRecvError::Disconnected) => {
                                    shutdown = true;
                                    break;
                                }
                            }
                        }
                        if shutdown || self.dirty {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        shutdown = true;
                        break;
                    }
                }
            }
            if shutdown {
                break;
            }
        }
    }

    fn handle_command(&mut self, cmd: WorkerCommand) -> bool {
        match cmd {
            WorkerCommand::KeyEvent { code, pressed } => {
                if let Some(machine) = self.machine.as_mut() {
                    if code == super::KEY_POWER {
                        machine.bus.adi.set_power_key(pressed);
                        machine.bus.intc1.set_irq(PMIC_INTC1_BIT, machine.bus.adi.irq_asserted());
                    } else {
                        machine.bus.set_key(code, pressed);
                    }
                    self.dirty = true;
                }
            }
            WorkerCommand::SetPaused(paused) => {
                self.paused = paused;
                self.dirty = true;
            }
            WorkerCommand::Reboot(profile) => {
                self.reset_runtime_state();
                self.try_boot(&BootRequest::from_profile(profile));
            }
            WorkerCommand::RebootRequest(req) => {
                self.reset_runtime_state();
                self.try_boot(&req);
            }
            WorkerCommand::SetPanelLayout(layout) => {
                if let Some(machine) = self.machine.as_mut() {
                    machine.bus.set_panel_layout(layout);
                    self.dirty = true;
                    self.force_pixels = true;
                }
            }
            WorkerCommand::Shutdown => return true,
        }
        false
    }

    fn reset_runtime_state(&mut self) {
        self.paused = false;
        self.stat_steps = 0;
        self.stat_frames = 0;
        self.display_mips = 0.0;
        self.display_fps = 0.0;
        self.last_stat_time = Instant::now();
    }

    fn try_boot(&mut self, req: &BootRequest) -> bool {
        match boot_request(req) {
            Ok(machine) => {
                self.profile_name = machine.profile_name.clone();
                self.machine = Some(machine);
                self.error = None;
                self.reset_runtime_state();
                self.generation = self.generation.wrapping_add(1);
                self.dirty = true;
                self.force_pixels = true;
                true
            }
            Err(err) => {
                if self.machine.is_none() {
                    self.profile_name = req.profile.name.clone();
                }
                self.error = Some(err);
                self.dirty = true;
                self.force_pixels = false;
                false
            }
        }
    }

    fn fill_metadata(&mut self) {
        if let Some(machine) = self.machine.as_mut() {
            let gc = &machine.bus.display.gc9106;
            self.back.madctl = gc.madctl;
            self.back.auto_dpad = auto_dpad_rotation(gc.fb_width, gc.fb_height, gc.madctl);
            self.back.mips = self.display_mips;
            self.back.fps = self.display_fps;
            self.back.pc = machine.cpu.pc();
            self.back.key_code = machine.bus.keypad.current_code();
            self.back.paused = self.paused;
            self.back.halted = machine.cpu.halted;
            self.back.booted = true;
        } else {
            self.back.fb_w = FB_WIDTH;
            self.back.fb_h = FB_HEIGHT;
            self.back.madctl = 0;
            self.back.auto_dpad = Orientation::Deg0;
            self.back.mips = 0.0;
            self.back.fps = 0.0;
            self.back.pc = 0;
            self.back.key_code = 0x08;
            self.back.paused = self.paused;
            self.back.halted = false;
            self.back.booted = false;
        }
        self.back.error = self.error.clone();
        self.back.profile_name = self.profile_name.clone();
        self.back.generation = self.generation;
    }

    fn publish(&mut self, refresh_pixels: bool) {
        if refresh_pixels {
            if let Some(machine) = self.machine.as_mut() {
                let (w, h) = machine.bus.display.gc9106.to_rgba8(&mut self.src_rgba);
                self.back.pixels.clear();
                self.back.pixels.extend_from_slice(&self.src_rgba);
                self.back.fb_w = w;
                self.back.fb_h = h;
            } else {
                self.back.pixels.clear();
                self.back.pixels.resize(FB_WIDTH * FB_HEIGHT * 4, 0);
                for px in self.back.pixels.chunks_exact_mut(4) {
                    px[3] = 0xFF;
                }
                self.back.fb_w = FB_WIDTH;
                self.back.fb_h = FB_HEIGHT;
            }
        }
        self.fill_metadata();

        let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let next_frame = guard.frame_seq.wrapping_add(1);
        if refresh_pixels {
            let next_pixel = guard.pixel_seq.wrapping_add(1);
            // Double-buffer swap: the old front becomes the worker's next back buffer.
            std::mem::swap(&mut *guard, &mut self.back);
            guard.frame_seq = next_frame;
            guard.pixel_seq = next_pixel;
        } else {
            // Metadata-only heartbeat: keep the front's latest pixel buffer and
            // pixel_seq intact so consumers never observe a stale back buffer.
            guard.madctl = self.back.madctl;
            guard.auto_dpad = self.back.auto_dpad;
            guard.mips = self.back.mips;
            guard.fps = self.back.fps;
            guard.pc = self.back.pc;
            guard.key_code = self.back.key_code;
            guard.paused = self.back.paused;
            guard.halted = self.back.halted;
            guard.booted = self.back.booted;
            guard.error = self.back.error.clone();
            guard.profile_name = self.back.profile_name.clone();
            guard.generation = self.back.generation;
            guard.frame_seq = next_frame;
        }
        drop(guard);
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::periph::key_code;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sc6531e_worker_test_{}_{}_{}",
            std::process::id(),
            nanos,
            name
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn boot_profile_loads_readonly_and_sets_entries() {
        let dir = temp_dir("boot");
        let sdboot = dir.join("sdboot1.bin");
        let flash = dir.join("flash.bin");
        let nop = 0xE1A0_0000u32.to_le_bytes();
        std::fs::write(&sdboot, nop).unwrap();
        std::fs::write(&flash, [0xAAu8, 0x55, 0x12, 0x34]).unwrap();

        let mut p1 = Profile::default_stage1();
        p1.sdboot1 = Some(sdboot.clone());
        p1.flash_bin = Some(flash.clone());
        let m1 = boot_profile(&p1).expect("stage1 boot");
        assert_eq!(m1.cpu.pc(), mem_map::PSRAM_ALIAS_BASE);
        assert_eq!(&m1.bus.psram[..4], &nop);
        assert_eq!(&m1.bus.nor[..4], &[0xAA, 0x55, 0x12, 0x34]);

        let mut p2 = Profile::default_stage2();
        p2.flash_bin = Some(flash.clone());
        let m2 = boot_profile(&p2).expect("stage2 boot");
        assert_eq!(m2.cpu.pc(), mem_map::NOR_BASE);
        assert_eq!(&m2.bus.nor[..4], &[0xAA, 0x55, 0x12, 0x34]);

        // Strictly read-only: files on disk are unchanged.
        assert_eq!(std::fs::read(&sdboot).unwrap(), nop);
        assert_eq!(std::fs::read(&flash).unwrap(), [0xAAu8, 0x55, 0x12, 0x34]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn boot_err(profile: &Profile) -> String {
        match boot_profile(profile) {
            Ok(_) => panic!("expected boot error"),
            Err(err) => err,
        }
    }

    #[test]
    fn missing_boot_paths_return_errors() {
        let mut p1 = Profile::default_stage1();
        assert!(boot_err(&p1).contains("no boot payload"));
        p1.sdboot1 = Some(PathBuf::from("/definitely/missing/sdboot1.bin"));
        assert!(boot_err(&p1).contains("read-only"));

        let p2 = Profile::default_stage2();
        assert!(boot_err(&p2).contains("not set"));
    }

    #[test]
    fn worker_reboots_and_handles_key_events() {
        let dir = temp_dir("worker");
        let sdboot = dir.join("sdboot1.bin");
        let flash = dir.join("flash.bin");
        let nops: Vec<u8> = std::iter::repeat_n(0xE1A0_0000u32.to_le_bytes(), 8)
            .flatten()
            .collect();
        std::fs::write(&sdboot, &nops).unwrap();
        std::fs::write(&flash, vec![0u8; 64]).unwrap();

        let mut p1 = Profile::default_stage1();
        p1.name = "T1".into();
        p1.sdboot1 = Some(sdboot.clone());
        let mut p2 = Profile::default_stage2();
        p2.name = "T2".into();
        p2.flash_bin = Some(flash.clone());

        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let handle = spawn_worker(
            egui::Context::default(),
            rx,
            shared.clone(),
            WorkerStart::Request(BootRequest::from_profile(p1)),
        )
        .expect("spawn");

        let wait_for = |pred: &dyn Fn(&FramePacket) -> bool| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                {
                    let g = shared.lock().unwrap();
                    if pred(&g) {
                        return true;
                    }
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };

        assert!(wait_for(&|p| p.booted && p.profile_name == "T1"));
        tx.send(WorkerCommand::KeyEvent {
            code: key_code::CENTER,
            pressed: true,
        })
        .unwrap();
        assert!(wait_for(&|p| p.key_code == key_code::CENTER));
        tx.send(WorkerCommand::SetPaused(true)).unwrap();
        assert!(wait_for(&|p| p.paused));
        tx.send(WorkerCommand::Reboot(p2)).unwrap();
        assert!(wait_for(&|p| p.booted && p.profile_name == "T2" && !p.paused));
        tx.send(WorkerCommand::Shutdown).unwrap();
        handle.join().expect("worker join");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn metadata_publish_keeps_latest_pixels_and_auto_rotation() {
        let (_tx, rx) = mpsc::channel();
        let shared = Arc::new(Mutex::new(FramePacket::default()));
        let mut worker = Worker::new(egui::Context::default(), rx, shared.clone());
        let mut machine = Machine::new(Cpu::new(), Sc6531eBus::new(), false, "meta");
        machine.bus.display.gc9106.fb_width = FB_HEIGHT;
        machine.bus.display.gc9106.fb_height = FB_WIDTH;
        machine.bus.display.gc9106.madctl = 0x60;
        machine.bus.display.gc9106.framebuffer[0] = 0xF800;
        worker.profile_name = "meta".to_string();
        worker.machine = Some(machine);

        worker.publish(true);
        let (pixels0, dims0, pixel_seq0, frame_seq0, auto0) = {
            let g = shared.lock().unwrap();
            (
                g.pixels.clone(),
                (g.fb_w, g.fb_h),
                g.pixel_seq,
                g.frame_seq,
                g.auto_dpad,
            )
        };
        assert_eq!(dims0, (FB_HEIGHT, FB_WIDTH));
        assert_eq!(&pixels0[..4], &[0xFF, 0, 0, 0xFF]);
        assert_eq!(pixel_seq0, 1);
        assert_eq!(auto0, Orientation::Deg270Cw);

        // Metadata-only publishes must not swap in the stale back buffer.
        worker.publish(false);
        worker.publish(false);
        {
            let g = shared.lock().unwrap();
            assert_eq!(g.pixels, pixels0);
            assert_eq!((g.fb_w, g.fb_h), dims0);
            assert_eq!(g.pixel_seq, pixel_seq0);
            assert_eq!(g.frame_seq, frame_seq0 + 2);
            assert_eq!(g.madctl, 0x60);
            assert_eq!(g.auto_dpad, Orientation::Deg270Cw);
            assert_eq!(g.profile_name, "meta");
        }

        // A subsequent pixel refresh updates the framebuffer and pixel_seq.
        worker
            .machine
            .as_mut()
            .unwrap()
            .bus
            .display
            .gc9106
            .framebuffer[0] = 0x07E0;
        worker.publish(true);
        {
            let g = shared.lock().unwrap();
            assert_eq!(&g.pixels[..4], &[0, 0xFF, 0, 0xFF]);
            assert_eq!(g.pixel_seq, pixel_seq0 + 1);
            assert_eq!(g.frame_seq, frame_seq0 + 3);
            assert_eq!((g.fb_w, g.fb_h), dims0);
        }
    }
}
