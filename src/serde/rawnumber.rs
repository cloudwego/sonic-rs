use ::serde::{
    de, de::Visitor, ser::SerializeStruct, Deserialize, Deserializer, Serialize, Serializer,
};
use ::std::{cell::Cell, fmt};
use faststr::FastStr;

use super::number::Number;
use crate::{parser::Parser, reader::Reader, util::private::Sealed, Error, JsonNumberTrait, Read};

thread_local! {
    static TRUSTED_RAW_NUMBER: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(crate) struct TrustedNumberGuard {
    prev: Option<(usize, usize)>,
}

impl TrustedNumberGuard {
    #[inline]
    pub(crate) fn enter(s: &str) -> Self {
        let key = Some((s.as_ptr() as usize, s.len()));
        let prev = TRUSTED_RAW_NUMBER.with(|c| c.replace(key));
        Self { prev }
    }
}

impl Drop for TrustedNumberGuard {
    #[inline]
    fn drop(&mut self) {
        TRUSTED_RAW_NUMBER.with(|c| c.set(self.prev));
    }
}

#[inline]
fn consume_trusted_number(s: &str) -> bool {
    let key = (s.as_ptr() as usize, s.len());
    TRUSTED_RAW_NUMBER.with(|c| {
        if c.get() == Some(key) {
            c.set(None);
            true
        } else {
            false
        }
    })
}

fn validate_external_raw_number<E: de::Error>(raw: &str) -> Result<&str, E> {
    let mut parser = Parser::new(Read::from(raw));
    let Some(first) = parser.read.next() else {
        return Err(E::custom("empty raw number"));
    };
    if !(first == b'-' || first.is_ascii_digit()) {
        return Err(E::custom("invalid JSON number"));
    }
    let validated = parser.skip_number(first).map_err(E::custom)?;
    if parser.read.remain() != 0 {
        return Err(E::custom("trailing characters in raw number"));
    }
    Ok(validated)
}

/// Represents a JSON number with arbitrary precision, the underlying representation of a string,
/// like as Golang `json.Number`.
///
/// Example1:
///
/// ```
/// use sonic_rs::RawNumber;
///
/// use crate::sonic_rs::JsonNumberTrait;
///
/// // RawNumber can be parsed from a JSON number text.
/// let num: RawNumber = sonic_rs::from_str("123").unwrap();
/// assert_eq!(num.as_i64(), Some(123));
/// assert_eq!(num.as_str(), "123");
///
/// // RawNumber can be parsed from a JSON string text that contains a number.
/// let num: RawNumber =
///     sonic_rs::from_str("\"1.2333333333333333333333333333333333333333\"").unwrap();
/// assert_eq!(num.as_f64(), Some(1.2333333333333334));
/// assert_eq!(num.as_str(), "1.2333333333333333333333333333333333333333");
/// ```
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct RawNumber {
    n: FastStr,
}

impl RawNumber {
    pub(crate) fn new(s: &str) -> Self {
        Self { n: FastStr::new(s) }
    }

    pub(crate) fn from_faststr(n: FastStr) -> Self {
        Self { n }
    }

    /// as_str returns the underlying string representation of the number.
    pub fn as_str(&self) -> &str {
        self.n.as_str()
    }
}

pub(crate) const TOKEN: &str = "$sonic_rs::private::JsonNumber";

impl<'de> Deserialize<'de> for RawNumber {
    #[inline]
    fn deserialize<D>(deserializer: D) -> Result<RawNumber, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct JsonNumberVisitor;

        impl<'de> Visitor<'de> for JsonNumberVisitor {
            type Value = RawNumber;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a JSON number")
            }

            fn visit_str<E>(self, raw: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if consume_trusted_number(raw) {
                    Ok(RawNumber::new(raw))
                } else {
                    let validated = validate_external_raw_number(raw)?;
                    Ok(RawNumber::new(validated))
                }
            }

            fn visit_borrowed_str<E>(self, raw: &'de str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if consume_trusted_number(raw) {
                    Ok(RawNumber::new(raw))
                } else {
                    let validated = validate_external_raw_number(raw)?;
                    Ok(RawNumber::new(validated))
                }
            }
        }

        deserializer.deserialize_newtype_struct(TOKEN, JsonNumberVisitor)
    }
}

impl Serialize for RawNumber {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut s = serializer.serialize_struct(TOKEN, 1)?;
        s.serialize_field(TOKEN, &self.n)?;
        s.end()
    }
}

impl Sealed for RawNumber {}

impl JsonNumberTrait for RawNumber {
    /// Returns true if the `Number` is an integer between `i64::MIN` and
    /// `i64::MAX`.
    ///
    /// For any Number on which `is_i64` returns true, `as_i64` is guaranteed to
    /// return the integer value.
    #[inline]
    fn is_i64(&self) -> bool {
        self.as_i64().is_some()
    }

    /// Returns true if the `Number` is an integer between zero and `u64::MAX`.
    ///
    /// For any Number on which `is_u64` returns true, `as_u64` is guaranteed to
    /// return the integer value.
    #[inline]
    fn is_u64(&self) -> bool {
        self.as_u64().is_some()
    }

    /// Returns true if the `Number` can be represented by f64.
    ///
    /// For any Number on which `is_f64` returns true, `as_f64` is guaranteed to
    /// return the floating point value.
    ///
    /// Currently this function returns true if and only if both `is_i64` and
    /// `is_u64` return false but this is not a guarantee in the future.
    #[inline]
    fn is_f64(&self) -> bool {
        !self.is_i64() && !self.is_u64() && self.as_f64().is_some()
    }

    /// If the `Number` is an integer, represent it as i64 if possible. Returns
    /// None otherwise.
    #[inline]
    fn as_i64(&self) -> Option<i64> {
        if self.n.as_str() == "-0" {
            return None;
        }
        self.n.parse().ok()
    }

    /// If the `Number` is an integer, represent it as u64 if possible. Returns
    /// None otherwise.
    #[inline]
    fn as_u64(&self) -> Option<u64> {
        self.n.parse().ok()
    }

    /// Represents the number as finite f64 if possible. Returns None otherwise.
    #[inline]
    fn as_f64(&self) -> Option<f64> {
        self.n.parse::<f64>().ok().filter(|float| float.is_finite())
    }
}

impl TryFrom<RawNumber> for Number {
    type Error = Error;

    fn try_from(value: RawNumber) -> Result<Self, Self::Error> {
        let num: Number = crate::from_str(value.n.as_str())?;
        Ok(num)
    }
}
