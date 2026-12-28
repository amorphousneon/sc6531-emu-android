//! CPSR bitfields, ARM processor modes, and condition-code evaluation.

/// ARM926EJ-S processor modes encoded in `CPSR[4:0]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Mode {
    User = 0b10000,
    Fiq = 0b10001,
    Irq = 0b10010,
    Supervisor = 0b10011,
    Abort = 0b10111,
    Undefined = 0b11011,
    System = 0b11111,
}

impl Mode {
    /// Decode the lower 5 mode bits of a PSR value.
    #[inline]
    pub const fn from_bits(bits: u32) -> Option<Self> {
        match bits & 0x1F {
            0b10000 => Some(Self::User),
            0b10001 => Some(Self::Fiq),
            0b10010 => Some(Self::Irq),
            0b10011 => Some(Self::Supervisor),
            0b10111 => Some(Self::Abort),
            0b11011 => Some(Self::Undefined),
            0b11111 => Some(Self::System),
            _ => None,
        }
    }

    /// Raw 5-bit encoding stored in `CPSR[4:0]`.
    #[inline]
    pub const fn bits(self) -> u32 {
        self as u32
    }

    /// Whether this mode has a banked SPSR register.
    #[inline]
    pub const fn has_spsr(self) -> bool {
        !matches!(self, Self::User | Self::System)
    }

    /// Whether this mode is privileged (anything other than User).
    #[inline]
    pub const fn is_privileged(self) -> bool {
        !matches!(self, Self::User)
    }

    /// Index into the 6-slot `r13`/`r14` bank table (`User` and `System` share slot 0).
    #[inline]
    pub const fn bank_index(self) -> usize {
        match self {
            Self::User | Self::System => 0,
            Self::Fiq => 1,
            Self::Irq => 2,
            Self::Supervisor => 3,
            Self::Abort => 4,
            Self::Undefined => 5,
        }
    }

    /// Index into the 5-slot `spsr` array, if the mode has an SPSR.
    #[inline]
    pub const fn spsr_index(self) -> Option<usize> {
        match self {
            Self::User | Self::System => None,
            Self::Fiq => Some(0),
            Self::Irq => Some(1),
            Self::Supervisor => Some(2),
            Self::Abort => Some(3),
            Self::Undefined => Some(4),
        }
    }
}

/// ARM condition code encoded in bits `[31:28]` of ARM instructions and
/// bits `[11:8]` of conditional Thumb branches.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Condition {
    Eq = 0x0,
    Ne = 0x1,
    Cs = 0x2,
    Cc = 0x3,
    Mi = 0x4,
    Pl = 0x5,
    Vs = 0x6,
    Vc = 0x7,
    Hi = 0x8,
    Ls = 0x9,
    Ge = 0xA,
    Lt = 0xB,
    Gt = 0xC,
    Le = 0xD,
    Al = 0xE,
    /// In ARMv5, `0b1111` introduces unconditional extension encodings (e.g.
    /// `BLX imm`, `PLD`) and must be decoded before checking `cond_passed`.
    Nv = 0xF,
}

impl Condition {
    #[inline]
    pub const fn from_bits(bits: u32) -> Self {
        match bits & 0xF {
            0x0 => Self::Eq,
            0x1 => Self::Ne,
            0x2 => Self::Cs,
            0x3 => Self::Cc,
            0x4 => Self::Mi,
            0x5 => Self::Pl,
            0x6 => Self::Vs,
            0x7 => Self::Vc,
            0x8 => Self::Hi,
            0x9 => Self::Ls,
            0xA => Self::Ge,
            0xB => Self::Lt,
            0xC => Self::Gt,
            0xD => Self::Le,
            0xE => Self::Al,
            _ => Self::Nv,
        }
    }
}

/// Current / Saved Program Status Register (`CPSR` / `SPSR`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Cpsr(pub u32);

impl Cpsr {
    pub const N_BIT: u32 = 1 << 31;
    pub const Z_BIT: u32 = 1 << 30;
    pub const C_BIT: u32 = 1 << 29;
    pub const V_BIT: u32 = 1 << 28;
    /// ARMv5TE sticky saturation flag.
    pub const Q_BIT: u32 = 1 << 27;
    pub const I_BIT: u32 = 1 << 7;
    pub const F_BIT: u32 = 1 << 6;
    pub const T_BIT: u32 = 1 << 5;
    pub const MODE_MASK: u32 = 0x1F;
    /// Mask of flags updated by NZCV data-processing ops.
    pub const NZCV_MASK: u32 = Self::N_BIT | Self::Z_BIT | Self::C_BIT | Self::V_BIT;

