use faststr::FastStr;

use crate::{
    serde::number::{Number, N},
    value::{
        node::{Value, ValueRefInner},
        value_trait::{JsonContainerTrait, JsonValueTrait},
    },
};
impl Eq for Value {}

#[inline]
fn is_int_syntax(s: &str) -> bool {
    !s.as_bytes()
        .iter()
        .any(|&b| matches!(b, b'.' | b'e' | b'E'))
        && s != "-0"
}

struct CanonicalFloat<'a> {
    neg: bool,
    int_sig: &'a [u8],
    frac_sig: &'a [u8],
    exp_str: &'a str,
    place: isize,
}

impl<'a> CanonicalFloat<'a> {
    fn parse(s: &'a str) -> Option<Self> {
        let (neg, rest) = match s.as_bytes().first() {
            Some(b'-') => (true, &s[1..]),
            _ => (false, s),
        };
        let (mantissa, exp_str) = match rest.find(['e', 'E']) {
            Some(pos) => (&rest[..pos], &rest[pos + 1..]),
            None => (rest, "0"),
        };
        let (int_part, frac_part) = match mantissa.find('.') {
            Some(pos) => (&mantissa[..pos], &mantissa[pos + 1..]),
            None => (mantissa, ""),
        };
        let int_b = int_part.as_bytes();
        let frac_b = frac_part.as_bytes();

        let (int_sig, frac_sig, place) =
            if let Some(first_int) = int_b.iter().position(|&b| b != b'0') {
                let place = (int_b.len() - 1 - first_int) as isize;
                if let Some(last_frac) = frac_b.iter().rposition(|&b| b != b'0') {
                    (&int_b[first_int..], &frac_b[..=last_frac], place)
                } else {
                    let last_int = int_b.iter().rposition(|&b| b != b'0').unwrap();
                    (&int_b[first_int..=last_int], &[][..], place)
                }
            } else {
                let first_frac = frac_b.iter().position(|&b| b != b'0')?;
                let last_frac = frac_b.iter().rposition(|&b| b != b'0').unwrap();
                let place = -((first_frac + 1) as isize);
                (&[][..], &frac_b[first_frac..=last_frac], place)
            };

        Some(Self {
            neg,
            int_sig,
            frac_sig,
            exp_str,
            place,
        })
    }

    fn sig_eq(&self, other: &Self) -> bool {
        if self.int_sig.len() + self.frac_sig.len() != other.int_sig.len() + other.frac_sig.len() {
            return false;
        }
        self.int_sig
            .iter()
            .chain(self.frac_sig.iter())
            .eq(other.int_sig.iter().chain(other.frac_sig.iter()))
    }

    fn normalized_exp_i128(&self) -> Option<i128> {
        self.exp_str
            .parse::<i128>()
            .ok()?
            .checked_add(self.place as i128)
    }

