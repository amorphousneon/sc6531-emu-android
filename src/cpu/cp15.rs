//! ARM926EJ-S CP15 system control coprocessor stub.
//!
//! Stage 1 only needs realistic ID/control register responses. Full MMU page
//! table walking hooks in here during Stage 2.

/// ARM926EJ-S Main ID register (`c0, c0, 0`): ARM, rev 0, part `0x926`, rev 5.
pub const ARM926EJS_MAIN_ID: u32 = 0x4106_9265;

/// ARM926EJ-S default reset value for Control Register `c1, c0, 0` (SBO bits set).
pub const CP15_CONTROL_RESET: u32 = 0x0005_0078;

#[derive(Clone, Debug)]
pub struct Cp15 {
    /// `c1, c0, 0`: Control register (MMU, caches, high vectors, endianness).
    pub control: u32,
    /// `c2, c0, 0`: Translation Table Base Register (Stage 2 MMU).
    pub ttbr: u32,
    /// `c3, c0, 0`: Domain Access Control Register (Stage 2 MMU).
    pub domain_access: u32,
    /// `c5, c0, 0`: Data Fault Status Register.
    pub dfsr: u32,
    /// `c5, c0, 1`: Instruction Fault Status Register.
    pub ifsr: u32,
    /// `c6, c0, 0`: Fault Address Register.
    pub far: u32,
    /// `c13, c0, 0`: FCSE PID register.
    pub fcse_pid: u32,
    /// `c13, c0, 1`: Context ID register.
    pub context_id: u32,
}

impl Default for Cp15 {
    fn default() -> Self {
        Self::new()
    }
}

impl Cp15 {
    pub const fn new() -> Self {
        Self {
            control: CP15_CONTROL_RESET,
            ttbr: 0,
            domain_access: 0,
            dfsr: 0,
            ifsr: 0,
            far: 0,
            fcse_pid: 0,
            context_id: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Whether the MMU (`control[0]`) is currently enabled.
    #[inline]
    pub const fn mmu_enabled(&self) -> bool {
        (self.control & 1) != 0
    }

    /// Whether high exception vectors (`0xFFFF_0000`, `control[13]`) are enabled.
    #[inline]
    pub const fn high_vectors(&self) -> bool {
        (self.control & (1 << 13)) != 0
    }

    /// Handle `MRC p15, op1, Rd, crn, crm, op2`.
    pub fn read(&self, op1: u8, crn: u8, crm: u8, op2: u8) -> u32 {
        match (op1, crn, crm, op2) {
            (0, 0, 0, 0) => ARM926EJS_MAIN_ID,
            // Cache type: placeholder reporting 16 KiB I/D 4-way set-associative caches.
            (0, 0, 0, 1) => 0x1D15_2152,
            // TCM status: no ITCM/DTCM populated by default.
            (0, 0, 0, 2) => 0,
            (0, 1, 0, 0) => self.control,
            (0, 2, 0, 0) => self.ttbr,
            (0, 3, 0, 0) => self.domain_access,
            (0, 5, 0, 0) => self.dfsr,
            (0, 5, 0, 1) => self.ifsr,
            (0, 6, 0, 0) => self.far,
            // Test & clean / test, clean & invalidate D-cache: Z=1 (bit 30) means clean.
            (0, 7, 10, 3) | (0, 7, 14, 3) => 0x4000_0000,
            (0, 13, 0, 0) => self.fcse_pid,
            (0, 13, 0, 1) => self.context_id,
            _ => 0,
        }
    }

    /// Handle `MCR p15, op1, Rd, crn, crm, op2`.
    pub fn write(&mut self, op1: u8, crn: u8, crm: u8, op2: u8, val: u32) {
        match (op1, crn, crm, op2) {
            (0, 1, 0, 0) => self.control = val,
            (0, 2, 0, 0) => self.ttbr = val,
            (0, 3, 0, 0) => self.domain_access = val,
            (0, 5, 0, 0) => self.dfsr = val,
            (0, 5, 0, 1) => self.ifsr = val,
            (0, 6, 0, 0) => self.far = val,
            (0, 13, 0, 0) => self.fcse_pid = val,
            (0, 13, 0, 1) => self.context_id = val,
            // Cache/TLB maintenance ops (c7, c8) are no-ops in Stage 1.
            _ => {}
        }
    }
}
