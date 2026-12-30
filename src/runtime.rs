//! Headless background emulation worker & shared display/input types.
//!
//! Zero GUI dependencies (`eframe`/`egui`/`image`) so both the desktop front-end
//! and the Android JNI library share the exact same ARM926EJ-S worker loop.

use crate::bus::{Bus, Sc6531eBus, mem_map};
use crate::config::{BootMode, ChipVariant, KeymapProfile, Profile, expand_tilde_path};
use crate::cpu::Cpu;
use crate::periph::adi::PMIC_INTC1_BIT;
use crate::periph::{FB_HEIGHT, FB_WIDTH, PanelLayout, key_code};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Synthetic code representing the phone's Power / End key (routed to PMIC `PBINT`).
pub const KEY_POWER: u8 = 0xFE;

const STEP_CHUNK: usize = 4_096;
const FRAME_BUDGET: Duration = Duration::from_millis(12);
const FRAME_PERIOD: Duration = Duration::from_millis(16);
const HUD_PUBLISH_INTERVAL: Duration = Duration::from_millis(80);

/// Callback fired by the worker whenever a new frame or metadata snapshot is published.
pub type WakeupCallback = Arc<dyn Fn() + Send + Sync + 'static>;

/// Logical D-pad directions before orientation remapping.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DpadDir {
    Up,
    Down,
    Left,
    Right,
}

/// Display & D-pad rotation mode.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Orientation {
    Deg0,
    Deg90Cw,
    Deg180,
    Deg270Cw,
}

impl Orientation {
    pub const fn quarters(self) -> u8 {
        match self {
            Self::Deg0 => 0,
            Self::Deg90Cw => 1,
            Self::Deg180 => 2,
            Self::Deg270Cw => 3,
        }
    }

    pub const fn from_quarters(q: u8) -> Self {
        match q & 3 {
            0 => Self::Deg0,
            1 => Self::Deg90Cw,
            2 => Self::Deg180,
            _ => Self::Deg270Cw,
        }
    }

    /// Compose two rotations (quarter-turns mod 4).
    pub const fn compose(self, other: Self) -> Self {
        Self::from_quarters(self.quarters() + other.quarters())
    }

    pub const fn next(self) -> Self {
        Self::from_quarters(self.quarters() + 1)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Deg0 => "0°",
            Self::Deg90Cw => "90° CW",
            Self::Deg180 => "180°",
            Self::Deg270Cw => "90° CCW",
        }
    }

    /// Output `(width, height)` in pixels after rotation for a given source `(src_w, src_h)`.
    pub const fn dims_for(self, src_w: usize, src_h: usize) -> (usize, usize) {
        match self {
            Self::Deg0 | Self::Deg180 => (src_w, src_h),
            Self::Deg90Cw | Self::Deg270Cw => (src_h, src_w),
        }
    }

    /// Output `(width, height)` in pixels after rotation for default `128×160`.
    pub const fn dims(self) -> (usize, usize) {
        self.dims_for(FB_WIDTH, FB_HEIGHT)
    }

    /// Remap a host arrow-key direction to the matching itel i2163 matrix code.
    pub const fn remap_dpad(self, dir: DpadDir) -> u8 {
        match (self, dir) {
            (Self::Deg0, DpadDir::Up) => key_code::UP,
            (Self::Deg0, DpadDir::Down) => key_code::DOWN,
            (Self::Deg0, DpadDir::Left) => key_code::LEFT,
            (Self::Deg0, DpadDir::Right) => key_code::RIGHT,

            (Self::Deg90Cw, DpadDir::Up) => key_code::LEFT,
            (Self::Deg90Cw, DpadDir::Right) => key_code::UP,
            (Self::Deg90Cw, DpadDir::Down) => key_code::RIGHT,
            (Self::Deg90Cw, DpadDir::Left) => key_code::DOWN,

            (Self::Deg180, DpadDir::Up) => key_code::DOWN,
            (Self::Deg180, DpadDir::Down) => key_code::UP,
            (Self::Deg180, DpadDir::Left) => key_code::RIGHT,
            (Self::Deg180, DpadDir::Right) => key_code::LEFT,

            (Self::Deg270Cw, DpadDir::Up) => key_code::RIGHT,
            (Self::Deg270Cw, DpadDir::Right) => key_code::DOWN,
            (Self::Deg270Cw, DpadDir::Down) => key_code::LEFT,
            (Self::Deg270Cw, DpadDir::Left) => key_code::UP,
        }
    }
}