    /// Exact big-integer decimal exponent for exponents that overflow `i128` (or when compared
    /// against one that did).
    #[cold]
    fn normalized_exp_bigint(&self) -> (bool, Vec<u8>) {
        let (mut neg, digits) = match self.exp_str.as_bytes().first() {
            Some(b'-') => (true, &self.exp_str.as_bytes()[1..]),
            Some(b'+') => (false, &self.exp_str.as_bytes()[1..]),
            _ => (false, self.exp_str.as_bytes()),
        };
        let digits = match digits.iter().position(|&b| b != b'0') {
            Some(i) => &digits[i..],
            None => &b"0"[..],
        };
        if digits == b"0" {
            neg = false;
        }
        let mut mag: Vec<u8> = digits.iter().rev().map(|&b| b - b'0').collect();
        let delta_neg = self.place < 0;
        let delta = self.place.unsigned_abs();
        if delta == 0 {
            return (neg, mag);
        }

        let mut delta_mag = Vec::new();
        let mut tmp = delta;
        while tmp > 0 {
            delta_mag.push((tmp % 10) as u8);
            tmp /= 10;
        }

        fn add_mag(a: &[u8], b: &[u8]) -> Vec<u8> {
            let max_len = a.len().max(b.len());
            let mut out = Vec::with_capacity(max_len + 1);
            let mut carry = 0u8;
            for i in 0..max_len {
                let da = a.get(i).copied().unwrap_or(0);
                let db = b.get(i).copied().unwrap_or(0);
                let sum = da + db + carry;
                out.push(sum % 10);
                carry = sum / 10;
            }
            if carry > 0 {
                out.push(carry);
            }
            out
        }

        fn cmp_mag(a: &[u8], b: &[u8]) -> core::cmp::Ordering {
            a.len()
                .cmp(&b.len())
                .then_with(|| a.iter().rev().cmp(b.iter().rev()))
        }

        fn sub_mag_ge(larger: &[u8], smaller: &[u8]) -> Vec<u8> {
            let mut out = Vec::with_capacity(larger.len());
            let mut borrow = 0i8;
            for (i, &dl) in larger.iter().enumerate() {
                let dl = dl as i8;
                let ds = smaller.get(i).copied().unwrap_or(0) as i8;
                let mut diff = dl - ds - borrow;
                if diff < 0 {
                    diff += 10;
                    borrow = 1;
                } else {
                    borrow = 0;
                }
                out.push(diff as u8);
            }
            while out.len() > 1 && out.last() == Some(&0) {
                out.pop();
            }
            out
        }

        if neg == delta_neg {
            mag = add_mag(&mag, &delta_mag);
        } else {
            match cmp_mag(&mag, &delta_mag) {
                core::cmp::Ordering::Greater => {
                    mag = sub_mag_ge(&mag, &delta_mag);
                }
                core::cmp::Ordering::Less => {
                    mag = sub_mag_ge(&delta_mag, &mag);
                    neg = delta_neg;
                }
                core::cmp::Ordering::Equal => {
                    mag.clear();
                    mag.push(0);
                    neg = false;
                }
            }
        }
        if mag.len() == 1 && mag[0] == 0 {
            neg = false;
        }
        (neg, mag)
    }
}

fn raw_decimal_value_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (CanonicalFloat::parse(a), CanonicalFloat::parse(b)) {
        (None, None) => true,
        (Some(ca), Some(cb)) => {
            if ca.neg != cb.neg || !ca.sig_eq(&cb) {
                return false;
            }
            match (ca.normalized_exp_i128(), cb.normalized_exp_i128()) {
                (Some(ea), Some(eb)) => ea == eb,
                _ => ca.normalized_exp_bigint() == cb.normalized_exp_bigint(),
            }
        }
        _ => false,
    }
}

fn raw_num_eq(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a_int = is_int_syntax(a);
    let b_int = is_int_syntax(b);
    if a_int != b_int {
        return false;
    }
    if a_int {
        // Valid JSON integers have no leading zeros or `+` sign, so canonical string equality
        // suffices.
        return false;
    }
    raw_decimal_value_eq(a, b)
}

fn raw_eq_number(raw: &str, num: &Number) -> bool {
    match num.n {
        N::PosInt(u) => {
            let mut buf = itoa::Buffer::new();
            raw_num_eq(raw, buf.format(u))
        }
        N::NegInt(i) => {
            let mut buf = itoa::Buffer::new();
            raw_num_eq(raw, buf.format(i))
        }
        N::Float(f) => {
            let mut buf = zmij::Buffer::new();
            raw_num_eq(raw, buf.format_finite(f))
        }
    }
}

