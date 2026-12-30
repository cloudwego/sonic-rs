use std::{
    fmt::{self, Debug, Display},
    str::from_utf8_unchecked,
    sync::atomic::{AtomicPtr, Ordering},
};

use faststr::FastStr;
use serde::ser::{SerializeMap, SerializeStruct};

use super::value::HasEsc;
use crate::{
    index::Index, input::JsonSlice, prelude::*, serde::Number, JsonType, JsonValueTrait, LazyValue,
    RawNumber, Result,
};

/// OwnedLazyValue wrappers a unparsed raw JSON text. It is owned and support `Get, Set`
///
/// It can be converted from [`LazyValue`](crate::lazyvalue::LazyValue). It can be used for serde.
///
/// Default value is a raw JSON text `null`.
///
/// # Examples
///
/// ```
/// use sonic_rs::{get, JsonValueTrait, OwnedLazyValue};
///
/// // get a lazyvalue from a json, the "a"'s value will not be parsed
/// let input = r#"{
///  "a": "hello world",
///  "b": true,
///  "c": [0, 1, 2],
///  "d": {
///     "sonic": "rs"
///   }
/// }"#;
///
/// let own_a = OwnedLazyValue::from(get(input, &["a"]).unwrap());
/// let own_c = OwnedLazyValue::from(get(input, &["c"]).unwrap());
///
/// // use as_xx to get the parsed value
/// assert_eq!(own_a.as_str().unwrap(), "hello world");
/// assert_eq!(own_c.as_str(), None);
/// assert!(own_c.is_array());
/// ```
///
/// # Serde Examples
///
/// ```
/// # use sonic_rs::{LazyValue, OwnedLazyValue};
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Debug, Deserialize, Serialize)]
/// struct TestLazyValue<'a> {
///     #[serde(borrow)]
///     borrowed_lv: LazyValue<'a>,
///     owned_lv: OwnedLazyValue,
/// }
///
/// let input = r#"{ "borrowed_lv": "hello", "owned_lv": "world" }"#;
///
/// let data: TestLazyValue = sonic_rs::from_str(input).unwrap();
/// assert_eq!(data.borrowed_lv.as_raw_str(), "\"hello\"");
/// ```
#[derive(Debug, Clone)]
pub struct OwnedLazyValue(pub(crate) LazyPacked);

impl Default for OwnedLazyValue {
    fn default() -> Self {
        Self(LazyPacked::Parsed(Parsed::Null))
    }
}

impl OwnedLazyValue {
    /// Return the raw JSON text if this value still retains its raw (lazy)
    /// representation. Returns `None` if the value was constructed from a
    /// parsed Rust value or converted in-place to a parsed representation
    /// (for example via mutable access such as
    /// [`as_object_mut`](crate::JsonValueMutTrait::as_object_mut)).
    ///
    /// Note that read-only accessors (such as [`get`](crate::JsonValueTrait::get) or
    /// [`as_array`](crate::JsonContainerTrait::as_array)) cache the parsed result
    /// internally while keeping the original raw text, so `as_raw_str` continues
    /// to return `Some`.
    ///
    /// This is the owned counterpart to [`LazyValue::as_raw_str`].
    ///
    /// # Examples
    ///
    /// ```
    /// use sonic_rs::{get, OwnedLazyValue};
    ///
    /// let input = r#"{"a": [1, 2, 3], "s": "hello"}"#;
    /// let own = OwnedLazyValue::from(get(input, &["a"]).unwrap());
    /// assert_eq!(own.as_raw_str(), Some("[1, 2, 3]"));
    /// let own_s = OwnedLazyValue::from(get(input, &["s"]).unwrap());
    /// assert_eq!(own_s.as_raw_str(), Some("\"hello\""));
    /// ```
    pub fn as_raw_str(&self) -> Option<&str> {
        match &self.0 {
            LazyPacked::Raw(raw) => Some(raw.raw.as_str()),
            LazyPacked::NonEscStrRaw(raw) => Some(raw.as_str()),
            LazyPacked::Parsed(_) => None,
        }
    }

    pub(crate) fn from_non_esc_str(raw: FastStr) -> Self {
        Self(LazyPacked::NonEscStrRaw(raw))
    }

    pub(crate) fn from_faststr(str: FastStr) -> Self {
        Self(LazyPacked::Parsed(Parsed::String(str)))
    }
}

impl From<Number> for OwnedLazyValue {
    fn from(number: Number) -> Self {
        Self(LazyPacked::Parsed(Parsed::Number(number)))
    }
}

