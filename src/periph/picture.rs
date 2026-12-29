//! Spreadtrum picture block (`0x2020_0000` JPEG/colour-converter, `0x2021_0000` decoder).
//!
//! Minimal status-level model of the SC6531BA picture pipeline, derived from the
//! itel i2163 firmware driver (`0x82EDFA0`/`0x82EE026`) and the SC6531E
//! register map (`docs/HARDWARE.md`, "JPEG decoder"). The hardware decodes
//! JPEGs and converts/scales pictures; this model keeps every register
//! readable/writable and fakes the *status* transitions the driver polls:
//!
//! - `CTRL` reads OR in `CTRL_DONE` (bit 7) once table upload is requested.
//! - `STREAM_STATE` reads report `STREAM_READY` (bit 31).
//! - `DECODE` reads never report `DECODE_BAD` (bit 30).
//! - `BAND_START` (bit 0) advances `PROGRESS` by `BAND_MCUS` MCUs (capped at
//!   `GRID` columns × rows) and raises `INT_BAND`; `BAND_SEL` reads set
//!   `SEL_DONE` (bit 2) once every MCU is done.
//! - `CONVERT` start (bit 0) clears itself and raises `INT_CONVERTED` when
//!   `CTRL` bit 1 enables the converter, updating `LINES` upper bits.
//! - `INT_STS`/`INT_EN`/`INT_CLR` drive IRQ line 38 (`INTC1` bit 6).
//!
//! Decoded planes are **not** written to RAM (no real Huffman/idct work);
//! status polls complete immediately so the driver never times out.

use std::collections::HashMap;

/// Base of the converter register file (`CTRL`, tables, converter, symbols).
pub const BASE: u32 = 0x2020_0000;
/// Span of both register files: `0x2020_0000..=0x2021_FFFF`.
pub const SPAN: u32 = 0x0002_0000;

// Converter-side registers (offsets from `BASE`).
pub const CTRL: u32 = 0x0000_0000;
pub const OUT_FMT: u32 = 0x0000_0008;
pub const SIZE: u32 = 0x0000_000C;
pub const OUT_SIZE: u32 = 0x0000_0010;
pub const INT_STS: u32 = 0x0000_0020;
pub const INT_EN: u32 = 0x0000_0024;
pub const INT_CLR: u32 = 0x0000_0028;
pub const ORDER: u32 = 0x0000_0064;
pub const BUSY: u32 = 0x0000_0068;
pub const CONVERT: u32 = 0x0000_0130;
pub const SRC_XY: u32 = 0x0000_0134;
pub const SRC_SIZE: u32 = 0x0000_0138;
pub const LINES: u32 = 0x0000_013C;
/// Huffman symbol table RAM (`0x2020_2000`, 162 words written by the driver).
pub const SYMBOLS: u32 = 0x0000_2000;

// Decoder-side registers (offsets from `BASE`; block base `0x2021_0000`).
pub const MODE: u32 = 0x0001_0000;
pub const GRID: u32 = 0x0001_0004;
pub const START: u32 = 0x0001_0400;
pub const STREAM_WORDS: u32 = 0x0001_0404;
pub const STREAM_SKIP: u32 = 0x0001_0408;
pub const STREAM_STATE: u32 = 0x0001_0418;
pub const DECODE: u32 = 0x0001_0800;
pub const MCU_COUNT: u32 = 0x0001_087C;
pub const SCALE: u32 = 0x0001_1800;
pub const PROGRESS: u32 = 0x0001_1808;
pub const BAND_MCUS: u32 = 0x0001_180C;
pub const BAND_SEL: u32 = 0x0001_1810;
pub const BAND_START: u32 = 0x0001_1818;

// CTRL bits.
pub const CTRL_CONVERT: u32 = 1 << 1;
pub const CTRL_DONE: u32 = 1 << 7;

// INT_STS bits (IRQ line 38).
pub const INT_CONVERTED: u32 = 1 << 4;
pub const INT_STREAM_USED: u32 = 1 << 7;
pub const INT_BAND: u32 = 1 << 9;
pub const INT_STREAM_BAD: u32 = 1 << 13;
/// Picture-block interrupt line on SC6531E/BA (`INTC1` bit 6 = IRQ 38).
pub const PICTURE_IRQ_LINE: u32 = 38;
pub const PICTURE_INTC1_BIT: u32 = PICTURE_IRQ_LINE - 32;

// DECODE / STREAM / BAND bits.
pub const DECODE_BAD: u32 = 1 << 30;
pub const STREAM_READY: u32 = 1 << 31;
pub const SEL_DONE: u32 = 1 << 2;

// CONVERT bits.
pub const CONVERT_START: u32 = 1 << 0;
pub const CONVERT_SLICES: u32 = 1 << 2;
pub const CONVERT_CUT: u32 = 1 << 3;

// Reset bits written to AHB syscon `0x2050_1040`.
pub const RESET_CONVERTER: u32 = 3 << 1;
pub const RESET_DECODER: u32 = 1 << 3;

#[derive(Clone, Debug)]
pub struct Picture {
    /// Sparse register file, keyed by offset from `BASE` (0..SPAN).
    regs: HashMap<u32, u32>,
    int_raw: u32,
    int_en: u32,
    /// Lines written by the converter since reset (read back in `LINES[27:16]`).
    lines: u32,
    /// MCUs decoded so far (drives `PROGRESS` and `SEL_DONE`).
    mcus_done: u32,
}

impl Default for Picture {
    fn default() -> Self {
        Self::new()
    }
}

