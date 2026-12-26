//! SC6531E Keypad Controller (`0x8700_0000`) with real itel i2163 matrix coordinates.
//!
//! Register behavior verified directly against `retris.bin` (`0x14002350..0x1400242E`):
//! - `+0x08` (`KPD_INT_RAW_STATUS`): bits `0..=3` = press (slots 0..=3),
//!   bits `4..=7` = release (slots 0..=3).
//! - `+0x10` (`KPD_INT_CLR`): write clears pending interrupt and advances the queue.
//! - `+0x2C` (`KPD_KEY_STATUS`): byte `slot` = `(col << 4) | row` (`row, col` in `0..=7`);
//!   bit 3 = `1` (`0x08`) marks an empty/invalid slot.

use std::collections::{HashMap, HashSet, VecDeque};

pub const REG_INT_EN: u32 = 0x04;
pub const REG_INT_RAW: u32 = 0x08;
pub const REG_INT_MASK: u32 = 0x0C;
pub const REG_INT_CLR: u32 = 0x10;
pub const REG_KEY_STATUS: u32 = 0x2C;
/// Keypad interrupt line on `INTC0` (verified from ThreadX IRQ table).
pub const KEYPAD_INTC0_BIT: u32 = 12;

pub const INT_PRESS_SLOT0: u32 = 1 << 0;
pub const INT_RELEASE_SLOT0: u32 = 1 << 4;
pub const KEY_STATUS_EMPTY: u32 = 0x08;

/// Encode a matrix `(row, col)` coordinate into a `KPD_KEY_STATUS` slot byte
/// (`(col << 4) | row`: bits `[2:0]` = row, bits `[6:4]` = col).
#[inline]
pub const fn rc(row: u8, col: u8) -> u8 {
    ((col & 0x07) << 4) | (row & 0x07)
}

/// Real itel i2163 5×5 matrix `(row, col)` coordinates extracted from
/// `psram_04000000.bin + 0x5429C`.
pub mod key_code {
    use super::rc;

    pub const LSOFT: u8 = rc(0, 0); // 0x08
    pub const UP: u8 = rc(0, 1); // 0x04
    pub const RSOFT: u8 = rc(0, 2); // 0x09
    pub const DIGIT_1: u8 = rc(0, 3); // 0x31
    pub const DIGIT_2: u8 = rc(0, 4); // 0x32

    pub const LEFT: u8 = rc(1, 0); // 0x06
    pub const CENTER: u8 = rc(1, 1); // 0x0D
    pub const RIGHT: u8 = rc(1, 2); // 0x07
    pub const DIGIT_3: u8 = rc(1, 3); // 0x33
    pub const DIGIT_4: u8 = rc(1, 4); // 0x34

    pub const DOWN: u8 = rc(2, 1); // 0x05
    pub const DIGIT_5: u8 = rc(2, 3); // 0x35
    pub const DIGIT_6: u8 = rc(2, 4); // 0x36

    pub const DIAL: u8 = rc(3, 0); // 0x01
    pub const DIGIT_7: u8 = rc(3, 1); // 0x37
    pub const DIGIT_8: u8 = rc(3, 2); // 0x38
    pub const DIGIT_9: u8 = rc(3, 3); // 0x39
    pub const STAR: u8 = rc(3, 4); // 0x2A

    pub const DIGIT_0: u8 = rc(4, 0); // 0x30
    pub const HASH: u8 = rc(4, 1); // 0x23
}

#[derive(Clone, Debug, Default)]
pub struct Keypad {
    regs: HashMap<u32, u32>,
    pressed: HashSet<u8>,
    queue: VecDeque<(u8, bool)>,
    active_event: Option<(u8, bool)>,
    last_pressed: Option<u8>,
}

impl Keypad {
    pub fn new() -> Self {
        Self::default()
    }

    /// Update key state; enqueues an edge event only on actual press/release transitions.
    pub fn set_key(&mut self, code: u8, is_down: bool) {
        if is_down {
            if self.pressed.insert(code) {
                self.last_pressed = Some(code);
                self.enqueue(code, true);
            }
        } else if self.pressed.remove(&code) {
            if self.pressed.is_empty() {
                self.last_pressed = None;
            }
            self.enqueue(code, false);
        }
    }

    fn enqueue(&mut self, code: u8, is_press: bool) {
        if self.active_event.is_none() {
            self.active_event = Some((code, is_press));
        } else {
            self.queue.push_back((code, is_press));
        }
    }

    pub fn clear(&mut self) {
        self.pressed.clear();
        self.queue.clear();
        self.active_event = None;
        self.last_pressed = None;
    }

    /// Currently held or pending matrix coordinate byte (for HUD display).
    pub fn current_code(&self) -> u8 {
        self.active_event
            .map(|(c, _)| c)
            .or(self.last_pressed)
            .unwrap_or(KEY_STATUS_EMPTY as u8)
    }

    #[inline]
    pub fn irq_asserted(&self) -> bool {
        (self.read32(REG_INT_RAW) & self.read32(REG_INT_EN)) != 0
    }

    pub fn read32(&self, offset: u32) -> u32 {
        match offset {
            REG_INT_RAW => match self.active_event {
                Some((_, true)) => INT_PRESS_SLOT0,
                Some((_, false)) => INT_RELEASE_SLOT0,
                None => 0,
            },
            REG_INT_MASK => self.read32(REG_INT_RAW) & self.read32(REG_INT_EN),
            REG_KEY_STATUS => match self.active_event {
                Some((code, _)) => code as u32,
                None => KEY_STATUS_EMPTY,
            },
            _ => *self.regs.get(&offset).unwrap_or(&0),
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        match offset {
            REG_INT_CLR => {
                if val != 0 {
                    self.active_event = self.queue.pop_front();
                }
            }
            _ => {
                self.regs.insert(offset, val);
            }
        }
    }
}
