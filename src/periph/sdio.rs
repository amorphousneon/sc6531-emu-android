//! Spreadtrum SC6531E SDIO0 controller (`0x2070_0000..=0x2070_0FFF`).
//!
//! M3 Part 2 adds full SDMA single/multi-block read/write (`CMD17`, `CMD18`,
//! `CMD24`, `CMD25`), `CMD12`/`CMD13`, and card-init command responses (`CMD0`,
//! `CMD8`, `CMD55`, `ACMD41`, `CMD2`, `CMD3`, `CMD7`, `CMD9`, `CMD16`).

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

pub const REG_SDMA_ADDR: u32 = 0x00;
pub const REG_BLK_SIZE_CNT: u32 = 0x04;
pub const REG_ARGUMENT: u32 = 0x08;
pub const REG_XFER_CMD: u32 = 0x0C;
pub const REG_RESP0: u32 = 0x10;
pub const REG_RESP1: u32 = 0x14;
pub const REG_RESP2: u32 = 0x18;
pub const REG_RESP3: u32 = 0x1C;
pub const REG_PRESENT_STATE: u32 = 0x24;
pub const REG_HOST_CTRL: u32 = 0x28;
pub const REG_CLK_RST_CTRL: u32 = 0x2C;
pub const REG_INT_STATUS: u32 = 0x30;
pub const REG_INT_STATUS_EN: u32 = 0x34;
pub const REG_INT_SIG_EN: u32 = 0x38;
pub const REG_CAPABILITIES: u32 = 0x40;
pub const REG_MAX_CURRENT: u32 = 0x48;
pub const REG_SLOT_INT_STATUS: u32 = 0x1FC;

/// `SDIO0` interrupt line on SC6531E (`INTC1` bit `40 - 32 = 8`).
pub const SDIO0_INTC1_BIT: u32 = 8;

/// `+0x2C` bit flags.
pub const CLK_INTERNAL_EN: u32 = 1 << 0;
pub const CLK_INTERNAL_STABLE: u32 = 1 << 1;
pub const CLK_SD_EN: u32 = 1 << 2;
pub const SW_RST_ALL: u32 = 1 << 24;
pub const SW_RST_CMD: u32 = 1 << 25;
pub const SW_RST_DAT: u32 = 1 << 26;
pub const SW_RST_MASK: u32 = SW_RST_ALL | SW_RST_CMD | SW_RST_DAT;

/// `+0x30` interrupt status bits.
pub const INT_CMD_COMPLETE: u32 = 1 << 0;
pub const INT_XFER_COMPLETE: u32 = 1 << 1;
pub const INT_ERR: u32 = 1 << 15;
pub const INT_CMD_TIMEOUT: u32 = 1 << 16;

/// R1 status response indicating `READY_FOR_DATA` in transfer/standby state.
pub const R1_READY_FOR_DATA: u32 = 0x0000_0900;

/// Maximum single SDMA transfer length (16 MiB cap prevents guest-driven OOM).
pub const MAX_SDMA_LEN: usize = 16 * 1024 * 1024;

/// DMA side-effect requested by a command write to `REG_XFER_CMD`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SdioAction {
    None,
    Read {
        sdma_addr: u32,
        byte_offset: u64,
        len: usize,
    },
    Write {
        sdma_addr: u32,
        byte_offset: u64,
        len: usize,
    },
    /// Write a zero-filled `SWITCH_FUNC` (CMD6) status buffer to `sdma_addr`.
    SwitchStatus {
        sdma_addr: u32,
        len: usize,
    },
}

#[derive(Default)]
pub struct Sdio {
    regs: HashMap<u32, u32>,
    /// Optional in-memory raw SD card image (used by unit tests).
    pub image: Option<Vec<u8>>,
    /// Open backing file handle for streaming `--sd <path>` sector reads/writes.
    backing_file: Option<File>,
    file_len: u64,
    /// Optional backing file path for persisting `CMD24`/`CMD25` sector writes to disk.
    pub backing_path: Option<PathBuf>,
    /// Block-addressed SDHC mode (default `true` for `fpdoom`).
    pub sdhc: bool,
    /// Log newly seen SDIO commands / unhandled register offsets to stderr.
    pub log_unhandled: bool,
    app_cmd: bool,
    seen_cmds: HashSet<u8>,
    seen_offsets: HashSet<(u32, bool)>,
}

