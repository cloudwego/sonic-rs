"""Model little-endian NEON mask reduction and exact first-match selection."""

from pathlib import Path
import re
import z3 as z

src = Path("sonic-simd/src/neon.rs").read_text()
tab = [
    int(v, 16)
    for v in re.findall(
        "0x[0-9a-fA-F]+", src.split("const BIT_MASK_TAB")[1].split("];")[0]
    )
]
assert len(tab) == 16


def check(name, bad):
    s = z.Solver()
    s.add(bad)
    if s.check() != z.unsat:
        raise RuntimeError(name, s.model())
    print(name, "UNSAT")


def add(a, b):
    v = a + b
    return [v[j] + v[j + 1] for j in range(0, len(v), 2)]


for n in (32, 64):
    x = [z.BitVec(f"b{j}", 8) for j in range(n)]
    flags = [z.Or(b == 34, b == 92, z.ULE(b, 31)) for b in x]
    v = [
        z.If(f, z.BitVecVal(255, 8), z.BitVecVal(0, 8)) & tab[j % 16]
        for j, f in enumerate(flags)
    ]
    p = add(v[:16], v[16:32])
    q = add(p, p if n == 32 else add(v[32:48], v[48:]))
    m = z.Concat(*reversed(add(q, q)[: n // 8]))
    check(
        f"{n} empty iff ordinary",
        (m == 0) != z.And(*[z.And(b != 34, b != 92, z.UGE(b, 32)) for b in x]),
    )
    for j in range(n):
        low = m & ((1 << (j + 1)) - 1)
        check(
            f"{n} first at {j}",
            (low == 1 << j) != z.And(flags[j], *[z.Not(t) for t in flags[:j]]),
        )
    off, remain = z.Ints("off remain")
    check(
        f"{n} progress",
        z.And(
            remain >= n,
            off >= 0,
            off < n,
            z.Or(off + 1 > remain, off + 1 <= 0, n > remain),
        ),
    )
    # Widening a non-empty 32-bit mask cannot change its first set bit.
    if n == 32:
        check("32 to 64 high bits clear", z.Extract(63, 32, z.ZeroExt(32, m)) != 0)
r = z.Int("remaining")
width = z.If(r >= 64, 64, z.If(r >= 32, 32, 0))
check("slice dispatch", z.And(r >= 0, z.Or(width > r, (width == 0) != (r < 32))))

x = [z.BitVec(f"key{i}", 8) for i in range(16)]
flags = [z.Or(c == 34, c == 92, z.ULE(c, 31)) for c in x]
v = [z.If(t, z.BitVecVal(255, 8), z.BitVecVal(0, 8)) for t in flags]
packed = z.Concat(
    *reversed([z.Extract(11, 4, z.Concat(v[j + 1], v[j])) for j in range(0, 16, 2)])
)
ordinary = [z.And(c != 34, c != 92, z.UGE(c, 32)) for c in x]
for stride, mask in [
    (4, packed),
    (1, z.Concat(*reversed([z.Extract(7, 7, b) for b in v]))),
]:
    hit = z.IntVal(0)
    ref = z.IntVal(0)
    for j in reversed(range(16)):
        # First set bit / stride is j iff lower groups are zero and this group is nonzero.
        first = z.And(
            (mask & ((1 << (stride * j)) - 1)) == 0,
            z.Extract(stride * j + stride - 1, stride * j, mask) != 0,
        )
        check(f"{stride} first {j}", first != z.And(flags[j], *ordinary[:j]))
        hit = z.If(z.And(first, x[j] == 34), j + 1, hit)
        ref = z.If(ordinary[j], ref, z.If(x[j] == 34, j + 1, 0))
    check(f"{stride} quote consumed exactly or unchanged fallback", hit != ref)
    check(f"{stride} in bounds", z.Or(hit < 0, hit > 16))
