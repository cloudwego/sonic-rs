use std::{result::Result as StdResult, slice};

use ::serde::{
    de::{
        self, Deserialize, DeserializeSeed, EnumAccess, Expected, IntoDeserializer, MapAccess,
        SeqAccess, Unexpected, VariantAccess, Visitor,
    },
    forward_to_deserialize_any,
};

use super::node::{ValueRef, ValueRefInner};
use crate::{
    error::{Error, ErrorCode},
    reader::Reader,
    serde::{hand_off, number::N, tri},
    value::{node::Value, Array, Object},
    JsonValueTrait,
};

/// Interpret a `sonic_rs::Value` as an instance of type `T`.
///
/// # Example
///
/// ```
/// use serde::Deserialize;
/// use sonic_rs::json;
///
/// #[derive(Deserialize, Debug)]
/// struct User {
///     string: String,
///     number: i32,
///     array: Vec<String>,
/// }
///
///  // The type of `j` is `sonic_rs::Value`
///  let j = json!({
///      "string": "hello",
///      "number": 123,
///      "array": ["a", "b", "c"],
///  });
///  let u: User = sonic_rs::from_value(&j).unwrap();
///  assert_eq!(u.string, "hello");
///  assert_eq!(u.number, 123);
///  assert_eq!(u.array, vec!["a", "b", "c"]);
/// ```
///
/// # Errors
///
/// This conversion can fail if the structure of the Value does not match the
/// structure expected by `T`, for example if `T` is a struct type but the Value
/// contains something other than a JSON map. It can also fail if the structure
/// is correct but `T`'s implementation of `Deserialize` decides that something
/// is wrong with the data, for example required struct fields are missing from
/// the JSON map or some number is too big to fit in the expected primitive
/// type.
pub fn from_value<'de, T>(value: &'de Value) -> Result<T, Error>
where
    T: Deserialize<'de>,
{
    T::deserialize(value)
}

impl<'de> Deserialize<'de> for Value {
    /// Deserialize this value from a `Deserializer`.
    ///
    /// # Examples
    ///
    /// ```
    /// use sonic_rs::Value;
    ///
    /// let v: Value = sonic_rs::from_str(r#"{"a": 1, "b": 2}"#).unwrap();
    /// assert_eq!(v["a"], 1);
    /// assert_eq!(v["b"], 2);
    /// ```
    fn deserialize<D>(deserializer: D) -> StdResult<Self, D::Error>
    where
        D: ::serde::Deserializer<'de>,
    {
        deserializer.deserialize_newtype_struct(TOKEN, ValueVisitor)
    }
}

pub(crate) const TOKEN: &str = "$sonic_rs::private::Value";

pub(crate) struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a valid json")
    }

    /// sonic-rs's own deserializers hand over the value they built (see `serde::hand_off`). Any
    /// other byte string is not a JSON value.
    fn visit_bytes<E>(self, v: &[u8]) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        hand_off::take(v).ok_or_else(|| E::invalid_type(Unexpected::Bytes(v), &self))
    }

    /// Any deserializer other than sonic-rs's own: build the value from its parts.
    fn visit_newtype_struct<D>(self, deserializer: D) -> StdResult<Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(ValueBuilder)
    }

    // Many deserializers (serde's `de::value::*`, `IntoDeserializer`, `MapAccessDeserializer`)
    // forward `deserialize_newtype_struct` to `deserialize_any`, so this visitor sees the parts
    // of the value directly: build it from them, as `ValueBuilder` does. `visit_bytes` is not
    // forwarded: it is the hand-off above.

    fn visit_bool<E>(self, v: bool) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_bool(v)
    }

    fn visit_i64<E>(self, v: i64) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_i64(v)
    }

    fn visit_i128<E>(self, v: i128) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_i128(v)
    }

    fn visit_u64<E>(self, v: u64) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_u64(v)
    }

    fn visit_u128<E>(self, v: u128) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_u128(v)
    }

    fn visit_f64<E>(self, v: f64) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_f64(v)
    }

    fn visit_str<E>(self, v: &str) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_str(v)
    }

    fn visit_unit<E>(self) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_unit()
    }

    fn visit_none<E>(self) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        ValueBuilder.visit_none()
    }

    fn visit_some<D>(self, deserializer: D) -> StdResult<Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        ValueBuilder.visit_some(deserializer)
    }

    fn visit_seq<A>(self, seq: A) -> StdResult<Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        ValueBuilder.visit_seq(seq)
    }

    fn visit_map<A>(self, map: A) -> StdResult<Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        ValueBuilder.visit_map(map)
    }
}

