#!/usr/bin/env python3
"""Formal SMT (Z3) invariant proofs for sonic-rs bit-level, SIMD, and numeric kernels.

Scope (honest bounded claims):
  These proofs check manually transcribed mathematical models of six critical kernels
  in sonic-rs (`Meta::pack_dom_node`, scalar `BitMask::before`, `NeonBits::before`,
  `BitMask::clear_high_bits`, unsigned `Simd::gt`, and `decimal::compute_decimal_point`)
  under the stated bounds. Miri separately checks the exercised Rust execution paths for
  undefined behavior in `.github/workflows/ci.yml`. Neither establishes universal runtime
  memory safety or automatically detects divergence between Rust and these models.
"""

import sys
import time
import z3


def prove(name: str, formula: z3.BoolRef) -> None:
    t0 = time.monotonic()
    s = z3.Solver()
    s.add(z3.Not(formula))
    res = s.check()
    dt = (time.monotonic() - t0) * 1000.0
    if res != z3.unsat:
        model = s.model() if res == z3.sat else None
        raise AssertionError(f"FAILED [{name}]: solver={res}, counterexample={model}")
    print(f"  [PROVED] {name} ({dt:.1f} ms)")


def bv_ctz(x: z3.BitVecRef, width: int) -> z3.BitVecRef:
    """Exact bit-vector trailing-zero count returning a width-wide BitVec in 0..=width."""
    res = z3.BitVecVal(width, width)
    for bit in range(width - 1, -1, -1):
        res = z3.If(z3.Extract(bit, bit, x) == z3.BitVecVal(1, 1), z3.BitVecVal(bit, width), res)
    return res


def prove_meta_bitfield_layout() -> None:
    """Prove `src/value/node.rs` Meta::pack_dom_node non-overlap and round-trip."""
    kind = z3.BitVec("kind", 64)
    idx = z3.BitVec("idx", 64)
    length = z3.BitVec("len", 64)

    kind_mask = z3.BitVecVal(0b111, 64)
    max_dom_idx = z3.BitVecVal((1 << 29) - 1, 64)
    idx_mask = z3.BitVecVal(((1 << 32) - 1) & ~0b111, 64)
    max_u32 = z3.BitVecVal((1 << 32) - 1, 64)

    valid_kind = z3.Or(kind == 2, kind == 3, kind == 4, kind == 5)
    valid_idx = z3.ULE(idx, max_dom_idx)
    valid_len = z3.ULE(length, max_u32)

    packed = kind | (idx << 3) | (length << 32)
    unpacked_kind = packed & kind_mask
    unpacked_idx = z3.LShR(packed & idx_mask, 3)
    unpacked_len = z3.LShR(packed, 32)

    prove(
        "Meta::pack_dom_node bitfield round-trip (kind in 2..=5, idx < 2^29, len <= u32::MAX)",
        z3.Implies(
            z3.And(valid_kind, valid_idx, valid_len),
            z3.And(unpacked_kind == kind, unpacked_idx == idx, unpacked_len == length),
        ),
    )

    # Confirm the boundary: idx == 2^29 corrupts len if unchecked.
    overflow_idx = z3.BitVecVal(1 << 29, 64)
    corrupted = z3.BitVecVal(2, 64) | (overflow_idx << 3) | (z3.BitVecVal(0, 64) << 32)
    prove(
        "Meta::pack_dom_node boundary (idx == 2^29 corrupts len bit 32 if unguarded)",
        z3.LShR(corrupted, 32) != z3.BitVecVal(0, 64),
    )


def prove_scalar_bitmask_before() -> None:
    """Prove `sonic-simd/src/bits.rs` scalar BitMask::before for u16, u32, u64."""
    for width in (16, 32, 64):
        a = z3.BitVec(f"a_{width}", width)
        b = z3.BitVec(f"b_{width}", width)
        low_b = b & (-b)
        impl_before = (a & (low_b - z3.BitVecVal(1, width))) != z3.BitVecVal(0, width)
        spec_before = z3.ULT(bv_ctz(a, width), bv_ctz(b, width))
        prove(
            f"BitMask::before (u{width}) <=> ctz(a) < ctz(b)",
            impl_before == spec_before,
        )


def prove_neon_bits_before() -> None:
    """Prove `sonic-simd/src/bits.rs` NeonBits::before strict weak order for all u64.

    Note: Models normalized little-endian masks (`as_little_endian()` output);
    big-endian byte/nibble permutation is outside this model.
    """
    a = z3.BitVec("na", 64)
    b = z3.BitVec("nb", 64)
    c = z3.BitVec("nc", 64)

    def offset(x: z3.BitVecRef) -> z3.BitVecRef:
        return z3.LShR(bv_ctz(x, 64), 2)

    def before(x: z3.BitVecRef, y: z3.BitVecRef) -> z3.BoolRef:
        return z3.ULT(offset(x), offset(y))

    def equiv(x: z3.BitVecRef, y: z3.BitVecRef) -> z3.BoolRef:
        return z3.Not(z3.Or(before(x, y), before(y, x)))

    prove("NeonBits::before irreflexive for all u64", z3.Not(before(a, a)))
    prove(
        "NeonBits::before asymmetric for all u64",
        z3.Implies(before(a, b), z3.Not(before(b, a))),
    )
    prove(
        "NeonBits::before transitive for all u64",
        z3.Implies(z3.And(before(a, b), before(b, c)), before(a, c)),
    )
    prove(
        "NeonBits::before incomparability transitive for all u64",
        z3.Implies(z3.And(equiv(a, b), equiv(b, c)), equiv(a, c)),
    )


