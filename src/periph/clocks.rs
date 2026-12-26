//! AHB clock/power gates (`0x2050_0000`) and CGA/AON clock generator (`0x8D20_0000`).

use std::collections::HashMap;

/// AHB clock/power gate registers (`0x2050_0000`).
#[derive(Clone, Debug, Default)]
pub struct AhbClks {
    regs: HashMap<u32, u32>,
}

impl AhbClks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn read32(&self, offset: u32) -> u32 {
        let base_off = if (0x1000..0x2000).contains(&offset) {
            offset - 0x1000
        } else if (0x2000..0x3000).contains(&offset) {
            offset - 0x2000
        } else {
            offset
        };
        *self.regs.get(&base_off).unwrap_or(&0)
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        if (0x1000..0x2000).contains(&offset) {
            *self.regs.entry(offset - 0x1000).or_insert(0) |= val;
        } else if (0x2000..0x3000).contains(&offset) {
            *self.regs.entry(offset - 0x2000).or_insert(0) &= !val;
        } else {
            self.regs.insert(offset, val);
        }
    }
}

/// Clock generator / AON registers (`0x8D20_0000`).
#[derive(Clone, Debug, Default)]
pub struct CgaClks {
    regs: HashMap<u32, u32>,
}

impl CgaClks {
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