/// Builds a `Value` from any self-describing deserializer, as `serde_json::Value` does. Unlike
/// [`ValueVisitor`], it never takes bytes as a ready `Value`.
struct ValueBuilder;

impl<'de> DeserializeSeed<'de> for ValueBuilder {
    type Value = Value;

    fn deserialize<D>(self, deserializer: D) -> StdResult<Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ValueBuilder {
    type Value = Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a valid json")
    }

    fn visit_bool<E>(self, v: bool) -> StdResult<Value, E> {
        Ok(Value::new_bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> StdResult<Value, E> {
        Ok(Value::new_i64(v))
    }

    fn visit_i128<E>(self, v: i128) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        if let Ok(v) = u64::try_from(v) {
            Ok(Value::new_u64(v))
        } else if let Ok(v) = i64::try_from(v) {
            Ok(Value::new_i64(v))
        } else {
            #[cfg(feature = "arbitrary_precision")]
            {
                Ok(Value::new_rawnum(&v.to_string()))
            }
            #[cfg(not(feature = "arbitrary_precision"))]
            {
                Err(E::custom("i128 value out of range"))
            }
        }
    }

    fn visit_u64<E>(self, v: u64) -> StdResult<Value, E> {
        Ok(Value::new_u64(v))
    }

    fn visit_u128<E>(self, v: u128) -> StdResult<Value, E>
    where
        E: de::Error,
    {
        if let Ok(v) = u64::try_from(v) {
            Ok(Value::new_u64(v))
        } else {
            #[cfg(feature = "arbitrary_precision")]
            {
                Ok(Value::new_rawnum(&v.to_string()))
            }
            #[cfg(not(feature = "arbitrary_precision"))]
            {
                Err(E::custom("u128 value out of range"))
            }
        }
    }

    /// A non-finite float has no JSON form and becomes `null`, as in `serde_json::Value`.
    fn visit_f64<E>(self, v: f64) -> StdResult<Value, E> {
        Ok(Value::new_f64(v).unwrap_or_default())
    }

    fn visit_str<E>(self, v: &str) -> StdResult<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_unit<E>(self) -> StdResult<Value, E> {
        Ok(Value::new_null())
    }

    fn visit_none<E>(self) -> StdResult<Value, E> {
        Ok(Value::new_null())
    }

    fn visit_some<D>(self, deserializer: D) -> StdResult<Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_newtype_struct<D>(self, deserializer: D) -> StdResult<Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A>(self, mut seq: A) -> StdResult<Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut array = Array::with_capacity(seq.size_hint().unwrap_or(0).min(4096));
        while let Some(item) = seq.next_element_seed(ValueBuilder)? {
            array.push(item);
        }
        Ok(array.into_value())
    }

    fn visit_map<A>(self, mut map: A) -> StdResult<Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut object = Object::with_capacity(map.size_hint().unwrap_or(0).min(4096));
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(ValueBuilder)?;
            object.insert(&key, value);
        }
        Ok(object.into_value())
    }
}

struct SeqRefDeserializer<'de> {
    iter: slice::Iter<'de, Value>,
}

impl<'de> SeqRefDeserializer<'de> {
    fn new(slice: &'de [Value]) -> Self {
        SeqRefDeserializer { iter: slice.iter() }
    }
}

impl<'de> SeqAccess<'de> for SeqRefDeserializer<'de> {
    type Error = Error;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Error>
    where
        T: DeserializeSeed<'de>,
    {
        match self.iter.next() {
            Some(value) => seed.deserialize(value).map(Some),
            None => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        match self.iter.size_hint() {
            (lower, Some(upper)) if lower == upper => Some(upper),
            _ => None,
        }
    }
}

struct MapRefDeserializer<'de> {
    iter: <&'de Object as IntoIterator>::IntoIter,
    value: Option<&'de Value>,
}

impl<'de> MapRefDeserializer<'de> {
    fn new(map: &'de Object) -> Self {
        MapRefDeserializer {
            iter: map.into_iter(),
            value: None,
        }
    }
}

