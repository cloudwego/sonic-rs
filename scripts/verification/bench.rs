use std::{hint::black_box as bb, time::Instant};

use serde::{de::IgnoredAny, Deserialize};
#[derive(Deserialize)]
struct Rec {
    keep: u64,
}
fn main() {
    for (name, part, n) in [
        ("plain", "abcdef", 64),
        ("mixed", "abcdef中文xyz", 32),
        ("short_escape", r#"\n\t\"\\"#, 32),
        (
            "sparse",
            r#"abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz\u4e2d"#,
            6,
        ),
        ("dense", r#"\u4e2d\u6587"#, 32),
        ("pairs", r#"\uD83D\uDE04"#, 32),
        ("single", r#"\u0041"#, 1),
    ] {
        let doc = format!(r#"{{"unused":"{}","keep":73}}"#, part.repeat(n));
        for path in ["struct", "skip", "get"] {
            let step = || {
                let s = bb(doc.as_str());
                match path {
                    "struct" => {
                        bb(sonic_rs::from_str::<Rec>(s).unwrap().keep);
                    }
                    "skip" => {
                        bb(sonic_rs::from_str::<IgnoredAny>(s).unwrap());
                    }
                    _ => {
                        bb(sonic_rs::get_from_str(s, ["keep"]).unwrap());
                    }
                }
            };
            for _ in 0..2000 {
                step()
            }
            let iterations = if name == "dense" || name == "pairs" {
                25000
            } else if name == "short_escape" {
                15000
            } else {
                130000
            };
            let start = Instant::now();
            for _ in 0..iterations {
                step()
            }
            println!(
                "{path}_{name} {:.4}",
                start.elapsed().as_secs_f64() * 1e9 / iterations as f64
            );
        }
    }
}
