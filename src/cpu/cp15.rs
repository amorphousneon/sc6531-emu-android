//! ARM926EJ-S CP15 system control coprocessor with ARMv5TE MMU & direct-mapped TLB.
//!
//! Supports:
//! - `c0`: Main ID (`0x4106_9265`), cache type, TCM status.
//! - `c1`: Control (`M` bit 0 MMU enable, `S` bit 8, `R` bit 9, `V` bit 13 high vectors).
//! - `c2`: TTBR (flushes TLB on write).
//! - `c3`: Domain Access Control Register (DACR).
//! - `c5`/`c6`: DFSR, IFSR, FAR.
//! - `c7`: Cache maintenance ops (no-ops; `c7,c10,3`/`c7,c14,3` return `Z=1`).
//! - `c8`: TLB invalidate (flushes TLB).
//! - 1-level 1 MiB sections and 2-level coarse/fine tables (64 KiB large, 4 KiB small, 1 KiB tiny).
//!
//! Stage 1 keeps `M == 0`, so `mmu_enabled()` returns `false` with zero page-walk overhead.

use crate::bus::{AccessType, Bus, TranslationFault};

/// ARM926EJ-S Main ID register (`c0, c0, 0`): ARM, rev 0, part `0x926`, rev 5.
pub const ARM926EJS_MAIN_ID: u32 = 0x4106_9265;

/// ARM926EJ-S default reset value for Control Register `c1, c0, 0` (SBO bits set).
pub const CP15_CONTROL_RESET: u32 = 0x0005_0078;

const TLB_SIZE: usize = 256;

/// ARMv5TE FSR status codes.
const FSR_SECTION_TRANSLATION: u8 = 0b0101;
const FSR_PAGE_TRANSLATION: u8 = 0b0111;
const FSR_SECTION_DOMAIN: u8 = 0b1001;
const FSR_PAGE_DOMAIN: u8 = 0b1011;
const FSR_SECTION_PERMISSION: u8 = 0b1101;
const FSR_PAGE_PERMISSION: u8 = 0b1111;

#[derive(Copy, Clone, Debug, Default)]
struct TlbEntry {
    valid: bool,
    va_page: u32,
    pa_page: u32,
    domain: u8,
    /// Packed 2-bit AP field (already selected for the entry's granularity).
    /// When `is_small_subpage` is true, bits `[7:0]` hold all 4 subpage APs.
    ap_bits: u8,
    is_page: bool,
    is_small_subpage: bool,
    is_large_subpage: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Cp15 {
    /// `c1, c0, 0`: Control register (MMU, caches, high vectors, endianness).
    pub control: u32,
    /// `c2, c0, 0`: Translation Table Base Register.
    pub ttbr: u32,
    /// `c3, c0, 0`: Domain Access Control Register.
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
    /// Direct-mapped 4 KiB TLB (lazily allocated when MMU turns on; zero cost in Stage 1).
    tlb: Option<Box<[TlbEntry; TLB_SIZE]>>,
    /// Set by `MCR p15, 0, rX, c7, c0, 4` (ARM926EJ-S Wait For Interrupt).
    pub wfi_pending: bool,
}

impl Cp15 {
    pub fn new() -> Self {
        Self {
            control: CP15_CONTROL_RESET,
            ttbr: 0,
            domain_access: 0,
            dfsr: 0,
            ifsr: 0,
            far: 0,
            fcse_pid: 0,
            context_id: 0,
            tlb: None,
            wfi_pending: false,
        }
    }

    pub fn reset(&mut self) {
        self.control = CP15_CONTROL_RESET;
        self.ttbr = 0;
        self.domain_access = 0;
        self.dfsr = 0;
        self.ifsr = 0;
        self.far = 0;
        self.fcse_pid = 0;
        self.context_id = 0;
        self.wfi_pending = false;
        self.flush_tlb();
    }

    /// Consume and clear the `WFI` pending flag.
    #[inline]
    pub fn take_wfi(&mut self) -> bool {
        let was = self.wfi_pending;
        self.wfi_pending = false;
        was
    }