impl<'de> MapAccess<'de> for MapRefDeserializer<'de> {
    type Error = Error;

    fn next_key_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Error>
    where
        T: DeserializeSeed<'de>,
    {
        match self.iter.next() {
            Some((key, value)) => {
                self.value = Some(value);
                let key_de = MapKeyDeserializer { key };
                seed.deserialize(key_de).map(Some)
            }
            None => Ok(None),
        }
    }

    fn next_value_seed<T>(&mut self, seed: T) -> Result<T::Value, Error>
    where
        T: DeserializeSeed<'de>,
    {
        match self.value.take() {
            Some(value) => seed.deserialize(value),
            None => Err(serde::de::Error::custom("value is missing")),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        match self.iter.size_hint() {
            (lower, Some(upper)) if lower == upper => Some(upper),
            _ => None,
        }
    }
}

struct MapKeyDeserializer<'de> {
    key: &'de str,
}

macro_rules! deserialize_numeric_key {
    ($method:ident) => {
        deserialize_numeric_key!($method, deserialize_number);
    };

    ($method:ident, $using:ident) => {
        fn $method<V>(self, visitor: V) -> Result<V::Value, Error>
        where
            V: Visitor<'de>,
        {
            let mut de =
                crate::Deserializer::new(crate::reader::Read::new(self.key.as_bytes(), false));
            match de.parser.read.peek() {
                Some(b'0'..=b'9' | b'-') => {}
                _ => return Err(Error::syntax(ErrorCode::ExpectedNumericKey, b"", 0)),
            }
            let number = tri!(de.$using(visitor));
            // the whole key must be the number: `{"1x": 0}` is not key 1 (as in serde_json, and
            // as when deserializing from text, where the closing quote must follow the number)
            if de.parser.read.peek().is_some() {
                return Err(Error::syntax(ErrorCode::ExpectedNumericKey, b"", 0));
            }
            Ok(number)
        }
    };
}

impl<'de> serde::Deserializer<'de> for MapKeyDeserializer<'de> {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_borrowed_str(self.key)
    }

    deserialize_numeric_key!(deserialize_i8);
    deserialize_numeric_key!(deserialize_i16);
    deserialize_numeric_key!(deserialize_i32);
    deserialize_numeric_key!(deserialize_i64);
    deserialize_numeric_key!(deserialize_u8);
    deserialize_numeric_key!(deserialize_u16);
    deserialize_numeric_key!(deserialize_u32);
    deserialize_numeric_key!(deserialize_u64);
    deserialize_numeric_key!(deserialize_f32, deserialize_f32);
    deserialize_numeric_key!(deserialize_f64);
    deserialize_numeric_key!(deserialize_i128, deserialize_i128);
    deserialize_numeric_key!(deserialize_u128, deserialize_u128);

    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if self.key == "true" {
            visitor.visit_bool(true)
        } else if self.key == "false" {
            visitor.visit_bool(false)
        } else {
            Err(serde::de::Error::invalid_type(
                Unexpected::Str(self.key),
                &visitor,
            ))
        }
    }

    #[inline]
    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        // Map keys cannot be null.
        visitor.visit_some(self)
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.key
            .into_deserializer()
            .deserialize_enum(name, variants, visitor)
    }

    forward_to_deserialize_any! {
        char str string bytes byte_buf unit unit_struct seq tuple tuple_struct
        map struct identifier ignored_any
    }
}

fn visit_array_ref<'de, V>(array: &'de [Value], visitor: V) -> Result<V::Value, Error>
where
    V: Visitor<'de>,
{
    let len = array.len();
    let mut deserializer = SeqRefDeserializer::new(array);
    let seq = tri!(visitor.visit_seq(&mut deserializer));
    let remaining = deserializer.iter.len();
    if remaining == 0 {
        Ok(seq)
    } else {
        Err(serde::de::Error::invalid_length(
            len,
            &"fewer elements in array",
        ))
    }
}

fn visit_object_ref<'de, V>(object: &'de Object, visitor: V) -> Result<V::Value, Error>
where
    V: Visitor<'de>,
{
    let len = object.len();
    let mut deserializer = MapRefDeserializer::new(object);
    let map = tri!(visitor.visit_map(&mut deserializer));
    let remaining = deserializer.iter.len();
    if remaining == 0 {
        Ok(map)
    } else {
        Err(serde::de::Error::invalid_length(
            len,
            &"fewer elements in map",
        ))
    }
}

macro_rules! deserialize_number {
    ($method:ident) => {
        fn $method<V>(self, visitor: V) -> Result<V::Value, Error>
        where
            V: Visitor<'de>,
        {
            if let ValueRefInner::RawNum(raw) = self.as_ref2() {
                return match crate::from_str::<crate::Number>(raw) {
                    Ok(n) => n.deserialize_any(visitor),
                    Err(_) => Err(Error::syntax(
                        ErrorCode::NumberOutOfRange,
                        raw.as_bytes(),
                        0,
                    )),
                };
            }
            match self.as_ref() {
                ValueRef::Number(n) => n.deserialize_any(visitor),
                _ => Err(self.invalid_type(&visitor)),
            }
        }
    };
}

