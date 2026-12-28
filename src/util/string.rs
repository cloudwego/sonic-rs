use std::{
    mem::MaybeUninit,
    slice::{from_raw_parts, from_raw_parts_mut},
    str::from_utf8_unchecked,
};

#[cfg(not(all(target_feature = "neon", target_arch = "aarch64")))]
use sonic_simd::u8x32;
#[cfg(all(target_feature = "neon", target_arch = "aarch64"))]
use sonic_simd::{bits::NeonBits, u8x16};
use sonic_simd::{BitMask, Mask, Simd};

use crate::{
    error::ErrorCode::{
        self, ControlCharacterWhileParsingString, InvalidEscape, InvalidUnicodeCodePoint,
    },
    util::unicode::handle_unicode_codepoint_mut,
};

#[inline(always)]
pub unsafe fn str_from_raw_parts<'a>(ptr: *const u8, len: usize) -> &'a str {
    from_utf8_unchecked(from_raw_parts(ptr, len))
}

pub const ESCAPED_TAB: [u8; 256] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, b'"', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b'/', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    b'\\', 0, 0, 0, 0, 0, b'\x08', /* \b */
    0, 0, 0, b'\x0c', /* \f */
    0, 0, 0, 0, 0, 0, 0, b'\n', 0, 0, 0, b'\r', 0, b'\t', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

#[derive(Debug)]
pub(crate) struct StringBlock<B: BitMask> {
    pub(crate) bs_bits: B,
    pub(crate) quote_bits: B,
    pub(crate) unescaped_bits: B,
}

#[cfg(not(all(target_feature = "neon", target_arch = "aarch64")))]
impl StringBlock<u32> {
    pub(crate) const LANES: usize = 32;

    #[inline]
    pub fn new(v: &u8x32) -> Self {
        Self {
            bs_bits: (v.eq(&u8x32::splat(b'\\'))).bitmask(),
            quote_bits: (v.eq(&u8x32::splat(b'"'))).bitmask(),
            unescaped_bits: (v.le(&u8x32::splat(0x1f))).bitmask(),
        }
    }
}

#[cfg(all(target_feature = "neon", target_arch = "aarch64"))]
impl StringBlock<NeonBits> {
    pub(crate) const LANES: usize = 16;

    #[inline]
    pub fn new(v: &u8x16) -> Self {
        Self {
            bs_bits: (v.eq(&u8x16::splat(b'\\'))).bitmask(),
            quote_bits: (v.eq(&u8x16::splat(b'"'))).bitmask(),
            unescaped_bits: (v.le(&u8x16::splat(0x1f))).bitmask(),
        }
    }
}

impl<B: BitMask> StringBlock<B> {
    #[inline(always)]
    pub fn has_unescaped(&self) -> bool {
        self.unescaped_bits.before(&self.quote_bits)
    }

    #[inline(always)]
    pub fn has_quote_first(&self) -> bool {
        self.quote_bits.before(&self.bs_bits) && !self.has_unescaped()
    }

    #[inline(always)]
    pub fn has_backslash(&self) -> bool {
        self.bs_bits.before(&self.quote_bits)
    }

    #[inline(always)]
    pub fn quote_index(&self) -> usize {
        self.quote_bits.first_offset()
    }

    #[inline(always)]
    pub fn bs_index(&self) -> usize {
        self.bs_bits.first_offset()
    }

    #[inline(always)]
    pub fn unescaped_index(&self) -> usize {
        self.unescaped_bits.first_offset()
    }
}

#[inline(always)]
pub(crate) unsafe fn load<V: Simd>(ptr: *const u8) -> V {
    let chunk = from_raw_parts(ptr, V::LANES);
    V::from_slice_unaligned_unchecked(chunk)
}