    #[inline]
    pub fn flush_tlb(&mut self) {
        if let Some(tlb) = &mut self.tlb {
            for entry in tlb.iter_mut() {
                entry.valid = false;
            }
        }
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
            (0, 1, 0, 0) => {
                // Flush TLB if M (bit 0), S (bit 8), or R (bit 9) changes.
                let changed = (self.control ^ val) & ((1 << 0) | (1 << 8) | (1 << 9));
                self.control = val;
                if changed != 0 {
                    self.flush_tlb();
                }
            }
            (0, 2, 0, 0) => {
                self.ttbr = val;
                self.flush_tlb();
            }
            (0, 3, 0, 0) => self.domain_access = val,
            (0, 5, 0, 0) => self.dfsr = val,
            (0, 5, 0, 1) => self.ifsr = val,
            (0, 6, 0, 0) => self.far = val,
            // ARM926EJ-S Wait For Interrupt (`MCR p15, 0, rX, c7, c0, 4`).
            (0, 7, 0, 4) => self.wfi_pending = true,
            // Cache maintenance ops (c7) are clean no-ops.
            (0, 7, _, _) => {}
            // TLB invalidate ops (c8): flush TLB.
            (0, 8, _, _) => self.flush_tlb(),
            (0, 13, 0, 0) => self.fcse_pid = val,
            (0, 13, 0, 1) => self.context_id = val,
            _ => {}
        }
    }

    /// Translate a virtual address to a physical address via the ARMv5TE page tables
    /// (with direct-mapped 4 KiB TLB caching).
    ///
    /// Returns `Ok(vaddr)` immediately when the MMU is disabled.
    #[inline]
    pub fn translate_va(
        &mut self,
        bus: &mut impl Bus,
        vaddr: u32,
        access: AccessType,
        privileged: bool,
    ) -> Result<u32, TranslationFault> {
        if !self.mmu_enabled() {
            return Ok(vaddr);
        }

        let va_page = vaddr >> 12;
        let idx = (va_page as usize) & (TLB_SIZE - 1);
        if let Some(tlb) = &self.tlb {
            let cached = tlb[idx];
            if cached.valid && cached.va_page == va_page {
                return self.check_and_finish(vaddr, access, privileged, cached);
            }
        }

        let entry = self.walk_table(bus, vaddr, access)?;
        if entry.valid {
            let tlb = self
                .tlb
                .get_or_insert_with(|| Box::new([TlbEntry::default(); TLB_SIZE]));
            tlb[idx] = entry;
        }
        self.check_and_finish(vaddr, access, privileged, entry)
    }

    /// Record a translation/permission fault into `DFSR`/`IFSR` and `FAR`.
    pub fn record_fault(&mut self, fault: TranslationFault) {
        let status = ((fault.domain as u32 & 0xF) << 4) | (fault.fsr_status as u32 & 0xF);
        match fault.access {
            AccessType::Fetch => self.ifsr = status,
            AccessType::Read | AccessType::Write => {
                self.dfsr = status;
                self.far = fault.vaddr;
            }
        }
    }

    fn walk_table(
        &self,
        bus: &mut impl Bus,
        vaddr: u32,
        access: AccessType,
    ) -> Result<TlbEntry, TranslationFault> {
        let l1_addr = (self.ttbr & 0xFFFF_C000) | ((vaddr >> 20) << 2);
        let l1 = bus.read32(l1_addr);
        let domain = ((l1 >> 5) & 0xF) as u8;
        let va_page = vaddr >> 12;

        match l1 & 0b11 {
            // Section (1 MiB)
            0b10 => {
                let pa_base = (l1 & 0xFFF0_0000) | (vaddr & 0x000F_F000);
                let ap = ((l1 >> 10) & 0b11) as u8;
                Ok(TlbEntry {
                    valid: true,
                    va_page,
                    pa_page: pa_base >> 12,
                    domain,
                    ap_bits: ap,
                    is_page: false,
                    is_small_subpage: false,
                    is_large_subpage: false,
                })
            }
            // Coarse page table (256 entries, 4 KiB / 64 KiB pages)
            0b01 => {
                let l2_addr = (l1 & 0xFFFF_FC00) | (((vaddr >> 12) & 0xFF) << 2);
                self.decode_l2(bus.read32(l2_addr), vaddr, domain, access, false)
            }
            // Fine page table (1024 entries, 1 KiB / 4 KiB / 64 KiB pages)
            0b11 => {
                let l2_addr = (l1 & 0xFFFF_F000) | (((vaddr >> 10) & 0x3FF) << 2);
                self.decode_l2(bus.read32(l2_addr), vaddr, domain, access, true)
            }
            // Fault
            _ => Err(TranslationFault {
                vaddr,
                access,
                fsr_status: FSR_SECTION_TRANSLATION,
                domain,
            }),
        }
    }

