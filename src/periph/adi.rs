//! ADI controller (`0x8200_0000`) and SC1161 / PMIC analog register window (`0x8200_1000..=0x8200_1FFF`).
//!
//! Protocol and handshake registers cross-referenced from `/mnt/hdd/nokia105-emu/adi.py`,
//! `battery.py`, and `pmic.py`:
//! - `0x8200_0004`: FIFO status (bit 21 = empty, bit 22 = not full)
//! - `0x8200_0008`: `RD_CMD` (analog offset relative to `0x8200_1000`)
//! - `0x8200_000C`: `RD_DATA` (bit 31 = 0 ready, bits 27..16 = echoed offset, bits 15..0 = data)
//! - `0x8200_1020` / `0x1028`: `ANA_INT_STS` / `ANA_INT_EN` (bit 2 = RTC, bit 5 = EIC -> `INTC1` bit 4 / IRQ 36)
//! - `0x8200_1080..=0x10A8`: slow-clock calibration (`CAL_START`, `CAL_N_LO/HI`, `CAL_LO/HI`, `CAL_BUSY`, `CAL_CLR`, `CAL_DONE`)
//! - `0x8200_1180..=0x11B8`: PMIC RTC (counters, set, alarm, `INT_EN`, `INT_STS`, `INT_CLR`)
//! - `0x8200_11D0` / `0x11D4`: RTC spare (`0xBB00` = time kept)
//! - `0x8200_1200..=0x127C`: PMIC EIC (`DATA`, `DMSK`, `IEV`, `IE`, `RIS`, `MIS`, `IC`, `TRIG`, `TIME`)
//! - `0x8200_1300..=0x135C`: PMIC ADC (`ADC_CTRL`, `ADC_CHANNEL`, `ADC_RESULT`, `ADC_CLR`, `ADC_DONE`)
//! - `0x8200_13D4`: audio codec calibration status bits
//! - `0x8200_1400` / `0x1404`: SC1161 chip ID `0x1161_A000`
//! - `0x8200_1414`: `BLOCK_RESET` (bit 3 = reset PMIC EIC)
//! - `0x8200_1588`: `PWR_PROTECT` (write `0x6E7F` to unlock -> reads `0x8000`)

pub const SC1161_CHIP_ID: u32 = 0x1161_A000;
pub const ANALOG_WINDOW_OFFSET: u32 = 0x1000;
pub const ANALOG_SIZE: usize = 0x1000; // covers 0x8200_1000..=0x8200_1FFF
/// PMIC analog interrupt line on `INTC1` (IRQ 36).
pub const PMIC_INTC1_BIT: u32 = 4;

// Analog offsets relative to ANA_BASE (0x8200_1000).
pub const ANA_INT_STS: usize = 0x020;
pub const ANA_INT_EN: usize = 0x028;
pub const ANA_INT_RTC: u16 = 1 << 2;
pub const ANA_INT_EIC: u16 = 1 << 5;

pub const ANA_CAL_START: usize = 0x080;
pub const ANA_CAL_N_LO: usize = 0x084;
pub const ANA_CAL_N_HI: usize = 0x088;
pub const ANA_CAL_LO: usize = 0x08C;
pub const ANA_CAL_HI: usize = 0x090;
pub const ANA_CAL_BUSY: usize = 0x094;
pub const ANA_CAL_CLR: usize = 0x0A4;
pub const ANA_CAL_DONE: usize = 0x0A8;

// PMIC RTC (`0x8200_1180..=0x11B8`).
pub const ANA_RTC_COUNT_BASE: usize = 0x180;
pub const ANA_RTC_SET_BASE: usize = 0x190;
pub const ANA_RTC_ALARM_BASE: usize = 0x1A0;
pub const ANA_RTC_INT_EN: usize = 0x1B0;
pub const ANA_RTC_INT_STS: usize = 0x1B4;
pub const ANA_RTC_INT_CLR: usize = 0x1B8;
pub const ANA_RTC_SPARE: usize = 0x1D0;
pub const ANA_RTC_SPARE_SET: usize = 0x1D4;

// PMIC EIC (`0x8200_1200..=0x127C`).
pub const ANA_EIC_DATA: usize = 0x200;
pub const ANA_EIC_DMSK: usize = 0x204;
pub const ANA_EIC_IEV: usize = 0x214;
pub const ANA_EIC_IE: usize = 0x218;
pub const ANA_EIC_RIS: usize = 0x21C;
pub const ANA_EIC_MIS: usize = 0x220;
pub const ANA_EIC_IC: usize = 0x224;
pub const ANA_EIC_TRIG: usize = 0x228;
pub const ANA_EIC_TIME_BASE: usize = 0x240;
pub const ANA_EIC_TIME_END: usize = 0x280;

