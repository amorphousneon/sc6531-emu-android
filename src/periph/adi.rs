//! ADI controller (`0x8200_0000`) and SC1161 analog register window (`0x8200_1400..=0x8200_1FFF`).

pub const SC1161_CHIP_ID: u32 = 0x1161_A000;
pub const ANALOG_WINDOW_OFFSET: u32 = 0x1400;
pub const ANALOG_SIZE: usize = 0x1000; // 4 KiB window (covers 0x1400..=0x1FFF and beyond)

/// ADI bridge with a 4 KiB backing array preloaded with SC1161 ID `0x1161_A000`.
#[derive(Clone, Debug)]
pub struct Adi {
    analog: Vec<u8>,
    last_rd_cmd: u32,
    last_rd_data: u32,
}

impl Default for Adi {
    fn default() -> Self {
        Self::new()
    }
}

impl Adi {
    pub fn new() -> Self {
        let mut analog = vec![0u8; ANALOG_SIZE];
        // Preload SC1161 ID 0x1161_A000 at +0x00 (low/high halfwords -> LE u32 = 0x1161_A000)
        // and mirror high halfword 0x1161 at +0x04 for 16-bit spaced ID probes.
        let id = SC1161_CHIP_ID.to_le_bytes();
        analog[0..4].copy_from_slice(&id);
        analog[4..6].copy_from_slice(&id[2..4]);
        Self {
            analog,
            last_rd_cmd: 0,
            last_rd_data: 0,
        }
    }

    pub fn read32(&self, offset: u32) -> u32 {
        if offset >= ANALOG_WINDOW_OFFSET {
            return self.read_analog32((offset - ANALOG_WINDOW_OFFSET) as usize);
        }
        match offset {
            // FIFO status: bit 21 = 1 (empty), bit 22 = 0 (not full).
            0x04 => 1 << 21,
            0x08 => self.last_rd_cmd,
            // Bit 31 = 0 (not busy), low 16 bits = read value.
            0x0C => self.last_rd_data & 0x0000_FFFF,
            _ => 0,
        }
    }

    pub fn read16(&self, offset: u32) -> u16 {
        if offset >= ANALOG_WINDOW_OFFSET {
            return self.read_analog16((offset - ANALOG_WINDOW_OFFSET) as usize);
        }
        self.read32(offset & !3) as u16
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        if offset >= ANALOG_WINDOW_OFFSET {
            self.write_analog32((offset - ANALOG_WINDOW_OFFSET) as usize, val);
            return;
        }
        match offset {
            0x08 => {
                self.last_rd_cmd = val;
                let addr = (val as usize) & (ANALOG_SIZE - 2);
                self.last_rd_data = self.read_analog16(addr) as u32;
            }
            _ => {}
        }
    }

    pub fn write16(&mut self, offset: u32, val: u16) {
        if offset >= ANALOG_WINDOW_OFFSET {
            self.write_analog16((offset - ANALOG_WINDOW_OFFSET) as usize, val);
        } else {
            self.write32(offset & !3, val as u32);
        }
    }

    fn read_analog16(&self, off: usize) -> u16 {
        if off + 2 <= self.analog.len() {
            u16::from_le_bytes([self.analog[off], self.analog[off + 1]])
        } else {
            0
        }
    }

    fn read_analog32(&self, off: usize) -> u32 {
        if off + 4 <= self.analog.len() {
            u32::from_le_bytes([
                self.analog[off],
                self.analog[off + 1],
                self.analog[off + 2],
                self.analog[off + 3],
            ])
        } else {
            0
        }
    }

    fn write_analog16(&mut self, off: usize, val: u16) {
        if off + 2 <= self.analog.len() {
            self.analog[off..off + 2].copy_from_slice(&val.to_le_bytes());
        }
    }

    fn write_analog32(&mut self, off: usize, val: u32) {
        if off + 4 <= self.analog.len() {
            self.analog[off..off + 4].copy_from_slice(&val.to_le_bytes());
        }
    }
}