impl Value {
    #[cold]
    fn invalid_type<E>(&self, exp: &dyn Expected) -> E
    where
        E: serde::de::Error,
    {
        serde::de::Error::invalid_type(self.unexpected(), exp)
    }

    #[cold]
    fn unexpected(&self) -> Unexpected<'_> {
        if matches!(self.as_ref2(), ValueRefInner::RawNum(_)) {
            return Unexpected::Other("number");
        }
        self.as_ref().unexpected()
    }
}

impl<'a> ValueRef<'a> {
    #[cold]
    fn unexpected(&self) -> Unexpected<'a> {
        match self {
            ValueRef::Null => Unexpected::Unit,
            ValueRef::Bool(b) => Unexpected::Bool(*b),
            ValueRef::Number(n) => match n.n {
                N::PosInt(u) => Unexpected::Unsigned(u),
                N::NegInt(i) => Unexpected::Signed(i),
                N::Float(f) => Unexpected::Float(f),
            },
            ValueRef::String(s) => Unexpected::Str(s),
            ValueRef::Array(_) => Unexpected::Seq,
            ValueRef::Object(_) => Unexpected::Map,
        }
    }
}

struct EnumRefDeserializer<'de> {
    variant: &'de str,
    value: Option<&'de Value>,
}

impl<'de> EnumAccess<'de> for EnumRefDeserializer<'de> {
    type Error = Error;
    type Variant = VariantRefDeserializer<'de>;

    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Error>
    where
        V: DeserializeSeed<'de>,
    {
        let variant = self.variant.into_deserializer();
        let visitor = VariantRefDeserializer { value: self.value };
        seed.deserialize(variant).map(|v| (v, visitor))
    }
}

struct VariantRefDeserializer<'de> {
    value: Option<&'de Value>,
}

impl<'de> VariantAccess<'de> for VariantRefDeserializer<'de> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        match self.value {
            Some(value) => Deserialize::deserialize(value),
            None => Ok(()),
        }
    }

    fn newtype_variant_seed<T>(self, seed: T) -> Result<T::Value, Error>
    where
        T: DeserializeSeed<'de>,
    {
        match self.value {
            Some(value) => seed.deserialize(value),
            None => Err(serde::de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"newtype variant",
            )),
        }
    }

    fn tuple_variant<V>(self, _len: usize, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.value.map(|v| v.as_ref()) {
            Some(ValueRef::Array(v)) => visit_array_ref(v, visitor),
            Some(other) => Err(serde::de::Error::invalid_type(
                other.unexpected(),
                &"tuple variant",
            )),
            None => Err(serde::de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"tuple variant",
            )),
        }
    }

    fn struct_variant<V>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.value.map(|v| v.as_ref()) {
            Some(ValueRef::Object(v)) => visit_object_ref(v, visitor),
            // a struct variant may be written as a sequence, as when deserializing from text
            Some(ValueRef::Array(v)) => visit_array_ref(v, visitor),
            Some(other) => Err(serde::de::Error::invalid_type(
                other.unexpected(),
                &"struct variant",
            )),
            None => Err(serde::de::Error::invalid_type(
                Unexpected::UnitVariant,
                &"struct variant",
            )),
        }
    }
}

impl<'de> IntoDeserializer<'de, Error> for &'de Value {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self::Deserializer {
        self
    }
}

