use bytes::Bytes;
use faststr::FastStr;

use crate::{
    parser::as_str,
    util::{private::Sealed, utf8::from_utf8},
};

#[inline]
fn is_subslice_of(parent: &[u8], sub: &[u8]) -> bool {
    let p_start = parent.as_ptr() as usize;
    let p_end = p_start + parent.len();
    let s_start = sub.as_ptr() as usize;
    let s_end = s_start + sub.len();
    s_start >= p_start && s_end <= p_end
}

#[inline]
pub(crate) fn str_subslice<'a>(parent: &str, sub: &'a [u8]) -> Option<&'a str> {
    if !is_subslice_of(parent.as_bytes(), sub) {
        return None;
    }
    let start = sub.as_ptr() as usize - parent.as_ptr() as usize;
    let end = start + sub.len();
    if parent.is_char_boundary(start) && parent.is_char_boundary(end) {
        // SAFETY: `sub` is a byte subslice of valid UTF-8 `parent` starting and ending
        // on UTF-8 character boundaries.
        Some(unsafe { std::str::from_utf8_unchecked(sub) })
    } else {
        None
    }
}

#[doc(hidden)]
pub enum ReadInput<'de> {
    Slice(&'de [u8]),
    FastStr(&'de FastStr),
    Bytes(&'de Bytes),
}

/// JsonSlice is a wrapper for different json input.
#[doc(hidden)]
#[non_exhaustive]
#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum JsonSlice<'de> {
    Raw(&'de [u8]),
    FastStr(FastStr), // note: FastStr maybe inlined and in the stack.
}

impl<'de> JsonSlice<'de> {
    #[inline(always)]
    pub(crate) fn as_faststr(&self) -> FastStr {
        match self {
            JsonSlice::Raw(sub) => FastStr::new(as_str(sub)),
            JsonSlice::FastStr(f) => f.clone(),
        }
    }
}

impl Default for JsonSlice<'_> {
    fn default() -> Self {
        JsonSlice::Raw(&b"null"[..])
    }
}

impl<'de> From<FastStr> for JsonSlice<'de> {
    fn from(value: FastStr) -> Self {
        JsonSlice::FastStr(value)
    }
}

impl<'de> From<Bytes> for JsonSlice<'de> {
    fn from(value: Bytes) -> Self {
        from_utf8(&value).expect("JsonSlice::from(Bytes) requires valid UTF-8");
        JsonSlice::FastStr(unsafe { FastStr::from_bytes_unchecked(value) })
    }
}

impl<'de> From<&'de [u8]> for JsonSlice<'de> {
    fn from(value: &'de [u8]) -> Self {
        JsonSlice::Raw(value)
    }
}

impl<'de> From<&'de str> for JsonSlice<'de> {
    fn from(value: &'de str) -> Self {
        JsonSlice::Raw(value.as_bytes())
    }
}

impl<'de> From<&'de String> for JsonSlice<'de> {
    fn from(value: &'de String) -> Self {
        JsonSlice::Raw(value.as_bytes())
    }
}

impl From<String> for JsonSlice<'_> {
    fn from(value: String) -> Self {
        JsonSlice::FastStr(FastStr::new(value))
    }
}

impl<'de> AsRef<[u8]> for JsonSlice<'de> {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Raw(r) => r,
            Self::FastStr(s) => s.as_bytes(),
        }
    }
}

/// A trait for string/bytes-like types that can be parsed into JSON.
pub trait JsonInput<'de>: Sealed {
    fn need_utf8_valid(&self) -> bool;
    fn to_json_slice(&self) -> JsonSlice<'de>;
    #[allow(clippy::wrong_self_convention)]
    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de>;
    fn to_u8_slice(&self) -> &'de [u8];
    #[doc(hidden)]
    fn to_read_input(&self) -> ReadInput<'de> {
        ReadInput::Slice(self.to_u8_slice())
    }
}

impl<'de> JsonInput<'de> for &'de [u8] {
    fn need_utf8_valid(&self) -> bool {
        true
    }

    fn to_json_slice(&self) -> JsonSlice<'de> {
        JsonSlice::Raw(self)
    }

    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de> {
        sub.into()
    }

    fn to_u8_slice(&self) -> &'de [u8] {
        self
    }
}

impl<'de> JsonInput<'de> for &'de str {
    fn need_utf8_valid(&self) -> bool {
        false
    }
    fn to_json_slice(&self) -> JsonSlice<'de> {
        JsonSlice::Raw((*self).as_bytes())
    }

    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de> {
        sub.into()
    }

    fn to_u8_slice(&self) -> &'de [u8] {
        (*self).as_bytes()
    }
}

impl<'de> JsonInput<'de> for &'de Bytes {
    fn need_utf8_valid(&self) -> bool {
        true
    }

    fn to_json_slice(&self) -> JsonSlice<'de> {
        let bytes: &'de [u8] = (*self).as_ref();
        if from_utf8(bytes).is_ok() {
            let newed = self.slice_ref(bytes);
            JsonSlice::FastStr(unsafe { FastStr::from_bytes_unchecked(newed) })
        } else {
            JsonSlice::Raw(bytes)
        }
    }

    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de> {
        if is_subslice_of(self.as_ref(), sub) && from_utf8(sub).is_ok() {
            JsonSlice::FastStr(unsafe { FastStr::from_bytes_unchecked(self.slice_ref(sub)) })
        } else {
            JsonSlice::Raw(sub)
        }
    }

    fn to_u8_slice(&self) -> &'de [u8] {
        (*self).as_ref()
    }

    fn to_read_input(&self) -> ReadInput<'de> {
        ReadInput::Bytes(self)
    }
}

impl<'de> JsonInput<'de> for &'de FastStr {
    fn need_utf8_valid(&self) -> bool {
        false
    }

    fn to_json_slice(&self) -> JsonSlice<'de> {
        JsonSlice::FastStr((**self).clone())
    }

    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de> {
        if let Some(s) = str_subslice(self.as_str(), sub) {
            return JsonSlice::FastStr(self.slice_ref(s));
        }
        JsonSlice::Raw(sub)
    }

    fn to_u8_slice(&self) -> &'de [u8] {
        (*self).as_ref()
    }

    fn to_read_input(&self) -> ReadInput<'de> {
        ReadInput::FastStr(self)
    }
}

impl<'de> JsonInput<'de> for &'de String {
    fn need_utf8_valid(&self) -> bool {
        false
    }

    fn to_json_slice(&self) -> JsonSlice<'de> {
        JsonSlice::Raw(self.as_bytes())
    }

    fn from_subset(&self, sub: &'de [u8]) -> JsonSlice<'de> {
        sub.into()
    }

    fn to_u8_slice(&self) -> &'de [u8] {
        (*self).as_bytes()
    }
}
