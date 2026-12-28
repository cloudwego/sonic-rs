//! A checked skip keeps the containers it is inside as bits in one word, so skipping a value
//! nested up to 63 levels deep allocates no more than skipping a flat one.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};

use serde::Deserialize;
use sonic_rs::{LazyValue, PointerTree};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

/// Counts the allocations of the current thread (`realloc` and `alloc_zeroed` call `alloc`).
struct Counting;

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATIONS.try_with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[derive(Deserialize)]
struct Known {
    known: u8,
}

/// Allocations made while skipping `value` as an unknown struct field, as a `LazyValue` and as
/// a `get_many` leaf.
fn allocations(value: &str) -> usize {
    let frame = format!(r#"{{"unknown":{value},"known":1}}"#);
    let mut tree = PointerTree::new();
    tree.add_path(["unknown"]);
    let before = ALLOCATIONS.with(Cell::get);
    let known = sonic_rs::from_str::<Known>(&frame).unwrap().known;
    black_box(sonic_rs::from_str::<LazyValue<'_>>(value).unwrap());
    black_box(sonic_rs::get_many(&frame, &tree).unwrap());
    let after = ALLOCATIONS.with(Cell::get);
    assert_eq!(known, 1);
    after - before
}

#[test]
fn skipping_a_nested_value_allocates_as_much_as_skipping_a_flat_one() {
    for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
        let nested = |depth: usize| format!("{}0{}", open.repeat(depth), close.repeat(depth));
        let flat = allocations(&nested(1));
        for depth in 2..=63 {
            assert_eq!(allocations(&nested(depth)), flat, "{}", nested(depth));
        }
    }
}
