"""Model a single transition at entry just after a consumed backslash."""

from pathlib import Path
import ast
import re
import z3 as z

s = (
    Path("src/parser.rs")
    .read_text()
    .split("fn skip_escaped_chars(")[1]
    .split("// skip_string skips")[0]
)
bound = int(re.search(r"remain\(\) < (\d+)", s)[1])
peek = int(re.search(r"peek_n\((\d+)\)", s)[1])
again, done, short, slash = map(int, re.findall(r"self.read.eat\((\d+)\)", s))
assert r"if *next == b'\\'" in s
tab = (
    Path("src/util/string.rs")
    .read_text()
    .split("pub const ESCAPED_TAB: [u8; 256] = ")[1]
    .split(";")[0]
)
values = ast.literal_eval(re.sub(r"/\*.*?\*/", "", tab))
assert len(values) == 256
assert {i for i, v in enumerate(values) if v} == set(b'"\\/bfnrt')
n, i = z.Ints("length index")
next_byte = z.BitVec("following", 8)
left = n - i
pre = z.And(i >= 0, i <= n, n < 2**63)


def prove(name, bad):
    solver = z.Solver()
    solver.add(pre, bad)
    if solver.check() != z.unsat:
        raise RuntimeError(name, solver.model())
    print(name, "UNSAT")


prove("short escape consumes one", z.And(left > 0, i + short != i + 1))
prove(
    "truncated escape rejected and peek bounded",
    z.Or((left >= bound) != (left >= 6), z.And(left >= bound, left < peek)),
)
# Scalar reference consumes u and four digits, then starts the next escape if appropriate.
ref = i + 5 + z.If(next_byte == 92, 1, 0)
new = i + z.If(next_byte == 92, again, done)
prove(
    "successor and progress", z.And(left >= bound, z.Or(new != ref, new > n, new <= i))
)
print("PASS short escape table and cursor model")
assert r"if self.read.peek() == Some(b'\\')" in s
step = i + short + z.If(z.And(left > short, next_byte == 92), slash, 0)
prove(
    "adjacent short escape",
    z.And(
        left >= 1,
        z.Or(
            step != i + 1 + z.If(z.And(left >= 2, next_byte == 92), 1, 0),
            step > n,
            step <= i,
        ),
    ),
)

# Materialize the actual overlapping tables, then index them symbolically.
source = Path("src/util/unicode.rs").read_text()
table = ast.literal_eval(
    source.split("const DIGIT_TO_VAL32: [u32; 886] = ")[1].split(";")[0]
)
offsets = [
    int(v or 0)
    for v in re.findall(r"DIGIT_TO_VAL32\[(?:(\d+) \+ )?src\[\d\] as usize\]", source)
]
assert len(table) == 886 and len(offsets) == 4
assert "v1 | v2 | v3 | v4" in source and "> u16::MAX as u32" in s
word = z.BitVecVal(0, 32)
valid = []
expected = z.BitVecVal(0, 32)
for j, offset in enumerate(offsets):
    byte = z.BitVec(f"hex_{j}", 8)
    assert offset + 256 <= len(table)
    lookup = z.BitVecVal(0xFFFFFFFF, 32)
    for index, value in enumerate(table[offset : offset + 256]):
        if value != 0xFFFFFFFF:
            lookup = z.If(byte == index, value, lookup)
    word = word | lookup
    c = z.ZeroExt(24, byte)
    number = z.And(c >= 48, c <= 57)
    upper = z.And(c >= 65, c <= 70)
    lower = z.And(c >= 97, c <= 102)
    valid.append(z.Or(number, upper, lower))
    expected = 16 * expected + z.If(number, c - 48, z.If(upper, c - 55, c - 87))
prove("hex syntax", z.ULE(word, 65535) != z.And(*valid))
prove("hex value", z.And(*valid, word != expected))