pub const EIC_CHARGER: u16 = 1 << 0;
pub const EIC_PBINT: u16 = 1 << 1;
pub const EIC_BAT_DETECT: u16 = 1 << 8;

pub const ANA_ADC_CTRL: usize = 0x300;
pub const ANA_ADC_CHANNEL: usize = 0x304;
pub const ANA_ADC_RESULT: usize = 0x34C;
pub const ANA_ADC_CLR: usize = 0x354;
pub const ANA_ADC_DONE: usize = 0x35C;
pub const ANA_CODEC: usize = 0x3D4;
pub const ANA_CHIP_ID_LOW: usize = 0x400;
pub const ANA_CHIP_ID_HIGH: usize = 0x404;
pub const ANA_BLOCK_RESET: usize = 0x414;
pub const ANA_BLOCK_RESET_EIC: u16 = 1 << 3;
pub const ANA_PWR_PROTECT: usize = 0x588;

const CAL_HZ: u64 = 3_250_000;
const PWR_KEY: u16 = 0x6E7F;
/// Default battery ADC reading (~4000 mV under itel i2163 NV cal: `4200 + (raw - 3504) * 1209 / 1000`).
pub const DEFAULT_VBAT_RAW: u16 = 3338;
/// Default battery temperature NTC ADC reading (within MOCOR's 985..1058 window).
pub const DEFAULT_TEMP_RAW: u16 = 0x0400;

/// ADI bridge with SC1161 / PMIC analog register bank (`0x8200_1000..=0x8200_1FFF`).
#[derive(Clone, Debug)]
pub struct Adi {
    analog: Vec<u8>,
    last_rd_cmd: u32,
    last_rd_data: u32,
    cal_done: u16,
    adc_done: u16,
    rtc_int_sts: u16,
    eic_inputs: u16,
    eic_latched: u16,
    eic_armed: u16,
}

impl Default for Adi {
    fn default() -> Self {
        Self::new()
    }
}

impl Adi {
    pub fn new() -> Self {
        let mut adi = Self {
            analog: vec![0u8; ANALOG_SIZE],
            last_rd_cmd: 0,
            last_rd_data: 0,
            cal_done: 0,
            adc_done: 0,
            rtc_int_sts: 0,
            // Assert power key (PBINT) on cold boot (per nokia105-emu docs/BOOT.md).
            eic_inputs: EIC_PBINT,
            eic_latched: 0,
            eic_armed: 0,
        };
        // Preload SC1161 ID 0x1161_A000 at 0x8200_1400 (low/high halfwords -> LE u32 = 0x1161_A000)
        // and mirror high halfword 0x1161 at 0x8200_1404 for 16-bit spaced ID probes.
        let id = SC1161_CHIP_ID.to_le_bytes();
        adi.analog[ANA_CHIP_ID_LOW..ANA_CHIP_ID_LOW + 4].copy_from_slice(&id);
        adi.analog[ANA_CHIP_ID_HIGH..ANA_CHIP_ID_HIGH + 2].copy_from_slice(&id[2..4]);
        // Keep Stage 1 SC6530/6531-style 0x0000/0x0004 indirect probe working too.
        adi.analog[0..4].copy_from_slice(&id);
        adi.analog[4..6].copy_from_slice(&id[2..4]);

        // RTC spare register: high byte 0xBB marks time as valid; default day 2023-01-01 (0x20D1).
        adi.write_analog16(ANA_RTC_SPARE, 0xBB00);
        adi.write_analog16(ANA_RTC_COUNT_BASE + 0x0C, 0x20D1);

        // Default power-on LDO supply registers (from nokia105-emu adi.py).
        for (off, val) in [
            (0x4A8, 0x23u16),
            (0x4A0, 0x60),
            (0x470, 0xD2),
            (0x498, 0x3C),
            (0x468, 0xA0),
            (0x478, 0x3C),
            (0x45C, 0xB4),
            (0x43C, 0xA0),
            (0x488, 0x3C),
            (0x544, 0xB4),
            (0x444, 0x3C),
            (0x450, 0x3C),
            (0x480, 0xD2),
            (0x490, 0x3C),
        ] {
            adi.write_analog16(off, val);
        }

        adi
    }