impl<'de> serde::Deserializer<'de> for &'de Value {
    type Error = Error;

    fn deserialize_any<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if let Some(rn) = self.as_raw_number() {
            let s = rn.as_str();
            let bytes = s.as_bytes();
            let neg = bytes.first() == Some(&b'-');
            let mut idx = usize::from(neg);
            match sonic_number::parse_number(bytes, &mut idx, neg) {
                Ok(sonic_number::ParserNumber::Signed(v)) => return visitor.visit_i64(v),
                Ok(sonic_number::ParserNumber::Unsigned(v)) => return visitor.visit_u64(v),
                Ok(sonic_number::ParserNumber::Float(v)) => return visitor.visit_f64(v),
                Err(_) => return Err(Error::syntax(ErrorCode::FloatMustBeFinite, bytes, idx)),
            }
        }
        match self.as_ref() {
            ValueRef::Null => visitor.visit_unit(),
            ValueRef::Bool(v) => visitor.visit_bool(v),
            ValueRef::Number(n) => n.deserialize_any(visitor),
            ValueRef::String(v) => visitor.visit_borrowed_str(v),
            ValueRef::Array(v) => visit_array_ref(v, visitor),
            ValueRef::Object(v) => visit_object_ref(v, visitor),
        }
    }

    deserialize_number!(deserialize_i8);
    deserialize_number!(deserialize_i16);
    deserialize_number!(deserialize_i32);
    deserialize_number!(deserialize_i64);
    fn deserialize_i128<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if let Some(rn) = self.as_raw_number() {
            let s = rn.as_str();
            if s != "-0" {
                if let Ok(v) = s.parse::<i128>() {
                    return visitor.visit_i128(v);
                }
            }
            return Err(Error::syntax(ErrorCode::NumberOutOfRange, s.as_bytes(), 0));
        }
        match self.as_ref() {
            ValueRef::Number(n) => n.deserialize_i128(visitor),
            other => Err(serde::de::Error::invalid_type(other.unexpected(), &visitor)),
        }
    }
    deserialize_number!(deserialize_u8);
    deserialize_number!(deserialize_u16);
    deserialize_number!(deserialize_u32);
    deserialize_number!(deserialize_u64);
    fn deserialize_u128<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if let Some(rn) = self.as_raw_number() {
            let s = rn.as_str();
            if let Ok(v) = s.parse::<u128>() {
                return visitor.visit_u128(v);
            }
            return Err(Error::syntax(ErrorCode::NumberOutOfRange, s.as_bytes(), 0));
        }
        match self.as_ref() {
            ValueRef::Number(n) => n.deserialize_u128(visitor),
            other => Err(serde::de::Error::invalid_type(other.unexpected(), &visitor)),
        }
    }
    deserialize_number!(deserialize_f32);
    deserialize_number!(deserialize_f64);

    fn deserialize_option<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if self.is_null() {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_enum<V>(
        self,
        _name: &str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        let (variant, value) = match self.as_ref() {
            ValueRef::Object(value) => {
                let mut iter = value.into_iter();
                let (variant, value) = match iter.next() {
                    Some(v) => v,
                    None => {
                        return Err(serde::de::Error::invalid_value(
                            Unexpected::Map,
                            &"map with a single key",
                        ));
                    }
                };
                // enums are encoded in json as maps with a single key:value pair
                if iter.next().is_some() {
                    return Err(serde::de::Error::invalid_value(
                        Unexpected::Map,
                        &"map with a single key",
                    ));
                }
                (variant, Some(value))
            }
            ValueRef::String(variant) => (variant, None),
            other => {
                return Err(serde::de::Error::invalid_type(
                    other.unexpected(),
                    &"string or map",
                ));
            }
        };

        visitor.visit_enum(EnumRefDeserializer { variant, value })
    }

    #[inline]
    fn deserialize_newtype_struct<V>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if name == TOKEN {
            // A `Value` from a `Value`: hand over a clone, as the text deserializer hands over
            // the value it parsed (a clone shares the document).
            return hand_off::hand_off(self.clone(), visitor);
        }
        if name == crate::serde::rawnumber::TOKEN {
            if let Some(rn) = self.as_raw_number() {
                let _guard = crate::serde::rawnumber::TrustedNumberGuard::enter(rn.as_str());
                return visitor.visit_str(rn.as_str());
            }
            if let Some(n) = self.as_number() {
                let s = n.to_string();
                let _guard = crate::serde::rawnumber::TrustedNumberGuard::enter(&s);
                return visitor.visit_string(s);
            }
            return Err(serde::de::Error::invalid_type(
                self.as_ref().unexpected(),
                &"a JSON number",
            ));
        }
        if name == crate::lazyvalue::OWNED_LAZY_VALUE_TOKEN {
            let s = crate::to_string(self)?;
            let owned = crate::from_str::<crate::OwnedLazyValue>(&s)?;
            return hand_off::hand_off(owned, visitor);
        }
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_bool<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::Bool(v) => visitor.visit_bool(v),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_char<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    fn deserialize_str<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::String(v) => visitor.visit_borrowed_str(v),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_string<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::String(v) => visitor.visit_borrowed_str(v),
            ValueRef::Array(v) => visit_array_ref(v, visitor),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_byte_buf<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_unit<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        if self.is_null() {
            visitor.visit_unit()
        } else {
            Err(self.invalid_type(&visitor))
        }
    }

    fn deserialize_unit_struct<V>(self, _name: &'static str, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_unit(visitor)
    }

    fn deserialize_seq<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::Array(v) => visit_array_ref(v, visitor),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_tuple<V>(self, _len: usize, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::Object(v) => visit_object_ref(v, visitor),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_struct<V>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        match self.as_ref() {
            ValueRef::Array(v) => visit_array_ref(v, visitor),
            ValueRef::Object(v) => visit_object_ref(v, visitor),
            _ => Err(self.invalid_type(&visitor)),
        }
    }

    fn deserialize_identifier<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V>(self, visitor: V) -> Result<V::Value, Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_unit()
    }
}

