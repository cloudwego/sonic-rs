#![allow(non_camel_case_types)]
#![no_std]

pub mod bits;
mod traits;

// pick v128 simd
cfg_if::cfg_if! {
    if #[cfg(target_feature = "sse2")] {
        mod sse2;
        use self::sse2::*;
    } else if #[cfg(all(target_feature="neon", target_arch="aarch64"))] {
        pub mod neon;
        use self::neon::*;
    } else if #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))] {
        mod wasm128;
        use self::wasm128::*;
    } else {
        mod v128;
        use self::v128::*;
    }
}

// pick v256 simd
cfg_if::cfg_if! {
    if #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))] {
        mod avx2;
        use self::avx2::*;
    } else {
        mod v256;
        use self::v256::*;
    }
}

pub use self::traits::{BitMask, Mask, Simd};
// pick v512 simd
cfg_if::cfg_if! {
    if #[cfg(all(target_arch = "x86_64", target_feature = "avx512f", target_feature = "avx512bw", feature = "avx512"))] {
        mod avx512;
        use self::avx512::*;
    } else {
        mod v512;
        use self::v512::*;
    }
}

pub type u8x16 = Simd128u;
pub type u8x32 = Simd256u;
pub type u8x64 = Simd512u;

pub type i8x16 = Simd128i;
pub type i8x32 = Simd256i;
pub type i8x64 = Simd512i;

pub type m8x32 = Mask256;

#[cfg(test)]
mod tests {
    extern crate std;

    use super::{u8x16, u8x32, u8x64, BitMask, Mask, Simd};

    /// Every backend has to hand out lane-ordered bitmasks: lane `i` of the vector is bit `i`
    /// of the mask, whatever the byte order of the target is. The parser and `format_string`
    /// turn `first_offset`/`trailing_zeros` straight into byte offsets.
    fn check_lane_order<V: Simd<Element = u8>>() {
        let mut buf = [0u8; 64];
        for i in 0..V::LANES {
            buf.iter_mut().for_each(|b| *b = 0);
            buf[i] = b'"';
            let v = unsafe { V::from_slice_unaligned_unchecked(&buf[..V::LANES]) };
            let mask = v.eq(&V::splat(b'"')).bitmask();
            assert!(!mask.all_zero(), "lane {} of {}", i, V::LANES);
            assert_eq!(mask.first_offset(), i, "lane {} of {}", i, V::LANES);
            // Dropping the lanes from `i` upwards clears the only set bit, keeping lane `i`
            // leaves it in place. (`clear_high_bits` takes fewer than LANES bits.)
            if i > 0 {
                assert!(mask.clear_high_bits(V::LANES - i).all_zero());
            }
            if i + 1 < V::LANES {
                assert_eq!(mask.clear_high_bits(V::LANES - i - 1).first_offset(), i);
            }
        }
    }

    #[test]
    fn bitmask_is_lane_ordered() {
        check_lane_order::<u8x16>();
        check_lane_order::<u8x32>();
        check_lane_order::<u8x64>();
    }

    #[test]
    fn simd_and_mask_types_are_copy() {
        fn assert_copy<T: Copy + Clone>() {}
        fn assert_simd_copy<V: Simd + Copy + Clone>()
        where
            V::Mask: Copy + Clone,
        {
            assert_copy::<V>();
            assert_copy::<V::Mask>();
        }

        assert_simd_copy::<u8x16>();
        assert_simd_copy::<u8x32>();
        assert_simd_copy::<u8x64>();
        assert_simd_copy::<super::i8x16>();
        assert_simd_copy::<super::i8x32>();
        assert_simd_copy::<super::i8x64>();
    }

    #[test]
    fn before_follows_lane_order() {
        let mut buf = [0u8; 32];
        buf[3] = b'"';
        buf[7] = b'\\';
        let v = unsafe { u8x32::from_slice_unaligned_unchecked(&buf) };
        let quote = v.eq(&u8x32::splat(b'"')).bitmask();
        let bs = v.eq(&u8x32::splat(b'\\')).bitmask();
        assert!(quote.before(&bs));
        assert!(!bs.before(&quote));
    }