    /// Reset CPSR: Supervisor mode, IRQ & FIQ disabled, ARM state.
    pub const fn reset() -> Self {
        Self(Mode::Supervisor.bits() | Self::I_BIT | Self::F_BIT)
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }

    #[inline]
    const fn flag(self, mask: u32) -> bool {
        (self.0 & mask) != 0
    }

    #[inline]
    fn set_flag(&mut self, mask: u32, val: bool) {
        if val {
            self.0 |= mask;
        } else {
            self.0 &= !mask;
        }
    }

    #[inline]
    pub const fn n(self) -> bool {
        self.flag(Self::N_BIT)
    }
    #[inline]
    pub fn set_n(&mut self, val: bool) {
        self.set_flag(Self::N_BIT, val);
    }

    #[inline]
    pub const fn z(self) -> bool {
        self.flag(Self::Z_BIT)
    }
    #[inline]
    pub fn set_z(&mut self, val: bool) {
        self.set_flag(Self::Z_BIT, val);
    }

    #[inline]
    pub const fn c(self) -> bool {
        self.flag(Self::C_BIT)
    }
    #[inline]
    pub fn set_c(&mut self, val: bool) {
        self.set_flag(Self::C_BIT, val);
    }

    #[inline]
    pub const fn v(self) -> bool {
        self.flag(Self::V_BIT)
    }
    #[inline]
    pub fn set_v(&mut self, val: bool) {
        self.set_flag(Self::V_BIT, val);
    }

    #[inline]
    pub const fn q(self) -> bool {
        self.flag(Self::Q_BIT)
    }
    #[inline]
    pub fn set_q(&mut self, val: bool) {
        self.set_flag(Self::Q_BIT, val);
    }

    #[inline]
    pub const fn i(self) -> bool {
        self.flag(Self::I_BIT)
    }
    #[inline]
    pub fn set_i(&mut self, val: bool) {
        self.set_flag(Self::I_BIT, val);
    }

    #[inline]
    pub const fn f(self) -> bool {
        self.flag(Self::F_BIT)
    }
    #[inline]
    pub fn set_f(&mut self, val: bool) {
        self.set_flag(Self::F_BIT, val);
    }

    #[inline]
    pub const fn t(self) -> bool {
        self.flag(Self::T_BIT)
    }
    #[inline]
    pub fn set_t(&mut self, val: bool) {
        self.set_flag(Self::T_BIT, val);
    }

    #[inline]
    pub const fn mode(self) -> Option<Mode> {
        Mode::from_bits(self.0)
    }

    #[inline]
    pub fn set_mode(&mut self, mode: Mode) {
        self.0 = (self.0 & !Self::MODE_MASK) | mode.bits();
    }

    /// Update `N` and `Z` from a 32-bit result.
    #[inline(always)]
    pub fn set_nz(&mut self, result: u32) {
        let n = (result >> 31) << 31;
        let z = ((result == 0) as u32) << 30;
        self.0 = (self.0 & !(Self::N_BIT | Self::Z_BIT)) | n | z;
    }

    /// Update `N`, `Z`, and `C` (leaving `V` untouched).
    #[inline(always)]
    pub fn set_nzc(&mut self, result: u32, carry: bool) {
        let n = (result >> 31) << 31;
        let z = ((result == 0) as u32) << 30;
        let c = (carry as u32) << 29;
        self.0 = (self.0 & !(Self::N_BIT | Self::Z_BIT | Self::C_BIT)) | n | z | c;
    }

    /// Update `N`, `Z`, `C`, and `V`.
    #[inline(always)]
    pub fn set_nzcv(&mut self, result: u32, carry: bool, overflow: bool) {
        let n = (result >> 31) << 31;
        let z = ((result == 0) as u32) << 30;
        let c = (carry as u32) << 29;
        let v = (overflow as u32) << 28;
        self.0 = (self.0 & !Self::NZCV_MASK) | n | z | c | v;
    }

