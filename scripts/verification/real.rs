use std::{hint::black_box, time::Instant};

use serde::de::IgnoredAny;
fn main() {
    for name in [
        "github_events",
        "twitter",
        "twitterescaped",
        "citm_catalog",
        "canada",
        "gsoc-2018",
        "golang_source",
        "synthea_fhir",
        "poet",
        "lottie",
    ] {
        let doc =
            std::fs::read_to_string(format!("benchmarks/benches/testdata/{name}.json")).unwrap();
        let run = || black_box(sonic_rs::from_str::<IgnoredAny>(black_box(&doc)).unwrap());
        run();
        let n = (8_000_000 / doc.len()).max(3);
        let start = Instant::now();
        for _ in 0..n {
            run();
        }
        println!(
            "{} {:.4}",
            name,
            start.elapsed().as_secs_f64() * 1e9 / n as f64
        );
    }
}
