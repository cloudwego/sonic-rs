use std::{marker::PhantomData, pin::Pin, ptr::NonNull};

use bytes::Bytes;
use faststr::FastStr;

use crate::{
    error::ErrorCode,
    input::{str_subslice, JsonSlice, ReadInput},
    util::{private::Sealed, utf8::from_utf8},
    Error, JsonInput, Result,
};

pub(crate) struct Position {
    pub line: usize,
    pub column: usize,
}

impl Position {
    pub(crate) fn from_index(mut i: usize, data: &[u8]) -> Self {
        // i must not exceed the length of data
        i = i.min(data.len());
        let mut position = Position { line: 1, column: 1 };
        for ch in &data[..i] {
            match *ch {
                b'\n' => {
                    position.line += 1;
                    position.column = 1;
                }
                _ => {
                    position.column += 1;
                }
            }
        }
        position
    }
}

/// Trait is used by the deserializer for iterating over input. And it is sealed and cannot be
/// implemented for types outside of sonic_rs.
#[doc(hidden)]
pub trait Reader<'de>: Sealed {
    fn remain(&self) -> usize;
    fn eat(&mut self, n: usize);
    fn backward(&mut self, n: usize);
    fn peek_n(&self, n: usize) -> Option<&'de [u8]>;
    fn peek(&self) -> Option<u8>;
    fn index(&self) -> usize;
    fn at(&self, index: usize) -> u8;
    fn set_index(&mut self, index: usize);
    fn next_n(&mut self, n: usize) -> Option<&'de [u8]>;

    /// Return the full buffer including padding. For unchecked number parsing.
    /// Default: same as as_u8_slice (no padding). PaddedSliceRead overrides.
    fn padded_slice(&self) -> &'de [u8] {
        self.as_u8_slice()
    }

    /// Peek next 2 bytes as a little-endian u16 for single-instruction matching.
    /// E.g., `peek_u16() == u16::from_le_bytes([b',', b'"'])` matches `,"` in one cmp.
    /// Returns 0 if fewer than 2 bytes remain (0 won't match any structural char).
    #[inline(always)]
    fn peek_u16(&self) -> u16 {
        match self.peek_n(2) {
            Some(s) => u16::from_le(unsafe { (s.as_ptr() as *const u16).read_unaligned() }),
            None => 0,
        }
    }

    #[inline(always)]
    fn next(&mut self) -> Option<u8> {
        self.peek().inspect(|_| {
            self.eat(1);
        })
    }
    fn cur_ptr(&mut self) -> *mut u8;

    /// # Safety
    /// cur must be a valid pointer in the slice
    unsafe fn set_ptr(&mut self, cur: *mut u8);
    fn slice_unchecked(&self, start: usize, end: usize) -> &'de [u8];

    fn as_u8_slice(&self) -> &'de [u8];

    fn check_utf8_final(&self) -> Result<()>;

    fn next_invalid_utf8(&self) -> usize;

    fn check_invalid_utf8(&mut self);

    fn slice_ref(&self, subset: &'de [u8]) -> JsonSlice<'de>;

    fn origin_input(&self) -> &'de [u8] {
        self.as_u8_slice()
    }
}

enum PinnedInput<'a> {
    OwnedFastStr(Pin<Box<FastStr>>),
    BorrowedFastStr(&'a FastStr),
    BorrowedBytes(&'a Bytes),
    Slice(&'a [u8]),
}

impl<'a> PinnedInput<'a> {
    #[inline(always)]
    fn as_slice(&self) -> &'a [u8] {
        match self {
            Self::BorrowedFastStr(f) => (*f).as_bytes(),
            Self::BorrowedBytes(b) => (*b).as_ref(),
            Self::Slice(slice) => slice,
            Self::OwnedFastStr(f) => {
                // SAFETY: OwnedFastStr is pinned in a heap Box; only used by internal
                // iterators that convert borrowed outputs to owned before returning.
                let ptr: NonNull<[u8]> = f.as_bytes().into();
                unsafe { ptr.as_ref() }
            }
        }
    }

    fn is_owned_faststr(&self) -> bool {
        matches!(self, Self::OwnedFastStr(_))
    }

    fn slice_ref(&self, subset: &'a [u8]) -> JsonSlice<'a> {
        match self {
            Self::BorrowedFastStr(f) => match str_subslice(f.as_str(), subset) {
                Some(s) => JsonSlice::FastStr(f.slice_ref(s)),
                None => JsonSlice::Raw(subset),
            },
            Self::OwnedFastStr(f) => match str_subslice(f.as_str(), subset) {
                Some(s) => JsonSlice::FastStr(f.slice_ref(s)),
                None => JsonSlice::Raw(subset),
            },
            Self::BorrowedBytes(b) => {
                if from_utf8(subset).is_ok() {
                    JsonSlice::FastStr(unsafe {
                        FastStr::from_bytes_unchecked(b.slice_ref(subset))
                    })
                } else {
                    JsonSlice::Raw(subset)
                }
            }
            Self::Slice(_) => JsonSlice::Raw(subset),
        }
    }
}

impl<'a> From<JsonSlice<'a>> for PinnedInput<'a> {
    fn from(input: JsonSlice<'a>) -> Self {
        match input {
            JsonSlice::Raw(slice) => Self::Slice(slice),
            JsonSlice::FastStr(f) => Self::OwnedFastStr(Pin::new(Box::new(f))),
        }
    }
}

impl<'a> From<ReadInput<'a>> for PinnedInput<'a> {
    fn from(input: ReadInput<'a>) -> Self {
        match input {
            ReadInput::Slice(slice) => Self::Slice(slice),
            ReadInput::FastStr(f) => Self::BorrowedFastStr(f),
            ReadInput::Bytes(b) => Self::BorrowedBytes(b),
        }
    }
}