#[cfg(test)]
mod test {

    #[test]
    fn test_value_as_deserializer() {
        // unimplemented!()
    }

    #[test]
    fn test_struct_variant_from_value_sequence() {
        // A struct variant written as a sequence deserializes from text; from a Value it failed
        // with "invalid type: sequence, expected struct variant".
        #[derive(Debug, PartialEq, serde::Deserialize)]
        enum E {
            S { a: u8, b: String },
        }
        use crate::{from_str, from_value, Value};
        let text = r#"{"S":[5,"k"]}"#;
        let expected = E::S {
            a: 5,
            b: "k".to_owned(),
        };
        assert_eq!(from_str::<E>(text).unwrap(), expected);
        let v: Value = from_str(text).unwrap();
        assert_eq!(from_value::<E>(&v).unwrap(), expected);
        for bad in [r#"{"S":[5]}"#, r#"{"S":[5,"k",1]}"#] {
            let v: Value = from_str(bad).unwrap();
            assert!(from_value::<E>(&v).is_err(), "{bad}");
        }
    }

    #[derive(Debug, PartialEq, serde::Deserialize)]
    struct WithValue {
        id: u32,
        ext: crate::Value,
        opt: Option<crate::Value>,
    }

    const WITH_VALUE: &str = r#"{"id":7,"ext":{"a":[1,-2,3.5,"s",null,true],"b":{}},"opt":[]}"#;

    #[test]
    fn test_value_field_from_value() {
        // A `Value` field decoded from a `Value` failed with "invalid type: newtype struct,
        // expected a valid json".
        use crate::{from_str, from_value, Value};
        let expected: WithValue = from_str(WITH_VALUE).unwrap();
        let v: Value = from_str(WITH_VALUE).unwrap();
        assert_eq!(from_value::<WithValue>(&v).unwrap(), expected);
        assert_eq!(from_value::<Value>(&v).unwrap(), v);
        assert_eq!(from_value::<Value>(&v["ext"]["a"]).unwrap(), v["ext"]["a"]);
    }

    #[test]
    fn test_value_from_other_deserializer() {
        // Any self-describing deserializer can build a `Value`, as with `serde_json::Value`.
        use crate::{from_str, Value};
        let expected: WithValue = from_str(WITH_VALUE).unwrap();
        assert_eq!(
            serde_json::from_str::<WithValue>(WITH_VALUE).unwrap(),
            expected
        );
        let v: Value = serde_json::from_str("[18446744073709551615,-9223372036854775808]").unwrap();
        assert_eq!(
            v,
            from_str::<Value>("[18446744073709551615,-9223372036854775808]").unwrap()
        );
    }

    #[test]
    fn test_numeric_map_key_from_value_must_be_whole_number() {
        // A numeric key is the whole key text. It used to be parsed as a prefix, so
        // `{"12abc": 1}` gave the key 12 through `from_value` (the text path rejects it).
        use std::collections::BTreeMap;

        use crate::{from_str, from_value, Value};

        for json in [
            r#"{"12abc":1}"#,
            r#"{"1 ":1}"#,
            r#"{"1,2":1}"#,
            r#"{"0x1":1}"#,
            r#"{"08":1}"#,
        ] {
            let v: Value = from_str(json).unwrap();
            assert!(
                from_value::<BTreeMap<i64, u8>>(&v).is_err(),
                "i64 key: {json}"
            );
            assert!(
                from_value::<BTreeMap<u32, u8>>(&v).is_err(),
                "u32 key: {json}"
            );
            assert!(from_str::<BTreeMap<i64, u8>>(json).is_err(), "text: {json}");
        }
        let v: Value = from_str(r#"{"12":1,"-3":2}"#).unwrap();
        assert_eq!(
            from_value::<BTreeMap<i64, u8>>(&v).unwrap(),
            BTreeMap::from([(12, 1), (-3, 2)])
        );
    }
}
