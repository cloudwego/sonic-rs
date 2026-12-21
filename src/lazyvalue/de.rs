use std::{cell::Cell, marker::PhantomData, mem::MaybeUninit};

use ::serde::{de, de::Visitor, Deserialize, Deserializer};
use faststr::FastStr;

use super::{owned::OwnedLazyValue, value::LazyValue};
use crate::{
    lazyvalue::value::HasEsc,
    parser::{ParseStatus, Parser},
    Read,
};

thread_local! {
    static TRUSTED_LAZY_SLICE: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

pub(crate) struct TrustedSliceGuard {
    prev: Option<(usize, usize)>,
}

impl TrustedSliceGuard {
    #[inline]
    pub(crate) fn enter(s: &str) -> Self {
        let key = Some((s.as_ptr() as usize, s.len()));
        let prev = TRUSTED_LAZY_SLICE.with(|c| c.replace(key));
        Self { prev }
    }
}

impl Drop for TrustedSliceGuard {
    #[inline]
    fn drop(&mut self) {
        TRUSTED_LAZY_SLICE.with(|c| c.set(self.prev));
    }
}

#[inline]
fn consume_trusted_slice(s: &str) -> bool {
    let key = (s.as_ptr() as usize, s.len());
    TRUSTED_LAZY_SLICE.with(|c| {
        if c.get() == Some(key) {
            c.set(None);
            true
        } else {
            false
        }
    })
}

fn validate_external_lazy_json<E: de::Error>(v: &str) -> Result<(&str, HasEsc), E> {
    let mut parser = Parser::new(Read::from(v));
    let (slice, status) = parser.skip_one(true).map_err(E::custom)?;
    parser.parse_trailing().map_err(E::custom)?;
    let validated = std::str::from_utf8(slice).map_err(E::custom)?;
    let has_esc = match status {
        ParseStatus::HasEscaped => HasEsc::Yes,
        ParseStatus::None => HasEsc::None,
    };
    Ok((validated, has_esc))
}

impl<'de: 'a, 'a> Deserialize<'de> for LazyValue<'a> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct LazyValueVisitor<'a> {
            _marker: PhantomData<&'a ()>,
        }

        impl<'de: 'a, 'a> Visitor<'de> for LazyValueVisitor<'a> {
            type Value = LazyValue<'a>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(formatter, "any valid JSON value")
            }

            // NOTE: only used for visit the str that has escaped chars
            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if consume_trusted_slice(v) {
                    Ok(LazyValue::new(FastStr::new(v).into(), HasEsc::Yes))
                } else {
                    let (validated, has_esc) = validate_external_lazy_json(v)?;
                    Ok(LazyValue::new(FastStr::new(validated).into(), has_esc))
                }
            }

            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                if consume_trusted_slice(v) {
                    Ok(LazyValue::new(v.as_bytes().into(), HasEsc::None))
                } else {
                    let (validated, has_esc) = validate_external_lazy_json(v)?;
                    let offset = validated.as_ptr() as usize - v.as_ptr() as usize;
                    let sub = &v.as_bytes()[offset..offset + validated.len()];
                    Ok(LazyValue::new(sub.into(), has_esc))
                }
            }
        }

        let visit = LazyValueVisitor {
            _marker: PhantomData,
        };
        deserializer.deserialize_newtype_struct(super::TOKEN, visit)
    }
}

impl<'de> Deserialize<'de> for OwnedLazyValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct OwnedVisitor;

        let visit = OwnedVisitor;

        impl<'de> Visitor<'de> for OwnedVisitor {
            type Value = OwnedLazyValue;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("expect a valid json")
            }

            fn visit_bytes<E>(self, value_binary: &[u8]) -> std::result::Result<Self::Value, E>
            where
                E: de::Error,
            {
                // we pass the value from value_binary
                unsafe {
                    assert!(
                        value_binary.len() == std::mem::size_of::<Self::Value>(),
                        "invalid value size {}",
                        value_binary.len()
                    );
                    let mut dom: MaybeUninit<Self::Value> = MaybeUninit::zeroed();
                    std::ptr::copy_nonoverlapping(
                        value_binary.as_ptr() as *const Self::Value,
                        dom.as_mut_ptr(),
                        1,
                    );
                    Ok(dom.assume_init())
                }
            }
        }

        deserializer.deserialize_newtype_struct(super::OWNED_LAZY_VALUE_TOKEN, visit)
    }
}
