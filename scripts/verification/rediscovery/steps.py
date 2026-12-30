from pathlib import Path
import re

p = Path("base/sonic-number/src")
a = (p / "lib.rs").read_text()
b = (p / "decimal.rs").read_text()
assert "while is_digit!(data, *index) {\n        *index += 1;" in a
assert "exponent -= *index as i32 - dot_pos as i32;" in a
assert "d.decimal_point += if neg_exp { -exp_num } else { exp_num };" in b
fast = re.search(
    r"while (exponent < \d+) && is_digit!.*?\{\s*(exponent = [^;]+;)", a, re.S
)
slow = re.search(r"if (exp_num < 0x\w+) \{\s*(exp_num = [^;]+;)", b)
src = "#![no_std]\n"
for name, acc, m in [("main_step", "exponent", fast), ("slow_step", "exp_num", slow)]:
    stmt = m[2].replace("digit!(data, *index)", "digit")
    src += f"#[no_mangle]\npub fn {name}(mut {acc}:i32, digit:u8)->i32 {{\n    if {m[1]} {{ {stmt} }}\n    {acc}\n}}\n"
Path("steps.rs").write_text(src)
