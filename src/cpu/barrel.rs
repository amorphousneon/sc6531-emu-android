//! ARMv5TE barrel shifter (immediate shifts, register shifts, and rotated imm12).
//!
//! Carefully preserves every ARM special encoding:
//! - Immediate `LSL #0`: no shift, carry unchanged.
//! - Immediate `LSR #0`: encodes `LSR #32` (result 0, carry = bit 31).
//! - Immediate `ASR #0`: encodes `ASR #32` (result sign-extended, carry = bit 31).
//! - Immediate `ROR #0`: encodes `RRX #1` (carry-in into bit 31, carry = bit 0).
//! - Register shifts: only `rs[7:0]` is used; amount `0` leaves value and carry
//!   unchanged for all four shift types (no `#0 -> 32` or `RRX` remapping).

/// The four ARM barrel shifter operations encoded in bits `[6:5]` (or Thumb ops).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ShiftType {
    Lsl = 0,
    Lsr = 1,
    Asr = 2,
    Ror = 3,
}

impl ShiftType {
    #[inline]
    pub const fn from_bits(bits: u32) -> Self {
        match bits & 0b11 {
            0 => Self::Lsl,
            1 => Self::Lsr,
            2 => Self::Asr,
            _ => Self::Ror,
        }
    }
}

/// Output of the barrel shifter: the shifted operand and the shifter carry-out.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ShiftResult {
    pub value: u32,
    pub carry: bool,
}

/// Shift `value` by a 5-bit immediate amount (`0..=31`).
#[inline]
pub fn shift_imm(value: u32, shift_type: ShiftType, amount: u8, carry_in: bool) -> ShiftResult {
    debug_assert!(amount < 32, "immediate shift amount must be 0..=31");
    let n = (amount & 0x1F) as u32;
    match shift_type {
        ShiftType::Lsl => {
            if n == 0 {
                ShiftResult {
                    value,
                    carry: carry_in,
                }
            } else {
                ShiftResult {
                    value: value << n,
                    carry: ((value >> (32 - n)) & 1) != 0,
                }
            }
        }
        ShiftType::Lsr => {
            if n == 0 {
                // Encodes LSR #32.
                ShiftResult {
                    value: 0,
                    carry: (value >> 31) != 0,
                }
            } else {
                ShiftResult {
                    value: value >> n,
                    carry: ((value >> (n - 1)) & 1) != 0,
                }
            }
        }
        ShiftType::Asr => {
            if n == 0 {
                // Encodes ASR #32.
                let sign = (value >> 31) != 0;
                ShiftResult {
                    value: if sign { u32::MAX } else { 0 },
                    carry: sign,
                }
            } else {
                ShiftResult {
                    value: ((value as i32) >> n) as u32,
                    carry: ((value >> (n - 1)) & 1) != 0,
                }
            }
        }
        ShiftType::Ror => {
            if n == 0 {
                // Encodes RRX #1.
                ShiftResult {
                    value: ((carry_in as u32) << 31) | (value >> 1),
                    carry: (value & 1) != 0,
                }
            } else {
                let res = value.rotate_right(n);
                ShiftResult {
                    value: res,
                    carry: (res >> 31) != 0,
                }
            }
        }
    }
}

/// Shift `value` by a register amount (`rs_val[7:0]`).
#[inline]
pub fn shift_reg(value: u32, shift_type: ShiftType, rs_val: u32, carry_in: bool) -> ShiftResult {
    let n = rs_val & 0xFF;
    if n == 0 {
        return ShiftResult {
            value,
            carry: carry_in,
        };
    }
    match shift_type {
        ShiftType::Lsl => {
            if n < 32 {
                ShiftResult {
                    value: value << n,
                    carry: ((value >> (32 - n)) & 1) != 0,
                }
            } else if n == 32 {
                ShiftResult {
                    value: 0,
                    carry: (value & 1) != 0,
                }
            } else {
                ShiftResult {
                    value: 0,
                    carry: false,
                }
            }
        }
        ShiftType::Lsr => {
            if n < 32 {
                ShiftResult {
                    value: value >> n,
                    carry: ((value >> (n - 1)) & 1) != 0,
                }
            } else if n == 32 {
                ShiftResult {
                    value: 0,
                    carry: (value >> 31) != 0,
                }
            } else {
                ShiftResult {
                    value: 0,
                    carry: false,
                }
            }
        }
        ShiftType::Asr => {
            if n < 32 {
                ShiftResult {
                    value: ((value as i32) >> n) as u32,
                    carry: ((value >> (n - 1)) & 1) != 0,
                }
            } else {
                let sign = (value >> 31) != 0;
                ShiftResult {
                    value: if sign { u32::MAX } else { 0 },
                    carry: sign,
                }
            }
        }
        ShiftType::Ror => {
            let rot = n & 31;
            if rot == 0 {
                // n is a non-zero multiple of 32 (32, 64, ..., 224).
                ShiftResult {
                    value,
                    carry: (value >> 31) != 0,
                }
            } else {
                let res = value.rotate_right(rot);
                ShiftResult {
                    value: res,
                    carry: (res >> 31) != 0,
                }
            }
        }
    }
}

