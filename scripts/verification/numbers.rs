use std::{hint::black_box as bb, time::Instant};
fn main() {
    let sets = [
        (
            "int",
            "1 12 12345 12345678 1234567890123456 18446744073709551615",
        ),
        (
            "decimal",
            "0.1 1.25 3.141592653589793 12345678.91 0.00000000235 123.456",
        ),
        (
            "exp",
            "1e3 6.022e23 1.23e-4 2.45E+120 1e-35 1.7976931348623157e308",
        ),
        ("zero", "0 -0 -0.0 0.0 0e12 -0.00E+2"),
        ("f32", "1.5 3.14e-3 1234567.25 1e10 1.23456789 0.01"),
        (
            "array",
            "0 1234567890 -12.3 3.14159 4.2e-15 100000000000000001 0.01 12345.0 -0.0 6.022e23",
        ),
        ("array_zero", "0 -0 -0.0 0.0 0e12 -0.00E+2"),
        (
            "array_exp",
            "1e3 6.022e23 1.23e-4 2.45E+120 1e-35 1.7976931348623157e308",
        ),
        (
            "array_decimal",
            "0.1 1.25 3.141592653589793 12345678.91 0.00000000235 123.456",
        ),
        (
            "slow",
            "1.00000000000000011102230246251565404236316680908203125 2.2250738585072014e-308 \
             5e-324",
        ),
    ];
    for (name, src) in sets {
        let items: Vec<_> = src
            .split_whitespace()
            .map(|s| (s.trim_start_matches('-').as_bytes(), s.starts_with('-')))
            .collect();
        let array = format!("[{}]", src.replace(' ', ", "));
        let step = || {
            if name.starts_with("array") {
                bb(sonic_rs::from_str::<Vec<f64>>(bb(&array)).unwrap());
            } else {
                for &(s, neg) in &items {
                    let mut i = 0;
                    if name == "f32" {
                        bb(sonic_number::parse_float32(bb(s), &mut i, bb(neg)).unwrap());
                    } else {
                        bb(sonic_number::parse_number(bb(s), &mut i, bb(neg)).unwrap());
                    }
                    bb(i);
                }
            }
        };
        for _ in 0..5000 {
            step()
        }
        let n = if name == "slow" {
            30000
        } else if name.starts_with("array") {
            200000
        } else {
            700000
        };
        let t = Instant::now();
        for _ in 0..n {
            step()
        }
        println!(
            "{} {:.5}",
            name,
            t.elapsed().as_secs_f64() * 1e9 / (n * items.len()) as f64
        );
    }
}
