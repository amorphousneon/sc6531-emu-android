//! Spreadtrum SC6531E Serial Flash Controller (`SFC`, `0x20A0_0000..=0x20A0_0FFF`).
//!
//! Register layout and SPI command execution cross-referenced from `/mnt/hdd/nokia105-emu/sfc.py`:
//! - `+0x00`: `CTRL` (mode/width)
//! - `+0x04`: `SOFT_REQ` (bit 0 runs staged command, clears bit 0, sets `STATUS` bit 0 done)
//! - `+0x08`: `TBUF_CLR` (bit 0 clears staged `CMD[0..12]` and `TYPE_INFO[0..12]`)
//! - `+0x0C`: `INT_CLR` (clears `STATUS` bit 0)
//! - `+0x10`: `STATUS` (bit 0 done, bit 1 idle — always idle after instant completion)
//! - `+0x20`: `CHIP` (chip select 0/1; only chip 0 is populated)
//! - `+0x40..+0x6F`: `CMD[0..12]` (read bytes returned MSB-aligned: first byte in bits `31..24`)
//! - `+0x70..+0x7B`: `TYPE_INFO[0..12]` (bit 0 valid, bits 1..2 width, bits 3..4 len-1,
//!   bits 5..6 op: 0=write/1=read/2=high-Z, bit 7 MSB-first)
//! - `+0x200`: `FLASH_SIZE` (MB, single bit: `4` for 4 MiB)
//! - `+0x204`: `CFG2`

use std::collections::HashMap;

pub const REG_CTRL: u32 = 0x00;
pub const REG_SOFT_REQ: u32 = 0x04;
pub const REG_TBUF_CLR: u32 = 0x08;
pub const REG_INT_CLR: u32 = 0x0C;
pub const REG_STATUS: u32 = 0x10;
pub const REG_CHIP: u32 = 0x20;
pub const REG_CMD_BASE: u32 = 0x40;
pub const REG_TYPE_INFO_BASE: u32 = 0x70;
pub const REG_FLASH_SIZE: u32 = 0x200;

pub const STATUS_DONE: u32 = 1 << 0;
pub const STATUS_IDLE: u32 = 1 << 1;

const OP_READ: u8 = 1;
const OP_HIGHZ: u8 = 2;

/// Winbond W25Q32 (4 MiB) JEDEC ID, matching `/mnt/hdd/nokia105-emu/sfc.py`.
pub const DEFAULT_JEDEC_ID: u32 = 0x00EF_4016;
const UNIQUE_ID: [u8; 8] = [0xD1, 0xA2, 0xB3, 0xC4, 0xD5, 0xE6, 0xF7, 0x08];

#[derive(Clone, Debug)]
pub struct Sfc {
    regs: HashMap<u32, u32>,
    done: bool,
    status: [u8; 3],
    wel: bool,
    pub jedec_id: u32,
}

impl Default for Sfc {
    fn default() -> Self {
        Self::new()
    }
}

impl Sfc {
    pub fn new() -> Self {
        Self {
            regs: HashMap::new(),
            done: false,
            status: [0; 3],
            wel: false,
            jedec_id: DEFAULT_JEDEC_ID,
        }
    }