/// Decode an ARM data-processing rotated 8-bit immediate (`rot` is 4 bits,
/// rotated right by `rot * 2`). When `rot == 0`, `carry_out` equals `carry_in`.
#[inline]
pub fn decode_imm12(imm8: u8, rot: u8, carry_in: bool) -> ShiftResult {
    let shift = ((rot & 0x0F) as u32) * 2;
    if shift == 0 {
        ShiftResult {
            value: imm8 as u32,
            carry: carry_in,
        }
    } else {
        let value = (imm8 as u32).rotate_right(shift);
        ShiftResult {
            value,
            carry: (value >> 31) != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imm_lsl_edge_cases() {
        let v = 0xA000_0005u32;
        assert_eq!(
            shift_imm(v, ShiftType::Lsl, 0, false),
            ShiftResult { value: v, carry: false }
        );
        assert_eq!(
            shift_imm(v, ShiftType::Lsl, 0, true),
            ShiftResult { value: v, carry: true }
        );
        assert_eq!(
            shift_imm(v, ShiftType::Lsl, 1, false),
            ShiftResult {
                value: 0x4000_000A,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(v, ShiftType::Lsl, 2, true),
            ShiftResult {
                value: 0x8000_0014,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0x0000_0001, ShiftType::Lsl, 31, false),
            ShiftResult {
                value: 0x8000_0000,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0x0000_0003, ShiftType::Lsl, 31, false),
            ShiftResult {
                value: 0x8000_0000,
                carry: true
            }
        );
    }

    #[test]
    fn imm_lsr_zero_means_32() {
        assert_eq!(
            shift_imm(0x8000_0000, ShiftType::Lsr, 0, false),
            ShiftResult { value: 0, carry: true }
        );
        assert_eq!(
            shift_imm(0x7FFF_FFFF, ShiftType::Lsr, 0, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_imm(0x0000_0003, ShiftType::Lsr, 1, false),
            ShiftResult { value: 1, carry: true }
        );
        assert_eq!(
            shift_imm(0x0000_0002, ShiftType::Lsr, 1, true),
            ShiftResult { value: 1, carry: false }
        );
        assert_eq!(
            shift_imm(0xC000_0000, ShiftType::Lsr, 31, false),
            ShiftResult { value: 1, carry: true }
        );
        assert_eq!(
            shift_imm(0x8000_0000, ShiftType::Lsr, 31, true),
            ShiftResult { value: 1, carry: false }
        );
    }

    #[test]
    fn imm_asr_zero_means_32() {
        assert_eq!(
            shift_imm(0x8000_0000, ShiftType::Asr, 0, false),
            ShiftResult {
                value: 0xFFFF_FFFF,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(0x7FFF_FFFF, ShiftType::Asr, 0, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_imm(0x8000_0001, ShiftType::Asr, 1, false),
            ShiftResult {
                value: 0xC000_0000,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(0x8000_0000, ShiftType::Asr, 31, false),
            ShiftResult {
                value: 0xFFFF_FFFF,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0xC000_0000, ShiftType::Asr, 31, false),
            ShiftResult {
                value: 0xFFFF_FFFF,
                carry: true
            }
        );
    }

    #[test]
    fn imm_ror_zero_means_rrx() {
        assert_eq!(
            shift_imm(0x0000_0003, ShiftType::Ror, 0, true),
            ShiftResult {
                value: 0x8000_0001,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(0x0000_0002, ShiftType::Ror, 0, true),
            ShiftResult {
                value: 0x8000_0001,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0x0000_0003, ShiftType::Ror, 0, false),
            ShiftResult {
                value: 0x0000_0001,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(0x0000_0002, ShiftType::Ror, 0, false),
            ShiftResult {
                value: 0x0000_0001,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0x0000_0001, ShiftType::Ror, 1, false),
            ShiftResult {
                value: 0x8000_0000,
                carry: true
            }
        );
        assert_eq!(
            shift_imm(0x1234_5678, ShiftType::Ror, 8, false),
            ShiftResult {
                value: 0x7812_3456,
                carry: false
            }
        );
        assert_eq!(
            shift_imm(0x8000_0000, ShiftType::Ror, 31, false),
            ShiftResult { value: 1, carry: false }
        );
    }

    #[test]
    fn reg_shifts_zero_and_oversized() {
        let v = 0x8000_0001u32;
        // Amount 0 leaves value and carry unchanged for ALL shift types.
        for ty in [ShiftType::Lsl, ShiftType::Lsr, ShiftType::Asr, ShiftType::Ror] {
            for carry_in in [false, true] {
                assert_eq!(
                    shift_reg(v, ty, 0, carry_in),
                    ShiftResult {
                        value: v,
                        carry: carry_in
                    }
                );
                // Only rs[7:0] is used: 0x100 behaves identically to 0.
                assert_eq!(
                    shift_reg(v, ty, 0x100, carry_in),
                    ShiftResult {
                        value: v,
                        carry: carry_in
                    }
                );
            }
        }

        // LSL == 32 and > 32
        assert_eq!(
            shift_reg(0x0000_0001, ShiftType::Lsl, 32, false),
            ShiftResult { value: 0, carry: true }
        );
        assert_eq!(
            shift_reg(0x0000_0002, ShiftType::Lsl, 32, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_reg(0xFFFF_FFFF, ShiftType::Lsl, 33, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_reg(0xFFFF_FFFF, ShiftType::Lsl, 255, true),
            ShiftResult { value: 0, carry: false }
        );

        // LSR == 32 and > 32
        assert_eq!(
            shift_reg(0x8000_0000, ShiftType::Lsr, 32, false),
            ShiftResult { value: 0, carry: true }
        );
        assert_eq!(
            shift_reg(0x7FFF_FFFF, ShiftType::Lsr, 32, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_reg(0xFFFF_FFFF, ShiftType::Lsr, 33, true),
            ShiftResult { value: 0, carry: false }
        );

        // ASR >= 32
        assert_eq!(
            shift_reg(0x8000_0000, ShiftType::Asr, 32, false),
            ShiftResult {
                value: 0xFFFF_FFFF,
                carry: true
            }
        );
        assert_eq!(
            shift_reg(0x8000_0000, ShiftType::Asr, 255, false),
            ShiftResult {
                value: 0xFFFF_FFFF,
                carry: true
            }
        );
        assert_eq!(
            shift_reg(0x7FFF_FFFF, ShiftType::Asr, 32, true),
            ShiftResult { value: 0, carry: false }
        );
        assert_eq!(
            shift_reg(0x7FFF_FFFF, ShiftType::Asr, 255, true),
            ShiftResult { value: 0, carry: false }
        );

        // ROR multiples of 32 and > 32
        assert_eq!(
            shift_reg(0x8000_0001, ShiftType::Ror, 32, false),
            ShiftResult {
                value: 0x8000_0001,
                carry: true
            }
        );
        assert_eq!(
            shift_reg(0x7FFF_FFFF, ShiftType::Ror, 64, true),
            ShiftResult {
                value: 0x7FFF_FFFF,
                carry: false
            }
        );
        assert_eq!(
            shift_reg(0x0000_0001, ShiftType::Ror, 33, false),
            ShiftResult {
                value: 0x8000_0000,
                carry: true
            }
        );
        assert_eq!(
            shift_reg(0x1234_5678, ShiftType::Ror, 0x108, false),
            ShiftResult {
                value: 0x7812_3456,
                carry: false
            }
        );
    }

    #[test]
    fn imm12_rotation() {
        assert_eq!(
            decode_imm12(0xAB, 0, true),
            ShiftResult {
                value: 0x0000_00AB,
                carry: true
            }
        );
        assert_eq!(
            decode_imm12(0xAB, 0, false),
            ShiftResult {
                value: 0x0000_00AB,
                carry: false
            }
        );
        assert_eq!(
            decode_imm12(0x01, 1, false),
            ShiftResult {
                value: 0x4000_0000,
                carry: false
            }
        );
        assert_eq!(
            decode_imm12(0x02, 1, false),
            ShiftResult {
                value: 0x8000_0000,
                carry: true
            }
        );
        assert_eq!(
            decode_imm12(0xFF, 4, false),
            ShiftResult {
                value: 0xFF00_0000,
                carry: true
            }
        );
    }
}