/// Determine the automatic D-pad rotation for the active panel geometry & `MADCTL`.
pub const fn auto_dpad_rotation(fb_w: usize, fb_h: usize, madctl: u8) -> Orientation {
    if fb_w <= fb_h {
        Orientation::Deg0
    } else if (madctl & 0xE0) == 0xA0 {
        Orientation::Deg90Cw
    } else {
        Orientation::Deg270Cw
    }
}

/// Booted emulator machine owned exclusively by the worker thread.
pub struct Machine {
    pub cpu: Cpu,
    pub bus: Sc6531eBus,
    pub realtime_syst: bool,
    pub is_stage2: bool,
    pub profile_name: String,
}

impl Machine {
    pub fn new(
        cpu: Cpu,
        mut bus: Sc6531eBus,
        realtime_syst: bool,
        profile_name: impl Into<String>,
    ) -> Self {
        bus.timer.set_realtime_syst(realtime_syst);
        Self {
            cpu,
            bus,
            realtime_syst,
            is_stage2: false,
            profile_name: profile_name.into(),
        }
    }

    /// Mark whether this machine booted a Stage 2 MOCOR/ThreadX firmware image.
    pub fn with_stage2(mut self, is_stage2: bool) -> Self {
        self.is_stage2 = is_stage2;
        self
    }
}

/// In-memory boot payload descriptor (used by Android SAF / embedded callers).
#[derive(Clone, Debug)]
pub struct BootBytes {
    pub name: String,
    pub mode: BootMode,
    pub chip: ChipVariant,
    pub keymap_spec: Option<String>,
    pub flash_bytes: Option<Vec<u8>>,
    pub sdboot1_bytes: Option<Vec<u8>>,
    pub fpmenu_bytes: Option<Vec<u8>>,
    pub sd_image_path: Option<std::path::PathBuf>,
    pub load_addr: Option<u32>,
    pub entry: Option<u32>,
    pub realtime_syst: bool,
}

