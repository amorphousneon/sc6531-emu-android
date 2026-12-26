//! SC6531E Pin Control / Pinmux (`0x8C00_0000..=0x8C00_0FFF`).

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Pinmux {
    regs: HashMap<u32, u32>,
}

impl Pinmux {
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
