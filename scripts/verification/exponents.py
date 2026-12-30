"""Inductive numeric invariants for exponent parsing. Assumes a valid Rust slice."""

from pathlib import Path
import re
import z3 as z

src = Path("sonic-number/src")
s = (src / "lib.rs").read_text()
decimal = (src / "decimal.rs").read_text()
hot, large = map(
    lambda t: int(t.replace("_", "")), re.findall(r"if magnitude >= ([\d_]+)", s)
)
low, high = map(int, re.search(r"point.clamp\((-?\d+), (\d+)\)", decimal).groups())
assert "base.saturating_add" in s and "base as i128 + signed" in s


def prove(name, pre, bad):
    solver = z.Solver()
    solver.add(pre, bad)
    if solver.check() != z.unsat:
        raise RuntimeError(name, solver.model())
    print("UNSAT", name)


def clamp(v, l, h):
    return z.If(v < l, l, z.If(v > h, h, v))


def observe(v):
    return clamp(v, -343, 309)


b, m, d, t, f, i, n = z.Ints("base prefix digit trailing fractional cursor length")
neg = z.Bool("negative")
L = 2**63 - 1
B = z.And(-L <= b, b <= L)
digit = z.And(d >= 0, d <= 9)
step = 10 * m + d
# Prefix invariant: before saturation, m is the exact decimal prefix.
prove(
    "hot multiply/add exact i64",
    z.And(0 <= m, m < hot, digit),
    z.Or(step > L, step < 0, step >= large),
)
prove(
    "cold multiply/add exact u64",
    z.And(0 <= m, m < large, digit),
    z.Or(step >= 2**64, step < 0),
)
# Once this threshold was crossed, consuming one more digit guarantees saturation.
prove("saturated suffix invariant", z.And(m >= large, digit), step < large)
prove(
    "all remaining positive suffixes",
    z.And(B, m >= large, digit),
    observe(b + step) != observe(L),
)
prove(
    "all remaining negative suffixes",
    z.And(B, m >= large, digit),
    observe(b - step) != observe(-L - 1),
)
signed = z.If(neg, -m, m)
v = b + signed
prove(
    "exact signed i128 combination",
    z.And(B, 0 <= m, m < 2**64),
    z.Or(v < -(2**127), v >= 2**127),
)
prove(
    "i64 saturation preserves relevant exponents",
    B,
    observe(clamp(v, -L - 1, L)) != observe(v),
)
prove(
    "decimal clamp preserves slow path",
    B,
    clamp(clamp(v, low, high), -325, 310) != clamp(v, -325, 310),
)
prove(
    "cursor progress",
    z.And(0 <= i, i < n, n <= L),
    z.Or(i + 1 > n, n - i - 1 >= n - i, i + 1 > L),
)
prove(
    "slow decimal position after removing trailing zeros",
    z.And(0 <= t, t <= n, n <= L, 0 <= f, f <= L),
    z.Or(n - f != (-f + t) + (n - t), n - f > L, n - f < -L),
)
# The explicit sign bit is used by checked and padded floating zero paths.
shift = int(re.search(r"negative as u64.*<< (\d+)", s)[1])
bit = z.BitVec("negative_bit", 1)
prove(
    "signed zero IEEE bits",
    True,
    (z.ZeroExt(63, bit) << shift)
    != z.If(bit == 1, z.BitVecVal(1 << 63, 64), z.BitVecVal(0, 64)),
)
