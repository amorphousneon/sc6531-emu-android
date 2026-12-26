//! AON Timer (`0x8100_0000..=0x8100_3FFF`).
//!
//! - `+0x24`: 23-bit free-running counter wrapping at `0x7F_FFFF`.
//! - `+0x40`: `LOAD` register.
//! - `+0x48`: `VALUE` register (counts down when enabled so busy-waits exit).
//! - `+0x4C`: `CTRL` register (bit 1 = enable).
//! - `+0x300C`: `SYST_VALUE` 1 kHz ms counter (NEVER incremented on read —
//!   `fpdoom`'s `sys_timer_ms()` performs a double-read equality debounce).
//!
//! In headless/test mode, `SYST_VALUE` advances by `syst_cycles_per_ms` so waits
//! finish quickly. In live GUI mode, call `set_realtime_syst(true)` and call
//! `sync_realtime()` between step chunks so key-repeat and game timers match
//! real wall-clock milliseconds.

use std::time::Instant;

pub const FREE_COUNTER_MASK: u32 = 0x007F_FFFF;

#[derive(Clone, Debug)]
pub struct AonTimer {
    free_counter: u32,
    load: u32,
    value: u32,
    ctrl: u32,
    cycle_accum: u32,
    pub cycles_per_tick: u32,
    syst_ms: u32,
    syst_accum: u32,
    pub syst_cycles_per_ms: u32,
    use_realtime_syst: bool,
    realtime_origin: Option<Instant>,
    realtime_base_ms: u32,
}

impl Default for AonTimer {
    fn default() -> Self {
        Self::new()
    }
}

impl AonTimer {
    pub fn new() -> Self {
        Self {
            free_counter: 0,
            load: 0,
            value: 0,
            ctrl: 0,
            cycle_accum: 0,
            cycles_per_tick: 208,
            syst_ms: 0,
            syst_accum: 0,
            // Fast cycle-driven default for headless mode / unit tests.
            syst_cycles_per_ms: 2_080,
            use_realtime_syst: false,
            realtime_origin: None,
            realtime_base_ms: 0,
        }
    }

    /// Enable or disable wall-clock millisecond tracking for `SYST_VALUE` (`+0x300C`).
    pub fn set_realtime_syst(&mut self, enabled: bool) {
        self.use_realtime_syst = enabled;
        if enabled {
            self.realtime_origin = Some(Instant::now());
            self.realtime_base_ms = self.syst_ms;
        } else {
            self.realtime_origin = None;
        }
    }

    /// Whether `SYST_VALUE` is currently driven by wall-clock time.
    #[inline]
    pub fn is_realtime_syst(&self) -> bool {
        self.use_realtime_syst
    }

    /// Synchronize `SYST_VALUE` from wall-clock time.
    /// Call between instruction chunks (never inside `read32`) so `sys_timer_ms()`'s
    /// double-read debounce check stays consistent.
    pub fn sync_realtime(&mut self) {
        if self.use_realtime_syst
            && let Some(origin) = self.realtime_origin
        {
            self.syst_ms = self
                .realtime_base_ms
                .wrapping_add(origin.elapsed().as_millis() as u32);
        }
    }

    /// Advance timer counters by `cycles` CPU cycles.
    pub fn tick(&mut self, cycles: u32) {
        self.cycle_accum = self.cycle_accum.saturating_add(cycles);
        let step = self.cycles_per_tick.max(1);
        let ticks = self.cycle_accum / step;
        if ticks > 0 {
            self.cycle_accum %= step;
            self.free_counter = self.free_counter.wrapping_add(ticks) & FREE_COUNTER_MASK;

            if self.is_enabled() {
                if self.value > ticks {
                    self.value -= ticks;
                } else if self.load != 0 {
                    self.value = self.load;
                } else {
                    self.value = 0;
                }
            }
        }

        if !self.use_realtime_syst {
            self.syst_accum = self.syst_accum.saturating_add(cycles);
            let ms_step = self.syst_cycles_per_ms.max(1);
            let ms_ticks = self.syst_accum / ms_step;
            if ms_ticks > 0 {
                self.syst_accum %= ms_step;
                self.syst_ms = self.syst_ms.wrapping_add(ms_ticks);
            }
        }
    }

    #[inline]
    fn is_enabled(&self) -> bool {
        (self.ctrl & (1 << 1)) != 0 || (self.ctrl & 1) != 0
    }

    pub fn read32(&mut self, offset: u32) -> u32 {
        match offset {
            0x24 => self.free_counter & FREE_COUNTER_MASK,
            0x40 => self.load,
            0x48 => {
                // Ensure tight busy-wait polls on VALUE always observe progress.
                let v = self.value;
                if self.is_enabled() && self.value > 0 {
                    self.value -= 1;
                }
                v
            }
            0x4C => self.ctrl,
            // Never increment on read: sys_timer_ms() double-reads for equality.
            0x300C => self.syst_ms,
            _ => 0,
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        match offset {
            0x24 => self.free_counter = val & FREE_COUNTER_MASK,
            0x40 => {
                self.load = val;
                self.value = val;
            }
            0x48 => self.value = val,
            0x4C => self.ctrl = val,
            0x300C => {
                self.syst_ms = val;
                self.realtime_base_ms = val;
                if self.use_realtime_syst {
                    self.realtime_origin = Some(Instant::now());
                }
            }
            _ => {}
        }
    }
}