/// Return the size of the actual parsed string, `repr` means repr invalid UTF16 surrogate with
/// `\uFFFD`
/// TODO: fix me, there are repeat codes!!!
#[inline(always)]
pub(crate) unsafe fn parse_string_inplace(
    src: &mut *mut u8,
    repr: bool,
) -> std::result::Result<usize, ErrorCode> {
    #[cfg(all(target_feature = "neon", target_arch = "aarch64"))]
    let mut block: StringBlock<NeonBits>;
    #[cfg(not(all(target_feature = "neon", target_arch = "aarch64")))]
    let mut block: StringBlock<u32>;

    let sdst = *src;
    let src: &mut *const u8 = std::mem::transmute(src);

    // loop for string without escaped chars
    loop {
        block = StringBlock::new(&unsafe { load(*src) });
        if block.has_quote_first() {
            let idx = block.quote_index();
            *src = src.add(idx + 1);
            return Ok(src.offset_from(sdst) as usize - 1);
        }
        if block.has_unescaped() {
            return Err(ControlCharacterWhileParsingString);
        }
        if block.has_backslash() {
            break;
        }
        *src = src.add(StringBlock::LANES);
    }

    let bs_dist = block.bs_index();
    *src = src.add(bs_dist);
    let mut dst = sdst.add((*src as usize) - sdst as usize);

    // loop for string with escaped chars
    loop {
        'escape: loop {
            let escaped_char: u8 = *src.add(1);
            if escaped_char == b'u' {
                if !handle_unicode_codepoint_mut(src, &mut dst, repr) {
                    return Err(InvalidUnicodeCodePoint);
                }
            } else {
                *dst = ESCAPED_TAB[escaped_char as usize];
                if *dst == 0 {
                    return Err(InvalidEscape);
                }
                *src = src.add(2);
                dst = dst.add(1);
            }

            // fast path for continuous escaped chars
            if **src == b'\\' {
                continue 'escape;
            }
            break 'escape;
        }

        'find_and_move: loop {
            let v = unsafe { load(*src) };
            let block = StringBlock::new(&v);
            if block.has_quote_first() {
                while **src != b'"' {
                    *dst = **src;
                    dst = dst.add(1);
                    *src = src.add(1);
                }
                *src = src.add(1); // skip ending quote
                return Ok(dst.offset_from(sdst) as usize);
            }
            if block.has_unescaped() {
                return Err(ControlCharacterWhileParsingString);
            }
            if !block.has_backslash() {
                let chunk = from_raw_parts_mut(dst, StringBlock::LANES);
                v.write_to_slice_unaligned_unchecked(chunk);
                *src = src.add(StringBlock::LANES);
                dst = dst.add(StringBlock::LANES);
                continue 'find_and_move;
            }
            // TODO: loop unrooling here
            while **src != b'\\' {
                *dst = **src;
                dst = dst.add(1);
                *src = src.add(1);
            }
            break 'find_and_move;
        }
    } // slow loop for escaped chars
}

pub const QUOTE_TAB: [(u8, [u8; 8]); 256] = [
    // 0x00 ~ 0x1f
    (6, *b"\\u0000\0\0"),
    (6, *b"\\u0001\0\0"),
    (6, *b"\\u0002\0\0"),
    (6, *b"\\u0003\0\0"),
    (6, *b"\\u0004\0\0"),
    (6, *b"\\u0005\0\0"),
    (6, *b"\\u0006\0\0"),
    (6, *b"\\u0007\0\0"),
    (2, *b"\\b\0\0\0\0\0\0"),
    (2, *b"\\t\0\0\0\0\0\0"),
    (2, *b"\\n\0\0\0\0\0\0"),
    (6, *b"\\u000b\0\0"),
    (2, *b"\\f\0\0\0\0\0\0"),
    (2, *b"\\r\0\0\0\0\0\0"),
    (6, *b"\\u000e\0\0"),
    (6, *b"\\u000f\0\0"),
    (6, *b"\\u0010\0\0"),
    (6, *b"\\u0011\0\0"),
    (6, *b"\\u0012\0\0"),
    (6, *b"\\u0013\0\0"),
    (6, *b"\\u0014\0\0"),
    (6, *b"\\u0015\0\0"),
    (6, *b"\\u0016\0\0"),
    (6, *b"\\u0017\0\0"),
    (6, *b"\\u0018\0\0"),
    (6, *b"\\u0019\0\0"),
    (6, *b"\\u001a\0\0"),
    (6, *b"\\u001b\0\0"),
    (6, *b"\\u001c\0\0"),
    (6, *b"\\u001d\0\0"),
    (6, *b"\\u001e\0\0"),
    (6, *b"\\u001f\0\0"),
    // 0x20 ~ 0x2f
    (0, [0; 8]),
    (0, [0; 8]),
    (2, *b"\\\"\0\0\0\0\0\0"),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    // 0x30 ~ 0x3f
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    // 0x40 ~ 0x4f
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    // 0x50 ~ 0x5f
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (2, *b"\\\\\0\0\0\0\0\0"),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    // 0x60 ~ 0xff
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
    (0, [0; 8]),
];

const NEED_ESCAPED: [u8; 256] = [
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

// Split QUOTE_TAB into two aligned tables for faster indexing:
// - QUOTE_LEN: 1 byte/entry (direct index, no multiply)
// - QUOTE_ESC: 8 bytes/entry (ch << 3 shift index, no multiply)
static QUOTE_LEN: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = QUOTE_TAB[i].0;
        i += 1;
    }
    t
};

