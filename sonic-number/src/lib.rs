#![no_std]

#[cfg(test)]
extern crate std;

mod arch;
mod common;
mod decimal;
mod float;
mod lemire;
mod slow;
pub mod swar;
mod table;

use self::{common::BiasedFp, float::RawFloat, table::POWER_OF_FIVE_128};
pub use crate::{arch::simd_str2int, swar::swar_str2int};

const FLOATING_LONGEST_DIGITS: usize = 17;
const FLOATING_LONGEST_DIGITS_F32: usize = 9;
const F64_BITS: u32 = 64;
const F64_SIG_BITS: u32 = 52;
const F64_SIG_FULL_BITS: u32 = 53;
const F64_EXP_BIAS: i32 = 1023;
const F64_SIG_MASK: u64 = 0x000F_FFFF_FFFF_FFFF;

#[derive(Debug)]
pub enum ParserNumber {
    Unsigned(u64),
    /// Always less than zero.
    Signed(i64),
    /// Always finite.
    Float(f64),
}

#[derive(Debug)]
pub enum Error {
    InvalidNumber,
    FloatMustBeFinite,
}

#[inline(always)]
fn signed_zero(negative: bool) -> ParserNumber {
    ParserNumber::Float(f64::from_bits((negative as u64) << 63))
}

// Checked macros (with bounds check — safe for any buffer)
macro_rules! match_digit {
    ($data:expr, $i:expr, $pattern:pat) => {
        $i < $data.len() && matches!($data[$i], $pattern)
    };
}
macro_rules! is_digit {
    ($data:expr, $i:expr) => {
        $i < $data.len() && $data[$i].is_ascii_digit()
    };
}
macro_rules! digit {
    ($data:expr, $i:expr) => {
        ($data[$i] - b'0') as u64
    };
}
macro_rules! check_digit {
    ($data:expr, $i:expr) => {
        if !($i < $data.len() && $data[$i].is_ascii_digit()) {
            return Err(Error::InvalidNumber);
        }
    };
}

// Unchecked macros (no bounds check — requires >=64 bytes padding after data)
macro_rules! match_digit_u {
    ($data:expr, $i:expr, $pattern:pat) => {
        matches!(unsafe { *$data.get_unchecked($i) }, $pattern)
    };
}
macro_rules! is_digit_u {
    ($data:expr, $i:expr) => {
        unsafe { *$data.get_unchecked($i) }.is_ascii_digit()
    };
}
macro_rules! digit_u {
    ($data:expr, $i:expr) => {
        (unsafe { *$data.get_unchecked($i) } - b'0') as u64
    };
}
macro_rules! check_digit_u {
    ($data:expr, $i:expr) => {
        if !(unsafe { *$data.get_unchecked($i) }.is_ascii_digit()) {
            return Err(Error::InvalidNumber);
        }
    };
}

#[inline(always)]
fn parse_exponent(data: &[u8], index: &mut usize, base: i64) -> Result<i64, Error> {
    let negative = match data.get(*index) {
        Some(b'+') => {
            *index += 1;
            false
        }
        Some(b'-') => {
            *index += 1;
            true
        }
        _ => false,
    };
    check_digit!(data, *index);

    let mut magnitude = 0i64;
    while is_digit!(data, *index) {
        if magnitude >= 1000 {
            return Ok(parse_long_exponent(
                data,
                index,
                base,
                negative,
                magnitude as u64,
            ));
        }
        magnitude = magnitude * 10 + digit!(data, *index) as i64;
        *index += 1;
    }
    Ok(base.saturating_add(if negative { -magnitude } else { magnitude }))
}

