use super::traits::BitMask;

macro_rules! impl_bits {
    () => {};
    ($($ty:ty)*) => {
        $(
            impl BitMask for $ty {
                const LEN: usize = core::mem::size_of::<$ty>() * 8;

                #[inline]
                fn before(&self, rhs: &Self) -> bool {
                    let b = rhs.as_little_endian();
                    let low_b = b & b.wrapping_neg();
                    (self.as_little_endian() & low_b.wrapping_sub(1)) != 0
                }

                #[inline]
                fn first_offset(&self) -> usize {
                    self.as_little_endian().trailing_zeros() as usize
                }

                #[inline]
                fn as_little_endian(&self) -> Self {
                    // Every backend builds its bitmask lane-ordered (lane `i` at bit `i`), so
                    // there is nothing to convert, whatever the byte order of the target is.
                    *self
                }

                #[inline]
                fn all_zero(&self) -> bool {
                    *self == 0
                }

                #[inline]
                fn clear_high_bits(&self, n: usize) -> Self {
                    debug_assert!(n <= Self::LEN);
                    if n >= Self::LEN {
                        0
                    } else {
                        *self & ((u64::MAX as $ty) >> n)
                    }
                }
            }
        )*
    };
}

impl_bits!(u16 u32 u64);

/// Use u64 representation the bitmask of Neon vector.
///         (low)
/// Vector: 00-ff-ff-ff-ff-00-00-00
/// Mask  : 0000-1111-1111-1111-1111-0000-0000-0000
///
/// first_offset() = 1
/// clear_high_bits(4) = Mask(0000-1111-1111-1111-[0000]-0000-0000-0000)
///
/// reference: https://community.arm.com/arm-community-blogs/b/infrastructure-solutions-blog/posts/porting-x86-vector-bitmask-optimizations-to-arm-neon
pub struct NeonBits(u64);

impl NeonBits {
    #[inline]
    pub fn new(u: u64) -> Self {
        Self(u)
    }
}

impl BitMask for NeonBits {
    const LEN: usize = 16;

    #[inline]
    fn first_offset(&self) -> usize {
        (self.as_little_endian().0.trailing_zeros() as usize) >> 2
    }

    #[inline]
    fn before(&self, rhs: &Self) -> bool {
        let b = rhs.as_little_endian().0 & 0x1111_1111_1111_1111;
        let low_b = b & b.wrapping_neg();
        (self.as_little_endian().0 & low_b.wrapping_sub(1)) != 0
    }

    #[inline]
    fn as_little_endian(&self) -> Self {
        #[cfg(target_endian = "little")]
        {
            Self::new(self.0)
        }
        #[cfg(target_endian = "big")]
        {
            // On aarch64_be, vshrn_n_u16 places lane 2k in high nibble and lane 2k+1 in low nibble
            // of byte k; swap both bytes and nibbles within each byte so lane i sits at nibble i.
            let swapped = self.0.swap_bytes();
            let lo = swapped & 0x0F0F_0F0F_0F0F_0F0F;
            let hi = (swapped >> 4) & 0x0F0F_0F0F_0F0F_0F0F;
            Self::new((lo << 4) | hi)
        }
    }

    #[inline]
    fn all_zero(&self) -> bool {
        self.0 == 0
    }

    #[inline]
    fn clear_high_bits(&self, n: usize) -> Self {
        debug_assert!(n <= Self::LEN);
        if n >= Self::LEN {
            Self(0)
        } else {
            #[cfg(target_endian = "little")]
            {
                Self(self.0 & (u64::MAX >> (n * 4)))
            }
            #[cfg(target_endian = "big")]
            {
                let le = self.as_little_endian().0 & (u64::MAX >> (n * 4));
                let lo = le & 0x0F0F_0F0F_0F0F_0F0F;
                let hi = (le >> 4) & 0x0F0F_0F0F_0F0F_0F0F;
                Self(((lo << 4) | hi).swap_bytes())
            }
        }
    }
}