    /// Evaluate an ARM condition code against `N`, `Z`, `C`, `V`.
    #[inline(always)]
    pub const fn cond_passed(self, cond: Condition) -> bool {
        match cond {
            Condition::Eq => self.z(),
            Condition::Ne => !self.z(),
            Condition::Cs => self.c(),
            Condition::Cc => !self.c(),
            Condition::Mi => self.n(),
            Condition::Pl => !self.n(),
            Condition::Vs => self.v(),
            Condition::Vc => !self.v(),
            Condition::Hi => self.c() && !self.z(),
            Condition::Ls => !self.c() || self.z(),
            Condition::Ge => self.n() == self.v(),
            Condition::Lt => self.n() != self.v(),
            Condition::Gt => !self.z() && (self.n() == self.v()),
            Condition::Le => self.z() || (self.n() != self.v()),
            Condition::Al => true,
            Condition::Nv => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_decode_and_properties() {
        let valid = [
            (0x10, Mode::User, false, false, 0, None),
            (0x11, Mode::Fiq, true, true, 1, Some(0)),
            (0x12, Mode::Irq, true, true, 2, Some(1)),
            (0x13, Mode::Supervisor, true, true, 3, Some(2)),
            (0x17, Mode::Abort, true, true, 4, Some(3)),
            (0x1B, Mode::Undefined, true, true, 5, Some(4)),
            (0x1F, Mode::System, false, true, 0, None),
        ];
        for (bits, expected, has_spsr, priv_, bank, spsr_idx) in valid {
            let m = Mode::from_bits(bits).unwrap();
            assert_eq!(m, expected);
            assert_eq!(m.bits(), bits);
            assert_eq!(m.has_spsr(), has_spsr);
            assert_eq!(m.is_privileged(), priv_);
            assert_eq!(m.bank_index(), bank);
            assert_eq!(m.spsr_index(), spsr_idx);
        }
        assert_eq!(Mode::from_bits(0x00), None);
        assert_eq!(Mode::from_bits(0x15), None);
        assert_eq!(Mode::from_bits(0x1E), None);
    }

    #[test]
    fn cpsr_reset_and_flag_helpers() {
        let mut cpsr = Cpsr::reset();
        assert_eq!(cpsr.mode(), Some(Mode::Supervisor));
        assert!(cpsr.i());
        assert!(cpsr.f());
        assert!(!cpsr.t());
        assert!(!cpsr.q());

        cpsr.set_nzcv(0, true, true);
        assert!(!cpsr.n());
        assert!(cpsr.z());
        assert!(cpsr.c());
        assert!(cpsr.v());

        cpsr.set_nzc(0x8000_0001, false);
        assert!(cpsr.n());
        assert!(!cpsr.z());
        assert!(!cpsr.c());
        assert!(cpsr.v(), "set_nzc must preserve V");

        cpsr.set_q(true);
        cpsr.set_t(true);
        cpsr.set_mode(Mode::Irq);
        assert!(cpsr.q());
        assert!(cpsr.t());
        assert_eq!(cpsr.mode(), Some(Mode::Irq));
    }

    #[test]
    fn all_condition_codes() {
        for nzcv in 0u32..16 {
            let n = (nzcv & 0b1000) != 0;
            let z = (nzcv & 0b0100) != 0;
            let c = (nzcv & 0b0010) != 0;
            let v = (nzcv & 0b0001) != 0;
            let cpsr = Cpsr(nzcv << 28);

            assert_eq!(cpsr.cond_passed(Condition::Eq), z);
            assert_eq!(cpsr.cond_passed(Condition::Ne), !z);
            assert_eq!(cpsr.cond_passed(Condition::Cs), c);
            assert_eq!(cpsr.cond_passed(Condition::Cc), !c);
            assert_eq!(cpsr.cond_passed(Condition::Mi), n);
            assert_eq!(cpsr.cond_passed(Condition::Pl), !n);
            assert_eq!(cpsr.cond_passed(Condition::Vs), v);
            assert_eq!(cpsr.cond_passed(Condition::Vc), !v);
            assert_eq!(cpsr.cond_passed(Condition::Hi), c && !z);
            assert_eq!(cpsr.cond_passed(Condition::Ls), !c || z);
            assert_eq!(cpsr.cond_passed(Condition::Ge), n == v);
            assert_eq!(cpsr.cond_passed(Condition::Lt), n != v);
            assert_eq!(cpsr.cond_passed(Condition::Gt), !z && n == v);
            assert_eq!(cpsr.cond_passed(Condition::Le), z || n != v);
            assert!(cpsr.cond_passed(Condition::Al));
            assert!(!cpsr.cond_passed(Condition::Nv));
        }
    }
}