impl From<Vec<(FastStr, OwnedLazyValue)>> for OwnedLazyValue {
    fn from(v: Vec<(FastStr, OwnedLazyValue)>) -> Self {
        Self(LazyPacked::Parsed(Parsed::LazyObject(v)))
    }
}

impl From<Vec<OwnedLazyValue>> for OwnedLazyValue {
    fn from(v: Vec<OwnedLazyValue>) -> Self {
        Self(LazyPacked::Parsed(Parsed::LazyArray(v)))
    }
}

impl From<bool> for OwnedLazyValue {
    fn from(v: bool) -> Self {
        Self(LazyPacked::Parsed(Parsed::Bool(v)))
    }
}

impl From<()> for OwnedLazyValue {
    fn from(_: ()) -> Self {
        Self(LazyPacked::Parsed(Parsed::Null))
    }
}

pub(crate) struct LazyRaw {
    // the raw slice from origin json
    pub(crate) raw: FastStr,
    pub(crate) parsed: AtomicPtr<Parsed>,
}

impl Drop for LazyRaw {
    fn drop(&mut self) {
        let ptr = self.parsed.get_mut();
        if !(*ptr).is_null() {
            unsafe {
                drop(Box::from_raw(*ptr));
            }
        }
    }
}

impl Debug for LazyRaw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ptr = self.parsed.load(Ordering::Acquire);
        let s = if ptr.is_null() {
            "<nill>".to_string()
        } else {
            format!("{:?}", unsafe { &*ptr })
        };
        f.debug_struct("LazyRaw")
            .field("raw", &self.raw)
            .field("parsed", &s)
            .finish()
    }
}

impl LazyRaw {
    fn load(&self) -> Result<&Parsed> {
        let ptr = self.parsed.load(Ordering::Acquire);
        if !ptr.is_null() {
            return Ok(unsafe { &*ptr });
        }

        let mut parser = crate::parser::Parser::new(crate::Read::from(&self.raw));
        let mut strbuf: Vec<u8> = Vec::new();
        let olv: OwnedLazyValue = parser.load_owned_lazyvalue(&mut strbuf)?;
        let OwnedLazyValue(LazyPacked::Parsed(v)) = olv else {
            unreachable!("must be lazy parsed");
        };
        let parsed = Box::into_raw(Box::new(v));
        loop {
            match self.parsed.compare_exchange_weak(
                ptr,
                parsed,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                // will free by drop
                Ok(_) => return Ok(unsafe { &*parsed }),
                Err(ptr) => {
                    if ptr.is_null() {
                        continue;
                    }
                    // # Safety
                    // the pointer is immutable here, and we can drop it
                    drop(unsafe { Box::from_raw(parsed) });
                    return Ok(unsafe { &*ptr });
                }
            }
        }
    }

    fn parse(&mut self) -> Result<Parsed> {
        let ptr = self.parsed.get_mut();
        if !(*ptr).is_null() {
            let v = unsafe { Box::from_raw(*ptr) };
            *ptr = std::ptr::null_mut();
            return Ok(*v);
        }

        let mut parser = crate::parser::Parser::new(crate::Read::from(&self.raw));
        let mut strbuf: Vec<u8> = Vec::new();
        let olv: OwnedLazyValue = parser.load_owned_lazyvalue(&mut strbuf)?;
        let OwnedLazyValue(LazyPacked::Parsed(v)) = olv else {
            unreachable!("must be lazy parsed");
        };
        Ok(v)
    }

    fn get<I: Index>(&self, idx: I) -> Option<&OwnedLazyValue> {
        match self.get_type() {
            JsonType::Array if idx.as_index().is_some() => {
                let parsed = self.load().ok()?;
                parsed.get(idx)
            }
            JsonType::Object if idx.as_key().is_some() => {
                let parsed = self.load().ok()?;
                parsed.get(idx)
            }
            _ => None,
        }
    }

