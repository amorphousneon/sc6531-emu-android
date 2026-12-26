//! Minimal SC6531E DSP shared-memory mailbox & boot-ack stub (`0x3000_0000..=0x3000_FFFF`).
//!
//! Cross-referenced from `/mnt/hdd/nokia105-emu/dsp.py` and `flash.bin` (`0x0000_0C20..0x0C54`):
//! - `0x3000_0000`: 16-bit ARM request/command word; `0x3000_0002` always reports `ACK_ALL` (`0x0007`).
//!   Writing `CMD_START` (`0x04 | 0x08`) sets `INT_BOOTED` (bit 2) in `0x8B00_0140` and raises IRQ 21.
//! - `0x3000_0FE0` / `0x3000_0FE4`: boot-ack mailbox polled by `flash.bin` at `0x0000_0C20`.
//!   Writing `3` to `0x3000_0FE0` immediately sets the `u16` at `0x3000_0FE4` to `1`.
//! - `0x8B00_0140`: DSP→ARM interrupt status (bit 2 = booted).
//! - `0x8B00_0160`: DSP→ARM interrupt clear (write-1-to-clear).

pub const DSP_SHM_SIZE: usize = 0x10000; // 64 KiB shared window
pub const OFF_SHARED_CMD: usize = 0x0000;
pub const OFF_SHARED_ACK: usize = 0x0002;
pub const OFF_BOOT_CMD: usize = 0x0FE0;
pub const OFF_BOOT_ACK: usize = 0x0FE4;

pub const CMD_START: u16 = 0x0004 | 0x0008;
pub const ACK_ALL: u16 = 0x0007;
pub const INT_BOOTED: u32 = 1 << 2;
pub const INT_IRQ_MASK: u32 = 0x0000_000C;
/// DSP→ARM interrupt line on `INTC0`.
pub const DSP_IRQ_LINE: u32 = 21;

#[derive(Clone, Debug)]
pub struct Dsp {
    shm: Vec<u8>,
    pub int_sts: u32,
}

impl Default for Dsp {
    fn default() -> Self {
        Self::new()
    }
}

impl Dsp {
    pub fn new() -> Self {
        let mut shm = vec![0u8; DSP_SHM_SIZE];
        shm[OFF_SHARED_ACK..OFF_SHARED_ACK + 2].copy_from_slice(&ACK_ALL.to_le_bytes());
        Self { shm, int_sts: 0 }
    }

    #[inline]
    pub const fn irq_asserted(&self) -> bool {
        (self.int_sts & INT_IRQ_MASK) != 0
    }

    pub fn read8(&self, offset: usize) -> u8 {
        if offset == OFF_SHARED_ACK {
            return ACK_ALL as u8;
        }
        if offset == OFF_SHARED_ACK + 1 {
            return (ACK_ALL >> 8) as u8;
        }
        self.shm.get(offset).copied().unwrap_or(0)
    }

    pub fn read16(&self, offset: usize) -> u16 {
        let lo = self.read8(offset) as u16;
        let hi = self.read8(offset + 1) as u16;
        lo | (hi << 8)
    }

    pub fn read32(&self, offset: usize) -> u32 {
        let lo = self.read16(offset) as u32;
        let hi = self.read16(offset + 2) as u32;
        lo | (hi << 16)
    }

    pub fn write8(&mut self, offset: usize, val: u8) {
        if offset < self.shm.len() {
            self.shm[offset] = val;
        }
    }

    pub fn write16(&mut self, offset: usize, val: u16) {
        if offset + 2 <= self.shm.len() {
            self.shm[offset..offset + 2].copy_from_slice(&val.to_le_bytes());
        }
        if offset == OFF_SHARED_CMD && (val & CMD_START) != 0 {
            self.int_sts |= INT_BOOTED;
        } else if offset == OFF_BOOT_CMD && val == 3 {
            self.shm[OFF_BOOT_ACK..OFF_BOOT_ACK + 2].copy_from_slice(&1u16.to_le_bytes());
        }
    }

    pub fn write32(&mut self, offset: usize, val: u32) {
        self.write16(offset, val as u16);
        self.write16(offset + 2, (val >> 16) as u16);
    }

    pub fn read_int_sts(&self) -> u32 {
        self.int_sts
    }

    pub fn write_int_clr(&mut self, val: u32) {
        self.int_sts &= !val;
    }
}