    pub fn read32(&self, offset: u32) -> u32 {
        match offset {
            REG_STATUS => STATUS_IDLE | if self.done { STATUS_DONE } else { 0 },
            _ => *self.regs.get(&offset).unwrap_or(&0),
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        self.write32_with_nor(offset, val, &mut []);
    }

    pub fn write32_with_nor(&mut self, offset: u32, val: u32, nor: &mut [u8]) {
        match offset {
            REG_SOFT_REQ => {
                if (val & 1) != 0 {
                    self.execute(nor);
                    self.regs.insert(REG_SOFT_REQ, val & !1);
                    self.done = true;
                } else {
                    self.regs.insert(REG_SOFT_REQ, val);
                }
            }
            REG_TBUF_CLR => {
                if (val & 1) != 0 {
                    for off in (REG_CMD_BASE..0x7C).step_by(4) {
                        self.regs.remove(&off);
                    }
                }
            }
            REG_INT_CLR => {
                if (val & 1) != 0 {
                    self.done = false;
                }
            }
            _ => {
                self.regs.insert(offset, val);
            }
        }
    }

    fn execute(&mut self, nor: &mut [u8]) {
        let mut tx = Vec::with_capacity(16);
        let mut reads: Vec<(u32, usize)> = Vec::new();

        for i in 0..12u32 {
            let word = *self
                .regs
                .get(&(REG_TYPE_INFO_BASE + (i / 4) * 4))
                .unwrap_or(&0);
            let t = ((word >> ((i % 4) * 8)) & 0xFF) as u8;
            if (t & 1) == 0 {
                continue;
            }
            let op = (t >> 5) & 3;
            let num = (((t >> 3) & 3) + 1) as usize;
            let msb_first = (t >> 7) != 0;
            let val = *self.regs.get(&(REG_CMD_BASE + 4 * i)).unwrap_or(&0);
            if op == OP_READ {
                reads.push((i, num));
            } else if op == OP_HIGHZ {
                tx.extend(std::iter::repeat_n(0u8, num));
            } else if msb_first {
                for k in (0..num).rev() {
                    tx.push(((val >> (8 * k)) & 0xFF) as u8);
                }
            } else {
                for k in 0..num {
                    tx.push(((val >> (8 * k)) & 0xFF) as u8);
                }
            }
        }

        if tx.is_empty() {
            return;
        }
        let total_read: usize = reads.iter().map(|&(_, n)| n).sum();
        let chip = *self.regs.get(&REG_CHIP).unwrap_or(&0);
        let data = if chip != 0 {
            // Only chip 0 is populated; other chips return 0s.
            vec![0u8; total_read]
        } else {
            self.spi_transaction(&tx, total_read, nor)
        };

        let mut pos = 0usize;
        for (i, num) in reads {
            let mut word = 0u32;
            for k in 0..num {
                let b = data.get(pos + k).copied().unwrap_or(0) as u32;
                word |= b << (24 - 8 * k);
            }
            pos += num;
            self.regs.insert(REG_CMD_BASE + 4 * i, word);
        }
    }

    fn spi_transaction(&mut self, tx: &[u8], nread: usize, nor: &mut [u8]) -> Vec<u8> {
        let cmd = tx[0];
        let mut out = vec![0u8; nread];
        match cmd {
            // JEDEC ID (0x9F)
            0x9F => {
                let id = [
                    ((self.jedec_id >> 16) & 0xFF) as u8,
                    ((self.jedec_id >> 8) & 0xFF) as u8,
                    (self.jedec_id & 0xFF) as u8,
                ];
                let n = nread.min(id.len());
                out[..n].copy_from_slice(&id[..n]);
            }
            // Read Status Register 1/2/3
            0x05 | 0x35 | 0x15 => {
                let idx = match cmd {
                    0x05 => 0,
                    0x35 => 1,
                    _ => 2,
                };
                let val = self.status[idx] | if idx == 0 && self.wel { 2 } else { 0 };
                out.fill(val);
            }
            // Write Enable / Disable
            0x06 => self.wel = true,
            0x04 => self.wel = false,
            // Write Status Register 1/2/3
            0x01 | 0x31 | 0x11 => {
                if self.wel {
                    let first = match cmd {
                        0x01 => 0,
                        0x31 => 1,
                        _ => 2,
                    };
                    for (i, &b) in tx[1..].iter().take(3).enumerate() {
                        if first + i < 3 {
                            self.status[first + i] = b & !1;
                        }
                    }
                }
                self.wel = false;
            }
            // Read / Fast Read / Dual / Quad Read
            0x03 | 0x0B | 0x3B | 0x6B | 0xBB | 0xEB => {
                if !nor.is_empty() && tx.len() >= 4 {
                    let addr = ((tx[1] as usize) << 16) | ((tx[2] as usize) << 8) | (tx[3] as usize);
                    let base = addr % nor.len();
                    for (i, slot) in out.iter_mut().enumerate() {
                        *slot = nor[(base + i) % nor.len()];
                    }
                }
            }
            // Page Program / Quad Page Program (in-memory NOR only; clears 1 -> 0 bits)
            0x02 | 0x32 => {
                if self.wel && !nor.is_empty() && tx.len() >= 4 {
                    let addr = (((tx[1] as usize) << 16)
                        | ((tx[2] as usize) << 8)
                        | (tx[3] as usize))
                        % nor.len();
                    let page = addr & !0xFF;
                    for (i, &b) in tx[4..].iter().enumerate() {
                        let a = page | ((addr + i) & 0xFF);
                        if a < nor.len() {
                            nor[a] &= b;
                        }
                    }
                }
                self.wel = false;
            }
            // Sector / 32K Block / 64K Block Erase
            0x20 | 0x52 | 0xD8 => {
                let size = match cmd {
                    0x20 => 0x1000,
                    0x52 => 0x8000,
                    _ => 0x1_0000,
                };
                if self.wel && !nor.is_empty() && tx.len() >= 4 {
                    let addr = ((((tx[1] as usize) << 16)
                        | ((tx[2] as usize) << 8)
                        | (tx[3] as usize))
                        % nor.len())
                        & !(size - 1);
                    let end = (addr + size).min(nor.len());
                    nor[addr..end].fill(0xFF);
                }
                self.wel = false;
            }
            // Chip Erase
            0xC7 | 0x60 => {
                if self.wel && !nor.is_empty() {
                    nor.fill(0xFF);
                }
                self.wel = false;
            }
            // Read Unique ID (0x4B)
            0x4B => {
                let n = nread.min(UNIQUE_ID.len());
                out[..n].copy_from_slice(&UNIQUE_ID[..n]);
            }
            // Reset, power-down/up, suspend/resume, QPI enter/exit, read params
            0x66 | 0x99 | 0xAB | 0xB9 | 0x75 | 0x7A | 0x38 | 0xFF | 0xC0 => {}
            _ => {}
        }
        out
    }
}