    pub fn read32(&self, offset: u32) -> u32 {
        if offset >= ANALOG_WINDOW_OFFSET {
            let ana_off = (offset - ANALOG_WINDOW_OFFSET) as usize;
            return self.read_analog_dynamic32(ana_off);
        }
        match offset {
            // FIFO status: bit 21 = 1 (empty), bit 22 = 0 (not full).
            0x04 => 1 << 21,
            0x08 => self.last_rd_cmd,
            // Bit 31 = 0 (not busy), bits 27..16 = echoed offset, low 16 bits = read value.
            0x0C => ((self.last_rd_cmd & 0x0FFF) << 16) | (self.last_rd_data & 0x0000_FFFF),
            _ => 0,
        }
    }

    pub fn read16(&self, offset: u32) -> u16 {
        if offset >= ANALOG_WINDOW_OFFSET {
            let ana_off = (offset - ANALOG_WINDOW_OFFSET) as usize;
            return self.read_analog_dynamic16(ana_off);
        }
        self.read32(offset & !3) as u16
    }

    pub fn write32(&mut self, offset: u32, val: u32) {
        if offset >= ANALOG_WINDOW_OFFSET {
            let ana_off = (offset - ANALOG_WINDOW_OFFSET) as usize;
            self.write_analog_with_hooks(ana_off, val, true);
            return;
        }
        if offset == 0x08 {
            self.last_rd_cmd = val;
            let addr = (val as usize) & (ANALOG_SIZE - 2);
            self.last_rd_data = self.read_analog_dynamic16(addr) as u32;
        }
    }

    pub fn write16(&mut self, offset: u32, val: u16) {
        if offset >= ANALOG_WINDOW_OFFSET {
            let ana_off = (offset - ANALOG_WINDOW_OFFSET) as usize;
            self.write_analog_with_hooks(ana_off, val as u32, false);
        } else {
            self.write32(offset & !3, val as u32);
        }
    }

    fn cal_ticks(&self) -> u32 {
        let lo = self.read_analog16(ANA_CAL_N_LO) as u64;
        let hi = (self.read_analog16(ANA_CAL_N_HI) & 0x00FF) as u64;
        let n = (hi << 16) | lo;
        (((n + 1) * CAL_HZ) / 32_768) as u32
    }

    fn adc_result(&self) -> u16 {
        let channel = self.read_analog16(ANA_ADC_CHANNEL) & 0x1F;
        match channel {
            0 => DEFAULT_TEMP_RAW,
            2 => DEFAULT_VBAT_RAW,
            _ => 0,
        }
    }

    /// Current raw PMIC EIC input line levels (`bit 0`=charger, `bit 1`=PBINT, `bit 8`=bat detect).
    #[inline]
    pub fn eic_inputs(&self) -> u16 {
        self.eic_inputs
    }

    /// Set raw PMIC EIC input line levels and re-evaluate armed trigger lines.
    pub fn set_eic_inputs(&mut self, inputs: u16) {
        self.eic_inputs = inputs;
        self.update_eic();
    }

    /// Set or clear the power key (`PBINT`, bit 1) on the PMIC EIC.
    pub fn set_power_key(&mut self, pressed: bool) {
        if pressed {
            self.eic_inputs |= EIC_PBINT;
        } else {
            self.eic_inputs &= !EIC_PBINT;
        }
        self.update_eic();
    }

    #[inline]
    fn eic_masked(&self) -> u16 {
        self.eic_latched & self.read_analog16(ANA_EIC_IE)
    }

    #[inline]
    fn rtc_masked(&self) -> u16 {
        self.rtc_int_sts & self.read_analog16(ANA_RTC_INT_EN)
    }

    #[inline]
    fn ana_int_sts(&self) -> u16 {
        let mut raw = 0u16;
        if self.rtc_masked() != 0 {
            raw |= ANA_INT_RTC;
        }
        if self.eic_masked() != 0 {
            raw |= ANA_INT_EIC;
        }
        raw & self.read_analog16(ANA_INT_EN)
    }

    /// Whether the PMIC analog interrupt line (`INTC1` bit 4 / IRQ 36) is asserted.
    #[inline]
    pub fn irq_asserted(&self) -> bool {
        self.ana_int_sts() != 0
    }

    fn update_eic(&mut self) {
        let iev = self.read_analog16(ANA_EIC_IEV);
        let matching = self.eic_armed & !(self.eic_inputs ^ iev);
        if matching != 0 {
            self.eic_armed &= !matching;
            self.eic_latched |= matching;
        }
    }