    fn decode_l2(
        &self,
        l2: u32,
        vaddr: u32,
        domain: u8,
        access: AccessType,
        fine: bool,
    ) -> Result<TlbEntry, TranslationFault> {
        let va_page = vaddr >> 12;
        match l2 & 0b11 {
            // Large page (64 KiB)
            0b01 => {
                let pa_base = (l2 & 0xFFFF_0000) | (vaddr & 0x0000_F000);
                Ok(TlbEntry {
                    valid: true,
                    va_page,
                    pa_page: pa_base >> 12,
                    domain,
                    ap_bits: ((l2 >> 4) & 0xFF) as u8,
                    is_page: true,
                    is_small_subpage: false,
                    is_large_subpage: true,
                })
            }
            // Small page (4 KiB)
            0b10 => {
                let pa_base = l2 & 0xFFFF_F000;
                Ok(TlbEntry {
                    valid: true,
                    va_page,
                    pa_page: pa_base >> 12,
                    domain,
                    ap_bits: ((l2 >> 4) & 0xFF) as u8,
                    is_page: true,
                    is_small_subpage: true,
                    is_large_subpage: false,
                })
            }
            // Tiny page (1 KiB, valid in fine page tables only)
            0b11 if fine => {
                // Store exact physical address with low 12 bits intact via `is_tiny` path.
                let pa = (l2 & 0xFFFF_FC00) | (vaddr & 0x03FF);
                Ok(TlbEntry {
                    valid: false,
                    va_page,
                    pa_page: pa, // raw PA when valid == false && !is_small_subpage && !is_large_subpage && is_page
                    domain,
                    ap_bits: ((l2 >> 4) & 0b11) as u8,
                    is_page: true,
                    is_small_subpage: false,
                    is_large_subpage: false,
                })
            }
            _ => Err(TranslationFault {
                vaddr,
                access,
                fsr_status: FSR_PAGE_TRANSLATION,
                domain,
            }),
        }
    }

    #[inline]
    fn check_and_finish(
        &self,
        vaddr: u32,
        access: AccessType,
        privileged: bool,
        entry: TlbEntry,
    ) -> Result<u32, TranslationFault> {
        let dom_perm = (self.domain_access >> ((entry.domain as u32) * 2)) & 0b11;
        match dom_perm {
            // No access
            0b00 => {
                return Err(TranslationFault {
                    vaddr,
                    access,
                    fsr_status: if entry.is_page {
                        FSR_PAGE_DOMAIN
                    } else {
                        FSR_SECTION_DOMAIN
                    },
                    domain: entry.domain,
                });
            }
            // Manager: bypass AP permission checks.
            0b11 => {}
            // Client (or reserved 0b10 treated as fault): check AP + S/R bits.
            0b01 => {
                let ap = if entry.is_small_subpage {
                    let sub = ((vaddr >> 10) & 0b11) * 2;
                    (entry.ap_bits >> sub) & 0b11
                } else if entry.is_large_subpage {
                    let sub = ((vaddr >> 14) & 0b11) * 2;
                    (entry.ap_bits >> sub) & 0b11
                } else {
                    entry.ap_bits & 0b11
                };
                if !self.ap_allows(ap, access, privileged) {
                    return Err(TranslationFault {
                        vaddr,
                        access,
                        fsr_status: if entry.is_page {
                            FSR_PAGE_PERMISSION
                        } else {
                            FSR_SECTION_PERMISSION
                        },
                        domain: entry.domain,
                    });
                }
            }
            _ => {
                return Err(TranslationFault {
                    vaddr,
                    access,
                    fsr_status: if entry.is_page {
                        FSR_PAGE_DOMAIN
                    } else {
                        FSR_SECTION_DOMAIN
                    },
                    domain: entry.domain,
                });
            }
        }

        if !entry.valid && entry.is_page && !entry.is_small_subpage && !entry.is_large_subpage {
            // Tiny page: `pa_page` holds the full 32-bit physical address.
            return Ok(entry.pa_page);
        }
        Ok((entry.pa_page << 12) | (vaddr & 0x0FFF))
    }

    #[inline]
    fn ap_allows(&self, ap: u8, access: AccessType, privileged: bool) -> bool {
        let is_write = access == AccessType::Write;
        match ap {
            0b00 => {
                let s = (self.control & (1 << 8)) != 0;
                let r = (self.control & (1 << 9)) != 0;
                match (s, r) {
                    (false, false) => false,
                    (true, false) => privileged && !is_write,
                    (false, true) => !is_write,
                    (true, true) => false,
                }
            }
            0b01 => privileged,
            0b10 => privileged || !is_write,
            _ => true,
        }
    }
}
