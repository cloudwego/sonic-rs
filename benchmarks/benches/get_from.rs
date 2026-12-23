#[macro_use]
extern crate criterion;
use std::io::Read;

use criterion::{BatchSize, Criterion, criterion_group};

fn bench_get(c: &mut Criterion) {
    let core_ids = core_affinity::get_core_ids().unwrap();
    core_affinity::set_for_current(core_ids[0]);

    let mut data = Vec::new();
    let root = env!("CARGO_MANIFEST_DIR").to_owned();
    std::fs::File::open(root + concat!("/benches/testdata/twitter.json"))
        .unwrap()
        .read_to_end(&mut data)
        .unwrap();
    let data = unsafe { std::str::from_utf8_unchecked(&data) };

    // verify sonic-rs parse
    let rpath = ["search_metadata", "count"];
    let gpath = "search_metadata.count";
    let gout = gjson::get(data, gpath);
    let rout = unsafe { sonic_rs::get_unchecked(data, &rpath) };
    assert_eq!(rout.unwrap().as_raw_str(), gout.str());

    let mut group = c.benchmark_group("twitter");

    group.bench_with_input("sonic-rs::get_unchecked_from_str", data, |b, data| {
        b.iter_batched(
            || data,
            |json| unsafe { sonic_rs::get_unchecked(json, &rpath) },
            BatchSize::SmallInput,
        )
    });

    group.bench_with_input("sonic-rs::get_from_str", data, |b, data| {
        b.iter_batched(
            || data,
            |json| sonic_rs::get(json, &rpath),
            BatchSize::SmallInput,
        )
    });

    group.bench_with_input("gjson::get_from_str", data, |b, data| {
        b.iter_batched(
            || data,
            |json| gjson::get(json, gpath),
            BatchSize::SmallInput,
        )
    });
}

fn bench_get_many(c: &mut Criterion) {
    let json = format!(
        r#"{{"id":1,"value":42,"status":200,"latency":35,"ignored":"{}"}}"#,
        "x".repeat(2048)
    );
    let mut tree = sonic_rs::PointerTree::new();
    for key in ["value", "status", "latency"] {
        tree.add_path([key]);
    }

    let mut group = c.benchmark_group("get_many");
    group.bench_function("allocated_results", |b| {
        b.iter(|| sonic_rs::get_many(std::hint::black_box(json.as_str()), &tree).unwrap())
    });
    let mut scratch = Vec::new();
    let mut results = [None, None, None];
    group.bench_function("reused_storage", |b| {
        b.iter(|| {
            sonic_rs::get_many_into(
                std::hint::black_box(json.as_str()),
                &tree,
                &mut results,
                &mut scratch,
            )
            .unwrap();
            std::hint::black_box(&results);
        })
    });
}

criterion_group!(benches, bench_get, bench_get_many);
criterion_main!(benches);