    fn reset_eic(&mut self) {
        for off in [ANA_EIC_DMSK, ANA_EIC_IEV, ANA_EIC_IE] {
            self.write_analog16(off, 0);
        }
        for off in (ANA_EIC_TIME_BASE..ANA_EIC_TIME_END).step_by(4) {
            self.write_analog16(off, 0);
        }
        self.eic_latched = 0;
        self.eic_armed = 0;
    }

    fn read_analog_dynamic16(&self, off: usize) -> u16 {
        match off {
            ANA_INT_STS => self.ana_int_sts(),
            ANA_CAL_DONE => self.cal_done,
            ANA_CAL_LO => self.cal_ticks() as u16,
            ANA_CAL_HI => (self.cal_ticks() >> 16) as u16,
            ANA_CAL_BUSY => self.read_analog16(ANA_CAL_BUSY) & !1,
            ANA_RTC_INT_STS => self.rtc_int_sts,
            ANA_RTC_INT_CLR => 0,
            ANA_EIC_DATA => self.eic_inputs & self.read_analog16(ANA_EIC_DMSK),
            ANA_EIC_RIS => self.eic_latched,
            ANA_EIC_MIS => self.eic_masked(),
            ANA_EIC_IC | ANA_EIC_TRIG => 0,
            ANA_ADC_DONE => self.adc_done,
            ANA_ADC_RESULT => self.adc_result() & 0x0FFF,
            ANA_CODEC => {
                let mut v = self.read_analog16(ANA_CODEC);
                if (v & (1 << 15)) != 0 {
                    v |= (1 << 12) | (1 << 10);
                }
                if (v & 0x01A0) == 0x01A0 {
                    v |= (1 << 4) | (1 << 3);
                }
                v
            }
            ANA_PWR_PROTECT => {
                if self.read_analog16(ANA_PWR_PROTECT) == PWR_KEY {
                    0x8000
                } else {
                    0
                }
            }
            _ => self.read_analog16(off),
        }
    }

    fn read_analog_dynamic32(&self, off: usize) -> u32 {
        let lo = self.read_analog_dynamic16(off) as u32;
        let hi = self.read_analog_dynamic16(off + 2) as u32;
        lo | (hi << 16)
    }

    fn write_analog_with_hooks(&mut self, off: usize, val: u32, is_u32: bool) {
        if is_u32 {
            self.write_analog32(off, val);
        } else {
            self.write_analog16(off, val as u16);
        }
        let v16 = val as u16;
        match off {
            ANA_CAL_START => self.cal_done |= v16 & 1,
            ANA_CAL_CLR => self.cal_done &= !v16,
            // RTC time field writes (0x1190/94/98/9C) update counter immediately and latch done bits [11:8].
            0x190 | 0x194 | 0x198 | 0x19C => {
                let field = (off - ANA_RTC_SET_BASE) / 4;
                self.write_analog16(ANA_RTC_COUNT_BASE + field * 4, v16);
                self.rtc_int_sts |= 1 << (8 + field);
            }
            // RTC alarm field writes (0x11A0/A4/A8/AC) latch done bits [15:12].
            0x1A0 | 0x1A4 | 0x1A8 | 0x1AC => {
                let field = (off - ANA_RTC_ALARM_BASE) / 4;
                self.rtc_int_sts |= 1 << (12 + field);
            }
            ANA_RTC_INT_CLR => self.rtc_int_sts &= !v16,
            ANA_RTC_SPARE_SET => self.write_analog16(ANA_RTC_SPARE, v16),
            ANA_EIC_DMSK | ANA_EIC_IEV | ANA_EIC_IE => self.update_eic(),
            ANA_EIC_IC => {
                self.eic_latched &= !v16;
                self.update_eic();
            }
            ANA_EIC_TRIG => {
                self.eic_armed |= v16;
                self.update_eic();
            }
            ANA_EIC_TIME_BASE..ANA_EIC_TIME_END => self.update_eic(),
            ANA_BLOCK_RESET => {
                if (v16 & ANA_BLOCK_RESET_EIC) != 0 {
                    self.reset_eic();
                }
            }
            ANA_ADC_CTRL => {
                if (v16 & 0x0003) == 0x0003 {
                    self.adc_done = 1;
                }
            }
            ANA_ADC_CLR => self.adc_done &= !v16,
            _ => {}
        }
    }

    fn read_analog16(&self, off: usize) -> u16 {
        if off + 2 <= self.analog.len() {
            u16::from_le_bytes([self.analog[off], self.analog[off + 1]])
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
