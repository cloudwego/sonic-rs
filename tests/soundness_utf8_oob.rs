#![forbid(unsafe_code)]
//! Regression tests for Release `format_string` OOB read, `parse_string_escaped` uninit slice,
//! `skip_number` invalid first byte, foreign `LazyValue` validation, and UTF-8 pre-checks.

use serde::Deserialize;
use sonic_rs::{
    from_slice, from_str, get, get_by_schema, get_many, json, parser::Parser, to_string,
    Deserializer, LazyValue, PointerTree, Read, Value,
};

#[test]
fn format_string_short_input_no_release_oob() {
    for s in ["", "a", "ab", "\"", "hello", "hello\"world\\test"] {
        let out = to_string(s).unwrap();
        let back: String = from_str(&out).unwrap();
        assert_eq!(back, s);
    }
}

#[test]
fn escaped_string_no_uninit_slice_ub() {
    let s: String = from_str(r#""hello\nworld\t\"quoted\"0123456789abcdef""#).unwrap();
    assert_eq!(s, "hello\nworld\t\"quoted\"0123456789abcdef");
}

#[test]
fn invalid_utf8_rejected_before_str_construction() {
    assert!(Deserializer::from_slice(b"\"\xff\"")
        .deserialize::<Value>()
        .is_err());
    assert!(Deserializer::from_slice(b"\"abc\\\xff\"")
        .deserialize::<Value>()
        .is_err());
    assert!(Deserializer::from_slice(b"\"\xff\"")
        .deserialize::<LazyValue>()
        .is_err());
    #[cfg(not(feature = "utf8_lossy"))]
    {
        assert!(from_slice::<Value>(b"\"\xff\"").is_err());
        assert!(from_slice::<LazyValue>(b"\"\xff\"").is_err());
    }
    #[cfg(feature = "utf8_lossy")]
    {
        assert_eq!(from_slice::<Value>(b"\"\xff\"").unwrap(), "\u{FFFD}");
    }

    let mut tree = PointerTree::new();
    tree.add_path(["a"]);
    assert!(get_many(b"{\"\xff\":1,\"a\":2}".as_slice(), &tree).is_err());
    assert!(get_by_schema(b"{\"\xff\":1,\"a\":2}".as_slice(), json!({"a": 0})).is_err());

    // Cold error path (`peek_invalid_type`) must also avoid constructing invalid `&str`.
    assert!(get(b"\"\xff\"".as_slice(), ["a"]).is_err());

    // Early-exit lazy lookup must NOT pre-scan unconsumed trailing bytes (keeps O(prefix)).
    let early = get(b"{\"a\":1,\"tail\":\"\xff\"}".as_slice(), ["a"]).unwrap();
    assert_eq!(early.as_raw_str(), "1");
    let many_early = get_many(b"{\"a\":1,\"tail\":\"\xff\"}".as_slice(), &tree).unwrap();
    assert_eq!(many_early[0].as_ref().unwrap().as_raw_str(), "1");
}

#[test]
fn lazyvalue_rejects_foreign_malformed_str() {
    use serde::de::value::{BorrowedStrDeserializer, Error as DeErr};
    let bad = "\"\u{00e9}";
    let de = BorrowedStrDeserializer::<DeErr>::new(bad);
    assert!(LazyValue::deserialize(de).is_err());
}

#[test]
fn skip_number_rejects_invalid_first_byte() {
    let mut p = Parser::new(Read::from("abc"));
    assert!(p.skip_number(b'a').is_err());
    assert!(p.skip_number(b'0').is_err());
}
