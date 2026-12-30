from pathlib import Path
import re, json, z3 as z

ir = Path("probes.ll").read_text()
steps = Path("steps.ll").read_text()


def ret(name, ty):
    block = ir.split("@probe_" + name + "(")[1].split("}")[0]
    assert len(block.splitlines()) == 3
    return re.search(r"ret " + ty + r" (\w+)", block)[1]


def solve(name, *args):
    s = z.Solver()
    s.add(*args)
    Path(name + ".smt2").write_text(s.to_smt2())
    r = s.check()
    print(name, r)
    assert r != z.unknown
    if r == z.sat:
        print(s.model())
        return s.model()


def prove(name, *args):
    assert solve(name, *args) is None


sign = z.Bool("negative")
check = z.BitVecVal(int(ret("zero", "i64")), 64) != z.If(
    sign, z.BitVecVal(1 << 63, 64), z.BitVecVal(0, 64)
)
m = solve("sign", check)
zero = ("-" if z.is_true(m[sign]) else "") + "0"
chars = [z.BitVec(f"char{i}", 8) for i in range(4)]


def rng(b, l, h):
    return z.And(z.UGE(b, l), z.ULE(b, h))


hexes = [z.Or(rng(b, 48, 57), rng(b, 65, 70), rng(b, 97, 102)) for b in chars]
accept = {"true": True, "false": False}[ret("skip", "i1")]
bad = accept != z.And(*hexes)
# Restrict to printable letters/digits and exactly one invalid nibble for readability.
m = solve(
    "skip",
    bad,
    z.PbEq([(v, 1) for v in hexes], 3),
    *[z.Or(rng(b, 48, 57), rng(b, 65, 90), rng(b, 97, 122)) for b in chars],
)
skip = bytes(m.eval(b).as_long() for b in chars).decode()


# Translate only the straight-line i32 steps extracted from the original loops.
def transition(kind, acc, digit):
    block = steps.split("@" + kind + "_step(")[1].split("}")[0]
    env = {"%0": acc, "%digit": digit}

    def arg(a):
        return env[a] if a.startswith("%") else z.BitVecVal(int(a), 32)

    for line in block.splitlines()[2:]:
        if line.strip().startswith("ret "):
            return arg(line.split()[-1])
        dst, rhs = line.strip().split(" = ")
        args = [arg(a) for a in re.findall(r"%[\w.]+|(?<=, )\d+", rhs)]
        op = rhs.split()[0]
        if op == "icmp":
            assert "slt i32" in rhs
            env[dst] = args[0] < args[1]
        elif op == "zext":
            env[dst] = z.ZeroExt(24, args[0])
        elif op == "mul":
            env[dst] = args[0] * args[1]
        elif op == "add":
            env[dst] = args[0] + args[1]
        elif op == "select":
            env[dst] = z.If(*args)
        else:
            raise ValueError(rhs)
    raise ValueError(block)


out = {"zero": zero, "skip": skip}
for kind in ["main", "slow"]:
    ds = [z.BitVec(f"{kind}_digit{i}", 8) for i in range(7)]
    pre = [z.ULE(d, 9) for d in ds]
    exact = actual = z.BitVecVal(0, 32)
    for d in ds:
        actual = transition(kind, actual, d)
        exact = exact * 10 + z.ZeroExt(24, d)
    # Point displacement exactly cancels the exponent. Look for classification as zero.
    mismatch = actual - exact < -325
    # Leading zero padding is inert. First divergent step must have consumed a prefix >= guard.
    cap = int(
        re.search(r"icmp slt i32 %0, (\d+)", steps.split("@" + kind + "_step(")[1])[1]
    )
    prove(kind + "_below", *pre, z.ULT(exact, cap * 10), exact != actual)
    m = solve(kind, *pre, mismatch, z.ULT(exact, cap * 100))
    out[kind] = dict(exp=m.eval(exact).as_long(), parsed=m.eval(actual).as_long())
    print(kind, out[kind])
    # Does a smaller nonnegative exponent admit any disagreement?
    smallest = cap * 10
    assert solve(kind + "_boundary", *pre, exact == smallest, mismatch) is not None
    out[kind]["min"] = smallest
# Nontrivial ties between consecutive f64 values in [1,2), even lower mantissa.
k = z.Int("lower_ulp")
m = solve("tie", k > 0, k < 2**52 - 1, k % 2 == 0)
out["ulp"] = m[k].as_long()
Path("witness.json").write_text(json.dumps(out, indent=2))
