use std::{
    cell::Cell,
    mem::{size_of, ManuallyDrop},
    ptr::NonNull,
};

use super::node::Value;

thread_local! {
    static NODE_BUF: Cell<Vec<ManuallyDrop<Value>>> = const { Cell::new(Vec::new()) };
}

const MAX_TLS_SIZE: usize = (3 << 20) / size_of::<Value>(); // 3 Mb

/// Unified, Miri-verified node staging buffer for DOM construction.
///
/// Decomposes a TLS-cached `Vec<ManuallyDrop<Value>>` into raw `(base, end, cap_end)`
/// pointers with NO co-resident live `Vec` (avoiding Stacked Borrows self-referential
/// aliasing while eliminating store-to-load forwarding stalls on `len`).
/// Reconstructs the `Vec` only on `grow` and `Drop`, running the exact same code in
/// both production and Miri (Stacked & Tree Borrows).
pub(crate) struct NodeBuf {
    base: *mut ManuallyDrop<Value>,
    end: *mut ManuallyDrop<Value>,
    cap_end: *mut ManuallyDrop<Value>,
}

impl NodeBuf {
    #[inline]
    pub fn with_capacity(n: usize) -> Self {
        let vec = if n >= MAX_TLS_SIZE {
            Vec::with_capacity(n)
        } else {
            let mut v = NODE_BUF.try_with(Cell::take).unwrap_or_default();
            v.clear();
            v.reserve(n);
            v
        };
        Self::from_vec(vec, 0)
    }

    #[inline(always)]
    fn from_vec(vec: Vec<ManuallyDrop<Value>>, len: usize) -> Self {
        let mut vec = ManuallyDrop::new(vec);
        let base = vec.as_mut_ptr();
        let cap = vec.capacity();
        unsafe {
            NodeBuf {
                base,
                end: base.add(len),
                cap_end: base.add(cap),
            }
        }
    }

    #[inline(always)]
    fn cap(&self) -> usize {
        unsafe { self.cap_end.offset_from(self.base) as usize }
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        unsafe { self.end.offset_from(self.base) as usize }
    }

    #[inline(always)]
    pub fn node_ref(&mut self, idx: usize) -> &ManuallyDrop<Value> {
        debug_assert!(idx < self.len());
        unsafe { &*self.base.add(idx) }
    }

    #[inline(always)]
    pub fn node_mut(&mut self, idx: usize) -> &mut ManuallyDrop<Value> {
        debug_assert!(idx < self.len());
        unsafe { &mut *self.base.add(idx) }
    }

    #[cold]
    #[inline(never)]
    fn grow(&mut self) {
        let cur_len = self.len();
        let cur_cap = self.cap();
        let old_base = self.base;
        // Neutralize `self` before calling `reserve` so unwinding on OOM cannot double-free.
        let dangling = NonNull::<ManuallyDrop<Value>>::dangling().as_ptr();
        self.base = dangling;
        self.end = dangling;
        self.cap_end = dangling;

        let mut vec = if cur_cap == 0 {
            Vec::new()
        } else {
            unsafe { Vec::from_raw_parts(old_base, cur_len, cur_cap) }
        };
        vec.reserve(1);
        *self = Self::from_vec(vec, cur_len);
    }

    /// Push a value, growing the backing buffer if needed so behavior never
    /// depends on previous TLS capacity history.
    #[inline(always)]
    pub fn push(&mut self, val: ManuallyDrop<Value>) -> bool {
        if self.end == self.cap_end {
            self.grow();
        }
        unsafe {
            self.end.write(val);
            self.end = self.end.add(1);
        }
        true
    }

    /// Copy `count` nodes starting at index `from` into `dst`.
    /// Uses `ptr::copy_nonoverlapping` (`llvm.memcpy`) to preserve embedded pointer provenance.
    #[inline(always)]
    pub unsafe fn copy_to(&mut self, from: usize, dst: *mut ManuallyDrop<Value>, count: usize) {
        debug_assert!(from.checked_add(count).is_some_and(|e| e <= self.len()));
        let src = self.base.add(from);
        std::ptr::copy_nonoverlapping(src, dst, count);
    }

    /// Truncate the buffer to `new_len`.
    #[inline(always)]
    pub unsafe fn truncate(&mut self, new_len: usize) {
        debug_assert!(new_len <= self.len());
        self.end = self.base.add(new_len);
    }
}

impl Drop for NodeBuf {
    fn drop(&mut self) {
        let cap = self.cap();
        if cap > 0 {
            // ManuallyDrop<Value> has trivial drop, so len=0 safely reclaims the backing
            // allocation.
            let vec = unsafe { Vec::from_raw_parts(self.base, 0, cap) };
            if cap < MAX_TLS_SIZE {
                let _ = NODE_BUF.try_with(|c| {
                    let prev = c.take();
                    if vec.capacity() >= prev.capacity() {
                        c.set(vec);
                    } else {
                        c.set(prev);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JsonValueTrait;

    #[test]
    fn nodebuf_grow_copy_truncate_and_tls_recycle() {
        // Drain any existing TLS buffer so `with_capacity(0)` starts at cap == 0 and exercises
        // every reallocation boundary in `NodeBuf::grow()`.
        NODE_BUF.with(|c| {
            let _ = c.take();
        });

        let mut buf = NodeBuf::with_capacity(0);
        assert_eq!(buf.len(), 0);
        for i in 0u64..150 {
            assert!(buf.push(ManuallyDrop::new(Value::from(i))));
        }
        assert_eq!(buf.len(), 150);
        assert_eq!(buf.node_ref(0).as_u64(), Some(0));
        assert_eq!(buf.node_ref(149).as_u64(), Some(149));
        *buf.node_mut(75) = ManuallyDrop::new(Value::from(999u64));
        assert_eq!(buf.node_ref(75).as_u64(), Some(999));

        let mut dst = Vec::<ManuallyDrop<Value>>::with_capacity(50);
        unsafe {
            buf.copy_to(50, dst.as_mut_ptr(), 50);
            dst.set_len(50);
            buf.truncate(50);
        }
        assert_eq!(buf.len(), 50);
        assert_eq!(dst[0].as_u64(), Some(50));
        assert_eq!(dst[25].as_u64(), Some(999));
        assert_eq!(dst[49].as_u64(), Some(99));
        drop(buf);

        // Next acquisition must reuse the recycled TLS capacity cleanly.
        let mut buf2 = NodeBuf::with_capacity(16);
        assert!(buf2.cap() >= 150);
        assert!(buf2.push(ManuallyDrop::new(Value::from(42u64))));
        assert_eq!(buf2.node_ref(0).as_u64(), Some(42));
    }
}