/// Boot a [`BootBytes`] payload directly from memory (strictly read-only).
pub fn boot_bytes(req: &BootBytes) -> Result<Machine, String> {
    let mut bus = Sc6531eBus::new();
    bus.set_chip(req.chip);
    if let Some(spec) = req.keymap_spec.as_deref()
        && !spec.trim().is_empty()
    {
        let km = KeymapProfile::resolve_spec(spec, req.chip)?;
        bus.set_keymap(km);
    }
    if let Some(flash) = &req.flash_bytes {
        bus.load_flash(flash);
    }
    if let Some(sd_path) = &req.sd_image_path
        && !sd_path.as_os_str().is_empty()
    {
        bus.sdio
            .load_image_file(sd_path)
            .map_err(|e| format!("SD image {}: {e}", sd_path.display()))?;
    }
    match req.mode {
        BootMode::Stage1BareMetal => {
            let (payload, default_load_addr) = match (&req.sdboot1_bytes, &req.fpmenu_bytes) {
                (Some(p), _) => (p, mem_map::NOR_FDL1_BASE),
                (None, Some(p)) => (p, mem_map::PSRAM_ALIAS_BASE),
                (None, None) => {
                    return Err("Stage 1: no boot payload provided".to_string());
                }
            };
            let load_addr = req.load_addr.unwrap_or(default_load_addr);
            bus.load_bytes(load_addr, payload)
                .map_err(|e| format!("Stage 1 loading at 0x{load_addr:08X}: {e}"))?;
            bus.adi.set_power_key(false);
            let mut cpu = Cpu::new();
            cpu.reset(req.entry.unwrap_or(load_addr), mem_map::SRAM_RESET_SP);
            Ok(Machine::new(cpu, bus, req.realtime_syst, req.name.clone()))
        }
        BootMode::Stage2Mocor => {
            if req.flash_bytes.is_none() {
                return Err("Stage 2 (MOCOR): flash.bin bytes are not set".to_string());
            }
            let mut cpu = Cpu::new();
            cpu.reset(req.entry.unwrap_or(mem_map::NOR_BASE), mem_map::SRAM_RESET_SP);
            Ok(Machine::new(cpu, bus, req.realtime_syst, req.name.clone()).with_stage2(true))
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
    Idle,
    Machine(Machine),
    Request(BootRequest),
    Bytes(BootBytes),
}

/// Frame + HUD snapshot shared from worker to UI / FFI host.
#[derive(Clone, Debug)]
pub struct FramePacket {
    /// RGBA8888 framebuffer (`fb_w * fb_h * 4`).
    pub pixels: Vec<u8>,
    pub fb_w: usize,
    pub fb_h: usize,
    pub madctl: u8,
    /// Automatic D-pad orientation derived from `fb_w/fb_h/madctl`.
    pub auto_dpad: Orientation,
    pub chip: ChipVariant,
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
            chip: ChipVariant::Sc6531e,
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

/// Commands sent from UI / JNI host to the worker.
#[derive(Clone, Debug)]
pub enum WorkerCommand {
    KeyEvent { code: u8, pressed: bool },
    /// Inject a raw hardware `(col << 4) | row` matrix coordinate directly.
    RawKeyEvent { hw_code: u8, pressed: bool },
    /// Release every latched matrix key and PMIC power key immediately.
    ReleaseAllKeys,
    /// Hot-swap the active keypad matrix profile without resetting the VM.
    SetKeymap(KeymapProfile),
    SetPaused(bool),
    Reboot(Profile),
    /// Reboot with explicit load-address/entry overrides (CLI startup flags).
    RebootRequest(BootRequest),
    /// Boot directly from in-memory bytes (Android SAF path).
    RebootBytes(BootBytes),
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
    bus.set_chip(profile.chip);
    if let Some(spec) = profile.keymap.as_deref()
        && !spec.trim().is_empty()
    {
        let km = KeymapProfile::resolve_spec(spec, profile.chip)?;
        bus.set_keymap(km);
    }
    match profile.mode {
        BootMode::Stage1BareMetal => {
            if let Some(flash) = &profile.flash_bin {
                let data = read_readonly(flash)?;
                bus.load_flash(&data);
            }
            load_extras(&mut bus, &profile.extra_bins)?;

            if profile.sdboot1.is_some()
                && let Some(second) = &profile.fpmenu_or_fpdoom
            {
                let second = expand_tilde_path(second);
                std::fs::File::open(&second).map_err(|e| {
                    format!("Cannot open {} (read-only): {e}", second.display())
                })?;
            }
            let (primary, default_load_addr) = match (&profile.sdboot1, &profile.fpmenu_or_fpdoom) {
                (Some(p), _) => (p, mem_map::NOR_FDL1_BASE),
                (None, Some(p)) => (p, mem_map::PSRAM_ALIAS_BASE),
                (None, None) => {
                    return Err(
                        "Stage 1: no boot payload configured (choose sdboot1 or fpmenu/fpdoom in Edit Paths)"
                            .to_string(),
                    );
                }
            };
            let payload = read_readonly(primary)?;
            let load_addr = req.load_addr.unwrap_or(default_load_addr);
            bus.load_bytes(load_addr, &payload).map_err(|e| {
                format!(
                    "Stage 1 loading {} at 0x{load_addr:08X}: {e}",
                    expand_tilde_path(primary).display()
                )
            })?;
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
            Ok(Machine::new(cpu, bus, profile.realtime_syst, profile.name.clone()).with_stage2(true))
        }
    }
}

fn read_readonly(path: &Path) -> Result<Vec<u8>, String> {
    let resolved = expand_tilde_path(path);
    std::fs::read(&resolved)
        .map_err(|e| format!("Cannot read {} (read-only): {e}", resolved.display()))
}

fn load_extras(bus: &mut Sc6531eBus, extras: &[(String, std::path::PathBuf)]) -> Result<(), String> {
    for (name, path) in extras {
        if path.as_os_str().is_empty() {
            continue;
        }
        let key = name.trim().to_ascii_lowercase();
        let resolved = expand_tilde_path(path);
        let is_img = resolved
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("img"));
        if matches!(key.as_str(), "sd" | "sd_image" | "sdio" | "sdcard") || (key.is_empty() && is_img) {
            bus.sdio
                .load_image_file(&resolved)
                .map_err(|e| format!("SD image {}: {e}", resolved.display()))?;
            continue;
        }
        if key == "nv" {
            std::fs::File::open(&resolved)
                .map_err(|e| format!("Cannot open NV file {}: {e}", resolved.display()))?;
            continue;
        }
        let data = read_readonly(&resolved)?;
        match key.as_str() {
            "" | "psram" | "psram_alias" | "psram_preset" | "preset" => {
                bus.load_bytes(mem_map::PSRAM_ALIAS_BASE, &data)
                    .map_err(|e| format!("{}: {e}", resolved.display()))?;
            }
            "psram_phys" | "psram_base" => {
                bus.load_bytes(mem_map::PSRAM_BASE, &data)
                    .map_err(|e| format!("{}: {e}", resolved.display()))?;
            }
            "sram" => {
                bus.load_bytes(mem_map::SRAM_BASE, &data)
                    .map_err(|e| format!("{}: {e}", resolved.display()))?;
            }
            "flash" | "nor" => bus.load_flash(&data),
            other => {
                if let Some(addr) = other
                    .strip_prefix("0x")
                    .and_then(|s| u32::from_str_radix(s, 16).ok())
                {
                    bus.load_bytes(addr, &data)
                        .map_err(|e| format!("{}: {e}", resolved.display()))?;
                } else {
                    return Err(format!(
                        "Unknown extra bin slot '{name}' for {} (use sd, psram, sram, nv, flash, or 0xADDR)",
                        resolved.display()
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Spawn the headless emulation worker thread with a generic wakeup callback.
///
/// Wraps execution in `catch_unwind` so panics surface cleanly in
/// `shared.error` (`halted = true`, zeroed FPS/MIPS) instead of hanging silently.
pub fn spawn_worker_with_wakeup(
    wakeup: WakeupCallback,
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    start: WorkerStart,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("sc6531e-emu-worker".to_string())
        .spawn(move || {
            let shared_panic = Arc::clone(&shared);
            let wakeup_panic = Arc::clone(&wakeup);
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let mut worker = Worker::new(wakeup, rx, shared);
                worker.run(start);
            }));
            if let Err(payload) = res {
                let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                    (*s).to_string()
                } else if let Some(s) = payload.downcast_ref::<String>() {
                    s.clone()
                } else {
                    "unknown panic".to_string()
                };
                if let Ok(mut g) = shared_panic.lock() {
                    g.error = Some(format!("Emulation worker panicked: {msg}"));
                    g.halted = true;
                    g.mips = 0.0;
                    g.fps = 0.0;
                    g.frame_seq = g.frame_seq.wrapping_add(1);
                }
                wakeup_panic();
            }
        })
}

/// Headless emulation worker state (exposed for unit tests).
pub struct Worker {
    wakeup: WakeupCallback,
    rx: Receiver<WorkerCommand>,
    shared: Arc<Mutex<FramePacket>>,
    pub machine: Option<Machine>,
    paused: bool,
    error: Option<String>,
    pub profile_name: String,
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
    pub fn new(
        wakeup: WakeupCallback,
        rx: Receiver<WorkerCommand>,
        shared: Arc<Mutex<FramePacket>>,
    ) -> Self {
        Self {
            wakeup,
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

    pub fn run(&mut self, start: WorkerStart) {
        match start {
            WorkerStart::Idle => {
                self.dirty = true;
                self.force_pixels = true;
            }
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
            WorkerStart::Bytes(req) => {
                self.try_boot_bytes(&req);
            }
        }

        loop {
            let mut shutdown = false;
            loop {
                match self.rx.try_recv() {
                    Ok(cmd) => {
                        if self.handle_command(cmd) {
                            shutdown = true;
                            break;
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

            let running = !self.paused && self.machine.as_ref().is_some_and(|m| !m.cpu.halted);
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
                        machine.bus.flush_pending_ticks();
                        machine.bus.timer.sync_realtime();
                    }
                    let mut chunk_steps = 0usize;
                    while chunk_steps < STEP_CHUNK {
                        machine.bus.current_pc = machine.cpu.pc();
                        let (executed, cyc) = machine.cpu.step_block(&mut machine.bus);
                        machine.bus.tick_deferred(cyc);
                        chunk_steps += executed.max(1) as usize;
                        steps += executed as u64;
                        if machine.cpu.cp15.take_wfi() {
                            machine.bus.flush_pending_ticks();
                            if machine.is_stage2
                                && !realtime
                                && machine.bus.timer.syst_cycles_per_ms != 208_000
                            {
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
                machine.bus.flush_pending_ticks();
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
            } else if stats_updated
                || self.dirty
                || self.last_publish.elapsed() >= HUD_PUBLISH_INTERVAL
            {
                let refresh = self.force_pixels;
                self.publish(refresh);
                self.last_publish = Instant::now();
                self.dirty = false;
                self.force_pixels = false;
            }

            let target = frame_start + FRAME_PERIOD;
            loop {
                let Some(rem) = target.checked_duration_since(Instant::now()) else {
                    break;
                };
                match self.rx.recv_timeout(rem) {
                    Ok(cmd) => {
                        if self.handle_command(cmd) {
                            shutdown = true;
                            break;
                        }
                        loop {
                            match self.rx.try_recv() {
                                Ok(cmd) => {
                                    if self.handle_command(cmd) {
                                        shutdown = true;
                                        break;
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
                    if code == KEY_POWER {
                        machine.bus.adi.set_power_key(pressed);
                        machine
                            .bus
                            .intc1
                            .set_irq(PMIC_INTC1_BIT, machine.bus.adi.irq_asserted());
                    } else {
                        machine.bus.set_key(code, pressed);
                    }
                    self.dirty = true;
                }
            }
            WorkerCommand::RawKeyEvent { hw_code, pressed } => {
                if let Some(machine) = self.machine.as_mut() {
                    if hw_code == KEY_POWER {
                        machine.bus.adi.set_power_key(pressed);
                        machine
                            .bus
                            .intc1
                            .set_irq(PMIC_INTC1_BIT, machine.bus.adi.irq_asserted());
                    } else {
                        machine.bus.set_raw_key(hw_code, pressed);
                    }
                    self.dirty = true;
                }
            }
            WorkerCommand::ReleaseAllKeys => {
                if let Some(machine) = self.machine.as_mut() {
                    machine.bus.keypad.clear();
                    machine.bus.sync_keypad_irq();
                    machine.bus.adi.set_power_key(false);
                    machine
                        .bus
                        .intc1
                        .set_irq(PMIC_INTC1_BIT, machine.bus.adi.irq_asserted());
                    self.dirty = true;
                }
            }
            WorkerCommand::SetKeymap(keymap) => {
                if let Some(machine) = self.machine.as_mut() {
                    machine.bus.keypad.clear();
                    machine.bus.sync_keypad_irq();
                    machine.bus.set_keymap(keymap);
                    self.dirty = true;
                }
            }
            WorkerCommand::SetPaused(paused) => {
                self.paused = paused;
                if let Some(machine) = self.machine.as_mut() {
                    machine.bus.timer.set_realtime_paused(paused);
                }
                self.dirty = true;
            }
            WorkerCommand::Reboot(profile) => {
                self.try_boot(&BootRequest::from_profile(profile));
            }
            WorkerCommand::RebootRequest(req) => {
                self.try_boot(&req);
            }
            WorkerCommand::RebootBytes(req) => {
                self.try_boot_bytes(&req);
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

    fn try_boot_bytes(&mut self, req: &BootBytes) -> bool {
        match boot_bytes(req) {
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
                    self.profile_name = req.name.clone();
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
            self.back.chip = machine.bus.chip;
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
            self.back.chip = ChipVariant::Sc6531e;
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

    pub fn publish(&mut self, refresh_pixels: bool) {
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
            std::mem::swap(&mut *guard, &mut self.back);
            guard.frame_seq = next_frame;
            guard.pixel_seq = next_pixel;
        } else {
            guard.madctl = self.back.madctl;
            guard.auto_dpad = self.back.auto_dpad;
            guard.chip = self.back.chip;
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
        (self.wakeup)();
    }
}