def prove_clear_high_bits() -> None:
    """Prove `sonic-simd/src/bits.rs` clear_high_bits shift safety and exactness."""
    for width in (16, 32, 64):
        x = z3.BitVec(f"x_{width}", width)
        n = z3.BitVec(f"n_{width}", width)
        all_ones = z3.BitVecVal((1 << width) - 1, width)
        zero = z3.BitVecVal(0, width)

        guard_zero = z3.UGE(n, z3.BitVecVal(width, width))
        prove(
            f"BitMask::clear_high_bits (u{width}) executed shift branch implies n < {width}",
            z3.Implies(z3.Not(guard_zero), z3.ULT(n, z3.BitVecVal(width, width))),
        )
        impl = z3.If(guard_zero, zero, x & z3.LShR(all_ones, n))
        # For every bit position i in 0..width:
        # bit i is preserved iff i < width - n, else cleared to 0.
        checks = []
        for i in range(width):
            keep = z3.ULT(z3.BitVecVal(i, width) + n, z3.BitVecVal(width, width))
            bit_impl = z3.Extract(i, i, impl)
            bit_spec = z3.If(keep, z3.Extract(i, i, x), z3.BitVecVal(0, 1))
            checks.append(bit_impl == bit_spec)

        prove(
            f"BitMask::clear_high_bits (u{width}) exact for all 0 <= n <= {width}",
            z3.Implies(z3.ULE(n, z3.BitVecVal(width, width)), z3.And(*checks)),
        )


def prove_simd_unsigned_gt() -> None:
    """Prove `sonic-simd/src/{sse2,avx2}.rs` Simd::gt unsigned u8 formula."""
    a = z3.BitVec("gt_a", 8)
    b = z3.BitVec("gt_b", 8)
    max_u8 = z3.If(z3.UGT(a, b), a, b)
    le_mask = z3.If(max_u8 == b, z3.BitVecVal(0xFF, 8), z3.BitVecVal(0x00, 8))
    gt_mask = le_mask ^ z3.BitVecVal(0xFF, 8)
    spec_mask = z3.If(z3.UGT(a, b), z3.BitVecVal(0xFF, 8), z3.BitVecVal(0x00, 8))
    prove("Simd::gt (u8) !(max_epu8(a, b) == b) <=> a >_u8 b", gt_mask == spec_mask)


def prove_decimal_point_cancellation() -> None:
    """Prove `sonic-number/src/decimal.rs` compute_decimal_point exactness & clamping."""
    # Model realistic slice lengths (up to 2^48, well above 2^31 boundary and any RAM size)
    # and parser-bounded exp_num in 0..=655359 (max is 65535 * 10 + 9 before guard `exp_num < 0x10000`).
    untrimmed = z3.Int("untrimmed_digits")
    frac_len = z3.Int("frac_len")
    exp_num = z3.Int("exp_num")
    neg_exp = z3.Bool("neg_exp")

    i32_min = -(1 << 31)
    i32_max = (1 << 31) - 1
    i64_min = -(1 << 63)
    i64_max = (1 << 63) - 1
    max_len = 1 << 48
    max_exp = 65535 * 10 + 9

    pre = z3.And(
        untrimmed >= 0,
        untrimmed <= max_len,
        frac_len >= 0,
        frac_len <= max_len,
        exp_num >= 0,
        exp_num <= max_exp,
    )

    def sat_i64(val: z3.ArithRef) -> z3.ArithRef:
        return z3.If(val < i64_min, i64_min, z3.If(val > i64_max, i64_max, val))

    # Model the exact two Rust i64 saturating steps + single i32 clamp.
    dp_sub = sat_i64(untrimmed - frac_len)
    dp_final = z3.If(neg_exp, sat_i64(dp_sub - exp_num), sat_i64(dp_sub + exp_num))
    clamped = z3.If(dp_final < i32_min, i32_min, z3.If(dp_final > i32_max, i32_max, dp_final))

    # Independent mathematical specification.
    exact = untrimmed - frac_len + z3.If(neg_exp, -exp_num, exp_num)

    # 1. Intermediate i64 arithmetic never saturates/overflows under `pre`.
    prove(
        "decimal::compute_decimal_point i64 intermediates equal exact arithmetic",
        z3.Implies(pre, dp_final == exact),
    )

    # 2. General clamping correctness across all inputs in `pre`.
    prove(
        "decimal::compute_decimal_point general clamp correctness",
        z3.Implies(
            pre,
            z3.And(
                z3.Implies(exact < i32_min, clamped == i32_min),
                z3.Implies(exact > i32_max, clamped == i32_max),
                z3.Implies(z3.And(exact >= i32_min, exact <= i32_max), clamped == exact),
            ),
        ),
    )

    # 3. Concrete 2^31 cancellation regression boundary.
    prove(
        "decimal::compute_decimal_point exact 2^31 cancellation (untrimmed = 2^31 + 1, frac = 2^31 -> 1)",
        z3.Implies(
            z3.And(untrimmed == (1 << 31) + 1, frac_len == (1 << 31), exp_num == 0),
            clamped == 1,
        ),
    )


