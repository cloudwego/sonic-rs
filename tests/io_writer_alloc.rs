//! `to_writer_io` allocates no scratch buffer for strings.
//!
//! This file has its own test binary because it installs a counting global allocator.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};

use serde::Serialize;

struct Counting;

thread_local! {
    // Only allocations made by the test thread are counted.
    static COUNTING: Cell<bool> = const { Cell::new(false) };
}

fn counting() -> bool {
    COUNTING.try_with(Cell::get).unwrap_or(false)
}

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if counting() {
            ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        }
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if counting() {
            ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
        }
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[derive(Serialize)]
struct Message<'a> {
    id: u64,
    plain: &'a str,
    escaped: &'a str,
    tags: [&'a str; 2],
    ratio: f64,
    flag: Option<bool>,
}

#[test]
fn strings_are_written_without_allocating() {
    let plain = "plain text é雪🦀 ".repeat(16 * 1024);
    let escaped = "\"quoted\"\n\t\\ \u{1}".repeat(16 * 1024);
    let value = Message {
        id: u64::MAX,
        plain: &plain,
        escaped: &escaped,
        tags: ["a", "\u{0}"],
        ratio: 0.5,
        flag: None,
    };
    let expected = sonic_rs::to_vec(&value).unwrap();
    let mut out = vec![0u8; expected.len()];

    ALLOCATIONS.store(0, Ordering::SeqCst);
    COUNTING.with(|on| on.set(true));
    let result = sonic_rs::to_writer_io(&mut out[..], &value);
    COUNTING.with(|on| on.set(false));

    result.unwrap();
    assert_eq!(ALLOCATIONS.load(Ordering::SeqCst), 0);
    assert_eq!(out, expected);
}
