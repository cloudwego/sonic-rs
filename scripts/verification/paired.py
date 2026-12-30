"""Compare two binaries printing a workload and ns per operation per line."""

import json
import random
import statistics as st
import subprocess
import sys
from pathlib import Path

if len(sys.argv) != 5 or int(sys.argv[3]) < 2:
    raise SystemExit("usage: paired.py BASE NEW PAIRS OUTPUT.json")


def run(name):
    return {
        k: float(v)
        for k, v in [
            s.split()
            for s in subprocess.check_output(
                [sys.argv[1 if name == "A" else 2]], text=True
            ).splitlines()
        ]
    }


for name in "AB":
    run(name)
pairs = []
for i in range(int(sys.argv[3])):
    pairs.append({n: run(n) for n in ("AB" if i % 2 == 0 else "BA")})
Path(sys.argv[4]).write_text(json.dumps(pairs, indent=2))
rng = random.Random(2026)
for k in pairs[0]["A"]:
    a, b = [[p[n][k] for p in pairs] for n in "AB"]
    ratios = [(v / u - 1) * 100 for u, v in zip(a, b)]
    bs = sorted(st.median(rng.choices(ratios, k=len(ratios))) for _ in range(10000))
    print(
        f"{k} {st.median(a):.3f} {st.median(b):.3f} {st.median(ratios):+.2f}% [{bs[249]:+.2f}, {bs[9749]:+.2f}]"
    )