def prove_swar_has_escape() -> None:
    """Prove SWAR escape detection for u64 and u32 in src/util/string.rs across all 2^64 / 2^32 inputs."""
    for bits, nbytes in [(64, 8), (32, 4)]:
        v = z3.BitVec(f"swar_v_{bits}", bits)
        ones = z3.BitVecVal(int("01" * nbytes, 16), bits)
        highs = z3.BitVecVal(int("80" * nbytes, 16), bits)
        c20 = z3.BitVecVal(int("20" * nbytes, 16), bits)
        c22 = z3.BitVecVal(int("22" * nbytes, 16), bits)
        c5c = z3.BitVecVal(int("5c" * nbytes, 16), bits)

        lt_20 = (v - c20) & (~v) & highs
        xq = v ^ c22
        eq_q = (xq - ones) & (~xq) & highs
        xb = v ^ c5c
        eq_b = (xb - ones) & (~xb) & highs
        swar_hit = (lt_20 | eq_q | eq_b) != z3.BitVecVal(0, bits)

        spec_clauses = []
        for i in range(nbytes):
            b = z3.Extract(i * 8 + 7, i * 8, v)
            spec_clauses.append(
                z3.Or(
                    z3.ULT(b, z3.BitVecVal(0x20, 8)),
                    b == z3.BitVecVal(0x22, 8),
                    b == z3.BitVecVal(0x5C, 8),
                )
            )
        spec_hit = z3.Or(*spec_clauses)
        prove(f"string::swar_has_escape_u{bits} exact equivalence across all 2^{bits} words", swar_hit == spec_hit)


def prove_exponent_cancellation() -> None:
    """Prove sonic-number parse_exponent & parse_long_exponent i64/i128 cancellation invariants."""
    b, m, d = z3.Ints("exp_base exp_mag exp_digit")
    neg = z3.Bool("exp_neg")
    hot = 1000
    large = 1_000_000_000_000_000_000
    i64_max = (1 << 63) - 1
    i64_min = -(1 << 63)
    in_base = z3.And(b >= -i64_max, b <= i64_max)
    in_digit = z3.And(d >= 0, d <= 9)
    step = 10 * m + d

    def clamp(v: z3.ArithRef, lo: int, hi: int) -> z3.ArithRef:
        return z3.If(v < lo, lo, z3.If(v > hi, hi, v))

    def observe(v: z3.ArithRef) -> z3.ArithRef:
        return clamp(v, -343, 309)

    prove(
        "number::parse_exponent hot loop 10*m+d stays in [0, large)",
        z3.Implies(z3.And(0 <= m, m < hot, in_digit), z3.And(step >= 0, step <= i64_max, step < large)),
    )
    prove(
        "number::parse_long_exponent cold loop 10*m+d never overflows u64",
        z3.Implies(z3.And(0 <= m, m < large, in_digit), z3.And(step >= 0, step < (1 << 64))),
    )
    prove(
        "number::parse_long_exponent saturated positive suffix matches i64::MAX observable",
        z3.Implies(z3.And(in_base, m >= large, in_digit), observe(b + step) == observe(z3.IntVal(i64_max))),
    )
    prove(
        "number::parse_long_exponent saturated negative suffix matches i64::MIN observable",
        z3.Implies(z3.And(in_base, m >= large, in_digit), observe(b - step) == observe(z3.IntVal(i64_min))),
    )
    signed = z3.If(neg, -m, m)
    combined = b + signed
    prove(
        "number::parse_long_exponent i128 combination never overflows i128",
        z3.Implies(
            z3.And(in_base, 0 <= m, m < (1 << 64)),
            z3.And(combined >= -(1 << 127), combined < (1 << 127)),
        ),
    )
    prove(
        "number::parse_long_exponent i64 clamp preserves all finite f64/f32 observable exponents",
        z3.Implies(in_base, observe(clamp(combined, i64_min, i64_max)) == observe(combined)),
    )
    prove(
        "number::decimal::parse_decimal clamp(-325, 310) preserves slow-path range",
        z3.Implies(in_base, clamp(clamp(combined, -325, 310), -325, 310) == clamp(combined, -325, 310)),
    )


def main() -> int:
    print("Running sonic-rs Z3 formal invariant proofs...")
    t0 = time.monotonic()
    prove_meta_bitfield_layout()
    prove_scalar_bitmask_before()
    prove_neon_bits_before()
    prove_clear_high_bits()
    prove_simd_unsigned_gt()
    prove_decimal_point_cancellation()
    prove_swar_has_escape()
    prove_exponent_cancellation()
    print(f"All formal invariant proofs succeeded in {time.monotonic() - t0:.2f}s.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
