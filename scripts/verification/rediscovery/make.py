from pathlib import Path
import json

w = json.loads(Path("witness.json").read_text())
k = w["ulp"]
num = (2**53 + 2 * k + 1) * 5**53
assert len(str(num)) == 54 and k % 2 == 0
print(
    "midpoint numerator", num, "over 10^53, expected bits", hex(0x3FF0000000000000 + k)
)
root = Path.cwd()
src = Path(__file__).with_name("replay.rs").read_text()
for name in ["base", "main_only", "both", "fixed"]:
    p = Path(root) / ("check_" + name)
    p.mkdir(exist_ok=True)
    (p / "Cargo.toml").write_text(
        f"""[package]
name="replay_{name}"
version="0.1.0"
edition="2021"
[dependencies]
serde="1"
sonic-rs={{path="../{name}"}}
[[bin]]
name="verify"
path="verify.rs"
"""
    )
    (p / "verify.rs").write_text(
        src.replace("ZERO", w["zero"])
        .replace("NIBBLES", w["skip"])
        .replace("MAIN_EXP", str(w["main"]["exp"]))
        .replace("SLOW_EXP", str(w["slow"]["exp"]))
        .replace("MANTISSA", str(num))
        .replace("EXPECTED", str(0x3FF0000000000000 + k))
        .replace("KIND", name)
    )

# Relax only the relevant guards in disposable copies for seven-digit inputs.
import shutil

for source, target, file, old, new in [
    (
        "base",
        "main_only",
        "lib.rs",
        "while exponent < 1000 &&",
        "while exponent < 100000000 &&",
    ),
    (
        "main_only",
        "both",
        "decimal.rs",
        "if exp_num < 0x10000",
        "if exp_num < 100000000",
    ),
]:
    shutil.copytree(source, target)
    path = Path(target) / "sonic-number/src" / file
    code = path.read_text()
    assert code.count(old) == 1
    path.write_text(code.replace(old, new))
