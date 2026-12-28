use std::{cell::UnsafeCell, fmt::Debug, sync::Arc};

use bumpalo::Bump;

// Represent a shared allocator.
#[derive(Debug, Default)]
#[repr(C, align(8))]
#[doc(hidden)]
pub struct Shared {
    json: Vec<u8>,
    alloc: UnsafeCell<Bump>,
}

impl Shared {
    pub fn get_alloc(&mut self) -> &mut Bump {
        self.alloc.get_mut()
    }

    /// Access the bump allocator through a shared `&Shared` reference.
    ///
    /// # Safety
    /// The caller must guarantee exclusive, non-reentrant access to this allocator for the
    /// entire lifetime of the returned `&Bump` reference (for example via `&mut Shared` or the
    /// unique `SharedArena`). No other thread may access allocator bookkeeping during that
    /// lifetime. Previously published allocations may be read concurrently provided they remain
    /// immutable and the arena remains alive.
    #[inline(always)]
    pub(crate) unsafe fn alloc_unchecked(&self) -> &Bump {
        &*self.alloc.get()
    }

    pub fn set_json(&mut self, json: Vec<u8>) {
        self.json = json;
    }

    pub(crate) fn json_mut_slice(&mut self) -> &mut [u8] {
        self.json.as_mut_slice()
    }
}

// SAFETY: `Shared` exposes no public `&Bump` API. `Value` instances only read immutable bytes
// previously allocated inside `Bump`'s heap chunks and never touch `self.alloc` directly.
// Exclusive mutation of `self.alloc` is gated by `&mut Shared` or the unique, non-`Clone`
// `SharedArena` writer handle; `Shared::drop` only runs once all `Arc<Shared>` handles drop.
unsafe impl Sync for Shared {}

/// Unique, non-`Clone` writer handle to a `Shared`'s `Bump` arena.
///
/// Allows a `Deserializer` to allocate multiple `Value`s into the same `Shared` arena
/// without ever constructing `&mut Shared` while `Arc<Shared>` has `strong_count > 1`.
pub(crate) struct SharedArena(Arc<Shared>);

/// Rotate a shared arena once it accumulates this many bytes while earlier `Value`s are still
/// alive, so a long stream that retains a few old values cannot pin unbounded memory forever.
const MAX_SHARED_ARENA_BYTES: usize = 256 * 1024;

impl SharedArena {
    #[inline]
    pub(crate) fn new() -> Self {
        let arc = Arc::new(Shared::default());
        Arc::as_ptr(&arc).expose_provenance();
        Self(arc)
    }

    /// Reclaim or rotate the arena before starting a new top-level `Value` parse:
    /// - If no previously parsed `Value` still references this `Shared`, reset the `Bump` in place
    ///   (O(1), keeps its warm chunk with bounded memory).
    /// - Otherwise, if the shared `Bump` has grown past `MAX_SHARED_ARENA_BYTES`, rotate to a fresh
    ///   `SharedArena` so old values do not pin unbounded memory across a long stream.
    #[inline]
    pub(crate) fn prepare_for_next(&mut self) {
        if let Some(shared) = Arc::get_mut(&mut self.0) {
            shared.get_alloc().reset();
        } else if unsafe { self.0.alloc_unchecked().allocated_bytes() } >= MAX_SHARED_ARENA_BYTES {
            *self = Self::new();
        }
    }

    #[inline(always)]
    pub(crate) fn as_shared(&self) -> &Shared {
        &self.0
    }
}
