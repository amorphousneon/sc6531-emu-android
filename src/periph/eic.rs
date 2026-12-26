//! Spreadtrum SC6531E Digital EIC (`0x8A00_1000..=0x8A00_10FF`).
//!
//! Register layout cross-referenced from `/mnt/hdd/nokia105-emu/eic.py`:
//! - `+0x00`: `DATA` (line levels masked by `DMSK`)
//! - `+0x04`: `DMSK` (data bit mask)
//! - `+0x14`: `IEV` (polarity: 1 = high, 0 = low)
//! - `+0x18`: `IE` (interrupt enable)
//! - `+0x1C`: `RIS` (raw latched status)
//! - `+0x20`: `MIS` (masked status = `RIS & IE`)
//! - `+0x24`: `IC` (write-1-to-clear `RIS`; reads 0)
//! - `+0x28`: `TRIG` (write bit to arm/evaluate line; reads 0)
//! - `+0x40 + 4*n`: `TIME[n]` (debounce duration / enable)
//!
//! Line 1 (`HEADSET_DETECT`) is active-low: `1 << 1` = unplugged (default).
//! Interrupt line connects to `INTC0` bit 11 (`IRQ 11`).

pub const REG_DATA: u32 = 0x00;
pub const REG_DMSK: u32 = 0x04;
pub const REG_IEV: u32 = 0x14;
pub const REG_IE: u32 = 0x18;
pub const REG_RIS: u32 = 0x1C;
pub const REG_MIS: u32 = 0x20;
pub const REG_IC: u32 = 0x24;
pub const REG_TRIG: u32 = 0x28;
pub const REG_TIME_BASE: u32 = 0x40;
pub const NUM_LINES: usize = 16;

/// Digital EIC line 1: active-low headset detect (`1` = unplugged).
pub const LINE_HEADSET: u32 = 1 << 1;
/// Digital EIC interrupt line on `INTC0`.
pub const DIGITAL_EIC_INTC0_BIT: u32 = 11;

#[derive(Clone, Debug)]
pub struct DigitalEic {
    inputs: u32,
    mask: u32,
    iev: u32,
    ie: u32,
    latched: u32,
    armed: u32,
    time: [u32; NUM_LINES],
}

impl Default for DigitalEic {
    fn default() -> Self {
        Self::new()
    }
}

impl DigitalEic {
    pub fn new() -> Self {
        Self {
            inputs: LINE_HEADSET,
            mask: 0,
            iev: 0,
            ie: 0,
            latched: 0,
            armed: 0,
            time: [0; NUM_LINES],
        }
    }

    #[inline]
    pub fn set_headset_plugged(&mut self, plugged: bool) {
        if plugged {
            self.inputs &= !LINE_HEADSET;
        } else {
            self.inputs |= LINE_HEADSET;
        }
        self.update();
    }

    #[inline]
    pub fn irq_asserted(&self) -> bool {
        (self.latched & self.ie) != 0
    }

    fn update(&mut self) {
        let matching = self.armed & !(self.inputs ^ self.iev);
        if matching != 0 {
            self.armed &= !matching;
            self.latched |= matching;
        }
    }

    pub fn read32(&self, offset: u32) -> u32 {
        match offset {
            REG_DATA => self.inputs & self.mask,
            REG_DMSK => self.mask,
            REG_IEV => self.iev,
            REG_IE => self.ie,
            REG_RIS => self.latched,
            REG_MIS => self.latched & self.ie,
            REG_IC | REG_TRIG => 0,
            off if (REG_TIME_BASE..REG_TIME_BASE + (NUM_LINES as u32) * 4).contains(&off) => {
                self.time[((off - REG_TIME_BASE) / 4) as usize]
            }
            _ => 0,
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        match offset {
            REG_DMSK => {
                self.mask = val;
                self.update();
            }
            REG_IEV => {
                self.iev = val;
                self.update();
            }
            REG_IE => {
                self.ie = val;
                self.update();
            }
            REG_IC => {
                self.latched &= !val;
                self.update();
            }
            REG_TRIG => {
                self.armed |= val & 0xFFFF;
                self.update();
            }
            off if (REG_TIME_BASE..REG_TIME_BASE + (NUM_LINES as u32) * 4).contains(&off) => {
                self.time[((off - REG_TIME_BASE) / 4) as usize] = val;
                self.update();
            }
            _ => {}
        }
    }
}
