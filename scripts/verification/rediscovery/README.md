# Symbolic replay of four known parser failures

Run from the PR checkout with upstream commit c143c0e available locally.
Use Bash, Git, tar, shasum, Python 3 with z3-solver==4.13.4.0, Cargo
and rustc 1.94.0 (tested on Apple ARM64).

```sh
bash scripts/verification/rediscovery/run.sh
```

The script archives the baseline and committed HEAD into a fresh directory.
It prints the location and leaves the builds, LLVM IR, SMT-LIB queries,
witness.json, hashes and replay.log there for inspection. No working-tree
edits enter the comparison. The LLVM reader expects the specific optimized
IR layout of these probes. Compiler or target changes can break extraction.

## What the solver checks

* In a temporary baseline copy, build.sh adds two probes and forces inlining.
  For the digit zero with symbolic sign, compare the returned bits to the
  signed f64 specification. For one escaped u followed by four alphanumeric
  bytes and a quote, require four hex digits. Request exactly one invalid
  digit to make the counterexample easy to read.
* steps.py extracts the two guarded updates and substitutes a decoded digit.
  solve.py interprets their straight-line LLVM instructions over seven
  symbolic digits, including leading zeros. It compares each accumulator
  with exact base-ten accumulation. The first disagreements are 10,000
  and 655,360 respectively (SAT there, UNSAT below each in this domain).
  A separate query asks for a displacement error below -325.
* For exponent n, place n-1 zeros after the decimal point before a 1
  and append e followed by n. The exact result is 1. For Decimal, replace
  the 1 with the digits of (2^53 + 2k + 1) times 5^53. This gives the
  midpoint 1 + (2k + 1)/2^53. Z3 selects a positive even lower offset k,
  so ties round to the bits of 1.0 plus k.

## Public API replay

Only after solving, make.py builds inputs from the witnesses. Two disposable
controls raise the exponent guards for this bounded experiment. They are
not proposed fixes. The Rust driver asserts the following observations
through from_str with f64 and serde::de::IgnoredAny.

| Source | Zero | Malformed escape | Shifted 1 | Midpoint |
|---|---|---|---|---|
| Baseline | +0 | accepted | 0 | 0 |
| Main guard relaxed | +0 | accepted | 1 | 0 |
| Both guards relaxed | +0 | accepted | 1 | expected bits |
| PR | -0 | rejected | 1 | expected bits |

These are targeted rediscoveries of known failures. The symbolic argument
covers the probes and accumulator steps. Input construction, path selection
and rounding are checked by concrete replay. This does not prove the full
parser, all LLVM semantics or all inputs on the fixed revision.
