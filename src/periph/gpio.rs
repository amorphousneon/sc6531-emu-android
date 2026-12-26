//! Spreadtrum SC6531E GPIO controller (`0x8A00_0000..=0x8A00_0FFF`).
//!
//! Register layout cross-referenced from `/mnt/hdd/nokia105-emu/gpio.py`:
//! 5 banks of 16 pins spaced `0x80` bytes apart:
//! - `+0x00`: `DATA` (pin levels masked by `DMSK`)
//! - `+0x04`: `DMSK` (data bit mask)
//! - `+0x08`: `DIR` (1 = output, 0 = input)
//! - `+0x0C`: `IS` (1 = level sensitive, 0 = edge)
//! - `+0x10`: `IBE` (1 = both edges)
//! - `+0x14`: `IEV` (1 = high/rising)
//! - `+0x18`: `IE` (interrupt enable)
//! - `+0x1C`: `RIS` (raw interrupt status)
//! - `+0x20`: `MIS` (masked interrupt status = `RIS & IE`)
//! - `+0x24`: `IC` (write-1-to-clear edge interrupts)

use std::collections::HashMap;

pub const BANK_SIZE: u32 = 0x80;
pub const NUM_BANKS: usize = 5;

pub const REG_DATA: u32 = 0x00;
pub const REG_DMSK: u32 = 0x04;
pub const REG_DIR: u32 = 0x08;
pub const REG_IS: u32 = 0x0C;
pub const REG_IBE: u32 = 0x10;
pub const REG_IEV: u32 = 0x14;
pub const REG_IE: u32 = 0x18;
pub const REG_RIS: u32 = 0x1C;
pub const REG_MIS: u32 = 0x20;
pub const REG_IC: u32 = 0x24;

#[derive(Clone, Debug, Default)]
struct GpioBank {
    inputs: u32,
    latch: u32,
    seen: u32,
    edges: u32,
    dmsk: u32,
    dir: u32,
    is: u32,
    ibe: u32,
    iev: u32,
    ie: u32,
}

impl GpioBank {
    #[inline]
    fn levels(&self) -> u32 {
        (self.latch & self.dir) | (self.inputs & !self.dir)
    }

    fn update_edges(&mut self) {
        let cur = self.levels();
        let diff = cur ^ self.seen;
        if diff != 0 {
            let rising = diff & cur;
            let falling = diff & !cur;
            let trig = (diff & self.ibe) | (rising & self.iev) | (falling & !self.iev);
            self.edges |= trig & !self.is;
            self.seen = cur;
        }
    }

    fn raw_int(&self) -> u32 {
        (self.edges & !self.is) | (!(self.levels() ^ self.iev) & self.is)
    }

    fn read(&self, reg: u32) -> u32 {
        match reg {
            REG_DATA => self.levels() & self.dmsk,
            REG_DMSK => self.dmsk,
            REG_DIR => self.dir,
            REG_IS => self.is,
            REG_IBE => self.ibe,
            REG_IEV => self.iev,
            REG_IE => self.ie,
            REG_RIS => self.raw_int(),
            REG_MIS => self.raw_int() & self.ie,
            _ => 0,
        }
    }

    fn write(&mut self, reg: u32, val: u32) {
        match reg {
            REG_DATA => {
                self.latch = (self.latch & !self.dmsk) | (val & self.dmsk);
                self.update_edges();
            }
            REG_DMSK => self.dmsk = val,
            REG_DIR => {
                self.dir = val;
                self.update_edges();
            }
            REG_IS => self.is = val,
            REG_IBE => self.ibe = val,
            REG_IEV => self.iev = val,
            REG_IE => self.ie = val,
            REG_IC => self.edges &= !val,
            _ => {}
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Gpio {
    banks: [GpioBank; NUM_BANKS],
    extra: HashMap<u32, u32>,
}

impl Gpio {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_input(&mut self, pin: usize, high: bool) {
        let bank = pin / 16;
        let bit = 1u32 << (pin % 16);
        if bank < NUM_BANKS {
            if high {
                self.banks[bank].inputs |= bit;
            } else {
                self.banks[bank].inputs &= !bit;
            }
            self.banks[bank].update_edges();
        }
    }

    pub fn irq_pending(&self) -> bool {
        self.banks.iter().any(|b| (b.raw_int() & b.ie) != 0)
    }

    pub fn read32(&self, offset: u32) -> u32 {
        let bank = (offset / BANK_SIZE) as usize;
        let reg = offset % BANK_SIZE;
        if bank < NUM_BANKS && reg <= REG_IC {
            self.banks[bank].read(reg)
        } else {
            *self.extra.get(&offset).unwrap_or(&0)
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        let bank = (offset / BANK_SIZE) as usize;
        let reg = offset % BANK_SIZE;
        if bank < NUM_BANKS && reg <= REG_IC {
            self.banks[bank].write(reg, val);
        } else {
            self.extra.insert(offset, val);
        }
    }
}
