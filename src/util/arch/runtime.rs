//! Runtime CPU feature detection for x86_64.
//!
//! This module is only compiled when targeting x86_64 without compile-time AVX2/PCLMULQDQ
//! features. It uses the `multiversion` crate to detect CPU features at runtime and dispatch
//! to either the optimized x86_64 implementations (AVX2/PCLMULQDQ) or the scalar fallback.
//!
//! When the features *are* known at compile time (e.g. via `-C target-cpu=native`), this
//! module is not compiled at all — the optimized implementations are used directly with
//! zero overhead. See the `cfg_if` dispatch in `mod.rs`.

use multiversion::{multiversion, target::match_target};

/// Detect non-whitespace bytes in a 64-byte block and return a bitmask.
///
/// At runtime, dispatches to:
/// - AVX2 shuffle-based implementation if the CPU supports AVX2
/// - Scalar byte-by-byte fallback otherwise
///
/// The `multiversion` macro compiles this function once per listed target. The `match_target!`
/// macro resolves at compile time *within each clone*, selecting the appropriate implementation.
#[multiversion(targets("x86_64+avx2", "x86_64+sse2"))]
pub unsafe fn get_nonspace_bits(data: &[u8; 64]) -> u64 {
    // SAFETY: match_target selects the intrinsic only in the matching CPU clone.
    match_target! {
        "x86_64+avx2" => unsafe { super::x86_64::get_nonspace_bits(data) },
        _ => unsafe { super::fallback::get_nonspace_bits(data) },
    }
}

/// Compute prefix XOR of a 64-bit bitmask.
///
/// At runtime, dispatches to:
/// - PCLMULQDQ carryless-multiply implementation if the CPU supports it
/// - Scalar shift-cascade fallback otherwise
#[multiversion(targets("x86_64+pclmulqdq", "x86_64+sse2"))]
pub unsafe fn prefix_xor(bitmask: u64) -> u64 {
    // SAFETY: match_target selects the intrinsic only in the matching CPU clone.
    match_target! {
        "x86_64+pclmulqdq" => unsafe { super::x86_64::prefix_xor(bitmask) },
        _ => unsafe { super::fallback::prefix_xor(bitmask) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_and_forced_scalar_match_reference() {
        for byte in 0..=u8::MAX {
            let mut block = [0u8; 64];
            let mut expected = 0u64;
            for (i, b) in block.iter_mut().enumerate() {
                *b = byte.wrapping_add(i as u8);
                if !matches!(*b, b' ' | b'\t' | b'\n' | b'\r') {
                    expected |= 1 << i;
                }
            }
            // SAFETY: the block is exactly 64 bytes and dispatch checks CPU support.
            unsafe {
                assert_eq!(super::super::fallback::get_nonspace_bits(&block), expected);
                assert_eq!(get_nonspace_bits(&block), expected);
            }
        }
        for bit in 0..64 {
            let input = 1u64 << bit;
            // SAFETY: scalar arithmetic is portable and dispatch checks CPU support.
            unsafe {
                assert_eq!(super::super::fallback::prefix_xor(input), u64::MAX << bit);
                assert_eq!(prefix_xor(input), u64::MAX << bit);
            }
        }
    }
}