/// JSON input source that reads from a string/bytes-like JSON input.
///
/// Support most common types: &str, &[u8], &FastStr, &Bytes and &String
///
/// # Examples
/// ```
/// use bytes::Bytes;
/// use faststr::FastStr;
/// use serde::de::Deserialize;
/// use sonic_rs::{Deserializer, Read};
///
/// let mut de = Deserializer::new(Read::from(r#"123"#));
/// let num: i32 = Deserialize::deserialize(&mut de).unwrap();
/// assert_eq!(num, 123);
///
/// let mut de = Deserializer::new(Read::from(r#"123"#.as_bytes()));
/// let num: i32 = Deserialize::deserialize(&mut de).unwrap();
/// assert_eq!(num, 123);
///
/// let f = FastStr::new("123");
/// let mut de = Deserializer::new(Read::from(&f));
/// let num: i32 = Deserialize::deserialize(&mut de).unwrap();
/// assert_eq!(num, 123);
/// ```
pub struct Read<'a> {
    // Cached borrowed slice for all non-owned inputs (`Slice`, `BorrowedFastStr`, `BorrowedBytes`)
    // to avoid 4-way `PinnedInput` dispatch on every `peek`/`next` without holding a raw pointer
    // into `OwnedFastStr(Pin<Box<FastStr>>)`.
    slice: Option<&'a [u8]>,
    // Owns or borrows the backing JSON input referenced by `slice`.
    input: PinnedInput<'a>,
    pub(crate) index: usize,
    // next invalid utf8 position, if not found, will be usize::MAX
    next_invalid_utf8: usize,
}

impl<'a> Read<'a> {
    /// Make a `Read` from string/bytes-like JSON input.
    pub fn from<I: JsonInput<'a>>(input: I) -> Self {
        let need = input.need_utf8_valid();
        Self::from_with_utf8(input, need)
    }

    pub(crate) fn from_with_utf8<I: JsonInput<'a>>(input: I, validate_utf8: bool) -> Self {
        Self::from_pinned(input.to_read_input().into(), validate_utf8)
    }

    pub(crate) fn new(slice: &'a [u8], validate_utf8: bool) -> Self {
        Self::from_pinned(PinnedInput::Slice(slice), validate_utf8)
    }

    pub(crate) fn new_in(input: JsonSlice<'a>, validate_utf8: bool) -> Self {
        Self::from_pinned(input.into(), validate_utf8)
    }

    fn from_pinned(input: PinnedInput<'a>, validate_utf8: bool) -> Self {
        let slice = match &input {
            PinnedInput::Slice(s) => Some(*s),
            PinnedInput::BorrowedFastStr(f) => Some((*f).as_bytes()),
            PinnedInput::BorrowedBytes(b) => Some((*b).as_ref()),
            PinnedInput::OwnedFastStr(_) => None,
        };
        let slice_ref = slice.unwrap_or_else(|| input.as_slice());

        // validate the utf-8 at first for slice
        let next_invalid_utf8 = validate_utf8
            .then(|| from_utf8(slice_ref).err().map(|e| e.offset()))
            .flatten()
            .unwrap_or(usize::MAX);

        Self {
            slice,
            input,
            index: 0,
            next_invalid_utf8,
        }
    }

    pub(crate) fn is_owned_faststr(&self) -> bool {
        self.input.is_owned_faststr()
    }

    #[inline(always)]
    fn slice(&self) -> &'a [u8] {
        match self.slice {
            Some(s) => s,
            None => self.input.as_slice(),
        }
    }
}

