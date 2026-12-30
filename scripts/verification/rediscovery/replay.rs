use serde::de::IgnoredAny;
use sonic_rs::from_str;
fn main() {
    let zero = from_str::<f64>("ZERO").unwrap().to_bits();
    let doc = r#""\uNIBBLES""#;
    let skip = from_str::<IgnoredAny>(doc).is_ok();
    let n: usize = MAIN_EXP;
    let main = format!("0.{}1e{n}", "0".repeat(n - 1));
    let number = from_str::<f64>(&main).unwrap();
    let n: usize = SLOW_EXP;
    let slow = format!("0.{}MANTISSAe{n}", "0".repeat(n - 1));
    let value = from_str::<f64>(&slow).unwrap().to_bits();
    let expected: u64 = EXPECTED;
    println!("KIND signed-zero={zero:#018x} skipped={skip} shifted={number} midpoint={value:#018x} expected={expected:#018x}");
    match "KIND" {
        "base" => assert!(zero == 0 && skip && number == 0.0 && value == 0),
        "main_only" => assert!(zero == 0 && skip && number == 1.0 && value == 0),
        "both" => assert!(zero == 0 && skip && number == 1.0 && value == expected),
        "fixed" => assert!(zero == 1 << 63 && !skip && number == 1.0 && value == expected),
        _ => unreachable!(),
    }
}