    #[test]
    fn before_handles_overlapping_and_equal_masks() {
        // Non-disjoint scalar bitmasks: a has first bit at 2, b has first bit at 0
        assert!(!0b100u16.before(&0b101u16));
        assert!(0b101u16.before(&0b100u16));
        assert!(!0b100u32.before(&0b101u32));
        assert!(!0b100u64.before(&0b101u64));
        // Irreflexivity on identical masks across every vector width (including NeonBits)
        let mut buf = [0u8; 64];
        buf[1] = b'"';
        buf[4] = b'"';
        let v16 = unsafe { u8x16::from_slice_unaligned_unchecked(&buf[..16]) };
        let m16 = v16.eq(&u8x16::splat(b'"')).bitmask();
        assert!(!m16.before(&m16));

        let v32 = unsafe { u8x32::from_slice_unaligned_unchecked(&buf[..32]) };
        let m32 = v32.eq(&u8x32::splat(b'"')).bitmask();
        assert!(!m32.before(&m32));

        let v64 = unsafe { u8x64::from_slice_unaligned_unchecked(&buf) };
        let m64 = v64.eq(&u8x64::splat(b'"')).bitmask();
        assert!(!m64.before(&m64));

        // Non-canonical public `NeonBits` input must also preserve strict irreflexivity.
        let non_canon = crate::bits::NeonBits::new(2);
        assert!(!non_canon.before(&non_canon));
        let lane0 = crate::bits::NeonBits::new(2u64.to_le());
        let lane1 = crate::bits::NeonBits::new(0x20u64.to_le());
        assert_eq!(
            lane0.before(&lane1),
            lane0.first_offset() < lane1.first_offset()
        );
        assert_eq!(
            lane1.before(&lane0),
            lane1.first_offset() < lane0.first_offset()
        );
    }

    #[test]
    fn clear_high_bits_full_len_zeroes_mask() {
        assert_eq!(0xFFFFu16.clear_high_bits(16), 0);
        assert_eq!(u32::MAX.clear_high_bits(32), 0);
        assert_eq!(u64::MAX.clear_high_bits(64), 0);
        let buf = [b'"'; 64];
        let v16 = unsafe { u8x16::from_slice_unaligned_unchecked(&buf[..16]) };
        let m16 = v16.eq(&u8x16::splat(b'"')).bitmask();
        assert!(m16.clear_high_bits(16).all_zero());
    }

    #[test]
    fn unsigned_simd_gt_matches_scalar() {
        let a: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(17));
        let b: [u8; 32] = core::array::from_fn(|i| (i as u8).wrapping_mul(29));
        let va16 = unsafe { u8x16::from_slice_unaligned_unchecked(&a[..16]) };
        let vb16 = unsafe { u8x16::from_slice_unaligned_unchecked(&b[..16]) };
        let got16 = va16.gt(&vb16).bitmask();
        let va32 = unsafe { u8x32::from_slice_unaligned_unchecked(&a) };
        let vb32 = unsafe { u8x32::from_slice_unaligned_unchecked(&b) };
        let got32 = va32.gt(&vb32).bitmask();
        let exp16 = (0..16).position(|i| a[i] > b[i]).unwrap_or(16);
        let exp32 = (0..32).position(|i| a[i] > b[i]).unwrap_or(32);
        assert_eq!(got16.first_offset(), exp16);
        assert_eq!(got32.first_offset(), exp32);
        // Verify every individual lane via one-hot inputs (catches any mis-mapped lane).
        for lane in 0..32 {
            let mut oa = [10u8; 32];
            let mut ob = [10u8; 32];
            oa[lane] = 200;
            ob[lane] = 100;
            if lane < 16 {
                let m = unsafe { u8x16::from_slice_unaligned_unchecked(&oa[..16]) }
                    .gt(unsafe { &u8x16::from_slice_unaligned_unchecked(&ob[..16]) })
                    .bitmask();
                assert_eq!(m.first_offset(), lane);
                assert!(m.clear_high_bits(16 - lane).all_zero());
            }
            let m32 = unsafe { u8x32::from_slice_unaligned_unchecked(&oa) }
                .gt(unsafe { &u8x32::from_slice_unaligned_unchecked(&ob) })
                .bitmask();
            assert_eq!(m32, 1u32 << lane);
        }
    }
}
