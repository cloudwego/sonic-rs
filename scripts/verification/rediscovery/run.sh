#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(git rev-parse --show-toplevel)
base=c143c0e7138ae0fe1d4e1ecb928d0d42c108880d
fixed=$(git rev-parse HEAD)
work=$(mktemp -d)
cd "$work"
echo "Artifacts in $PWD, comparing $base and $fixed"
unset PYTHONOPTIMIZE
python3 -c 'import z3; print(z3.get_version_string())'
mkdir base fixed ir
git -C "$root" archive "$base" | tar xf - -C base
git -C "$root" archive "$fixed" | tar xf - -C fixed
export CARGO_TARGET_DIR="$PWD/target"
bash "$here/build.sh"
python3 "$here/steps.py"
rustc --crate-type lib --emit=llvm-ir -O steps.rs
python3 "$here/solve.py" | tee solve.log
shasum -a 256 probes.ll steps.ll witness.json *.smt2 > sealed.sha
python3 "$here/make.py"
shasum -a 256 -c sealed.sha
for v in base main_only both fixed; do
    cargo run --release --manifest-path "check_$v/Cargo.toml" --bin verify
done | tee replay.log
