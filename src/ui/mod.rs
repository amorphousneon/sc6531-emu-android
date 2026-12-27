//! Desktop UI (`eframe`/`egui`) rendering the 128×160 GC9106 framebuffer
//! with screen/D-pad rotation (`F2`), real-time wall-clock `SYST_VALUE`,
//! selectable key sensitivity (`Normal` / `Slow (Menu)` / `Tap Only`), and a
//! live MIPS/FPS HUD.

use crate::bus::{Bus, Sc6531eBus};
use crate::cpu::Cpu;
use crate::periph::{FB_HEIGHT, FB_WIDTH, Keypad, PanelLayout, key_code};
use eframe::egui;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const SCALE: f32 = 3.0;
const STEP_CHUNK: usize = 4_096;
const FRAME_BUDGET: Duration = Duration::from_millis(12);
const SLOW_MENU_COOLDOWN: Duration = Duration::from_millis(180);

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

/// Rotate a `src_w × src_h` RGBA8888 buffer into `dst`, returning `(out_w, out_h)`.
pub fn rotate_rgba_dims(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst: &mut Vec<u8>,
    orientation: Orientation,
) -> (usize, usize) {
    let (out_w, out_h) = orientation.dims_for(src_w, src_h);
    dst.resize(out_w * out_h * 4, 0);

    match orientation {
        Orientation::Deg0 => {
            dst.copy_from_slice(&src[..src_w * src_h * 4]);
        }
        Orientation::Deg90Cw => {
            for y in 0..src_h {
                for x in 0..src_w {
                    let dx = src_h - 1 - y;
                    let dy = x;
                    let si = (y * src_w + x) * 4;
                    let di = (dy * out_w + dx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
        Orientation::Deg180 => {
            for y in 0..src_h {
                for x in 0..src_w {
                    let dx = src_w - 1 - x;
                    let dy = src_h - 1 - y;
                    let si = (y * src_w + x) * 4;
                    let di = (dy * out_w + dx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
        Orientation::Deg270Cw => {
            for y in 0..src_h {
                for x in 0..src_w {
                    let dx = y;
                    let dy = src_w - 1 - x;
                    let si = (y * src_w + x) * 4;
                    let di = (dy * out_w + dx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
        }
    }
    (out_w, out_h)
}

/// Rotate a `FB_WIDTH × FB_HEIGHT` (`128×160`) RGBA8888 buffer into `dst`.
pub fn rotate_rgba(src: &[u8], dst: &mut Vec<u8>, orientation: Orientation) -> (usize, usize) {
    rotate_rgba_dims(src, FB_WIDTH, FB_HEIGHT, dst, orientation)
}

/// D-pad rotation mode (independent override or automatic matching landscape/MADCTL).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum KeyRotation {
    Auto,
    Fixed(Orientation),
}

impl KeyRotation {
    pub const fn next(self) -> Self {
        match self {
            Self::Auto => Self::Fixed(Orientation::Deg0),
            Self::Fixed(Orientation::Deg0) => Self::Fixed(Orientation::Deg90Cw),
            Self::Fixed(Orientation::Deg90Cw) => Self::Fixed(Orientation::Deg180),
            Self::Fixed(Orientation::Deg180) => Self::Fixed(Orientation::Deg270Cw),
            Self::Fixed(Orientation::Deg270Cw) => Self::Auto,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Fixed(o) => o.label(),
        }
    }
}

/// Determine the automatic D-pad rotation for the active panel geometry & `MADCTL`.
///
/// - Portrait (`fb_w <= fb_h`): `0°`.
/// - Landscape (`fb_w > fb_h`):
///   - `MADCTL` `MV|MY` (`0xA0`, without `MX`, i.e. `fpdoom --rotate 1`): `90° CW`.
///   - Default / `MADCTL` `MV|MX` (`0x60`, i.e. `fpdoom --rotate 3`): `90° CCW`.
pub const fn auto_dpad_rotation(fb_w: usize, fb_h: usize, madctl: u8) -> Orientation {
    if fb_w <= fb_h {
        Orientation::Deg0
    } else if (madctl & 0xE0) == 0xA0 {
        Orientation::Deg90Cw
    } else {
        Orientation::Deg270Cw
    }
}

/// Compute the effective D-pad orientation from screen rotation, override, and panel state.
pub const fn effective_dpad_orientation(
    screen_rot: Orientation,
    key_rot: KeyRotation,
    fb_w: usize,
    fb_h: usize,
    madctl: u8,
) -> Orientation {
    match key_rot {
        KeyRotation::Auto => screen_rot.compose(auto_dpad_rotation(fb_w, fb_h, madctl)),
        KeyRotation::Fixed(o) => o,
    }
}

/// Keypad input sensitivity mode.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum KeySensitivity {
    Normal,
    SlowMenu,
    TapOnly,
}

impl KeySensitivity {
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::SlowMenu,
            Self::SlowMenu => Self::TapOnly,
            Self::TapOnly => Self::Normal,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::SlowMenu => "Slow (Menu)",
            Self::TapOnly => "Tap Only",
        }
    }
}

/// Edge-filtering wrapper translating host key states into SC6531E keypad events.
#[derive(Clone, Debug, Default)]
pub struct KeyFilter {
    prev_down: HashMap<u8, bool>,
    last_press: HashMap<u8, Instant>,
}

impl KeyFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn update(
        &mut self,
        keypad: &mut Keypad,
        code: u8,
        down: bool,
        mode: KeySensitivity,
        now: Instant,
    ) {
        let was_down = self.prev_down.get(&code).copied().unwrap_or(false);
        self.prev_down.insert(code, down);

        match mode {
            KeySensitivity::Normal => {
                // Only emit on real transitions (ignores OS auto-repeat events).
                if down != was_down {
                    keypad.set_key(code, down);
                }
            }
            KeySensitivity::SlowMenu => {
                if down && !was_down {
                    let allowed = self
                        .last_press
                        .get(&code)
                        .is_none_or(|t| now.duration_since(*t) >= SLOW_MENU_COOLDOWN);
                    if allowed {
                        self.last_press.insert(code, now);
                        keypad.set_key(code, true);
                    }
                } else if !down && was_down {
                    keypad.set_key(code, false);
                }
            }
            KeySensitivity::TapOnly => {
                if down && !was_down {
                    // Single clean press + release edge per physical key-down.
                    keypad.set_key(code, true);
                    keypad.set_key(code, false);
                }
            }
        }
    }

    /// Release all tracked keys (e.g. when changing rotation or sensitivity).
    pub fn reset(&mut self, keypad: &mut Keypad) {
        self.prev_down.clear();
        keypad.clear();
    }
}

pub struct EmulatorApp {
    cpu: Cpu,
    bus: Sc6531eBus,
    texture: Option<egui::TextureHandle>,
    src_rgba: Vec<u8>,
    rot_rgba: Vec<u8>,
    paused: bool,
    orientation: Orientation,
    layout: PanelLayout,
    key_rot: KeyRotation,
    last_dpad_orient: Orientation,
    last_dims: (usize, usize),
    realtime_syst: bool,
    sensitivity: KeySensitivity,
    key_filter: KeyFilter,
    last_stat_time: Instant,
    stat_steps: u64,
    stat_frames: u32,
    display_mips: f64,
    display_fps: f64,
}

impl EmulatorApp {
    pub fn new(cpu: Cpu, bus: Sc6531eBus) -> Self {
        Self::with_syst_mode(cpu, bus, true)
    }

    pub fn with_syst_mode(cpu: Cpu, mut bus: Sc6531eBus, realtime_syst: bool) -> Self {
        // Stage 1 (--bin) drives SYST_VALUE from real wall-clock time so fpmenu/fpdoom
        // key-repeat delays match hardware. Stage 2 (--flash only) keeps cycle-driven
        // SYST_VALUE locked to TIM0 (208 MHz) across WFI fast-forwards, matching --recon.
        bus.timer.set_realtime_syst(realtime_syst);
        Self {
            cpu,
            bus,
            texture: None,
            src_rgba: vec![0u8; FB_WIDTH * FB_HEIGHT * 4],
            rot_rgba: vec![0u8; FB_WIDTH * FB_HEIGHT * 4],
            paused: false,
            orientation: Orientation::Deg0,
            layout: PanelLayout::Auto,
            key_rot: KeyRotation::Auto,
            last_dpad_orient: Orientation::Deg0,
            last_dims: (FB_WIDTH, FB_HEIGHT),
            realtime_syst,
            sensitivity: KeySensitivity::Normal,
            key_filter: KeyFilter::new(),
            last_stat_time: Instant::now(),
            stat_steps: 0,
            stat_frames: 0,
            display_mips: 0.0,
            display_fps: 0.0,
        }
    }

    fn cycle_orientation(&mut self) {
        self.orientation = self.orientation.next();
        self.key_filter.reset(&mut self.bus.keypad);
    }

    fn cycle_layout(&mut self) {
        self.layout = self.layout.next();
        self.bus.set_panel_layout(self.layout);
    }

    fn cycle_key_rot(&mut self) {
        self.key_rot = self.key_rot.next();
        self.key_filter.reset(&mut self.bus.keypad);
    }

    fn cycle_sensitivity(&mut self) {
        self.sensitivity = self.sensitivity.next();
        self.key_filter.reset(&mut self.bus.keypad);
    }

    fn poll_input(&mut self, ctx: &egui::Context) {
        let (rotate_pressed, layout_pressed, key_rot_pressed) = ctx.input(|inp| {
            (
                inp.key_pressed(egui::Key::F2),
                inp.key_pressed(egui::Key::F3),
                inp.key_pressed(egui::Key::F4),
            )
        });
        if rotate_pressed {
            self.cycle_orientation();
        }
        if layout_pressed {
            self.cycle_layout();
        }
        if key_rot_pressed {
            self.cycle_key_rot();
        }

        let dpad_orient = effective_dpad_orientation(
            self.orientation,
            self.key_rot,
            self.bus.display.gc9106.fb_width,
            self.bus.display.gc9106.fb_height,
            self.bus.display.gc9106.madctl,
        );
        if dpad_orient != self.last_dpad_orient {
            self.key_filter.reset(&mut self.bus.keypad);
            self.last_dpad_orient = dpad_orient;
        }

        let bindings = [
            (egui::Key::ArrowUp, dpad_orient.remap_dpad(DpadDir::Up)),
            (egui::Key::ArrowDown, dpad_orient.remap_dpad(DpadDir::Down)),
            (egui::Key::ArrowLeft, dpad_orient.remap_dpad(DpadDir::Left)),
            (egui::Key::ArrowRight, dpad_orient.remap_dpad(DpadDir::Right)),
            (egui::Key::Enter, key_code::CENTER),
            (egui::Key::Z, key_code::LSOFT),
            (egui::Key::X, key_code::RSOFT),
            (egui::Key::C, key_code::DIAL),
            (egui::Key::Num0, key_code::DIGIT_0),
            (egui::Key::Num1, key_code::DIGIT_1),
            (egui::Key::Num2, key_code::DIGIT_2),
            (egui::Key::Num3, key_code::DIGIT_3),
            (egui::Key::Num4, key_code::DIGIT_4),
            (egui::Key::Num5, key_code::DIGIT_5),
            (egui::Key::Num6, key_code::DIGIT_6),
            (egui::Key::Num7, key_code::DIGIT_7),
            (egui::Key::Num8, key_code::DIGIT_8),
            (egui::Key::Num9, key_code::DIGIT_9),
        ];

        let now = Instant::now();
        let mode = self.sensitivity;
        ctx.input(|inp| {
            for (key, code) in bindings {
                self.key_filter
                    .update(&mut self.bus.keypad, code, inp.key_down(key), mode, now);
            }
            self.bus.sync_keypad_irq();
        });
    }
}

impl eframe::App for EmulatorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_input(ctx);

        if !self.paused && !self.cpu.halted {
            let start = Instant::now();
            let mut frame_skip_left: u32 = 3_328_000; // ~16 ms @ 208 MHz
            'frame: while start.elapsed() < FRAME_BUDGET && !self.cpu.halted {
                // Sync wall-clock SYST_VALUE only in Stage 1 realtime mode.
                if self.realtime_syst {
                    self.bus.timer.sync_realtime();
                }
                for _ in 0..STEP_CHUNK {
                    self.bus.current_pc = self.cpu.pc();
                    let cyc = self.cpu.step(&mut self.bus);
                    self.bus.tick(cyc);
                        {
                            use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
                            static STREAK: AtomicU32 = AtomicU32::new(0);
                            static DUMPED: AtomicBool = AtomicBool::new(false);
                            let pc = self.bus.current_pc;
                            if (0x0400_5100..=0x0400_5200).contains(&pc) {
                                let n = STREAK.fetch_add(1, Ordering::Relaxed) + 1;
                                if n == 5_000 && !DUMPED.swap(true, Ordering::Relaxed) {
                                    eprint!("[FM CALLER] ");
                                    let mut a = 0x0400_5370u32;
                                    while a < 0x0400_5440 {
                                        let hw = <crate::bus::Sc6531eBus as crate::bus::Bus>::read16(
                                            &mut self.bus,
                                            a,
                                        );
                                        eprint!("{a:#010x}:{hw:04x} ");
                                        a += 2;
                                    }
                                    eprintln!();
                                    eprint!("[FM STRUCT] ");
                                    let mut s = 0x042C_2E0Cu32;
                                    while s < 0x042C_2E50 {
                                        let w = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(
                                            &mut self.bus,
                                            s,
                                        );
                                        eprint!("{s:#010x}:{w:08x} ");
                                        s += 4;
                                    }
                                    let i0_en  = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(&mut self.bus, 0x8000_0008);
                                    let i0_raw = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(&mut self.bus, 0x8000_0004);
                                    let i1_en  = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(&mut self.bus, 0x8000_1008);
                                    let i1_raw = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(&mut self.bus, 0x8000_1004);
                                    eprintln!("[FM IRQ] intc0_en={i0_en:#010x} raw={i0_raw:#010x} | intc1_en={i1_en:#010x} raw={i1_raw:#010x}");
                                    eprint!("[FM REGS] ");
                                    for off in (0x2000u32..=0x2030).step_by(4) {
                                        let v = <crate::bus::Sc6531eBus as crate::bus::Bus>::read32(&mut self.bus, 0x8800_0000 + off);
                                        if v != 0 {
                                            eprint!("{off:#06x}:{v:#010x} ");
                                        }
                                    }
                                    eprintln!();
                                    eprintln!();
                                    eprintln!(
                                        "[FM SPIN] pc={pc:#010x} lr={:#010x} sp={:#010x} cpsr={:#010x} T={}",
                                        self.cpu.lr(),
                                              self.cpu.sp(),
                                              self.cpu.cpsr.raw(),
                                              self.cpu.cpsr.t() as u8
                                    );
                                    for r in 0..13 {
                                        eprint!("r{r}={:#010x} ", self.cpu.reg(r));
                                    }
                                    eprintln!();
                                    let start = (pc & !1).saturating_sub(0x20);
                                    let end = start + 0x50;
                                    let mut addr = start;
                                    while addr < end {
                                        let hw = <crate::bus::Sc6531eBus as crate::bus::Bus>::read16(
                                            &mut self.bus,
                                            addr,
                                        );
                                        eprint!("{addr:#010x}:{hw:04x} ");
                                        addr += 2;
                                    }
                                    eprintln!();
                                }
                            } else {
                                STREAK.store(0, Ordering::Relaxed);
                            }
                        }
                    if self.cpu.cp15.take_wfi() {
                        if !self.realtime_syst && self.bus.timer.syst_cycles_per_ms != 208_000 {
                            self.bus.timer.syst_cycles_per_ms = 208_000;
                        }
                        if !self.bus.irq_pending() && !self.bus.fiq_pending() {
                            let skip = self.bus.idle_skip_cycles().min(frame_skip_left);
                            self.bus.tick(skip);
                            self.cpu.cycles = self.cpu.cycles.wrapping_add(skip as u64);
                            frame_skip_left = frame_skip_left.saturating_sub(skip);
                            if frame_skip_left == 0 {
                                break 'frame;
                            }
                            break;
                        }
                    }
                    if self.cpu.halted {
                        break 'frame;
                    }
                }
                self.stat_steps += STEP_CHUNK as u64;
                if self.bus.display.refreshed {
                    self.bus.display.refreshed = false;
                    self.stat_frames += 1;
                    break 'frame;
                }
            }
        }

        let elapsed = self.last_stat_time.elapsed().as_secs_f64();
        if elapsed >= 0.5 {
            self.display_mips = (self.stat_steps as f64) / elapsed / 1_000_000.0;
            self.display_fps = (self.stat_frames as f64) / elapsed;
            self.stat_steps = 0;
            self.stat_frames = 0;
            self.last_stat_time = Instant::now();
        }

        let (src_w, src_h) = self.bus.display.gc9106.to_rgba8(&mut self.src_rgba);
        let (out_w, out_h) = rotate_rgba_dims(
            &self.src_rgba,
            src_w,
            src_h,
            &mut self.rot_rgba,
            self.orientation,
        );
        let img = egui::ColorImage::from_rgba_unmultiplied([out_w, out_h], &self.rot_rgba);

        if (out_w, out_h) != self.last_dims {
            self.texture = None;
            self.last_dims = (out_w, out_h);
        }
        let tex = self.texture.get_or_insert_with(|| {
            ctx.load_texture("gc9106_fb", img.clone(), egui::TextureOptions::NEAREST)
        });
        tex.set(img, egui::TextureOptions::NEAREST);
        let tex_id = tex.id();

        egui::TopBottomPanel::top("controls").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if self.paused { "Resume" } else { "Pause" })
                    .clicked()
                {
                    self.paused = !self.paused;
                }
                if ui
                    .button(format!("Rotate: {}", self.orientation.label()))
                    .clicked()
                {
                    self.cycle_orientation();
                }
                if ui
                    .button(format!("Layout: {} ({}×{})", self.layout.label(), src_w, src_h))
                    .clicked()
                {
                    self.cycle_layout();
                }
                if ui
                    .button(format!(
                        "KeyRot: {} ({})",
                        self.key_rot.label(),
                        self.last_dpad_orient.label()
                    ))
                    .clicked()
                {
                    self.cycle_key_rot();
                }
                if ui
                    .button(format!("Keys: {}", self.sensitivity.label()))
                    .clicked()
                {
                    self.cycle_sensitivity();
                }
                ui.label(format!(
                    "{:.1} MIPS | {:.0} FPS | PC:0x{:08X} Key:0x{:02X}",
                    self.display_mips,
                    self.display_fps,
                    self.cpu.pc(),
                    self.bus.keypad.current_code(),
                ));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.image((
                    tex_id,
                    egui::vec2(out_w as f32 * SCALE, out_h as f32 * SCALE),
                ));
                ui.add_space(6.0);
                ui.small("F2=Rotate  F3=Layout  F4=KeyRot  Arrows=D-pad  Enter=Center  Z/X=Soft  C=Dial  0-9=Digits");
            });
        });

        ctx.request_repaint();
    }
}

pub fn run(cpu: Cpu, bus: Sc6531eBus, realtime_syst: bool) -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([
                FB_HEIGHT as f32 * SCALE + 32.0,
                FB_HEIGHT as f32 * SCALE + 110.0,
            ])
            .with_title("sc6531e-emu (itel i2163)"),
        ..Default::default()
    };
    eframe::run_native(
        "sc6531e-emu",
        options,
        Box::new(move |_cc| Box::new(EmulatorApp::with_syst_mode(cpu, bus, realtime_syst))),
    )
}