impl<'a> Reader<'a> for Read<'a> {
    #[inline(always)]
    fn remain(&self) -> usize {
        self.slice().len().saturating_sub(self.index)
    }

    #[inline(always)]
    fn slice_ref(&self, subset: &'a [u8]) -> JsonSlice<'a> {
        self.input.slice_ref(subset)
    }

    #[inline(always)]
    fn peek_n(&self, n: usize) -> Option<&'a [u8]> {
        let end = self.index + n;
        let slice = self.slice();
        (end <= slice.len()).then(|| &slice[self.index..end])
    }

    #[inline(always)]
    fn set_index(&mut self, index: usize) {
        self.index = index
    }

    #[inline(always)]
    fn peek(&self) -> Option<u8> {
        self.slice().get(self.index).copied()
    }

    #[inline(always)]
    fn at(&self, index: usize) -> u8 {
        self.slice()[index]
    }

    #[inline(always)]
    fn next_n(&mut self, n: usize) -> Option<&'a [u8]> {
        let new_index = self.index + n;
        let slice = self.slice();
        if new_index <= slice.len() {
            let ret = &slice[self.index..new_index];
            self.index = new_index;
            Some(ret)
        } else {
            None
        }
    }

    #[inline(always)]
    fn cur_ptr(&mut self) -> *mut u8 {
        panic!("should only used in PaddedSliceRead");
    }

    #[inline(always)]
    unsafe fn set_ptr(&mut self, _cur: *mut u8) {
        panic!("should only used in PaddedSliceRead");
    }

    #[inline(always)]
    fn index(&self) -> usize {
        self.index
    }

    #[inline(always)]
    fn eat(&mut self, n: usize) {
        self.index += n;
    }

    #[inline(always)]
    fn backward(&mut self, n: usize) {
        self.index -= n;
    }

    #[inline(always)]
    fn slice_unchecked(&self, start: usize, end: usize) -> &'a [u8] {
        &self.slice()[start..end]
    }

    #[inline(always)]
    fn as_u8_slice(&self) -> &'a [u8] {
        self.slice()
    }

    #[inline(always)]
    fn check_utf8_final(&self) -> Result<()> {
        if self.next_invalid_utf8 == usize::MAX {
            Ok(())
        } else {
            Err(Error::syntax(
                ErrorCode::InvalidUTF8,
                self.origin_input(),
                self.next_invalid_utf8,
            ))
        }
    }

    fn check_invalid_utf8(&mut self) {
        // Stop at the first invalid byte. Rechecking the entire suffix for
        // each ignored or binary field would make repeated errors quadratic.
        #[cfg(miri)]
        use std::str::from_utf8 as validate;

        #[cfg(not(miri))]
        use simdutf8::compat::from_utf8 as validate;
        self.next_invalid_utf8 = match validate(&self.origin_input()[self.index..]) {
            Ok(_) => usize::MAX,
            Err(e) => self.index + e.valid_up_to(),
        };
    }

    fn next_invalid_utf8(&self) -> usize {
        self.next_invalid_utf8
    }
}

pub(crate) struct PaddedSliceRead<'a> {
    base: NonNull<u8>,
    cur: NonNull<u8>,
    len: usize,
    origin: &'a [u8],
    _life: PhantomData<&'a mut [u8]>,
}

impl<'a> PaddedSliceRead<'a> {
    const PADDING_SIZE: usize = 64;
    pub fn new(buffer: &'a mut [u8], json: &'a [u8]) -> Self {
        // Use as_mut_ptr() to preserve provenance over the entire buffer slice.
        // NonNull::from(&mut buffer[0]) would narrow provenance to a single byte.
        let base = NonNull::new(buffer.as_mut_ptr()).expect("slice pointer is non-null");
        Self {
            base,
            cur: base,
            len: buffer.len() - Self::PADDING_SIZE,
            origin: json,
            _life: PhantomData,
        }
    }
}