impl PartialEq for Value {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        if self.get_type() != other.get_type() {
            return false;
        }
        match (self.as_ref2(), other.as_ref2()) {
            (ValueRefInner::Null, ValueRefInner::Null) => true,
            (ValueRefInner::Bool(a), ValueRefInner::Bool(b)) => a == b,
            (ValueRefInner::Number(a), ValueRefInner::Number(b)) => a == b,
            (ValueRefInner::RawNum(a), ValueRefInner::RawNum(b)) => raw_num_eq(a, b),
            (ValueRefInner::RawNum(a), ValueRefInner::Number(b)) => raw_eq_number(a, &b),
            (ValueRefInner::Number(a), ValueRefInner::RawNum(b)) => raw_eq_number(b, &a),
            (ValueRefInner::Str(a), ValueRefInner::Str(b)) => a == b,
            (
                ValueRefInner::Array(_) | ValueRefInner::EmptyArray,
                ValueRefInner::Array(_) | ValueRefInner::EmptyArray,
            ) => other.as_value_slice() == self.as_value_slice(),
            (
                ValueRefInner::Object(_)
                | ValueRefInner::EmptyObject
                | ValueRefInner::ObjectOwned(_),
                ValueRefInner::Object(_)
                | ValueRefInner::EmptyObject
                | ValueRefInner::ObjectOwned(_),
            ) => other.as_object() == self.as_object(),
            _ => false,
        }
    }
}

macro_rules! impl_str_eq {
    ($($eq:ident [$($ty:ty)*])*) => {
        $($(
            impl PartialEq<$ty> for Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    let s: &str = other.as_ref();
                    $eq(self, s)
                }
            }

            impl PartialEq<Value> for $ty {
                #[inline]
                fn eq(&self, other: &Value) -> bool {
                    let s: &str = self.as_ref();
                    $eq(other, s)
                }
            }

            impl PartialEq<$ty> for &Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    let s: &str = other.as_ref();
                    $eq(*self, s)
                }
            }

            impl PartialEq<$ty> for &mut Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    let s: &str = other.as_ref();
                    $eq(*self, s)
                }
            }
        )*)*
    }
}

impl_str_eq! {
    eq_str[str String FastStr]
}

impl PartialEq<&str> for Value {
    #[inline]
    fn eq(&self, other: &&str) -> bool {
        eq_str(self, other)
    }
}

impl PartialEq<Value> for &str {
    #[inline]
    fn eq(&self, other: &Value) -> bool {
        eq_str(other, self)
    }
}

///////////////////////////////////////////////////////////////////
// Copied from serde_json

macro_rules! impl_eq_fn {
    ($($name:ident($ty:ty) => $accessor:ident;)*) => {
        $(
            #[inline]
            fn $name(value: &Value, other: $ty) -> bool {
                value.$accessor() == Some(other)
            }
        )*
    };
}

impl_eq_fn! {
    eq_i64(i64) => as_i64;
    eq_u64(u64) => as_u64;
    eq_bool(bool) => as_bool;
}

#[inline]
fn eq_f64(value: &Value, other: f64) -> bool {
    if !other.is_finite() {
        return false;
    }
    match value.as_ref2() {
        ValueRefInner::Number(n) => matches!(n.n, N::Float(f) if f == other),
        ValueRefInner::RawNum(raw) => {
            let mut buf = zmij::Buffer::new();
            raw_num_eq(raw, buf.format_finite(other))
        }
        _ => false,
    }
}

#[inline]
fn eq_str(value: &Value, other: &str) -> bool {
    value.as_str() == Some(other)
}

macro_rules! impl_numeric_eq {
    ($($eq:ident [$($ty:ty)*])*) => {
        $($(
            impl PartialEq<$ty> for Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    $eq(self, *other as _)
                }
            }

            impl PartialEq<Value> for $ty {
                #[inline]
                fn eq(&self, other: &Value) -> bool {
                    $eq(other, *self as _)
                }
            }

            impl PartialEq<$ty> for &Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    $eq(*self, *other as _)
                }
            }

            impl PartialEq<$ty> for &mut Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    $eq(*self, *other as _)
                }
            }
        )*)*
    }
}

impl_numeric_eq! {
    eq_i64[i8 i16 i32 i64 isize]
    eq_u64[u8 u16 u32 u64 usize]
    eq_f64[f32 f64]
    eq_bool[bool]
}

//////////////////////////////////////////////////////////////////////////////