impl fmt::Debug for Sdio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sdio")
            .field("has_image", &self.image.is_some())
            .field("has_file", &self.backing_file.is_some())
            .field("image_len", &self.image_len())
            .field("backing_path", &self.backing_path)
            .field("sdhc", &self.sdhc)
            .field("app_cmd", &self.app_cmd)
            .finish()
    }
}

impl Sdio {
    pub fn new() -> Self {
        Self {
            regs: HashMap::new(),
            image: None,
            backing_file: None,
            file_len: 0,
            backing_path: None,
            sdhc: true,
            log_unhandled: false,
            app_cmd: false,
            seen_cmds: HashSet::new(),
            seen_offsets: HashSet::new(),
        }
    }

    /// Load an in-memory SD card image (does not write back to disk).
    pub fn load_image(&mut self, data: Vec<u8>) {
        self.image = Some(data);
        self.backing_file = None;
        self.file_len = 0;
        self.backing_path = None;
    }

    /// Open a raw SD card image from disk for streaming sector reads and writes.
    /// Falls back to read-only access if opening for write is denied.
    pub fn load_image_file(&mut self, path: impl Into<PathBuf>) -> io::Result<()> {
        let path = path.into();
        let file = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(f) => f,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
                ) =>
            {
                File::open(&path)?
            }
            Err(e) => return Err(e),
        };
        let len = file.metadata()?.len();
        self.image = None;
        self.backing_file = Some(file);
        self.file_len = len;
        self.backing_path = Some(path);
        Ok(())
    }

    /// Total length in bytes of the attached SD image (in-memory or backing file).
    pub fn image_len(&self) -> u64 {
        if let Some(img) = &self.image {
            img.len() as u64
        } else if self.backing_file.is_some() {
            self.file_len
        } else {
            0
        }
    }

    /// Read sector bytes from the attached image into `dst` (bytes past EOF are zeroed).
    pub fn read_sectors(&mut self, byte_offset: u64, dst: &mut [u8]) {
        dst.fill(0);
        if let Some(img) = &self.image {
            let start = byte_offset as usize;
            if start < img.len() {
                let copy_len = (img.len() - start).min(dst.len());
                dst[..copy_len].copy_from_slice(&img[start..start + copy_len]);
            }
            return;
        }
        if let Some(file) = &mut self.backing_file {
            if byte_offset >= self.file_len {
                return;
            }
            let avail = (self.file_len - byte_offset).min(dst.len() as u64) as usize;
            if file.seek(SeekFrom::Start(byte_offset)).is_err() {
                return;
            }
            let mut read_total = 0usize;
            while read_total < avail {
                match file.read(&mut dst[read_total..avail]) {
                    Ok(0) => break,
                    Ok(n) => read_total += n,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }
    }

    /// Write sector bytes into the in-memory image or directly to `backing_file`.
    /// Returns an I/O error if persisting to disk fails so the bus can surface `INT_ERR`.
    pub fn write_sectors(&mut self, byte_offset: u64, data: &[u8]) -> io::Result<()> {
        if let Some(img) = &mut self.image {
            let start = byte_offset as usize;
            if start >= img.len() {
                return Ok(());
            }
            let copy_len = (img.len() - start).min(data.len());
            img[start..start + copy_len].copy_from_slice(&data[..copy_len]);
            return Ok(());
        }
        if let Some(file) = &mut self.backing_file {
            if byte_offset >= self.file_len {
                return Ok(());
            }
            let copy_len = (self.file_len - byte_offset).min(data.len() as u64) as usize;
            let slice = &data[..copy_len];
            let res = file
                .seek(SeekFrom::Start(byte_offset))
                .and_then(|_| file.write_all(slice))
                .and_then(|_| file.flush());
            if let Err(e) = res {
                let target = self
                    .backing_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "<sd>".to_string());
                eprintln!(
                    "[SDIO0 WRITE ERR] failed to persist {} bytes at 0x{byte_offset:X} to {target}: {e}",
                    copy_len,
                );
                return Err(e);
            }
        }
        Ok(())
    }

    /// Latch `INT_ERR` in `REG_INT_STATUS` (e.g. after a backing-file write failure).
    pub fn set_error_status(&mut self) {
        let cur = *self.regs.get(&REG_INT_STATUS).unwrap_or(&0);
        self.regs.insert(REG_INT_STATUS, cur | INT_ERR);
    }

    pub fn has_card(&self) -> bool {
        self.image.is_some() || self.backing_file.is_some()
    }

    /// Returns `true` when at least one enabled SDIO interrupt status bit is active.
    pub fn irq_asserted(&self) -> bool {
        let sts = *self.regs.get(&REG_INT_STATUS).unwrap_or(&0);
        let st_en = *self.regs.get(&REG_INT_STATUS_EN).unwrap_or(&0);
        let sig_en = *self.regs.get(&REG_INT_SIG_EN).unwrap_or(&0);
        (sts & st_en & sig_en) != 0
    }

    pub fn read32(&mut self, offset: u32) -> u32 {
        match offset {
            REG_SDMA_ADDR
            | REG_BLK_SIZE_CNT
            | REG_ARGUMENT
            | REG_XFER_CMD
            | REG_RESP0
            | REG_RESP1
            | REG_RESP2
            | REG_RESP3
            | REG_HOST_CTRL
            | REG_CLK_RST_CTRL
            | REG_INT_STATUS
            | REG_INT_STATUS_EN
            | REG_INT_SIG_EN
            | REG_CAPABILITIES
            | REG_MAX_CURRENT => *self.regs.get(&offset).unwrap_or(&0),
            REG_SLOT_INT_STATUS => u32::from(self.irq_asserted()),
            REG_PRESENT_STATE => {
                // Bit 16: card inserted, bit 18: card detect pin level.
                let mut val = *self.regs.get(&offset).unwrap_or(&0);
                if self.has_card() {
                    val |= (1 << 16) | (1 << 18);
                } else {
                    val &= !(1 << 16);
                }
                val
            }
            _ => {
                self.note_unhandled(offset, false, 0);
                *self.regs.get(&offset).unwrap_or(&0)
            }
        }
    }

    pub fn write32(&mut self, offset: u32, val: u32) -> SdioAction {
        match offset {
            REG_CLK_RST_CTRL => {
                // Only SW_RST_ALL resets command prefix state and latched IRQ status.
                // SW_RST_CMD / SW_RST_DAT must preserve `app_cmd` (MOCOR pulses
                // 0x060E_4007 between CMD55 and ACMD41).
                if (val & SW_RST_ALL) != 0 {
                    self.app_cmd = false;
                    self.regs.insert(REG_INT_STATUS, 0);
                }
                // Auto-clear software reset bits (24..=26).
                let mut next = val & !SW_RST_MASK;
                // Reflect clock-stable immediately when internal or SD clock is enabled.
                if (next & (CLK_INTERNAL_EN | CLK_SD_EN)) != 0 {
                    next |= CLK_INTERNAL_STABLE;
                } else {
                    next &= !CLK_INTERNAL_STABLE;
                }
                self.regs.insert(offset, next);
                SdioAction::None
            }
            REG_INT_STATUS => {
                // Write-1-to-clear.
                let cur = *self.regs.get(&offset).unwrap_or(&0);
                self.regs.insert(offset, cur & !val);
                SdioAction::None
            }
            REG_XFER_CMD => self.exec_cmd(val),
            REG_SDMA_ADDR
            | REG_BLK_SIZE_CNT
            | REG_ARGUMENT
            | REG_RESP0
            | REG_RESP1
            | REG_RESP2
            | REG_RESP3
            | REG_PRESENT_STATE
            | REG_HOST_CTRL
            | REG_INT_STATUS_EN
            | REG_INT_SIG_EN
            | REG_CAPABILITIES
            | REG_MAX_CURRENT => {
                self.regs.insert(offset, val);
                SdioAction::None
            }
            _ => {
                self.note_unhandled(offset, true, val);
                self.regs.insert(offset, val);
                SdioAction::None
            }
        }
    }

    fn exec_cmd(&mut self, val: u32) -> SdioAction {
        self.regs.insert(REG_XFER_CMD, val);
        let cmd_idx = ((val >> 24) & 0x3F) as u8;
        let arg = *self.regs.get(&REG_ARGUMENT).unwrap_or(&0);

        if self.log_unhandled && self.seen_cmds.insert(cmd_idx) {
            eprintln!(
                "[SDIO0 CMD] cmd=CMD{cmd_idx} raw=0x{val:08X} arg=0x{arg:08X} card={}",
                self.has_card()
            );
        }

        let cur_sts = *self.regs.get(&REG_INT_STATUS).unwrap_or(&0);

        // No card image attached: keep clean CMD timeout behavior.
        if !self.has_card() {
            self.regs
                .insert(REG_INT_STATUS, cur_sts | INT_ERR | INT_CMD_TIMEOUT);
            return SdioAction::None;
        }

        // Clear stale R2 upper response words on non-R2 commands.
        if !matches!(cmd_idx, 2 | 9) {
            self.regs.insert(REG_RESP1, 0);
            self.regs.insert(REG_RESP2, 0);
            self.regs.insert(REG_RESP3, 0);
        }

        let is_r1b = matches!(cmd_idx, 7 | 12) || (val & 0x0003_0000) == 0x0003_0000;
        let cmd_done_flags = if is_r1b {
            INT_CMD_COMPLETE | INT_XFER_COMPLETE
        } else {
            INT_CMD_COMPLETE
        };

        let blk_reg = *self.regs.get(&REG_BLK_SIZE_CNT).unwrap_or(&0);
        let raw_size = (blk_reg & 0x0FFF) as usize;
        let blk_size = if (blk_reg & 0x8000) != 0 {
            4096
        } else if raw_size == 0 {
            512
        } else {
            raw_size
        };
        let raw_count = ((blk_reg >> 16) & 0xFFFF) as usize;
        let blk_count = if raw_count == 0 { 1 } else { raw_count };
        let sdma_addr = *self.regs.get(&REG_SDMA_ADDR).unwrap_or(&0);
        // In SDHC mode, command argument is always a 512-byte sector address
        // regardless of the programmed block size.
        let byte_offset = if self.sdhc {
            (arg as u64).saturating_mul(512)
        } else {
            arg as u64
        };
        let xfer_len = blk_count.saturating_mul(blk_size);

        if self.app_cmd && cmd_idx == 41 {
            self.app_cmd = false;
            // OCR: card ready (bit 31), SDHC CCS (bit 30), 3.2-3.4V window.
            self.regs.insert(REG_RESP0, 0xC0FF_8000);
            self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
            return SdioAction::None;
        }
        self.app_cmd = false;

        match cmd_idx {
            // Read Single / Multiple Block
            17 | 18 => {
                if xfer_len > MAX_SDMA_LEN {
                    self.regs.insert(REG_INT_STATUS, cur_sts | INT_ERR);
                    return SdioAction::None;
                }
                self.regs.insert(REG_RESP0, R1_READY_FOR_DATA);
                self.regs
                    .insert(REG_SDMA_ADDR, sdma_addr.wrapping_add(xfer_len as u32));
                if (val & (1 << 1)) != 0 {
                    self.regs.insert(REG_BLK_SIZE_CNT, blk_reg & 0x0000_FFFF);
                }
                self.regs.insert(
                    REG_INT_STATUS,
                    cur_sts | INT_CMD_COMPLETE | INT_XFER_COMPLETE,
                );
                SdioAction::Read {
                    sdma_addr,
                    byte_offset,
                    len: xfer_len,
                }
            }
            // Write Single / Multiple Block
            24 | 25 => {
                if xfer_len > MAX_SDMA_LEN {
                    self.regs.insert(REG_INT_STATUS, cur_sts | INT_ERR);
                    return SdioAction::None;
                }
                self.regs.insert(REG_RESP0, R1_READY_FOR_DATA);
                self.regs
                    .insert(REG_SDMA_ADDR, sdma_addr.wrapping_add(xfer_len as u32));
                if (val & (1 << 1)) != 0 {
                    self.regs.insert(REG_BLK_SIZE_CNT, blk_reg & 0x0000_FFFF);
                }
                self.regs.insert(
                    REG_INT_STATUS,
                    cur_sts | INT_CMD_COMPLETE | INT_XFER_COMPLETE,
                );
                SdioAction::Write {
                    sdma_addr,
                    byte_offset,
                    len: xfer_len,
                }
            }
            // Stop Transmission / Send Status / Set Blocklen / Switch Function (CMD6 / ACMD6)
            6 | 12 | 13 | 16 => {
                self.regs.insert(REG_RESP0, R1_READY_FOR_DATA);
                let mut flags = cmd_done_flags;
                // CMD6 (SWITCH_FUNC) passes a 64-byte status buffer (DATA_PRESENT bit 21).
                let action = if (val & (1 << 21)) != 0 {
                    flags |= INT_XFER_COMPLETE;
                    SdioAction::SwitchStatus {
                        sdma_addr,
                        len: 64,
                    }
                } else {
                    SdioAction::None
                };
                self.regs.insert(REG_INT_STATUS, cur_sts | flags);
                action
            }
            // Go Idle State
            0 => {
                self.regs.insert(REG_RESP0, 0);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
            // Send Interface Condition (echo voltage/check pattern)
            8 => {
                self.regs.insert(REG_RESP0, arg);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
            // App Command prefix
            55 => {
                self.app_cmd = true;
                self.regs.insert(REG_RESP0, 0x0000_0120);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
            // All Send CID
            2 => {
                self.regs.insert(REG_RESP0, 0x0000_0001);
                self.regs.insert(REG_RESP1, 0x454D_5530);
                self.regs.insert(REG_RESP2, 0x5343_3635);
                self.regs.insert(REG_RESP3, 0x0001_0000);
                self.regs.insert(REG_INT_STATUS, cur_sts | INT_CMD_COMPLETE);
                SdioAction::None
            }
            // Send Relative Address (RCA = 0x0001)
            3 => {
                self.regs.insert(REG_RESP0, 0x0001_0000);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
            // Select/Deselect Card
            7 => {
                self.regs.insert(REG_RESP0, 0x0000_0700);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
            // Send CSD (SDHC v2 dummy)
            9 => {
                let c_size = (self.image_len() / (512 * 1024)).saturating_sub(1) as u32;
                self.regs.insert(REG_RESP0, 0x0A40_4000);
                self.regs.insert(REG_RESP1, (c_size << 8) & 0xFFFF_FF00);
                self.regs.insert(REG_RESP2, 0x5B59_0000);
                self.regs.insert(REG_RESP3, 0x0040_0E00);
                self.regs.insert(REG_INT_STATUS, cur_sts | INT_CMD_COMPLETE);
                SdioAction::None
            }
            _ => {
                self.regs.insert(REG_RESP0, R1_READY_FOR_DATA);
                self.regs.insert(REG_INT_STATUS, cur_sts | cmd_done_flags);
                SdioAction::None
            }
        }
    }

    fn note_unhandled(&mut self, offset: u32, is_write: bool, val: u32) {
        if self.log_unhandled && self.seen_offsets.insert((offset, is_write)) {
            let dir = if is_write { "W" } else { "R" };
            eprintln!("[SDIO0 UNHANDLED {dir}32] off=0x{offset:03X} val=0x{val:08X}");
        }
    }
}