static QUOTE_ESC: [[u8; 8]; 256] = {
    let mut t = [[0u8; 8]; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = QUOTE_TAB[i].1;
        i += 1;
    }
    t
};

// only check the src length.
#[inline(always)]
unsafe fn escape_unchecked(src: &mut *const u8, nb: &mut usize, dst: &mut *mut u8) {
    debug_assert!(*nb >= 1);
    loop {
        let ch = *(*src);
        // Fast path: " and \ are the most common escaped chars.
        // Emit directly without table lookup.
        if ch == b'"' {
            *(*dst) = b'\\';
            *(*dst).add(1) = b'"';
            *dst = (*dst).add(2);
        } else if ch == b'\\' {
            *(*dst) = b'\\';
            *(*dst).add(1) = b'\\';
            *dst = (*dst).add(2);
        } else {
            // Slow path: control chars → table lookup with aligned tables.
            let cnt = QUOTE_LEN[ch as usize] as usize;
            debug_assert!(cnt != 0);
            std::ptr::copy_nonoverlapping(QUOTE_ESC[ch as usize].as_ptr(), *dst, 8);
            *dst = (*dst).add(cnt);
        }
        *src = (*src).add(1);
        *nb -= 1;
        if *nb == 0 || NEED_ESCAPED[*(*src) as usize] == 0 {
            return;
        }
    }
}

/// SWAR bitmask indicating whether any byte in an 8-byte word needs JSON escaping
/// (`b < 0x20 || b == b'"' || b == b'\\'`). Non-zero iff at least one byte needs escaping.
/// Formally proved in Z3 across all 2^64 inputs.
#[inline(always)]
fn swar_escape_mask_u64(v: u64) -> u64 {
    const ONES: u64 = 0x0101_0101_0101_0101;
    const HIGHS: u64 = 0x8080_8080_8080_8080;
    let lt_20 = v.wrapping_sub(0x2020_2020_2020_2020) & !v & HIGHS;
    let xq = v ^ 0x2222_2222_2222_2222;
    let eq_q = xq.wrapping_sub(ONES) & !xq & HIGHS;
    let xb = v ^ 0x5c5c_5c5c_5c5c_5c5c;
    let eq_b = xb.wrapping_sub(ONES) & !xb & HIGHS;
    lt_20 | eq_q | eq_b
}

/// SWAR bitmask indicating whether any byte in a 4-byte word needs JSON escaping
/// (`b < 0x20 || b == b'"' || b == b'\\'`). Non-zero iff at least one byte needs escaping.
/// Formally proved in Z3 across all 2^32 inputs.
#[inline(always)]
fn swar_escape_mask_u32(v: u32) -> u32 {
    const ONES: u32 = 0x0101_0101;
    const HIGHS: u32 = 0x8080_8080;
    let lt_20 = v.wrapping_sub(0x2020_2020) & !v & HIGHS;
    let xq = v ^ 0x2222_2222;
    let eq_q = xq.wrapping_sub(ONES) & !xq & HIGHS;
    let xb = v ^ 0x5c5c_5c5c;
    let eq_b = xb.wrapping_sub(ONES) & !xb & HIGHS;
    lt_20 | eq_q | eq_b
}