impl Picture {
    pub fn new() -> Self {
        Self {
            regs: HashMap::new(),
            int_raw: 0,
            int_en: 0,
            lines: 0,
            mcus_done: 0,
        }
    }

    #[inline]
    fn reg(&self, off: u32) -> u32 {
        self.regs.get(&off).copied().unwrap_or(0)
    }

    /// `GRID` layout: columns in bits 0..10, MCU rows in bits 12..22.
    #[inline]
    fn grid_cols(&self) -> u32 {
        self.reg(GRID) & 0x3FF
    }

    #[inline]
    fn grid_rows(&self) -> u32 {
        (self.reg(GRID) >> 12) & 0x3FF
    }

    /// The picture is done once every MCU of `GRID` has been decoded.
    #[inline]
    fn done(&self) -> bool {
        let (cols, rows) = (self.grid_cols(), self.grid_rows());
        0 < cols * rows && cols * rows <= self.mcus_done
    }

    /// `PROGRESS` layout: `(MCU row << 16) | MCU column`.
    fn progress(&self) -> u32 {
        let cols = self.grid_cols().max(1);
        let row = self.mcus_done / cols;
        let col = self.mcus_done % cols;
        (row << 16) | col
    }

    #[inline]
    pub const fn irq_asserted(&self) -> bool {
        (self.int_raw & self.int_en) != 0
    }

    /// AHB syscon `0x2050_1040` reset bits; returns `true` if IRQ state changed.
    pub fn reset(&mut self, bits: u32) -> bool {
        let (raw, en) = (self.int_raw, self.int_en);
        if bits & RESET_CONVERTER != 0 {
            self.reset_converter();
        }
        if bits & RESET_DECODER != 0 {
            self.reset_decoder();
        }
        self.irq_asserted() != ((raw & en) != 0)
    }

    fn reset_converter(&mut self) {
        self.lines = 0;
        self.regs.remove(&CONVERT);
        self.regs.remove(&LINES);
        self.int_raw &= !INT_CONVERTED;
    }

    fn reset_decoder(&mut self) {
        self.mcus_done = 0;
        self.int_raw &= !(INT_STREAM_USED | INT_BAND | INT_STREAM_BAD);
    }

    pub fn read32(&self, addr: u32) -> u32 {
        let off = addr.wrapping_sub(BASE) & (SPAN - 1);
        let reg = self.reg(off);
        match off {
            // The table file is always ready once the driver opens it (bit 4).
            CTRL => reg | CTRL_DONE,
            INT_STS => self.int_raw,
            INT_EN => self.int_en,
            // "What it does takes no time."
            BUSY => 0,
            LINES => (reg & !(0xFFF << 16)) | (self.lines << 16),
            STREAM_STATE => STREAM_READY | 0x8,
            // Never report a damaged stream.
            DECODE => reg & !DECODE_BAD,
            PROGRESS => self.progress(),
            BAND_SEL => {
                let done = if self.done() { SEL_DONE } else { 0 };
                (reg & !SEL_DONE) | done
            }
            _ => reg,
        }
    }

    pub fn write32(&mut self, addr: u32, val: u32) {
        let off = addr.wrapping_sub(BASE) & (SPAN - 1);
        match off {
            INT_EN => {
                self.int_en = val;
            }
            INT_CLR => {
                self.int_raw &= !val;
                self.regs.insert(INT_CLR, 0);
                return;
            }
            STREAM_WORDS => {
                self.regs.insert(off, val);
                // Writing bit 31 forgets the stream (new picture).
                if val >> 31 != 0 {
                    self.reset_decoder();
                }
                return;
            }
            START => {
                self.regs.insert(off, val);
                // A fresh `START` (any bit 30/31 slice feed) makes the stream ready.
                return;
            }
            BAND_START => {
                self.regs.insert(off, val);
                if val & 1 != 0 {
                    self.run_band();
                }
                return;
            }
            CONVERT => {
                // The driver never takes the start bit back itself.
                self.regs.insert(off, val & !CONVERT_START);
                if val & CONVERT_START != 0 && self.reg(CTRL) & CTRL_CONVERT != 0 {
                    self.run_convert();
                }
                return;
            }
            _ => {}
        }
        self.regs.insert(off, val);
    }

    /// Fake one decode band: advance `PROGRESS` by `BAND_MCUS` MCUs and latch
    /// `INT_BAND` (capped at the `GRID` MCU total).
    fn run_band(&mut self) {
        let cols = self.grid_cols();
        let total = cols * self.grid_rows();
        if cols == 0 || total == 0 || self.mcus_done >= total {
            return;
        }
        let asked = self.reg(BAND_MCUS) & 0xFFFF;
        // Whole MCU rows when requested >= cols; otherwise advance by the requested
        // count (minimum 1 if non-zero) so small `BAND_MCUS` values still complete.
        let mut count = if asked >= cols {
            asked / cols * cols
        } else {
            asked
        };
        count = count.min(total - self.mcus_done);
        if count == 0 {
            return;
        }
        self.mcus_done += count;
        self.int_raw |= INT_BAND;
    }

    /// Fake one conversion: raise `INT_CONVERTED` and update `LINES`.
    fn run_convert(&mut self) {
        let target_h = (self.reg(OUT_SIZE) >> 16) & 0xFFF;
        let first = if self.reg(CONVERT) & CONVERT_SLICES != 0 {
            // Slices keep converting where the last one stopped.
            let step = self.reg(LINES) & 0xFFF;
            self.lines + step
        } else {
            target_h
        };
        self.lines = first;
        self.int_raw |= INT_CONVERTED;
    }
}
