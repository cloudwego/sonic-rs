"""UTF-8 cursor policy. Assume a correct first-error offset and suffix rescan."""

import z3 as z


def check(label, bad):
    s = z.Solver()
    s.add(bad)
    r = s.check()
    print(label, r)
    assert r == z.unsat, s.model()


x = z.BitVec("x", 8)
u = z.BitVecVal(2**64 - 1, 64)
first = z.If(z.UGE(x, 128), z.BitVecVal(1, 64), u)
ordinary = z.And(z.UGE(x, 32), x != 34, x != 92)
check(
    "manual single raw byte",
    z.And(ordinary, z.Not(z.ULT(first, 3))) != z.And(ordinary, z.ULT(x, 128)),
)
start, end, marker, next_error = z.Ints("start end marker next_error")
valid = z.And(0 <= start, start < end, end <= next_error, marker >= 0)


def transition(allowed):
    past = marker < end
    return z.Or(z.Not(past), allowed), z.If(z.And(past, allowed), next_error, marker)


strict, _ = transition(False)
check("strict skip and lazy reject consumed error", z.And(valid, marker < end, strict))
check(
    "strict current item unaffected by later error",
    z.And(valid, marker >= end, z.Not(strict)),
)
byte_ok, after = transition(marker >= start)
check("bytes cannot forgive earlier error", z.And(valid, marker < start, byte_ok))
check(
    "own bytes allowed, suffix tracked",
    z.And(
        valid, marker >= start, marker < end, z.Or(z.Not(byte_ok), after != next_error)
    ),
)
check(
    "future marker unchanged",
    z.And(valid, marker >= end, z.Or(after != marker, z.Not(byte_ok))),
)
_, lossy = transition(True)
check(
    "lossy advances only on consumed error",
    z.And(valid, marker >= start, lossy != z.If(marker < end, next_error, marker)),
)
skip_end = z.Int("skip_end")
skip_ok = z.substitute(strict, (end, skip_end))
# Marker is either in the skipped string, the following bytes field, or absent.
doc_end = z.Int("doc_end")
layout = z.And(
    valid,
    0 < skip_end,
    skip_end <= start,
    end < doc_end,
    next_error >= doc_end,
    z.Or(marker < skip_end, z.And(marker >= start, marker < end), marker >= doc_end),
)
accepted = z.And(skip_ok, byte_ok, after >= doc_end)
check(
    "ignored then bytes document equivalence",
    z.And(layout, accepted != (marker >= skip_end)),
)

# Positive control: the old bytes policy ignored the beginning of the field.
old_ok, old_marker = transition(True)
s = z.Solver()
s.add(layout, marker < skip_end, old_ok, old_marker >= doc_end)
assert s.check() == z.sat
print("Old policy admits a skipped error:", s.model())