#[inline(always)]
pub fn format_string(value: &str, dst: &mut [MaybeUninit<u8>], need_quote: bool) -> usize {
    let required = value
        .len()
        .checked_mul(6)
        .and_then(|n| n.checked_add(32 + 3))
        .expect("string length overflow");
    assert!(dst.len() >= required);

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    let mut v: u8x16;
    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
    let mut v: u8x32;

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    const LANES: usize = 16;
    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
    const LANES: usize = 32;

    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    #[inline]
    fn escaped_mask(v: &u8x16) -> NeonBits {
        let x1f = u8x16::splat(0x1f); // 0x00 ~ 0x20
        let blash = u8x16::splat(b'\\');
        let quote = u8x16::splat(b'"');
        let v = v.le(&x1f) | v.eq(&blash) | v.eq(&quote);
        v.bitmask()
    }

    #[cfg(not(all(target_arch = "aarch64", target_feature = "neon")))]
    #[inline]
    fn escaped_mask(v: &u8x32) -> u32 {
        let x1f = u8x32::splat(0x1f); // 0x00 ~ 0x20
        let blash = u8x32::splat(b'\\');
        let quote = u8x32::splat(b'"');
        let v = v.le(&x1f) | v.eq(&blash) | v.eq(&quote);
        v.bitmask()
    }

    unsafe {
        let slice = value.as_bytes();
        let mut sptr = slice.as_ptr();
        let mut dptr = dst.as_mut_ptr() as *mut u8;
        let dstart = dptr;
        let mut nb: usize = slice.len();

        if need_quote {
            *dptr = b'"';
            dptr = dptr.add(1);
        }
        while nb >= LANES {
            v = load(sptr);
            v.storeu(dptr);
            let mask = escaped_mask(&v);
            if mask.all_zero() {
                nb -= LANES;
                dptr = dptr.add(LANES);
                sptr = sptr.add(LANES);
            } else {
                let cn = mask.first_offset();
                nb -= cn;
                dptr = dptr.add(cn);
                sptr = sptr.add(cn);
                escape_unchecked(&mut sptr, &mut nb, &mut dptr);
            }
        }

        // Fast in-bounds overlapping SIMD tail for strings with `slice.len() >= LANES`.
        // If the final `LANES` bytes contain no escape characters, the overlapping prefix
        // `[len - LANES .. len - nb)` was already emitted verbatim into `dptr - overlap .. dptr`,
        // so overwriting it with the same bytes + writing the `nb` tail bytes is exact and safe.
        if nb > 0 && slice.len() >= LANES {
            let overlap = LANES - nb;
            v = load(sptr.sub(overlap));
            if escaped_mask(&v).all_zero() {
                v.storeu(dptr.sub(overlap));
                dptr = dptr.add(nb);
                nb = 0;
            }
        }

        // Bounded zero-stack SWAR tail (< LANES bytes): strictly reads only `[sptr, sptr + nb)`,
        // avoiding both out-of-bounds SIMD loads and stack-buffer store-to-load forwarding stalls.
        if nb >= 8 {
            // Handle 17..31 byte tails (when LANES == 32) in full 8-byte chunks first.
            while nb > 16 {
                let w = std::ptr::read_unaligned(sptr as *const u64);
                if swar_escape_mask_u64(w) == 0 {
                    std::ptr::write_unaligned(dptr as *mut u64, w);
                    sptr = sptr.add(8);
                    dptr = dptr.add(8);
                    nb -= 8;
                } else {
                    break;
                }
            }
            if (8..=16).contains(&nb) {
                let w0 = std::ptr::read_unaligned(sptr as *const u64);
                let w1 = std::ptr::read_unaligned(sptr.add(nb - 8) as *const u64);
                if (swar_escape_mask_u64(w0) | swar_escape_mask_u64(w1)) == 0 {
                    std::ptr::write_unaligned(dptr as *mut u64, w0);
                    std::ptr::write_unaligned(dptr.add(nb - 8) as *mut u64, w1);
                    dptr = dptr.add(nb);
                    nb = 0;
                }
            }
        } else if nb >= 4 {
            let w0 = std::ptr::read_unaligned(sptr as *const u32);
            let w1 = std::ptr::read_unaligned(sptr.add(nb - 4) as *const u32);
            if (swar_escape_mask_u32(w0) | swar_escape_mask_u32(w1)) == 0 {
                std::ptr::write_unaligned(dptr as *mut u32, w0);
                std::ptr::write_unaligned(dptr.add(nb - 4) as *mut u32, w1);
                dptr = dptr.add(nb);
                nb = 0;
            }
        }
        while nb > 0 {
            let b = *sptr;
            if b < 0x20 || b == b'"' || b == b'\\' {
                escape_unchecked(&mut sptr, &mut nb, &mut dptr);
            } else {
                *dptr = b;
                dptr = dptr.add(1);
                sptr = sptr.add(1);
                nb -= 1;
            }
        }
        if need_quote {
            *dptr = b'"';
            dptr = dptr.add(1);
        }
        dptr as usize - dstart as usize
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_format_string_short_input_next_to_high_bytes() {
        // format_string loads the tail of the input 32 bytes at a time without copying it (when
        // that does not cross a page), so the bytes behind a short string are read. They must
        // not change the result. `serialize_char` passes a string that lives in a 4-byte local;
        // with 0x80 in the bytes after it, `'"'` came out as `"\x80"` (invalid UTF-8).
        let mut dst = [0u8; 1000];
        let fmt = |value: &str, dst: &mut [u8]| -> usize {
            let dst_ref = unsafe { std::mem::transmute::<&mut [u8], &mut [MaybeUninit<u8>]>(dst) };
            format_string(value, dst_ref, true)
        };
        for junk in [0x00u8, 0x80, 0xff] {
            for c in ['"', '\\', '\n', '\0', 'a'] {
                // the char at the start of a 64-byte aligned buffer filled with `junk`, as in
                // `serialize_char` with whatever the stack held
                #[repr(align(64))]
                struct Buf([u8; 64]);
                let mut buf = Buf([junk; 64]);
                let s = c.encode_utf8(&mut buf.0);
                let n = fmt(s, &mut dst);
                assert_eq!(
                    std::str::from_utf8(&dst[..n]).unwrap(),
                    serde_json::to_string(&c).unwrap(),
                    "{c:?} with 0x{junk:02x} behind it"
                );
            }
        }
    }

    #[test]
    fn test_format_string_exhaustive_tails_and_escapes() {
        let mut dst = vec![MaybeUninit::<u8>::uninit(); if cfg!(miri) { 512 } else { 1024 }];
        let check = |s: &str, dst: &mut [MaybeUninit<u8>]| {
            let want_quoted = serde_json::to_string(s).unwrap();
            let want_unquoted = &want_quoted[1..want_quoted.len() - 1];
            for (need_quote, want) in [(true, want_quoted.as_str()), (false, want_unquoted)] {
                let needed = s.len() * 6 + 35;
                dst[..needed].fill(MaybeUninit::new(0xA5));
                let n = format_string(s, &mut dst[..needed], need_quote);
                let got = unsafe { std::slice::from_raw_parts(dst.as_ptr() as *const u8, n) };
                assert_eq!(
                    std::str::from_utf8(got).unwrap(),
                    want,
                    "input={s:?} need_quote={need_quote}"
                );
            }
        };

        let lengths: Vec<usize> = if cfg!(miri) {
            vec![0, 1, 3, 4, 7, 8, 15, 16, 17, 23, 24, 31, 32, 33, 48]
        } else {
            (0..=66).collect()
        };
        let escapes: &[char] = if cfg!(miri) {
            &['"', '\\', '\x1f']
        } else {
            &['"', '\\', '\n', '\0', '\x1f']
        };

        for len in lengths {
            let base = "a".repeat(len);
            check(&base, &mut dst);
            let positions: Vec<usize> = if cfg!(miri) {
                let mut ps = Vec::new();
                for p in [0, 1, len / 2, len.saturating_sub(2), len.saturating_sub(1)] {
                    if p < len && !ps.contains(&p) {
                        ps.push(p);
                    }
                }
                ps
            } else {
                (0..len).collect()
            };
            for &esc in escapes {
                for &pos in &positions {
                    let mut s = base.clone();
                    s.replace_range(pos..pos + 1, &esc.to_string());
                    check(&s, &mut dst);
                }
            }
            // Multiple / consecutive escapes with different expansion lengths.
            if len >= 4 {
                let mut s = base.clone();
                s.replace_range(0..2, "\"\\");
                s.replace_range(len - 2..len, "\x00\n");
                check(&s, &mut dst);
            }
            let utf8 = format!("{}中文🚀", "x".repeat(len));
            check(&utf8, &mut dst);
        }
    }

    #[test]
    fn test_quote() {
        let mut dst = [0u8; 1000];
        let fmt = |value: &str, dst: &mut [u8]| -> usize {
            let dst_ref = unsafe { std::mem::transmute::<&mut [u8], &mut [MaybeUninit<u8>]>(dst) };
            format_string(value, dst_ref, true)
        };

        assert_eq!(fmt("", &mut dst), 2);
        assert_eq!(dst[..2], *b"\"\"");
        assert_eq!(fmt("\x00", &mut dst), 8);
        assert_eq!(dst[..8], *b"\"\\u0000\"");
        assert_eq!(fmt("test", &mut dst), 6);
        assert_eq!(dst[..6], *b"\"test\"");
        assert_eq!(fmt("test\"test", &mut dst), 12);
        assert_eq!(dst[..12], *b"\"test\\\"test\"");
        assert_eq!(fmt("\\testtest\"", &mut dst), 14);
        assert_eq!(dst[..14], *b"\"\\\\testtest\\\"\"");

        let long_str = "this is a long string that should be \\\"quoted and escaped multiple \
                        times to test the performance and correctness of the function.";
        assert_eq!(fmt(long_str, &mut dst), 129 + 4);
        assert_eq!(dst[..133], *b"\"this is a long string that should be \\\\\\\"quoted and escaped multiple times to test the performance and correctness of the function.\"");
    }
}