    fn as_number(&self) -> Option<Number> {
        match self.get_type() {
            JsonType::Number => match self.load().ok()? {
                Parsed::Number(n) => Some(n.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self.get_type() {
            JsonType::String => match self.load().ok()? {
                Parsed::String(s) => Some(s.as_str()),
                _ => None,
            },
            _ => None,
        }
    }

    fn as_raw_number(&self) -> Option<RawNumber> {
        let trimmed = self.raw.trim_end_matches([' ', '\t', '\r', '\n']);
        if trimmed
            .as_bytes()
            .first()
            .is_some_and(|&b| b == b'-' || b.is_ascii_digit())
        {
            Some(RawNumber::from_faststr(FastStr::new(trimmed)))
        } else {
            None
        }
    }

    fn get_type(&self) -> JsonType {
        match self.raw.as_bytes().first().copied() {
            Some(b'-' | b'0'..=b'9') => JsonType::Number,
            Some(b'"') => JsonType::String,
            Some(b'[') => JsonType::Array,
            Some(b'{') => JsonType::Object,
            Some(b't' | b'f') => JsonType::Boolean,
            Some(b'n') => JsonType::Null,
            _ => unreachable!("invalid raw json value"),
        }
    }

    fn clone_lazyraw(&self) -> LazyRaw {
        LazyRaw {
            raw: self.raw.clone(),
            parsed: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

#[derive(Debug)]
pub(crate) enum LazyPacked {
    // raw value: number, maybe esc strings, raw object, raw array
    Raw(LazyRaw),
    // most JSON string without escaped chars, will also optimize serialize
    NonEscStrRaw(FastStr),
    Parsed(Parsed),
}

impl LazyPacked {}

impl Clone for LazyPacked {
    fn clone(&self) -> Self {
        match self {
            Self::Raw(raw) => Self::Raw(raw.clone_lazyraw()),
            Self::NonEscStrRaw(s) => Self::NonEscStrRaw(s.clone()),
            Self::Parsed(v) => Self::Parsed(v.clone()),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Parsed {
    LazyObject(Vec<(FastStr, OwnedLazyValue)>),
    LazyArray(Vec<OwnedLazyValue>),
    String(FastStr),
    Number(Number),
    Null,
    Bool(bool),
}

impl Parsed {
    fn get_type(&self) -> JsonType {
        match self {
            Parsed::LazyObject(_) => JsonType::Object,
            Parsed::LazyArray(_) => JsonType::Array,
            Parsed::String(_) => JsonType::String,
            Parsed::Number(_) => JsonType::Number,
            Parsed::Null => JsonType::Null,
            Parsed::Bool(_) => JsonType::Boolean,
        }
    }

    fn get<I: Index>(&self, index: I) -> Option<&OwnedLazyValue> {
        match self {
            Parsed::LazyObject(obj) => {
                if let Some(key) = index.as_key() {
                    for (k, v) in obj {
                        if k == key {
                            return Some(v);
                        }
                    }
                }
                None
            }
            Parsed::LazyArray(arr) => {
                if let Some(index) = index.as_index() {
                    arr.get(index)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn get_mut<I: Index>(&mut self, index: I) -> Option<&mut OwnedLazyValue> {
        match self {
            Parsed::LazyObject(obj) => {
                if let Some(key) = index.as_key() {
                    for (k, v) in obj {
                        if k == key {
                            return Some(v);
                        }
                    }
                }
                None
            }
            Parsed::LazyArray(arr) => {
                if let Some(index) = index.as_index() {
                    arr.get_mut(index)
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

impl JsonValueTrait for OwnedLazyValue {
    type ValueType<'v> = &'v OwnedLazyValue;

    fn as_bool(&self) -> Option<bool> {
        if let LazyPacked::Parsed(Parsed::Bool(b)) = &self.0 {
            Some(*b)
        } else {
            None
        }
    }

    fn as_number(&self) -> Option<Number> {
        match &self.0 {
            LazyPacked::Parsed(Parsed::Number(n)) => Some(n.clone()),
            LazyPacked::Raw(raw) => raw.as_number(),
            _ => None,
        }
    }

    fn as_raw_number(&self) -> Option<crate::RawNumber> {
        match &self.0 {
            LazyPacked::Raw(raw) => raw.as_raw_number(),
            LazyPacked::Parsed(Parsed::Number(n)) => Some(crate::RawNumber::new(&n.to_string())),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match &self.0 {
            LazyPacked::Parsed(Parsed::String(s)) => Some(s.as_str()),
            LazyPacked::Raw(raw) => raw.as_str(),
            LazyPacked::NonEscStrRaw(raw) => {
                Some(unsafe { from_utf8_unchecked(&raw.as_bytes()[1..raw.len() - 1]) })
            }
            _ => None,
        }
    }

    fn get_type(&self) -> JsonType {
        match &self.0 {
            LazyPacked::Parsed(v) => v.get_type(),
            LazyPacked::Raw(raw) => raw.get_type(),
            LazyPacked::NonEscStrRaw(_) => JsonType::String,
        }
    }

    fn get<I: Index>(&self, index: I) -> Option<&OwnedLazyValue> {
        match &self.0 {
            LazyPacked::Parsed(v) => v.get(index),
            LazyPacked::Raw(raw) => raw.get(index),
            _ => None,
        }
    }

    fn pointer<P: IntoIterator>(&self, path: P) -> Option<&OwnedLazyValue>
    where
        P::Item: Index,
    {
        let mut next = self;
        for index in path {
            next = match &next.0 {
                LazyPacked::Parsed(v) => v.get(index),
                LazyPacked::Raw(raw) => raw.get(index),
                _ => None,
            }?;
        }
        Some(next)
    }
}

impl JsonValueMutTrait for OwnedLazyValue {
    type ValueType = OwnedLazyValue;
    type ArrayType = LazyArray;
    type ObjectType = LazyObject;

    fn as_object_mut(&mut self) -> Option<&mut LazyObject> {
        if let LazyPacked::Raw(raw) = &mut self.0 {
            if raw.get_type() == JsonType::Object {
                let parsed = raw.parse().ok()?;
                self.0 = LazyPacked::Parsed(parsed);
            } else {
                return None;
            }
        }

        if let LazyPacked::Parsed(Parsed::LazyObject(_)) = &mut self.0 {
            // SAFETY: `LazyObject` is `#[repr(transparent)]` over `OwnedLazyValue`, and we just
            // verified `self.0` is `LazyPacked::Parsed(Parsed::LazyObject(_))`.
            Some(unsafe { LazyObject::from_owned_mut(self) })
        } else {
            None
        }
    }

    fn as_array_mut(&mut self) -> Option<&mut LazyArray> {
        if let LazyPacked::Raw(raw) = &mut self.0 {
            if raw.get_type() == JsonType::Array {
                let parsed = raw.parse().ok()?;
                self.0 = LazyPacked::Parsed(parsed);
            } else {
                return None;
            }
        }

        if let LazyPacked::Parsed(Parsed::LazyArray(_)) = &mut self.0 {
            // SAFETY: `LazyArray` is `#[repr(transparent)]` over `OwnedLazyValue`, and we just
            // verified `self.0` is `LazyPacked::Parsed(Parsed::LazyArray(_))`.
            Some(unsafe { LazyArray::from_owned_mut(self) })
        } else {
            None
        }
    }

    fn get_mut<I: Index>(&mut self, index: I) -> Option<&mut OwnedLazyValue> {
        if matches!(self.0, LazyPacked::Raw(_)) {
            self.get_mut_from_raw(index)
        } else if let LazyPacked::Parsed(parsed) = &mut self.0 {
            parsed.get_mut(index)
        } else {
            None
        }
    }

    fn pointer_mut<P: IntoIterator>(&mut self, path: P) -> Option<&mut OwnedLazyValue>
    where
        P::Item: Index,
    {
        let mut next = self;
        for index in path {
            if matches!(next.0, LazyPacked::Raw(_)) {
                next = next.get_mut_from_raw(index)?;
            } else {
                next = match &mut next.0 {
                    LazyPacked::Parsed(v) => v.get_mut(index),
                    _ => None,
                }?;
            }
        }
        Some(next)
    }
}

impl JsonContainerTrait for OwnedLazyValue {
    type ArrayType = LazyArray;
    type ObjectType = LazyObject;

    #[inline]
    fn as_array(&self) -> Option<&Self::ArrayType> {
        let parsed = match &self.0 {
            LazyPacked::Raw(raw) if raw.get_type() == JsonType::Array => raw.load().ok()?,
            LazyPacked::Parsed(parsed) => parsed,
            _ => return None,
        };

        if let Parsed::LazyArray(_) = parsed {
            // SAFETY: `LazyArray` is `#[repr(transparent)]` over `OwnedLazyValue`, and we just
            // verified `self` represents a `Parsed::LazyArray`.
            Some(unsafe { LazyArray::from_owned_ref(self) })
        } else {
            None
        }
    }

    #[inline]
    fn as_object(&self) -> Option<&Self::ObjectType> {
        let parsed = match &self.0 {
            LazyPacked::Raw(raw) if raw.get_type() == JsonType::Object => raw.load().ok()?,
            LazyPacked::Parsed(parsed) => parsed,
            _ => return None,
        };

        if let Parsed::LazyObject(_) = parsed {
            // SAFETY: `LazyObject` is `#[repr(transparent)]` over `OwnedLazyValue`, and we just
            // verified `self` represents a `Parsed::LazyObject`.
            Some(unsafe { LazyObject::from_owned_ref(self) })
        } else {
            None
        }
    }
}

impl OwnedLazyValue {
    pub fn take(&mut self) -> Self {
        std::mem::take(self)
    }

    pub(crate) fn new(raw: JsonSlice, status: HasEsc) -> Self {
        let raw = match raw {
            JsonSlice::Raw(r) => FastStr::new(unsafe { from_utf8_unchecked(r) }),
            JsonSlice::FastStr(f) => f.clone(),
        };

        match raw.as_bytes().first().copied() {
            Some(b't') => return Self(LazyPacked::Parsed(Parsed::Bool(true))),
            Some(b'f') => return Self(LazyPacked::Parsed(Parsed::Bool(false))),
            Some(b'n') => return Self(LazyPacked::Parsed(Parsed::Null)),
            Some(b'"') if status == HasEsc::None => return Self(LazyPacked::NonEscStrRaw(raw)),
            _ => {}
        }

        Self(LazyPacked::Raw(LazyRaw {
            raw,
            parsed: AtomicPtr::new(std::ptr::null_mut()),
        }))
    }

    fn get_mut_from_raw<I: Index>(&mut self, index: I) -> Option<&mut Self> {
        let raw = if let LazyPacked::Raw(raw) = &mut self.0 {
            raw
        } else {
            return None;
        };

        match raw.get_type() {
            JsonType::Array if index.as_index().is_some() => {
                let parsed = raw.parse().ok()?;
                *self = Self(LazyPacked::Parsed(parsed));
            }
            JsonType::Object if index.as_key().is_some() => {
                let parsed = raw.parse().ok()?;
                *self = Self(LazyPacked::Parsed(parsed));
            }
            _ => return None,
        }

        if let LazyPacked::Parsed(parsed) = &mut self.0 {
            parsed.get_mut(index)
        } else {
            None
        }
    }
}

impl<'de> From<LazyValue<'de>> for OwnedLazyValue {
    fn from(lv: LazyValue<'de>) -> Self {
        let raw = lv.raw.as_faststr();
        match raw.as_bytes().first().copied() {
            Some(b't') => return Self(LazyPacked::Parsed(Parsed::Bool(true))),
            Some(b'f') => return Self(LazyPacked::Parsed(Parsed::Bool(false))),
            Some(b'n') => return Self(LazyPacked::Parsed(Parsed::Null)),
            Some(b'"') if lv.inner.no_escaped() => return Self(LazyPacked::NonEscStrRaw(raw)),
            _ => {}
        }

        Self(LazyPacked::Raw(LazyRaw {
            raw,
            parsed: AtomicPtr::new(std::ptr::null_mut()),
        }))
    }
}

impl Display for OwnedLazyValue {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match crate::to_string(self) {
            Ok(s) => f.write_str(&s),
            Err(_) => Err(fmt::Error),
        }
    }
}

impl serde::ser::Serialize for OwnedLazyValue {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match &self.0 {
            LazyPacked::Raw(raw) => {
                let raw = raw.raw.as_str();
                let mut s = serializer.serialize_struct(super::TOKEN, 1)?;
                // will directly write raw in `LazyValueStrEmitter::seriazlie_str`
                s.serialize_field(super::TOKEN, raw)?;
                s.end()
            }
            LazyPacked::NonEscStrRaw(raw) => {
                let raw = raw.as_str();
                let mut s = serializer.serialize_struct(super::TOKEN, 1)?;
                // will directly write raw in `LazyValueStrEmitter::seriazlie_str`
                s.serialize_field(super::TOKEN, raw)?;
                s.end()
            }
            LazyPacked::Parsed(Parsed::LazyObject(vec)) => {
                // if expected to be sort-keys, should use `sonic_rs::Value`
                let mut map = serializer.serialize_map(Some(vec.len()))?;
                for (k, v) in vec {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
            LazyPacked::Parsed(Parsed::LazyArray(vec)) => vec.serialize(serializer),
            LazyPacked::Parsed(Parsed::String(s)) => s.serialize(serializer),
            LazyPacked::Parsed(Parsed::Number(n)) => n.serialize(serializer),
            LazyPacked::Parsed(Parsed::Bool(b)) => b.serialize(serializer),
            LazyPacked::Parsed(Parsed::Null) => serializer.serialize_none(),
        }
    }
}

#[derive(Debug)]
#[repr(transparent)]
pub struct LazyObject(OwnedLazyValue);

impl Clone for LazyObject {
    fn clone(&self) -> Self {
        Self::from((**self).clone())
    }
}

impl LazyObject {
    /// # Safety
    /// Caller must ensure `v` represents a JSON object (either `Parsed::LazyObject` or `Raw` with
    /// cached/parseable `Parsed::LazyObject`).
    #[inline]
    pub(crate) unsafe fn from_owned_ref(v: &OwnedLazyValue) -> &Self {
        &*(v as *const OwnedLazyValue as *const Self)
    }

    /// # Safety
    /// Caller must ensure `v.0` is `LazyPacked::Parsed(Parsed::LazyObject(_))`.
    #[inline]
    pub(crate) unsafe fn from_owned_mut(v: &mut OwnedLazyValue) -> &mut Self {
        &mut *(v as *mut OwnedLazyValue as *mut Self)
    }
}

impl std::ops::Deref for LazyObject {
    type Target = Vec<(FastStr, OwnedLazyValue)>;
    fn deref(&self) -> &Self::Target {
        // `as_object(&self)` hands out a `LazyObject` for a value that is still `Raw` (its parse
        // is cached in `LazyRaw::parsed`), so both representations reach here.
        match &self.0 .0 {
            LazyPacked::Parsed(Parsed::LazyObject(obj)) => obj,
            LazyPacked::Raw(raw) => match raw.load() {
                Ok(Parsed::LazyObject(obj)) => obj,
                _ => unreachable!("must be a lazy object"),
            },
            _ => unreachable!("must be a lazy object"),
        }
    }
}

impl std::ops::DerefMut for LazyObject {
    fn deref_mut(&mut self) -> &mut Self::Target {
        if let LazyPacked::Parsed(Parsed::LazyObject(obj)) = &mut self.0 .0 {
            obj
        } else {
            unreachable!("must be a lazy object");
        }
    }
}

impl Default for LazyObject {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyObject {
    pub fn new() -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyObject(
            Vec::new(),
        ))))
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyObject(
            Vec::with_capacity(cap),
        ))))
    }

    pub fn append_pair(&mut self, key: FastStr, value: OwnedLazyValue) {
        if let LazyPacked::Parsed(Parsed::LazyObject(obj)) = &mut self.0 .0 {
            obj.push((key, value));
        } else {
            unreachable!("must be a lazy object");
        }
    }
}

impl From<Vec<(FastStr, OwnedLazyValue)>> for LazyObject {
    fn from(v: Vec<(FastStr, OwnedLazyValue)>) -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyObject(v))))
    }
}

impl From<LazyObject> for OwnedLazyValue {
    fn from(v: LazyObject) -> Self {
        v.0
    }
}

#[derive(Debug)]
#[repr(transparent)]
pub struct LazyArray(OwnedLazyValue);

impl Clone for LazyArray {
    fn clone(&self) -> Self {
        Self::from((**self).clone())
    }
}

impl LazyArray {
    /// # Safety
    /// Caller must ensure `v` represents a JSON array (either `Parsed::LazyArray` or `Raw` with
    /// cached/parseable `Parsed::LazyArray`).
    #[inline]
    pub(crate) unsafe fn from_owned_ref(v: &OwnedLazyValue) -> &Self {
        &*(v as *const OwnedLazyValue as *const Self)
    }

    /// # Safety
    /// Caller must ensure `v.0` is `LazyPacked::Parsed(Parsed::LazyArray(_))`.
    #[inline]
    pub(crate) unsafe fn from_owned_mut(v: &mut OwnedLazyValue) -> &mut Self {
        &mut *(v as *mut OwnedLazyValue as *mut Self)
    }
}

impl From<Vec<OwnedLazyValue>> for LazyArray {
    fn from(v: Vec<OwnedLazyValue>) -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyArray(v))))
    }
}

impl From<LazyArray> for OwnedLazyValue {
    fn from(v: LazyArray) -> Self {
        v.0
    }
}

impl std::ops::DerefMut for LazyArray {
    fn deref_mut(&mut self) -> &mut Self::Target {
        if let LazyPacked::Parsed(Parsed::LazyArray(obj)) = &mut self.0 .0 {
            obj
        } else {
            unreachable!("must be a lazy array");
        }
    }
}

impl std::ops::Deref for LazyArray {
    type Target = Vec<OwnedLazyValue>;
    fn deref(&self) -> &Self::Target {
        // `as_array(&self)` hands out a `LazyArray` for a value that is still `Raw` (its parse is
        // cached in `LazyRaw::parsed`), so both representations reach here.
        match &self.0 .0 {
            LazyPacked::Parsed(Parsed::LazyArray(arr)) => arr,
            LazyPacked::Raw(raw) => match raw.load() {
                Ok(Parsed::LazyArray(arr)) => arr,
                _ => unreachable!("must be a lazy array"),
            },
            _ => unreachable!("must be a lazy array"),
        }
    }
}

impl Default for LazyArray {
    fn default() -> Self {
        Self::new()
    }
}

impl LazyArray {
    pub fn new() -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyArray(
            Vec::new(),
        ))))
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self(OwnedLazyValue(LazyPacked::Parsed(Parsed::LazyArray(
            Vec::with_capacity(cap),
        ))))
    }
}

#[cfg(test)]
mod test {
    use crate::{get, pointer, prelude::*, to_lazyvalue, to_string, FastStr, OwnedLazyValue};
    #[test]
    fn test_owned_lazy_value() {
        let mut lv: OwnedLazyValue =
            crate::get_from_faststr(&FastStr::new(r#"{"a": "hello world"}"#), pointer![])
                .unwrap()
                .into();
        dbg!(&lv);

        if let Some(obj) = lv.as_object_mut() {
            for (k, v) in obj.iter_mut() {
                dbg!(k, v);
            }

            obj.append_pair(FastStr::new("foo"), to_lazyvalue("bar").unwrap());
        }

        dbg!(crate::to_string(&lv).unwrap());

        let input = r#"{
          "a": "hello world",
          "a\\": "\\hello \" world",
          "b": true,
          "c": [0, 1, 2],
          "d": {
             "sonic": "rs"
           }
         }"#;
        let own_a = OwnedLazyValue::from(get(input, ["a"]).unwrap());
        let own_c = OwnedLazyValue::from(get(input, ["c"]).unwrap());
        let own = OwnedLazyValue::from(get(input, pointer![]).unwrap());
        // use as_xx to get the parsed value
        assert_eq!(own_a.as_str().unwrap(), "hello world");
        assert_eq!(own.get("a\\").as_str().unwrap(), "\\hello \" world");
        assert_eq!(own_c.as_str(), None);
        assert!(own_c.is_array());
    }

    #[test]
    fn test_owned_as_array_as_object_on_raw() {
        // `as_array`/`as_object` (the `&self` versions) return a view of a value that is still
        // unparsed; using it (len, iter, index) used to panic with "must be a lazy array".
        let lv: OwnedLazyValue = crate::from_str(r#"[1, "a", [2]]"#).unwrap();
        let arr = lv.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[1].as_str(), Some("a"));
        assert_eq!(arr.iter().count(), 3);
        assert_eq!(arr[2].as_array().unwrap().len(), 1);

        let lv: OwnedLazyValue = crate::from_str(r#"{"a": 1, "b": {"c": [true]}}"#).unwrap();
        let obj = lv.as_object().unwrap();
        assert_eq!(obj.len(), 2);
        let keys: Vec<&str> = obj.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["a", "b"]);
        let inner = obj[1].1.as_object().unwrap();
        assert_eq!(inner[0].1.as_array().unwrap()[0].as_bool(), Some(true));

        let empty: OwnedLazyValue = crate::from_str("[]").unwrap();
        assert!(empty.as_array().unwrap().is_empty());
        let empty: OwnedLazyValue = crate::from_str("{}").unwrap();
        assert!(empty.as_object().unwrap().is_empty());

        // wrong kind is still None
        assert!(lv.as_array().is_none());
        let n: OwnedLazyValue = crate::from_str("1").unwrap();
        assert!(n.as_array().is_none() && n.as_object().is_none());
    }

    #[test]
    fn test_owned_array() {
        let mut lv: OwnedLazyValue =
            crate::get_from_faststr(&FastStr::new(r#"["a", "hello world"]"#), pointer![])
                .unwrap()
                .into();
        dbg!(&lv);

        if let Some(arr) = lv.as_array_mut() {
            for v in arr.iter_mut() {
                dbg!(v);
            }

            arr.push(to_lazyvalue("bar").unwrap());
        }

        dbg!(crate::to_string(&lv).unwrap());
    }

    #[test]
    fn test_owned_value_pointer() {
        let input = FastStr::from(String::from(
            r#"{
          "a": "hello world",
          "b": true,
          "c": [0, 1, 2],
          "d": {
             "sonic": "rs"
           }
         }"#,
        ));
        let root: OwnedLazyValue =
            unsafe { crate::get_unchecked(&input, pointer![]).unwrap() }.into();
        test_pointer(&root);
        test_pointer(&root.clone());
        test_pointer(&to_lazyvalue(&root).unwrap());

        fn test_pointer(lv: &OwnedLazyValue) {
            assert!(lv.pointer(pointer!["aa"]).is_none());
            assert!(lv.get("aa").is_none());
            assert_eq!(lv.pointer(pointer!["a"]).as_str(), Some("hello world"));
            assert_eq!(lv.get("a").as_str(), Some("hello world"));
            assert_eq!(lv.pointer(pointer!["b"]).as_bool(), Some(true));
            assert_eq!(lv.get("b").as_bool(), Some(true));
            assert_eq!(lv.pointer(pointer!["c", 1]).as_i64(), Some(1));
            assert_eq!(lv.pointer(pointer!["c", 3]).as_i64(), None);
        }
    }

    #[test]
    fn test_owned_value_mut() {
        let input = FastStr::from(String::from(
            r#"{
          "a": "hello world",
          "b": true,
          "c": [0, 1, 2],
          "d": {
             "sonic": "rs"
           }
         }"#,
        ));
        let mut root: OwnedLazyValue =
            unsafe { crate::get_unchecked(&input, pointer![]).unwrap() }.into();
        let mut root2 = root.clone();
        let mut root3 = to_lazyvalue(&root2).unwrap();
        test_pointer(&mut root);
        test_pointer(&mut root2);
        test_pointer(&mut root3);

        fn test_pointer(lv: &mut OwnedLazyValue) {
            assert!(lv.pointer_mut(pointer!["aa"]).is_none());
            assert!(lv.get_mut("aa").is_none());
            assert_eq!(
                lv.pointer_mut(pointer!["a"]).unwrap().as_str(),
                Some("hello world")
            );
            assert_eq!(lv.get_mut("a").unwrap().as_str(), Some("hello world"));
            assert_eq!(lv.pointer_mut(pointer!["b"]).unwrap().as_bool(), Some(true));
            assert_eq!(lv.get_mut("b").unwrap().as_bool(), Some(true));
            let sub = lv.pointer_mut(pointer!["c", 1]).unwrap();
            assert_eq!(sub.as_i64(), Some(1));
            *sub = to_lazyvalue(&3).unwrap();
            assert_eq!(sub.as_i64(), Some(3));
            assert!(lv.pointer_mut(pointer!["c", 3]).is_none());
            assert_eq!(lv.pointer_mut(pointer!["c", 1]).unwrap().as_i64(), Some(3));
        }

        assert_eq!(to_string(&root).unwrap(), to_string(&root2).unwrap());
        assert_eq!(to_string(&root).unwrap(), to_string(&root3).unwrap());
    }

    #[test]
    fn test_owned_as_raw_str() {
        let input = r#"{"a": [1, 2, 3], "s": "hello", "esc": "a\"b", "n": 42}"#;

        let mut arr = OwnedLazyValue::from(get(input, ["a"]).unwrap());
        assert_eq!(arr.as_raw_str(), Some("[1, 2, 3]"));
        // Read-only access caches parsed form while retaining raw text.
        assert_eq!(arr.get(0).as_i64(), Some(1));
        assert_eq!(arr.as_raw_str(), Some("[1, 2, 3]"));
        // Mutable access converts in-place to Parsed, dropping raw text.
        assert!(arr.as_array_mut().is_some());
        assert_eq!(arr.as_raw_str(), None);

        // Non-escaped strings are stored in LazyPacked::NonEscStrRaw.
        let s = OwnedLazyValue::from(get(input, ["s"]).unwrap());
        assert_eq!(s.as_raw_str(), Some("\"hello\""));
        assert_eq!(s.as_str(), Some("hello"));

        // Escaped strings and numbers are stored in LazyPacked::Raw.
        let esc = OwnedLazyValue::from(get(input, ["esc"]).unwrap());
        assert_eq!(esc.as_raw_str(), Some(r#""a\"b""#));
        let n = OwnedLazyValue::from(get(input, ["n"]).unwrap());
        assert_eq!(n.as_raw_str(), Some("42"));

        // Directly constructed parsed values return None.
        assert_eq!(OwnedLazyValue::default().as_raw_str(), None);
        assert_eq!(OwnedLazyValue::from(true).as_raw_str(), None);
    }

    #[test]
    fn test_owned_from_invalid() {
        for json in [
            r#"", 
            r#"{"a":"#,
            r#"{"a":123"#,
            r#"{"a":}"#,
            r#"{"a": x}"#,
            r#"{"a":1.}"#,
            r#"{"a:1.}"#,
            r#"{"a" 1}"#,
            r#"{"a"[1}}"#,
        ] {
            crate::from_str::<OwnedLazyValue>(json).expect_err(json);
        }
    }
}