// The decimal point can move by the length of the entire input. Preserve the
// explicit exponent until it has cancelled that displacement.
#[cold]
fn parse_long_exponent(
    data: &[u8],
    index: &mut usize,
    base: i64,
    negative: bool,
    mut magnitude: u64,
) -> i64 {
    while is_digit!(data, *index) {
        if magnitude >= 1_000_000_000_000_000_000 {
            // Another digit gives at least 10^19, beyond any slice length.
            while is_digit!(data, *index) {
                *index += 1;
            }
            return if negative { i64::MIN } else { i64::MAX };
        }
        magnitude = magnitude * 10 + digit!(data, *index);
        *index += 1;
    }
    // A 19-digit magnitude can exceed i64::MAX yet still cancel the base.
    let signed = if negative {
        -(magnitude as i128)
    } else {
        magnitude as i128
    };
    (base as i128 + signed).clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

const POW10_UINT: [u64; 18] = [
    1,
    10,
    100,
    1000,
    10000,
    100000,
    1000000,
    10000000,
    100000000,
    1000000000,
    10000000000,
    100000000000,
    1000000000000,
    10000000000000,
    100000000000000,
    1000000000000000,
    10000000000000000,
    100000000000000000,
];

// parse at most 16 digits for fraction, record the exponent.
// because we calcaute at least the first significant digit when both normal or subnormal float
// points
#[inline(always)]
fn parse_number_fraction(
    data: &[u8],
    index: &mut usize,
    significant: &mut u64,
    exponent: &mut i64,
    need: isize,
    dot_pos: usize,
) -> Result<bool, Error> {
    debug_assert!(need < FLOATING_LONGEST_DIGITS as isize);

    // Use SWAR (integer pipeline) instead of SSE simd_str2int (FP pipeline).
    // On AMD Zen, SSE maddubs/madd go through FP ports causing ALU saturation.
    // Two-step SWAR: 8-digit batch + tolerant SWAR for remaining 1-8 digits,
    // eliminating the scalar while-loop tail for float-heavy workloads.
    //
    // Note: `significant` may wrap on u64 overflow when the integer part has many
    // digits. This is harmless — wrapping makes the fast path in `parse_float` fail,
    // which falls back to `slow::parse_long_mantissa(raw_num)` for a correct result.
    if need > 0 {
        let need = need as usize;
        unsafe {
            let c = data.get_unchecked(*index..);
            if need >= 8 && c.len() >= 8 && swar::is_eight_digits(c) {
                let first8 = swar::parse_eight_digits(c) as u64;
                let remaining = need - 8;
                if remaining >= 8 && c.len() >= 16 && swar::is_eight_digits(&c[8..]) {
                    let second8 = swar::parse_eight_digits(&c[8..]) as u64;
                    *significant = *significant * POW10_UINT[16] + first8 * 100_000_000 + second8;
                    *index += 16;
                } else if remaining > 0 && c.len() >= 16 {
                    // Tolerant SWAR for remaining 1-8 digits (no scalar loop)
                    let (mut tail_val, tail_n) = swar::parse_digits_tolerant(&c[8..]);
                    let tail_n = if tail_n > remaining {
                        // Parsed more digits than needed — drop the excess trailing digits.
                        tail_val /= POW10_UINT[tail_n - remaining];
                        remaining
                    } else {
                        tail_n
                    };
                    let total = 8 + tail_n;
                    *significant =
                        *significant * POW10_UINT[total] + first8 * POW10_UINT[tail_n] + tail_val;
                    *index += total;
                } else {
                    // c.len() < 16: not enough bytes for tolerant SWAR on tail.
                    // Parse first 8 digits via SWAR, then scalar tail for remaining.
                    *significant = *significant * POW10_UINT[8] + first8;
                    *index += 8;
                    let mut rem = remaining;
                    while rem > 0 && is_digit!(data, *index) {
                        *significant = *significant * 10 + digit!(data, *index);
                        *index += 1;
                        rem -= 1;
                    }
                }
            } else {
                let (frac, ndigits) = swar::swar_str2int(c, need);
                *significant = *significant * POW10_UINT[ndigits] + frac;
                *index += ndigits;
            }
        }
    }

    *exponent -= (*index - dot_pos) as i64;
    let mut trunc = false;
    while is_digit!(data, *index) {
        trunc = true;
        *index += 1;
    }

    if match_digit!(data, *index, b'e' | b'E') {
        *index += 1;
        *exponent = parse_exponent(data, index, *exponent)?;
    }
    Ok(trunc)
}

#[inline(always)]
pub fn parse_number(data: &[u8], index: &mut usize, negative: bool) -> Result<ParserNumber, Error> {
    let mut significant: u64;
    let mut exponent: i64 = 0;
    let mut trunc = false;
    // Checked slice: validates *index <= data.len() (panics otherwise).
    // This bounds guarantee is relied upon by the unchecked slice at the SWAR branch below.
    let raw_num = &data[*index..];

    if match_digit!(data, *index, b'0') {
        *index += 1;

        if is_digit!(data, *index) {
            return Err(Error::InvalidNumber);
        }

        if *index >= data.len() || !matches!(data[*index], b'.' | b'e' | b'E') {
            // view -0 as float number
            if negative {
                return Ok(ParserNumber::Float(-0.0));
            }
            return Ok(ParserNumber::Unsigned(0));
        }

        // deal with 0e123 or 0.000e123
        match data[*index] {
            b'.' => {
                *index += 1;
                let dot_pos = *index;
                check_digit!(data, *index);
                while match_digit!(data, *index, b'0') {
                    *index += 1;
                }
                // special case: 0.000e123
                if match_digit!(data, *index, b'e' | b'E') {
                    *index += 1;
                    if match_digit!(data, *index, b'-' | b'+') {
                        *index += 1;
                    }
                    check_digit!(data, *index);
                    while is_digit!(data, *index) {
                        *index += 1;
                    }
                    return Ok(signed_zero(negative));
                }

                // we calculate the first digit here for two reasons:
                // 1. fastpath for small float number
                // 2. we only need parse at most 16 digits in parse_number_fraction
                // and it is friendly for simd
                if !is_digit!(data, *index) {
                    return Ok(signed_zero(negative));
                }

                significant = digit!(data, *index);
                *index += 1;

                if is_digit!(data, *index) {
                    let need = FLOATING_LONGEST_DIGITS as isize - 1;
                    trunc = parse_number_fraction(
                        data,
                        index,
                        &mut significant,
                        &mut exponent,
                        need,
                        dot_pos,
                    )?;
                } else {
                    exponent -= (*index - dot_pos) as i64;
                    if match_digit!(data, *index, b'e' | b'E') {
                        *index += 1;
                        exponent = parse_exponent(data, index, exponent)?;
                    }
                }
            }
            b'e' | b'E' => {
                *index += 1;
                if match_digit!(data, *index, b'-' | b'+') {
                    *index += 1;
                }
                check_digit!(data, *index);
                while is_digit!(data, *index) {
                    *index += 1;
                }
                return Ok(signed_zero(negative));
            }
            _ => unreachable!("unreachable branch in parse_number_unchecked"),
        }
    } else {
        // SWAR-optimized integer digit parsing.
        let digit_start = *index;
        // Safety: *index <= data.len() is guaranteed by the checked slice `&data[*index..]`
        // above (line 223), which would have panicked on out-of-bounds.
        let remaining = unsafe { data.get_unchecked(*index..) };

        let digits_cnt;
        if remaining.len() >= 8 && swar::is_eight_digits(remaining) {
            // SWAR path: first 8 bytes are all digits.
            significant = swar::parse_eight_digits(remaining) as u64;
            *index += 8;

            // Try second 8-digit batch
            if data.len() - *index >= 8 && swar::is_eight_digits(&data[*index..]) {
                significant =
                    significant * 100_000_000 + swar::parse_eight_digits(&data[*index..]) as u64;
                *index += 8;
            }

            // Scalar tail for remaining digits (at most 3 more to stay within u64)
            while (*index - digit_start) < 19 && is_digit!(data, *index) {
                significant = significant * 10 + digit!(data, *index);
                *index += 1;
            }
            digits_cnt = *index - digit_start;

            // Handle overflow digits beyond 19
            while is_digit!(data, *index) {
                exponent = exponent.saturating_add(1);
                *index += 1;
                trunc = true;
            }
        } else {
            // Scalar path: fewer than 8 leading digits or short input.
            // Includes single-digit fast path — if only one digit and not followed
            // by '.', 'e', 'E', return immediately without further checks.
            if !is_digit!(data, *index) {
                return Err(Error::InvalidNumber);
            }
            significant = digit!(data, *index);
            *index += 1;

            if is_digit!(data, *index) {
                // 2-7 digits: continue scalar loop
                while is_digit!(data, *index) {
                    significant = significant * 10 + digit!(data, *index);
                    *index += 1;
                }
                digits_cnt = *index - digit_start;
            } else if !match_digit!(data, *index, b'.' | b'e' | b'E') {
                // Single digit integer — fast return
                if negative {
                    return Ok(ParserNumber::Signed(-(significant as i64)));
                }
                return Ok(ParserNumber::Unsigned(significant));
            } else {
                digits_cnt = 1;
            }
        }
        if match_digit!(data, *index, b'e' | b'E') {
            // parse exponent
            *index += 1;
            exponent = parse_exponent(data, index, exponent)?;
        } else if match_digit!(data, *index, b'.') {
            *index += 1;
            check_digit!(data, *index);
            let dot_pos = *index;

            if digits_cnt < 8 {
                // Short integer part — continue scalar accumulation into fraction.
                // Avoids SIMD setup + POW10 table multiplication overhead.
                // yyjson uses this approach: sig = sig*10+digit continuously.
                let mut need = FLOATING_LONGEST_DIGITS as isize - digits_cnt as isize;
                while need > 0 && is_digit!(data, *index) {
                    significant = significant * 10 + digit!(data, *index);
                    *index += 1;
                    need -= 1;
                }
                exponent -= (*index - dot_pos) as i64;
                while is_digit!(data, *index) {
                    trunc = true;
                    *index += 1;
                }
                if match_digit!(data, *index, b'e' | b'E') {
                    *index += 1;
                    exponent = parse_exponent(data, index, exponent)?;
                }
            } else {
                // Long integer part — use SIMD fraction parsing
                let need = FLOATING_LONGEST_DIGITS as isize - digits_cnt as isize;
                trunc = parse_number_fraction(
                    data,
                    index,
                    &mut significant,
                    &mut exponent,
                    need,
                    dot_pos,
                )?;
            }
        } else {
            // parse integer, all parse has finished.
            if exponent == 0 {
                if negative {
                    if significant > (1u64 << 63) {
                        return Ok(ParserNumber::Float(-(significant as f64)));
                    } else {
                        // if significant is 0x8000_0000_0000_0000, it will overflow here.
                        // so, we must use wrapping_sub here.
                        return Ok(ParserNumber::Signed(0_i64.wrapping_sub(significant as i64)));
                    }
                } else {
                    return Ok(ParserNumber::Unsigned(significant));
                }
            } else if exponent == 1 {
                // now we get 20 digits, it maybe overflow for uint64
                let last = digit!(data, *index - 1);
                let (out, ov0) = significant.overflowing_mul(10);
                let (out, ov1) = out.overflowing_add(last);
                if !ov0 && !ov1 {
                    // negative must be overflow here.
                    significant = out;
                    if negative {
                        return Ok(ParserNumber::Float(-(significant as f64)));
                    } else {
                        return Ok(ParserNumber::Unsigned(significant));
                    }
                }
            }
            trunc = true;
        }
    }

    // raw_num is pass-through for fallback parsing logic
    parse_float(significant, exponent, negative, trunc, raw_num)
}

#[allow(unused_assignments)]
#[inline(always)]
pub fn parse_float32(data: &[u8], index: &mut usize, negative: bool) -> Result<f32, Error> {
    let mut significant: u64 = 0;
    let mut exponent: i64 = 0;
    let mut trunc = false;
    let raw_num = &data[*index..];

    if match_digit!(data, *index, b'0') {
        *index += 1;

        if is_digit!(data, *index) {
            return Err(Error::InvalidNumber);
        }

        if *index >= data.len() || !matches!(data[*index], b'.' | b'e' | b'E') {
            let zero = 0.0f32;
            return Ok(if negative { -zero } else { zero });
        }

        match data[*index] {
            b'.' => {
                *index += 1;
                let dot_pos = *index;
                check_digit!(data, *index);
                while match_digit!(data, *index, b'0') {
                    *index += 1;
                }

                if match_digit!(data, *index, b'e' | b'E') {
                    *index += 1;
                    if match_digit!(data, *index, b'-' | b'+') {
                        *index += 1;
                    }
                    check_digit!(data, *index);
                    while is_digit!(data, *index) {
                        *index += 1;
                    }
                    let zero = 0.0f32;
                    return Ok(if negative { -zero } else { zero });
                }

                if !is_digit!(data, *index) {
                    let zero = 0.0f32;
                    return Ok(if negative { -zero } else { zero });
                }

                significant = digit!(data, *index);
                *index += 1;

                if is_digit!(data, *index) {
                    let need = FLOATING_LONGEST_DIGITS_F32 as isize - 1;
                    trunc = parse_number_fraction(
                        data,
                        index,
                        &mut significant,
                        &mut exponent,
                        need,
                        dot_pos,
                    )?;
                } else {
                    exponent -= (*index - dot_pos) as i64;
                    if match_digit!(data, *index, b'e' | b'E') {
                        *index += 1;
                        exponent = parse_exponent(data, index, exponent)?;
                    }
                }
            }
            b'e' | b'E' => {
                *index += 1;
                if match_digit!(data, *index, b'-' | b'+') {
                    *index += 1;
                }
                check_digit!(data, *index);
                while is_digit!(data, *index) {
                    *index += 1;
                }
                let zero = 0.0f32;
                return Ok(if negative { -zero } else { zero });
            }
            _ => unreachable!("unreachable branch in parse_float32"),
        }
    } else {
        let digit_start = *index;
        let remaining = unsafe { data.get_unchecked(*index..) };

        let digits_cnt;
        if remaining.len() >= 8 && swar::is_eight_digits(remaining) {
            significant = swar::parse_eight_digits(remaining) as u64;
            *index += 8;

            if data.len() - *index >= 8 && swar::is_eight_digits(&data[*index..]) {
                significant =
                    significant * 100_000_000 + swar::parse_eight_digits(&data[*index..]) as u64;
                *index += 8;
            }

            while (*index - digit_start) < 19 && is_digit!(data, *index) {
                significant = significant * 10 + digit!(data, *index);
                *index += 1;
            }
            digits_cnt = *index - digit_start;

            while is_digit!(data, *index) {
                exponent = exponent.saturating_add(1);
                *index += 1;
                trunc = true;
            }
        } else {
            if !is_digit!(data, *index) {
                return Err(Error::InvalidNumber);
            }
            significant = digit!(data, *index);
            *index += 1;

            if is_digit!(data, *index) {
                while is_digit!(data, *index) {
                    significant = significant * 10 + digit!(data, *index);
                    *index += 1;
                }
                digits_cnt = *index - digit_start;
            } else if !match_digit!(data, *index, b'.' | b'e' | b'E') {
                let mut float = significant as f32;
                if negative {
                    float = -float;
                }
                return Ok(float);
            } else {
                digits_cnt = 1;
            }
        }

        if match_digit!(data, *index, b'e' | b'E') {
            *index += 1;
            exponent = parse_exponent(data, index, exponent)?;
        } else if match_digit!(data, *index, b'.') {
            *index += 1;
            check_digit!(data, *index);
            let dot_pos = *index;

            if digits_cnt < 8 {
                let mut need = FLOATING_LONGEST_DIGITS_F32 as isize - digits_cnt as isize;
                while need > 0 && is_digit!(data, *index) {
                    significant = significant * 10 + digit!(data, *index);
                    *index += 1;
                    need -= 1;
                }
                exponent -= (*index - dot_pos) as i64;
                while is_digit!(data, *index) {
                    trunc = true;
                    *index += 1;
                }
                if match_digit!(data, *index, b'e' | b'E') {
                    *index += 1;
                    exponent = parse_exponent(data, index, exponent)?;
                }
            } else {
                let need = FLOATING_LONGEST_DIGITS_F32 as isize - digits_cnt as isize;
                trunc = parse_number_fraction(
                    data,
                    index,
                    &mut significant,
                    &mut exponent,
                    need,
                    dot_pos,
                )?;
            }
        } else {
            if exponent == 0 {
                let mut float = significant as f32;
                if negative {
                    float = -float;
                }
                return Ok(float);
            } else if exponent == 1 {
                let last = digit!(data, *index - 1);
                let (out, ov0) = significant.overflowing_mul(10);
                let (out, ov1) = out.overflowing_add(last);
                if !ov0 && !ov1 {
                    significant = out;
                    let mut float = significant as f32;
                    if negative {
                        float = -float;
                    }
                    return Ok(float);
                }
            }
            trunc = true;
        }
    }

    parse_float_generic::<f32>(significant, exponent, negative, trunc, raw_num)
}

/// Unchecked version — caller must ensure data has >=64 bytes padding.
#[inline(always)]
pub unsafe fn parse_number_unchecked(
    data: &[u8],
    index: &mut usize,
    negative: bool,
) -> Result<ParserNumber, Error> {
    let mut significant: u64;
    let mut exponent: i64 = 0;
    let mut trunc = false;
    let raw_num = unsafe { data.get_unchecked(*index..) };

    if match_digit_u!(data, *index, b'0') {
        *index += 1;

        if is_digit_u!(data, *index) {
            return Err(Error::InvalidNumber);
        }

        if !match_digit_u!(data, *index, b'.' | b'e' | b'E') {
            // view -0 as float number
            if negative {
                return Ok(ParserNumber::Float(-0.0));
            }
            return Ok(ParserNumber::Unsigned(0));
        }

        // deal with 0e123 or 0.000e123
        match data[*index] {
            b'.' => {
                *index += 1;
                let dot_pos = *index;
                check_digit_u!(data, *index);
                while match_digit_u!(data, *index, b'0') {
                    *index += 1;
                }
                // special case: 0.000e123
                if match_digit_u!(data, *index, b'e' | b'E') {
                    *index += 1;
                    if match_digit_u!(data, *index, b'-' | b'+') {
                        *index += 1;
                    }
                    check_digit_u!(data, *index);
                    while is_digit_u!(data, *index) {
                        *index += 1;
                    }
                    return Ok(signed_zero(negative));
                }

                // we calculate the first digit here for two reasons:
                // 1. fastpath for small float number
                // 2. we only need parse at most 16 digits in parse_number_fraction
                // and it is friendly for simd
                if !is_digit_u!(data, *index) {
                    return Ok(signed_zero(negative));
                }

                significant = digit_u!(data, *index);
                *index += 1;

                if is_digit_u!(data, *index) {
                    let need = FLOATING_LONGEST_DIGITS as isize - 1;
                    trunc = parse_number_fraction(
                        data,
                        index,
                        &mut significant,
                        &mut exponent,
                        need,
                        dot_pos,
                    )?;
                } else {
                    exponent -= (*index - dot_pos) as i64;
                    if match_digit_u!(data, *index, b'e' | b'E') {
                        *index += 1;
                        exponent = parse_exponent(data, index, exponent)?;
                    }
                }
            }
            b'e' | b'E' => {
                *index += 1;
                if match_digit_u!(data, *index, b'-' | b'+') {
                    *index += 1;
                }
                check_digit_u!(data, *index);
                while is_digit_u!(data, *index) {
                    *index += 1;
                }
                return Ok(signed_zero(negative));
            }
            _ => unreachable!("unreachable branch in parse_number_unchecked"),
        }
    } else {
        // SWAR-optimized integer digit parsing.
        let digit_start = *index;
        let remaining = unsafe { data.get_unchecked(*index..) };

        let digits_cnt;
        if remaining.len() >= 8 && swar::is_eight_digits(remaining) {
            // SWAR path: first 8 bytes are all digits.
            significant = swar::parse_eight_digits(remaining) as u64;
            *index += 8;

            // Try second 8-digit batch
            if data.len() - *index >= 8
                && swar::is_eight_digits(unsafe { data.get_unchecked(*index..) })
            {
                significant = significant * 100_000_000
                    + swar::parse_eight_digits(unsafe { data.get_unchecked(*index..) }) as u64;
                *index += 8;
            }

            // Scalar tail for remaining digits (at most 3 more to stay within u64)
            while (*index - digit_start) < 19 && is_digit_u!(data, *index) {
                significant = significant * 10 + digit_u!(data, *index);
                *index += 1;
            }
            digits_cnt = *index - digit_start;

            // Handle overflow digits beyond 19
            while is_digit_u!(data, *index) {
                exponent = exponent.saturating_add(1);
                *index += 1;
                trunc = true;
            }
        } else {
            // Scalar path: fewer than 8 leading digits or short input.
            // Includes single-digit fast path — if only one digit and not followed
            // by '.', 'e', 'E', return immediately without further checks.
            if !is_digit_u!(data, *index) {
                return Err(Error::InvalidNumber);
            }
            significant = digit_u!(data, *index);
            *index += 1;

            if is_digit_u!(data, *index) {
                // 2-7 digits: continue scalar loop
                while is_digit_u!(data, *index) {
                    significant = significant * 10 + digit_u!(data, *index);
                    *index += 1;
                }
                digits_cnt = *index - digit_start;
            } else if !match_digit_u!(data, *index, b'.' | b'e' | b'E') {
                // Single digit integer — fast return
                if negative {
                    return Ok(ParserNumber::Signed(-(significant as i64)));
                }
                return Ok(ParserNumber::Unsigned(significant));
            } else {
                digits_cnt = 1;
            }
        }
        if match_digit_u!(data, *index, b'e' | b'E') {
            // parse exponent
            *index += 1;
            exponent = parse_exponent(data, index, exponent)?;
        } else if match_digit_u!(data, *index, b'.') {
            *index += 1;
            check_digit_u!(data, *index);
            let dot_pos = *index;

            // parse fraction
            let need = FLOATING_LONGEST_DIGITS as isize - digits_cnt as isize;
            trunc =
                parse_number_fraction(data, index, &mut significant, &mut exponent, need, dot_pos)?;
        } else {
            // parse integer, all parse has finished.
            if exponent == 0 {
                if negative {
                    if significant > (1u64 << 63) {
                        return Ok(ParserNumber::Float(-(significant as f64)));
                    } else {
                        // if significant is 0x8000_0000_0000_0000, it will overflow here.
                        // so, we must use wrapping_sub here.
                        return Ok(ParserNumber::Signed(0_i64.wrapping_sub(significant as i64)));
                    }
                } else {
                    return Ok(ParserNumber::Unsigned(significant));
                }
            } else if exponent == 1 {
                // now we get 20 digits, it maybe overflow for uint64
                let last = digit_u!(data, *index - 1);
                let (out, ov0) = significant.overflowing_mul(10);
                let (out, ov1) = out.overflowing_add(last);
                if !ov0 && !ov1 {
                    // negative must be overflow here.
                    significant = out;
                    if negative {
                        return Ok(ParserNumber::Float(-(significant as f64)));
                    } else {
                        return Ok(ParserNumber::Unsigned(significant));
                    }
                }
            }
            trunc = true;
        }
    }

    // raw_num is pass-through for fallback parsing logic
    parse_float(significant, exponent, negative, trunc, raw_num)
}

#[inline(always)]
fn parse_float(
    significant: u64,
    exponent: i64,
    negative: bool,
    trunc: bool,
    raw_num: &[u8],
) -> Result<ParserNumber, Error> {
    // parse double fast
    if significant < (1u64 << F64_SIG_FULL_BITS) && (-22..=(22 + 15)).contains(&exponent) {
        if let Some(mut float) = parse_float_fast(exponent as i32, significant) {
            if negative {
                float = -float;
            }
            return Ok(ParserNumber::Float(float));
        }
    }

    if !trunc && exponent > (-308 + 1) && exponent < (308 - 20) {
        if let Some(raw) = parse_floating_normal_fast(exponent as i32, significant) {
            let mut float = f64::from_u64_bits(raw);
            if negative {
                float = -float;
            }
            return Ok(ParserNumber::Float(float));
        }
    }

    // If significant digits were truncated, then we can have rounding error
    // only if `mantissa + 1` produces a different result. We also avoid
    // redundantly using the Eisel-Lemire algorithm if it was unable to
    // correctly round on the first pass.
    let mut fp = lemire::compute_float::<f64>(exponent, significant);
    if trunc && fp.e >= 0 && fp != lemire::compute_float::<f64>(exponent, significant + 1) {
        fp.e = -1;
    }

    // Unable to correctly round the float using the Eisel-Lemire algorithm.
    // Fallback to a slower, but always correct algorithm.
    if fp.e < 0 {
        fp = slow::parse_long_mantissa::<f64>(raw_num);
    }

    let mut float = biased_fp_to_float::<f64>(fp);
    if negative {
        float = -float;
    }

    // check inf for float
    if float.is_infinite() {
        return Err(Error::FloatMustBeFinite);
    }
    Ok(ParserNumber::Float(float))
}

#[inline(always)]
fn parse_float_generic<T: RawFloat>(
    significant: u64,
    exponent: i64,
    negative: bool,
    trunc: bool,
    raw_num: &[u8],
) -> Result<T, Error> {
    if let Some(mut float) = parse_float_fast_generic::<T>(exponent, significant) {
        if negative {
            float = -float;
        }
        return Ok(float);
    }

    let mut fp = lemire::compute_float::<T>(exponent, significant);
    if trunc && fp.e >= 0 && fp != lemire::compute_float::<T>(exponent, significant + 1) {
        fp.e = -1;
    }

    if fp.e < 0 {
        fp = slow::parse_long_mantissa::<T>(raw_num);
    }

    let mut float = biased_fp_to_float::<T>(fp);
    if negative {
        float = -float;
    }

    if matches!(float.classify(), core::num::FpCategory::Infinite) {
        return Err(Error::FloatMustBeFinite);
    }
    Ok(float)
}

// This function is modified from yyjson
#[inline(always)]
fn parse_floating_normal_fast(exp10: i32, man: u64) -> Option<u64> {
    let (mut hi, lo, hi2, add, bits);
    let mut exp2: i32;
    let mut exact = false;
    let idx = exp10 + 342;
    let sig2_ext = POWER_OF_FIVE_128[idx as usize].1;
    let sig2 = POWER_OF_FIVE_128[idx as usize].0;

    let mut lz = man.leading_zeros();
    let sig1 = man << lz;
    exp2 = ((217706 * exp10 - 4128768) >> 16) - lz as i32;

    (lo, hi) = lemire::full_multiplication(sig1, sig2);

    bits = hi & ((1u64 << (64 - 54 - 1)) - 1);
    if bits.wrapping_sub(1) < ((1u64 << (64 - 54 - 1)) - 2) {
        exact = true;
    } else {
        (_, hi2) = lemire::full_multiplication(sig1, sig2_ext);
        // not need warring overflow here
        add = lo.wrapping_add(hi2);
        if add.wrapping_add(1) > 1u64 {
            let carry = add < lo || add < hi2;
            hi += carry as u64;
            exact = true;
        }
    }

    if exact {
        lz = if hi < (1u64 << 63) { 1 } else { 0 };
        hi <<= lz;
        exp2 -= lz as i32;
        exp2 += 64;

        let round_up = (hi & (1u64 << (64 - 54))) > 0;
        hi = hi.wrapping_add(if round_up { 1u64 << (64 - 54) } else { 0 });

        if hi < (1u64 << (64 - 54)) {
            hi = 1u64 << 63;
            exp2 += 1;
        }

        hi >>= F64_BITS - F64_SIG_FULL_BITS;
        exp2 += F64_BITS as i32 - F64_SIG_FULL_BITS as i32 + F64_SIG_BITS as i32;
        exp2 += F64_EXP_BIAS;
        let raw = ((exp2 as u64) << F64_SIG_BITS) | (hi & F64_SIG_MASK);
        return Some(raw);
    }
    None
}

#[inline(always)]
/// Converts a `BiasedFp` to the closest machine float type.
fn biased_fp_to_float<T: RawFloat>(x: BiasedFp) -> T {
    let mut word = x.f;
    word |= (x.e as u64) << T::MANTISSA_EXPLICIT_BITS;
    T::from_u64_bits(word)
}

#[inline(always)]
fn parse_float_fast_generic<T: RawFloat>(mut exp10: i64, mut significant: u64) -> Option<T> {
    if significant > T::MAX_MANTISSA_FAST_PATH {
        return None;
    }

    if exp10 < T::MIN_EXPONENT_FAST_PATH || exp10 > T::MAX_EXPONENT_DISGUISED_FAST_PATH {
        return None;
    }

    if exp10 > T::MAX_EXPONENT_FAST_PATH {
        let shift = (exp10 - T::MAX_EXPONENT_FAST_PATH) as usize;
        let pow10 = *POW10_UINT.get(shift)?;
        significant = significant.checked_mul(pow10)?;
        if significant > T::MAX_MANTISSA_FAST_PATH {
            return None;
        }
        exp10 = T::MAX_EXPONENT_FAST_PATH;
    }

    let mut float = T::from_u64(significant);
    if exp10 > 0 {
        float = float * T::pow10_fast_path(exp10 as usize);
    } else if exp10 < 0 {
        float = float / T::pow10_fast_path((-exp10) as usize);
    }
    Some(float)
}

#[inline(always)]
fn parse_float_fast(exp10: i32, significant: u64) -> Option<f64> {
    let mut d = significant as f64;
    if exp10 > 0 {
        if exp10 > 22 {
            d *= POW10_FLOAT[exp10 as usize - 22];
            if (-1e15..=1e15).contains(&d) {
                Some(d * POW10_FLOAT[22])
            } else {
                None
            }
        } else {
            Some(d * POW10_FLOAT[exp10 as usize])
        }
    } else {
        Some(d / POW10_FLOAT[(-exp10) as usize])
    }
}

const POW10_FLOAT: [f64; 23] = [
    /* <= the connvertion to double is not exact when less than 1 => */ 1e-000, 1e+001,
    1e+002, 1e+003, 1e+004, 1e+005, 1e+006, 1e+007, 1e+008, 1e+009, 1e+010, 1e+011, 1e+012, 1e+013,
    1e+014, 1e+015, 1e+016, 1e+017, 1e+018, 1e+019, 1e+020, 1e+021,
    1e+022, /* <= the connvertion to double is not exact when larger,  => */
];

#[cfg(test)]
mod test {
    use crate::{parse_float32, parse_number, ParserNumber};

    #[test]
    fn exponent_extremes_and_consumption() {
        for (text, base, want) in [
            ("0000010000", -10000, 0),
            ("-10000", 10000, 0),
            ("9223372036854775808", -i64::MAX, 1),
            ("-9223372036854775808", i64::MAX, -1),
            ("+999999999999999999999999", 0, i64::MAX),
            ("-999999999999999999999999", 0, i64::MIN),
        ] {
            let mut i = 0;
            let input = std::format!("{text},");
            assert_eq!(
                super::parse_exponent(input.as_bytes(), &mut i, base).unwrap(),
                want
            );
            assert_eq!(i, text.len());
        }
        for text in ["", "+", "-", "x", "+,"] {
            assert!(super::parse_exponent(text.as_bytes(), &mut 0, 0).is_err());
        }
    }

    #[test]
    fn padded_and_checked_zero_and_cancellation() {
        for (text, expected) in [
            (std::string::String::from("0"), -0.0f64),
            (std::string::String::from("0.0"), -0.0),
            (std::string::String::from("0e10"), -0.0),
            (std::string::String::from("0.00e-10"), -0.0),
            (std::format!("0.{}1e10000", "0".repeat(9999)), -1.0),
            (std::format!("1{}e-10000", "0".repeat(10000)), -1.0),
        ] {
            let mut padded = text.as_bytes().to_vec();
            padded.extend([b' '; 64]);
            for unchecked in [false, true] {
                let mut i = 0;
                let result = if unchecked {
                    // SAFETY: the number is followed by 64 readable spaces.
                    unsafe { super::parse_number_unchecked(&padded, &mut i, true) }
                } else {
                    parse_number(text.as_bytes(), &mut i, true)
                };
                assert!(
                    matches!(result, Ok(ParserNumber::Float(x)) if x.to_bits() == expected.to_bits())
                );
                assert_eq!(i, text.len());
            }
        }
    }

    fn test_parse_ok(input: &str, expect: f64) {
        assert_eq!(input.parse::<f64>().unwrap(), expect);

        let mut data = input.as_bytes().to_vec();
        data.push(b' ');
        let mut index = 0;
        let num = parse_number(&data, &mut index, false).unwrap();
        assert!(
            matches!(num, ParserNumber::Float(f) if f == expect),
            "parsed is {:?} failed num is {}",
            num,
            input
        );
        assert_eq!(data[index], b' ', "failed num is {}", input);
    }

    fn test_parse_int_ok(input: &str, expected: u64) {
        let mut data = input.as_bytes().to_vec();
        data.push(b' ');
        let mut index = 0;
        let num = parse_number(&data, &mut index, false).unwrap();
        assert!(
            matches!(num, ParserNumber::Unsigned(v) if v == expected),
            "input {} parsed as {:?}, expected Unsigned({})",
            input,
            num,
            expected
        );
        assert_eq!(data[index], b' ', "trailing byte for {}", input);
    }

    fn test_parse_f32_ok(input: &str, expect: f32) {
        assert_eq!(input.parse::<f32>().unwrap().to_bits(), expect.to_bits());

        let mut data = input.as_bytes().to_vec();
        data.push(b' ');
        let mut index = if input.starts_with('-') { 1 } else { 0 };
        let num = parse_float32(&data, &mut index, input.starts_with('-')).unwrap();
        assert_eq!(
            num.to_bits(),
            expect.to_bits(),
            "parsed is {:?} failed num is {}",
            num,
            input
        );
        assert_eq!(data[index], b' ', "failed num is {}", input);
    }

    fn test_parse_f32_finite_err(input: &str) {
        let mut data = input.as_bytes().to_vec();
        data.push(b' ');
        let mut index = if input.starts_with('-') { 1 } else { 0 };
        let err = parse_float32(&data, &mut index, input.starts_with('-')).unwrap_err();
        assert!(
            matches!(err, crate::Error::FloatMustBeFinite),
            "input {} returned {:?}",
            input,
            err
        );
    }

    fn test_parse_signed_ok(input: &str, expected: i64) {
        let mut data = input.as_bytes().to_vec();
        data.push(b' ');
        let mut index = 1; // skip '-'
        let num = parse_number(&data, &mut index, true).unwrap();
        assert!(
            matches!(num, ParserNumber::Signed(v) if v == expected),
            "input {} parsed as {:?}, expected Signed({})",
            input,
            num,
            expected
        );
    }

    #[test]
    fn test_parse_number_integers() {
        // Small integers (scalar fallback path, remaining < 8)
        test_parse_int_ok("0", 0);
        test_parse_int_ok("1", 1);
        test_parse_int_ok("42", 42);
        test_parse_int_ok("123", 123);
        test_parse_int_ok("1234", 1234);
        test_parse_int_ok("12345", 12345);
        test_parse_int_ok("123456", 123456);
        test_parse_int_ok("1234567", 1234567);
        // 8-digit (first SWAR batch boundary)
        test_parse_int_ok("12345678", 12345678);
        test_parse_int_ok("99999999", 99999999);
        // 9-15 digits (SWAR + scalar tail)
        test_parse_int_ok("123456789", 123456789);
        test_parse_int_ok("1234567890", 1234567890);
        test_parse_int_ok("123456789012345", 123456789012345);
        // 16 digits (two SWAR batches)
        test_parse_int_ok("1234567890123456", 1234567890123456);
        // 17-19 digits (two SWAR + scalar tail)
        test_parse_int_ok("12345678901234567", 12345678901234567);
        test_parse_int_ok("123456789012345678", 123456789012345678);
        test_parse_int_ok("1234567890123456789", 1234567890123456789);
        // u64::MAX
        test_parse_int_ok("18446744073709551615", u64::MAX);
        // Negative integers
        test_parse_signed_ok("-1", -1);
        test_parse_signed_ok("-12345678", -12345678);
        test_parse_signed_ok("-1234567890123456789", -1234567890123456789);
        test_parse_signed_ok("-9223372036854775808", i64::MIN);
    }

    #[test]
    fn test_parse_number_overflow_to_float() {
        // > 20 digits → float
        test_parse_ok("33333333333333333333", 3.333333333333333e19);
        test_parse_ok("123456789012345678901", 1.2345678901234568e20);
        // Truncated integer without dot
        test_parse_ok("12448139190673828122020e-47", 1.244813919067383e-25);
        test_parse_ok(
            "3469446951536141862700000000000000000e-62",
            3.469446951536142e-26,
        );
    }

    #[test]
    fn test_parse_float() {
        test_parse_ok("0.0", 0.0);
        test_parse_ok("0.01", 0.01);
        test_parse_ok("0.1", 0.1);
        test_parse_ok("0.12", 0.12);
        test_parse_ok("0.123", 0.123);
        test_parse_ok("0.1234", 0.1234);
        test_parse_ok("0.12345", 0.12345);
        test_parse_ok("0.123456", 0.123456);
        test_parse_ok("0.1234567", 0.1234567);
        test_parse_ok("0.12345678", 0.12345678);
        test_parse_ok("0.123456789", 0.123456789);
        test_parse_ok("0.1234567890", 0.1234567890);
        test_parse_ok("0.10000000149011612", 0.10000000149011612);
        test_parse_ok("0.06411743306171047", 0.06411743306171047);

        test_parse_ok("0e-1", 0e-1);
        test_parse_ok("0e+1000000", 0e+1000000);
        test_parse_ok("0.001e-1", 0.001e-1);
        test_parse_ok("0.001e+123", 0.001e+123);
        test_parse_ok(
            "0.000000000000000000000000001e+123",
            0.000000000000000000000000001e+123,
        );

        test_parse_ok("1.0", 1.0);
        test_parse_ok("1350.0", 1350.0);
        test_parse_ok("1.10000000149011612", 1.1000000014901161);

        // 8+ integer digits + fraction: exercises parse_number_fraction
        // with digits_cnt >= 8, need <= 9, fraction slice may be < 16 bytes.
        test_parse_ok("12345678.123456789", 12345678.123456789);
        test_parse_ok("12345678.1", 12345678.1);
        test_parse_ok("12345678.12345678", 12345678.12345678);
        test_parse_ok("123456789.123456", 123456789.123456);
        test_parse_ok("1234567890.1234567", 1234567890.1234567);
        test_parse_ok("99999999.99999999", 99999999.99999999);

        test_parse_ok("1e0", 1e0);
        test_parse_ok("1.0e0", 1.0e0);
        test_parse_ok("1.0e+0", 1.0e+0);
        test_parse_ok("1.001e-123", 1.001e-123);
        test_parse_ok("10000000149011610000.0e-123", 1.000_000_014_901_161e-104);
        test_parse_ok(
            "10000000149011612123.001e-123",
            1.000_000_014_901_161_2e-104,
        );
        test_parse_ok("33333333333333333333", 3.333333333333333e19);
        test_parse_ok("135e-12", 135e-12);

        // test truncated float number without dot
        test_parse_ok("12448139190673828122020e-47", 1.244813919067383e-25);
        test_parse_ok(
            "3469446951536141862700000000000000000e-62",
            3.469446951536142e-26,
        );
    }

    #[test]
    fn test_parse_float32() {
        test_parse_f32_ok("0", 0.0);
        test_parse_f32_ok("-0", -0.0);
        test_parse_f32_ok("1", 1.0);
        test_parse_f32_ok("0.1", 0.1);
        test_parse_f32_ok("1.23", 1.23);
        test_parse_f32_ok("100e11", "100e11".parse().unwrap());
        test_parse_f32_ok(
            "17005001.000000000000130",
            "17005001.000000000000130".parse().unwrap(),
        );
        test_parse_f32_ok("3.4028235e38", "3.4028235e38".parse().unwrap());
        test_parse_f32_ok("1.17549435e-38", "1.17549435e-38".parse().unwrap());
        test_parse_f32_ok(
            "12448139190673828122020e-47",
            "12448139190673828122020e-47".parse().unwrap(),
        );
        test_parse_f32_finite_err("3.4028236e38");
        test_parse_f32_finite_err("1e39");
    }

    #[test]
    fn test_reject_leading_zero_integers() {
        let mut idx = 0;
        assert!(matches!(
            parse_number(b"01 ", &mut idx, false),
            Err(crate::Error::InvalidNumber)
        ));
        let mut idx = 0;
        assert!(matches!(
            parse_float32(b"01 ", &mut idx, false),
            Err(crate::Error::InvalidNumber)
        ));
        let mut padded = b"01".to_vec();
        padded.extend_from_slice(&[b' '; 64]);
        let mut idx = 0;
        assert!(matches!(
            unsafe { crate::parse_number_unchecked(&padded, &mut idx, false) },
            Err(crate::Error::InvalidNumber)
        ));
    }
}
