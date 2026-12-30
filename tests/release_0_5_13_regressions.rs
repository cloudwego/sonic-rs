use faststr::FastStr;
use serde::Deserialize;
use sonic_rs::{parse_owned_lazy_value, to_string, JsonContainerTrait, JsonValueTrait, Value};

#[test]
fn owned_lazy_value_clone_after_read_preserves_raw_precision() {
    let n = parse_owned_lazy_value("1.0000000000000000001").unwrap();
    let before = n.clone();
    let _ = n.as_number().unwrap();
    let after = n.clone();

    assert_eq!(before.as_raw_str(), Some("1.0000000000000000001"));
    assert_eq!(after.as_raw_str(), Some("1.0000000000000000001"));
    assert_eq!(to_string(&before).unwrap(), to_string(&after).unwrap());
    assert_eq!(to_string(&after).unwrap(), "1.0000000000000000001");

    // Also verify containers retain raw formatting across read + clone.
    let obj = parse_owned_lazy_value(r#"{ "k" : 1.0000000000000000001 }"#).unwrap();
    let _ = obj.get("k").unwrap().as_number().unwrap();
    let cloned = obj.clone();
    assert_eq!(
        cloned.as_raw_str(),
        Some(r#"{ "k" : 1.0000000000000000001 }"#)
    );
}

#[test]
fn cloned_lazy_array_and_object_can_be_mutated_independently() {
    let raw_arr = parse_owned_lazy_value("[1, 2]").unwrap();
    let mut cloned_arr = raw_arr.as_array().unwrap().clone();
    cloned_arr.clear();
    assert!(cloned_arr.is_empty());
    assert_eq!(raw_arr.as_array().unwrap().len(), 2);
    assert_eq!(raw_arr.as_raw_str(), Some("[1, 2]"));

    let raw_obj = parse_owned_lazy_value(r#"{"a": 1}"#).unwrap();
    let mut cloned_obj = raw_obj.as_object().unwrap().clone();
    cloned_obj.append_pair(FastStr::new("b"), parse_owned_lazy_value("2").unwrap());
    assert_eq!(cloned_obj.len(), 2);
    cloned_obj.clear();
    assert!(cloned_obj.is_empty());
    assert_eq!(raw_obj.as_object().unwrap().len(), 1);
    assert_eq!(raw_obj.as_raw_str(), Some(r#"{"a": 1}"#));
}

#[test]
fn foreign_i128_u128_deserializers_into_value() {
    use serde::de::value::{Error as ValueError, I128Deserializer, U128Deserializer};

    let v_i = Value::deserialize(I128Deserializer::<ValueError>::new(-42i128)).unwrap();
    assert_eq!(v_i.as_i64(), Some(-42));

    let v_u = Value::deserialize(U128Deserializer::<ValueError>::new(42u128)).unwrap();
    assert_eq!(v_u.as_u64(), Some(42));

    let v_max_u64 =
        Value::deserialize(U128Deserializer::<ValueError>::new(u64::MAX as u128)).unwrap();
    assert_eq!(v_max_u64.as_u64(), Some(u64::MAX));

    let v_min_i64 =
        Value::deserialize(I128Deserializer::<ValueError>::new(i64::MIN as i128)).unwrap();
    assert_eq!(v_min_i64.as_i64(), Some(i64::MIN));

    let v_i64_max_plus_1 =
        Value::deserialize(I128Deserializer::<ValueError>::new(i64::MAX as i128 + 1)).unwrap();
    assert_eq!(v_i64_max_plus_1.as_u64(), Some(i64::MAX as u64 + 1));

    let v_u64_max_as_i128 =
        Value::deserialize(I128Deserializer::<ValueError>::new(u64::MAX as i128)).unwrap();
    assert_eq!(v_u64_max_as_i128.as_u64(), Some(u64::MAX));

    #[cfg(feature = "arbitrary_precision")]
    {
        use sonic_rs::from_value;
        let big_u = Value::deserialize(U128Deserializer::<ValueError>::new(u128::MAX)).unwrap();
        assert_eq!(to_string(&big_u).unwrap(), u128::MAX.to_string());
        assert_eq!(from_value::<u128>(&big_u).unwrap(), u128::MAX);

        let big_i = Value::deserialize(I128Deserializer::<ValueError>::new(i128::MIN)).unwrap();
        assert_eq!(to_string(&big_i).unwrap(), i128::MIN.to_string());
        assert_eq!(from_value::<i128>(&big_i).unwrap(), i128::MIN);

        let u64_max_plus_1 =
            Value::deserialize(I128Deserializer::<ValueError>::new(u64::MAX as i128 + 1)).unwrap();
        assert_eq!(
            from_value::<i128>(&u64_max_plus_1).unwrap(),
            u64::MAX as i128 + 1
        );

        let i64_min_minus_1 =
            Value::deserialize(I128Deserializer::<ValueError>::new(i64::MIN as i128 - 1)).unwrap();
        assert_eq!(
            from_value::<i128>(&i64_min_minus_1).unwrap(),
            i64::MIN as i128 - 1
        );
    }

    #[cfg(not(feature = "arbitrary_precision"))]
    {
        assert!(Value::deserialize(U128Deserializer::<ValueError>::new(u128::MAX)).is_err());
        assert!(Value::deserialize(I128Deserializer::<ValueError>::new(i128::MIN)).is_err());
        assert!(
            Value::deserialize(I128Deserializer::<ValueError>::new(u64::MAX as i128 + 1)).is_err()
        );
        assert!(
            Value::deserialize(I128Deserializer::<ValueError>::new(i64::MIN as i128 - 1)).is_err()
        );
    }
}

#[cfg(feature = "arbitrary_precision")]
mod arbitrary_precision_tests {
    use sonic_rs::{from_value, json, parse_value, to_string, to_value, JsonValueTrait, Value};

    #[test]
    fn distinct_large_integers_and_decimals_are_not_equal() {
        let a = to_value(&u128::MAX).unwrap();
        let b = to_value(&(u128::MAX - 1)).unwrap();
        assert_ne!(to_string(&a).unwrap(), to_string(&b).unwrap());
        assert_ne!(a, b);
        assert_eq!(a, parse_value(&u128::MAX.to_string()).unwrap());

        let c = to_value(&i128::MIN).unwrap();
        let d = to_value(&(i128::MIN + 1)).unwrap();
        assert_ne!(c, d);
        assert_eq!(c, parse_value(&i128::MIN.to_string()).unwrap());

        let f1 = parse_value("1.0000000000000000001").unwrap();
        let f2 = parse_value("1.0").unwrap();
        assert_ne!(f1, f2);
        assert_ne!(f1, json!(1.0));
        assert_ne!(json!(1.0), f1);
        assert_eq!(f2, json!(1.0));
        assert_eq!(parse_value("1.00").unwrap(), json!(1.0));
        assert_eq!(parse_value("1").unwrap(), json!(1));
        assert_ne!(parse_value("1").unwrap(), parse_value("1.0").unwrap());

        // Cross-type f64 equality preserves transitivity and representation-independence.
        assert_ne!(f1, 1.0_f64);
        assert_ne!(1.0_f64, f1);
        assert_eq!(f2, 1.0_f64);
        assert_eq!(1.0_f64, f2);
        assert_ne!(parse_value("1").unwrap(), 1.0_f64);
        assert_ne!(json!(1), 1.0_f64);
        assert_ne!(f2, f64::NAN);
        assert_ne!(f2, f64::INFINITY);

        // Mixed-representation consistency around 2^53 and 2^63.
        let a_53 = parse_value("9007199254740993").unwrap();
        let b_53 = Value::from(9007199254740993_u64);
        let x_53 = 9007199254740992_f64;
        assert_eq!(a_53, b_53);
        assert_ne!(a_53, x_53);
        assert_ne!(b_53, x_53);

        let a_63 = parse_value("9223372036854775807").unwrap();
        let b_63 = Value::from(i64::MAX);
        let x_63 = 9223372036854775808.0_f64;
        assert_eq!(a_63, b_63);
        assert_ne!(a_63, x_63);
        assert_ne!(b_63, x_63);

        // Multi-digit borrow in bigint exponent subtraction (10^40 - 12).
        assert_eq!(
            parse_value("0.000000000001e10000000000000000000000000000000000000000").unwrap(),
            parse_value("1e9999999999999999999999999999999999999988").unwrap()
        );

        // Huge exponents (including mixed i128 boundary overflow, carry, borrow, negative).
        assert_eq!(
            parse_value("1e400").unwrap(),
            parse_value("10e399").unwrap()
        );
        assert_ne!(parse_value("1e400").unwrap(), parse_value("1e401").unwrap());
        assert_eq!(
            parse_value("0.1e170141183460469231731687303715884105728").unwrap(),
            parse_value("1e170141183460469231731687303715884105727").unwrap()
        );
        assert_eq!(
            parse_value("10e-170141183460469231731687303715884105729").unwrap(),
            parse_value("1e-170141183460469231731687303715884105728").unwrap()
        );
        assert_eq!(
            parse_value("1e9999999999999999999999999999999999999999").unwrap(),
            parse_value("10e9999999999999999999999999999999999999998").unwrap()
        );
        assert_ne!(
            parse_value("1e9999999999999999999999999999999999999999").unwrap(),
            parse_value("1e9999999999999999999999999999999999999998").unwrap()
        );
        assert_eq!(
            parse_value("0.1e-9999999999999999999999999999999999999999").unwrap(),
            parse_value("1e-10000000000000000000000000000000000000000").unwrap()
        );

        // Zeroes.
        assert_eq!(parse_value("-0").unwrap(), parse_value("-0.0").unwrap());
        assert_eq!(parse_value("-0").unwrap(), parse_value("0.0").unwrap());
        assert_eq!(parse_value("-0").unwrap(), json!(-0.0));
        assert_ne!(parse_value("-0").unwrap(), json!(0));
    }

    #[test]
    fn large_number_is_not_null() {
        let v = parse_value("1e400").unwrap();

        assert!(v.is_number());
        assert!(!v.is_null());
        assert_eq!(v.as_raw_number().unwrap().as_str(), "1e400");
        assert!(from_value::<()>(&v).is_err());
        assert!(from_value::<f64>(&v).is_err());
        assert!(from_value::<i64>(&v).is_err());
        assert!(from_value::<u64>(&v).is_err());
    }
}

#[test]
fn parser_parse_str_rejects_non_utf8_char_boundary() {
    use sonic_rs::{parser::Parser, reader::Reader, Read};

    // Valid UTF-8 overall ("é\""), but advance 1 byte into the middle of 'é' (0xC3, 0xA9).
    let input = "é\"";
    let mut reader = Read::from(input);
    assert_eq!(reader.next(), Some(0xC3));
    let mut parser = Parser::new(reader);
    let mut buf = Vec::new();
    // Strict mode must reject the invalid UTF-8 range (0xA9) rather than constructing invalid &str.
    assert!(parser.parse_str(&mut buf).is_err());

    // Also test escaped path starting mid-codepoint.
    let escaped_input = "é\\n\"";
    let mut reader2 = Read::from(escaped_input);
    assert_eq!(reader2.next(), Some(0xC3));
    let mut parser2 = Parser::new(reader2);
    let mut buf2 = Vec::new();
    assert!(parser2.parse_str(&mut buf2).is_err());
}

#[test]
fn lazy_ref_cast_clone_and_mut_compat() {
    use ref_cast::RefCast;
    use sonic_rs::{LazyArray, LazyObject, OwnedLazyValue};

    // Cloning a RefCast view over a non-container OwnedLazyValue must not panic (matches 0.5.12).
    let null_val = OwnedLazyValue::default();
    let _cloned_arr = LazyArray::ref_cast(&null_val).clone();
    let _cloned_obj = LazyObject::ref_cast(&null_val).clone();

    // Direct ref_cast_mut on a Raw container materializes cleanly on mutation.
    let mut raw_arr = parse_owned_lazy_value("[1, 2]").unwrap();
    LazyArray::ref_cast_mut(&mut raw_arr).clear();
    assert!(raw_arr.as_array().unwrap().is_empty());

    let mut raw_obj = parse_owned_lazy_value(r#"{"a": 1}"#).unwrap();
    LazyObject::ref_cast_mut(&mut raw_obj)
        .append_pair(FastStr::new("b"), parse_owned_lazy_value("2").unwrap());
    assert_eq!(raw_obj.as_object().unwrap().len(), 2);
}

#[test]
fn json_and_object_macros_accept_boxed_and_temporary_keys() {
    let key = Box::new(String::from("boxed"));
    let v = sonic_rs::json!({ key: 1, String::from("tmp"): 2 });
    assert_eq!(v["boxed"], 1);
    assert_eq!(v["tmp"], 2);

    let key2 = Box::new(String::from("k"));
    let obj = sonic_rs::object! { key2: 3, String::from("t"): 4 };
    assert_eq!(obj["k"], 3);
    assert_eq!(obj["t"], 4);
}

#[test]
fn value_ref_six_variants_exhaustive_and_deprecated_parse_number_unchecked() {
    use sonic_rs::{parser::Parser, reader::Reader, JsonNumberTrait, Read, ValueRef};

    let v = sonic_rs::json!(null);
    let tag = match v.as_ref() {
        ValueRef::Null => 0,
        ValueRef::Bool(_) => 1,
        ValueRef::Number(_) => 2,
        ValueRef::String(_) => 3,
        ValueRef::Array(_) => 4,
        ValueRef::Object(_) => 5,
    };
    assert_eq!(tag, 0);

    let mut reader = Read::from(&b"42"[..]);
    let first = reader.next().unwrap();
    let mut parser = Parser::new(reader);
    #[allow(deprecated)]
    let parsed = parser.parse_number_unchecked(first).unwrap();
    assert_eq!(sonic_rs::Number::from(parsed).as_u64(), Some(42));
}
