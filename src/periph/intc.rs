//! Spreadtrum SC6531E Interrupt Controller (`INTC0` `0x8000_0000` / `INTC1` `0x8000_1000`).
//!
//! Register layout (per controller):
//! - `+0x00`: `IRQ_MSK_STS` (read-only: `(raw | soft) & en`)
//! - `+0x04`: `IRQ_RAW_STS` (read-only: `raw | soft`)
//! - `+0x08`: `IRQ_EN` (read: current mask; write-1-to-enable)
//! - `+0x0C`: `IRQ_DIS` (write-1-to-disable)
//! - `+0x10`: `IRQ_SOFT` (R/W software-triggered IRQ bits)
//! - `+0x20`: `FIQ_MSK_STS` (read-only: `(fiq_raw | fiq_soft) & fiq_en`)
//! - `+0x24`: `FIQ_RAW_STS` (read-only: `fiq_raw | fiq_soft`)
//! - `+0x28`: `FIQ_EN` (read: current mask; write-1-to-enable)
//! - `+0x2C`: `FIQ_DIS` (write-1-to-disable)
//! - `+0x30`: `FIQ_SOFT` (R/W software-triggered FIQ bits)

pub const REG_IRQ_STS: u32 = 0x00;
pub const REG_IRQ_RAW: u32 = 0x04;
pub const REG_IRQ_EN: u32 = 0x08;
pub const REG_IRQ_DIS: u32 = 0x0C;
pub const REG_IRQ_SOFT: u32 = 0x10;

pub const REG_FIQ_STS: u32 = 0x20;
pub const REG_FIQ_RAW: u32 = 0x24;
pub const REG_FIQ_EN: u32 = 0x28;
pub const REG_FIQ_DIS: u32 = 0x2C;
pub const REG_FIQ_SOFT: u32 = 0x30;

#[derive(Clone, Debug, Default)]
pub struct Intc {
    pub irq_raw: u32,
    pub irq_en: u32,
    pub irq_soft: u32,
    pub fiq_raw: u32,
    pub fiq_en: u32,
    pub fiq_soft: u32,
}

impl Intc {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn set_irq(&mut self, bit: u32, high: bool) {
        let mask = 1u32 << (bit & 31);
        if high {
            self.irq_raw |= mask;
        } else {
            self.irq_raw &= !mask;
        }
    }

    #[inline]
    pub fn set_fiq(&mut self, bit: u32, high: bool) {
        let mask = 1u32 << (bit & 31);
        if high {
            self.fiq_raw |= mask;
        } else {
            self.fiq_raw &= !mask;
        }
    }

    #[inline]
    pub const fn irq_masked(&self) -> u32 {
        (self.irq_raw | self.irq_soft) & self.irq_en
    }

    #[inline]
    pub const fn fiq_masked(&self) -> u32 {
        (self.fiq_raw | self.fiq_soft) & self.fiq_en
    }

    #[inline]
    pub const fn irq_pending(&self) -> bool {
        self.irq_masked() != 0
    }

    #[inline]
    pub const fn fiq_pending(&self) -> bool {
        self.fiq_masked() != 0
    }

    pub fn read32(&self, offset: u32) -> u32 {
        match offset {
            REG_IRQ_STS => self.irq_masked(),
            REG_IRQ_RAW => self.irq_raw | self.irq_soft,
            REG_IRQ_EN => self.irq_en,
            REG_IRQ_SOFT => self.irq_soft,
            REG_FIQ_STS => self.fiq_masked(),
            REG_FIQ_RAW => self.fiq_raw | self.fiq_soft,
            REG_FIQ_EN => self.fiq_en,
            REG_FIQ_SOFT => self.fiq_soft,
            _ => 0,
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        match offset {
            REG_IRQ_EN => self.irq_en |= val,
            REG_IRQ_DIS => self.irq_en &= !val,
            REG_IRQ_SOFT => self.irq_soft = val,
            REG_FIQ_EN => self.fiq_en |= val,
            REG_FIQ_DIS => self.fiq_en &= !val,
            REG_FIQ_SOFT => self.fiq_soft = val,
            _ => {}
        }
    }
}