macro_rules! impl_slice_eq {
    ([$($vars:tt)*], $rhs:ty $(where $ty:ty: $bound:ident)?) => {
        impl<U, $($vars)*> PartialEq<$rhs> for Array
        where
            Value: PartialEq<U>,
            $($ty: $bound)?
        {
            #[inline]
            fn eq(&self, other: &$rhs) -> bool {
                let len = self.len();
                if len != other.len() {
                    return false;
                }
                let slf = self.as_ref();
                let other: &[U] = other.as_ref();
                slf.iter().zip(other).all(|(a, b)| *a == *b )
            }
        }

        impl<U, $($vars)*> PartialEq<$rhs> for Value
        where
            Value: PartialEq<U>,
            $($ty: $bound)?
        {
            #[inline]
            fn eq(&self, other: &$rhs) -> bool {
                self.as_array().map(|arr| arr == other).unwrap_or(false)
            }
        }


        impl<U, $($vars)*> PartialEq<Array> for $rhs
        where
            Value: PartialEq<U>,
            $($ty: $bound)?
        {
            #[inline]
            fn eq(&self, other: &Array) -> bool {
                other == self
            }
        }

        impl<U, $($vars)*> PartialEq<Value> for $rhs
        where
            Value: PartialEq<U>,
            $($ty: $bound)?
        {
            #[inline]
            fn eq(&self, other: &Value) -> bool {
                other == self
            }
        }
    }
}

impl_slice_eq!([], &[U]);
impl_slice_eq!([], &mut [U]);
impl_slice_eq!([], [U]);
impl_slice_eq!([const N: usize], &[U; N]);
impl_slice_eq!([const N: usize], [U; N]);
impl_slice_eq!([], Vec<U>);

//////////////////////////////////////////////////////////////////////////////

use super::{array::Array, object::Object};

macro_rules! impl_container_eq {
    ($($ty:ty)*) => {
        $(
            impl PartialEq<$ty> for Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    self == &other.0
                }
            }

            impl PartialEq<Value> for $ty {
                #[inline]
                fn eq(&self, other: &Value) -> bool {
                    other == &self.0
                }
            }

            impl  PartialEq<$ty> for &Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    *self == &other.0
                }
            }

            impl  PartialEq<$ty> for &mut Value {
                #[inline]
                fn eq(&self, other: &$ty) -> bool {
                    *self == &other.0
                }
            }

            impl PartialEq<Value> for &$ty {
                #[inline]
                fn eq(&self, other: &Value) -> bool {
                    other == &self.0
                }
            }

            impl PartialEq<Value> for &mut $ty {
                #[inline]
                fn eq(&self, other: &Value) -> bool {
                    other == &self.0
                }
            }

        )*
    }
}

impl_container_eq!(Array Object);

#[cfg(test)]
mod test {
    use faststr::FastStr;

    #[test]
    fn test_slice_eq() {
        assert_eq!(json!([1, 2, 3]), &[1, 2, 3]);
        assert_eq!(array![1, 2, 3], &[1, 2, 3]);
        assert_eq!(json!([1, 2, 3]), array![1, 2, 3].as_slice());

        assert_eq!(json!([1, 2, 3]), vec![1, 2, 3]);
        assert_eq!(vec![1, 2, 3], array![1, 2, 3]);
        assert_eq!(array![1, 2, 3], &[1, 2, 3][..]);
        assert_eq!(json!([1, 2, 3]), array![1, 2, 3].as_slice());
    }

    #[test]
    fn test_str_eq() {
        assert_eq!(json!("123"), FastStr::new("123"));
        assert_eq!(json!("123"), "123");
    }

    #[test]
    fn test_container_eq() {
        assert_eq!(json!([1, 2, 3]), array![1, 2, 3]);
        assert_eq!(array![1, 2, 3], json!([1, 2, 3]));
        assert_eq!(json!({"a": 1, "b": 2}), json!({"b": 2, "a": 1}));
        assert_eq!(json!({"a": 1, "b": 2}), object! {"a": 1, "b": 2});
        assert_eq!(object! {"a": 1, "b": 2}, json!({"a": 1, "b": 2}));
    }
}