impl<'a> Reader<'a> for PaddedSliceRead<'a> {
    #[inline(always)]
    fn as_u8_slice(&self) -> &'a [u8] {
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
    }

    /// Return full buffer including padding (len + PADDING_SIZE bytes).
    /// Safe for unchecked digit reads that may overshoot by up to 64 bytes.
    fn padded_slice(&self) -> &'a [u8] {
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len + Self::PADDING_SIZE) }
    }

    #[inline(always)]
    fn slice_ref(&self, subset: &'a [u8]) -> JsonSlice<'a> {
        subset.into()
    }

    #[inline(always)]
    fn remain(&self) -> usize {
        let remain = self.len as isize - self.index() as isize;
        std::cmp::max(remain, 0) as usize
    }

    #[inline(always)]
    fn peek_n(&self, n: usize) -> Option<&'a [u8]> {
        debug_assert!(self.index() + n <= self.len + Self::PADDING_SIZE);
        unsafe { Some(std::slice::from_raw_parts(self.cur.as_ptr(), n)) }
    }

    #[inline(always)]
    fn peek_u16(&self) -> u16 {
        u16::from_le(unsafe { (self.cur.as_ptr() as *const u16).read_unaligned() })
    }

    #[inline(always)]
    fn set_index(&mut self, index: usize) {
        debug_assert!(index <= self.len + Self::PADDING_SIZE);
        unsafe { self.cur = NonNull::new_unchecked(self.base.as_ptr().add(index)) }
    }

    #[inline(always)]
    fn peek(&self) -> Option<u8> {
        unsafe { Some(*self.cur.as_ptr()) }
    }

    #[inline(always)]
    fn at(&self, index: usize) -> u8 {
        unsafe { *(self.base.as_ptr().add(index)) }
    }

    #[inline(always)]
    fn next_n(&mut self, n: usize) -> Option<&'a [u8]> {
        debug_assert!(self.index() + n <= self.len + Self::PADDING_SIZE);
        unsafe {
            let ptr = self.cur.as_ptr();
            self.cur = NonNull::new_unchecked(ptr.add(n));
            Some(std::slice::from_raw_parts(ptr, n))
        }
    }

    #[inline(always)]
    fn index(&self) -> usize {
        unsafe { self.cur.as_ptr().offset_from(self.base.as_ptr()) as usize }
    }

    fn eat(&mut self, n: usize) {
        debug_assert!(self.index() + n <= self.len + Self::PADDING_SIZE);
        unsafe {
            self.cur = NonNull::new_unchecked(self.cur.as_ptr().add(n));
        }
    }

    #[inline(always)]
    fn cur_ptr(&mut self) -> *mut u8 {
        self.cur.as_ptr()
    }

    #[inline(always)]
    unsafe fn set_ptr(&mut self, cur: *mut u8) {
        self.cur = NonNull::new_unchecked(cur);
    }

    #[inline(always)]
    fn backward(&mut self, n: usize) {
        debug_assert!(n <= self.index());
        unsafe {
            self.cur = NonNull::new_unchecked(self.cur.as_ptr().sub(n));
        }
    }

    #[inline(always)]
    fn slice_unchecked(&self, start: usize, end: usize) -> &'a [u8] {
        unsafe {
            let ptr = self.base.as_ptr().add(start);
            let n = end - start;
            std::slice::from_raw_parts(ptr, n)
        }
    }

    #[inline(always)]
    fn check_invalid_utf8(&mut self) {
        /* need to nothing here */
    }

    #[inline(always)]
    fn next_invalid_utf8(&self) -> usize {
        usize::MAX
    }

    #[inline(always)]
    fn check_utf8_final(&self) -> Result<()> {
        Ok(())
    }

    #[inline(always)]
    fn origin_input(&self) -> &'a [u8] {
        self.origin
    }
}

#[cfg(test)]
mod test {
    use bytes::Bytes;
    use faststr::FastStr;

    use super::*;
    use crate::{Deserialize, Deserializer};
    fn test_peek() {
        let data = b"1234567890";
        let reader = Read::new(data, false);
        assert_eq!(reader.peek(), Some(b'1'));
        assert_eq!(reader.peek_n(4).unwrap(), &b"1234"[..]);
    }

    fn test_next() {
        let data = b"1234567890";
        let mut reader = Read::new(data, false);
        assert_eq!(reader.next(), Some(b'1'));
        assert_eq!(reader.peek(), Some(b'2'));
        assert_eq!(reader.next_n(4).unwrap(), &b"2345"[..]);
        assert_eq!(reader.peek(), Some(b'6'));
    }

    fn test_index() {
        let data = b"1234567890";
        let mut reader = Read::new(data, false);
        assert_eq!(reader.index(), 0);

        reader.next().unwrap();
        assert_eq!(reader.index(), 1);

        reader.next_n(4).unwrap();
        assert_eq!(reader.index(), 5);
    }

    #[test]
    fn test_reader() {
        test_peek();
        test_next();
        test_index();
    }

    macro_rules! test_deserialize_reader {
        ($json:expr) => {
            let mut de = Deserializer::new(Read::from($json));
            let num: i32 = Deserialize::deserialize(&mut de).unwrap();
            assert_eq!(num, 123);
        };
    }

    #[test]
    fn test_deserialize() {
        let b = Bytes::from(r#"123"#);
        let f = FastStr::from(r#"123"#);
        let s = String::from(r#"123"#);
        test_deserialize_reader!(r#"123"#);
        test_deserialize_reader!(r#"123"#.as_bytes());
        test_deserialize_reader!(&b);
        test_deserialize_reader!(&f);
        test_deserialize_reader!(&s);
    }
}
