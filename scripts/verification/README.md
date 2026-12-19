# Parser checks and measurements

Run from the repository root. The standalone benchmark crate and Python
checks add no dependencies to the library.

## Reproduce

```sh
cargo test --manifest-path sonic-number/Cargo.toml
cargo test --lib --tests
cargo test --features utf8_lossy --lib --tests
cargo test --release --lib --tests
python3 -m venv target/proof
target/proof/bin/python -m pip install z3-solver
for check in exponents escapes masks utf8; do
  target/proof/bin/python "scripts/verification/$check.py" || exit 1
done
```

Run Python with assertions enabled. Each negated property should be UNSAT.
The UTF-8 script also asks for a SAT witness under the old policy.

## What was checked

* Exponents. A long fraction or integer can cancel an equally long exponent.
  Rounding the exponent independently loses that cancellation. The model
  checks accumulation bounds, saturation once another digit cannot affect
  classification, decimal point displacement and the slow-path clamp.
  Rust tests exercise signed zero, checked and padded paths and exact
  halfway values. Correct rounding of all floating point inputs is open.
* Escapes. A bounded public API comparison first exposed invalid hexadecimal
  escapes in ignored values. The model now indexes the Rust lookup table
  with four symbolic bytes, checks both acceptance and value, and checks
  cursor progress for adjacent escapes. Raw skipping validates syntax and
  keeps the existing policy for unpaired UTF-16 surrogates.
* Scanning. The model uses the little-endian NEON mask constants to check
  the first matching lane in 32 and 64 byte blocks. A 16 byte key probe
  may commit only when the first special byte is a closing quote.
  Escapes, control bytes and misses restart at the original cursor.
* UTF-8. A separate symbolic model predicted that a skipped string could
  leave an error pending and a later bytes field could clear it. Rust
  regressions replay both witnesses. The model assumes the reader supplies
  the first invalid offset and correctly rescans the remaining suffix.
  A strict reader rejects consumed errors without rejecting future items.

These are local models with selected source constants and handwritten
transitions. They do not verify the Rust compiler, pointer operations,
SIMD intrinsics, all CPU targets or the entire parser. Review the models
alongside changes to the corresponding functions.

## Measure two revisions

Use the same harness, toolchain, target features and dependency versions.
Copy this directory into the baseline checkout if it predates the harness.
Run this in each checkout with a distinct absolute output directory.

```sh
cargo build --release --manifest-path scripts/verification/Cargo.toml --target-dir "$OUT"
```

From the candidate root, set BASE and NEW to the respective output directories.

```sh
for b in numbers strings documents; do
  python3 scripts/verification/paired.py "$BASE/release/$b" "$NEW/release/$b" 16 "target/$b.json"
done
```

The driver warms each executable, alternates AB and BA and reports median
nanoseconds per operation for each build, the median paired time change
and a per-case 95% bootstrap interval. Negative means faster. Numbers are
normalized per number, including arrays. Documents are parsed as IgnoredAny
with file reads outside the timer. Strings exercise ignored struct fields,
IgnoredAny and get_from_str. These workloads carry no production weights.

## Optimization sequence

Checking adjacent escapes together avoids repeatedly entering the scanner.
A preliminary two-vector test helped long runs but rescanned hits. A full
64-bit lane mask lets the scanner find the first hit directly. Shorter
tails use 32 bytes or scalar code. Applying a 16-byte probe to every
string regressed several lengths, so only checked object keys use it.
Forcing the whole string scanner out of line improved some isolated
measurements but regressed several complete documents. Always compare both.

## Symbolic rediscovery

[Replay four known failures](rediscovery/README.md) against upstream c143c0e, two temporary controls and committed HEAD.
