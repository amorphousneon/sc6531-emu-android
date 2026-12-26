//! SC6531E USB/UDC controller stub (`0x9000_0000..=0x9000_0FFF`).
//!
//! Backs R/W register accesses made during `fpdoom` / `fpj2me` USB initialization
//! (`0x9000_0000` enable bit, `0x0028`/`0x0064`/`0x0068`/`0x0070`, and EP config
//! `0x0100..=0x0154`) so USB-aware binaries initialize cleanly without flooding
//! unhandled MMIO logs when no USB host is attached.

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct UsbUdc {
    regs: HashMap<u32, u32>,
}

impl UsbUdc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn read32(&self, offset: u32) -> u32 {
        *self.regs.get(&offset).unwrap_or(&0)
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        self.regs.insert(offset, val);
    }
}
