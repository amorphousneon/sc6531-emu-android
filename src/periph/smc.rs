//! SC6531E Static Memory Controller / SMC (`0x2000_0000..=0x2000_0FFF`).
//!
//! During `sdboot1`'s `sc6531e_init_smc()`, firmware clears bit 0 of `+0x84` to
//! enter PSRAM ID-probe mode, reads the vendor/density bytes at `PSRAM + 1`
//! (expecting `id & 0x1F` to be `6` or `13`) and `PSRAM + 2`, then sets bit 0
//! of `+0x84` to return to normal PSRAM access.

use std::collections::HashMap;

pub const REG_ID_MODE_CTRL: u32 = 0x84;
/// Valid SC6531E PSRAM ID (`conf_0d` in upstream `fpdoom/init_sc6531e.h`).
pub const PSRAM_ID_BYTE1: u8 = 0x0D;
pub const PSRAM_ID_BYTE2: u8 = 0x00;

#[derive(Clone, Debug, Default)]
pub struct Smc {
    regs: HashMap<u32, u32>,
    id_mode: bool,
}

impl Smc {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn in_id_mode(&self) -> bool {
        self.id_mode
    }

    pub fn read32(&self, offset: u32) -> u32 {
        *self.regs.get(&offset).unwrap_or(&0)
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        self.regs.insert(offset, val);
        if offset == REG_ID_MODE_CTRL {
            self.id_mode = (val & 1) == 0;
        }
    }
}
