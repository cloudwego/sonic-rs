#![forbid(unsafe_code)]
//! Regression tests for Safe-Rust memory safety and Miri (Stacked & Tree Borrows) soundness fixes.

use bytes::Bytes;
use faststr::FastStr;
use serde::Deserialize;
use sonic_rs::{
    from_slice, from_str, get_by_schema, get_many, json, object, parser::Parser, to_object_iter,
    to_string, value::object::Entry, Deserializer, JsonInput, JsonValueTrait, LazyValue,
    OwnedLazyValue, PointerTree, Read, Value,
};

#[test]
fn read_from_short_faststr_no_uaf() {
    let f = FastStr::new("\"hello\"");
    let s: &str = {
        let mut de = Deserializer::from_json(&f);
        de.deserialize().unwrap()
    };
    assert_eq!(s, "hello");

    let obj = FastStr::new(r#"{"k":"v"}"#);
    let pairs: Vec<_> = to_object_iter(&obj)
        .map(|r| {
            let (k, v) = r.unwrap();
            (k.into_owned(), v.as_raw_str().to_owned())
        })
        .collect();
    assert_eq!(pairs, vec![("k".to_string(), "\"v\"".to_string())]);
}

#[test]
fn occupied_entry_remove_no_stacked_borrows_ub() {
    let mut obj = object! { "a": 1, "b": true, "c": null };
    if let Entry::Occupied(entry) = obj.entry(&"a") {
        assert_eq!(entry.remove(), 1);
    }
    assert_eq!(obj.len(), 2);
}

#[test]
fn parse_value_and_multi_value_deser_no_tree_borrows_ub() {
    let v: Value = from_str(r#"{"a":[1,"hello",{"b":true}]}"#).unwrap();
    assert_eq!(v["a"][1], "hello");

    let pair: (Value, Value) = from_str(r#"[{"x":"hello"}, {"y":"world"}]"#).unwrap();
    assert_eq!(pair.0["x"], "hello");
    assert_eq!(pair.1["y"], "world");

    let stream: Vec<Value> = Deserializer::from_str(r#"{"a":"1"} {"b":"2"}"#)
        .into_stream::<Value>()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(stream.len(), 2);
}

#[test]
fn owned_lazyvalue_concurrent_access_no_data_race() {
    let raw: OwnedLazyValue = from_str(r#"{"a":1,"b":[2,3]}"#).unwrap();
    std::thread::scope(|s| {
        let r = &raw;
        let t1 = s.spawn(move || {
            let _ = r.get("a");
            let _ = format!("{r:?}");
        });
        let t2 = s.spawn(move || {
            let c = r.clone();
            assert_eq!(c.get("a").unwrap().as_i64(), Some(1));
        });
        t1.join().unwrap();
        t2.join().unwrap();
    });
}

#[test]
fn format_string_short_input_no_release_oob() {
    for s in ["", "a", "ab", "\"", "hello", "hello\"world\\test"] {
        let out = to_string(s).unwrap();
        let back: String = from_str(&out).unwrap();
        assert_eq!(back, s);
    }
}

#[test]
fn json_input_invalid_utf8_no_ub() {
    let bad = Bytes::from_static(&[0xff, 0xfe]);
    let slice = (&bad).to_json_slice();
    assert_eq!(slice.as_ref(), &[0xff, 0xfe]);
    assert!(from_slice::<Value>(&bad).is_err());
}

#[test]
fn parse_with_padding_never_leaks_sentinel_bytes() {
    let mut de = Deserializer::from_str("\"hello");
    assert!(de.deserialize::<Value>().is_err());

    let mut items = Deserializer::from_str("\"hello").into_stream::<Value>();
    assert!(items.next().unwrap().is_err());
}

#[test]
fn invalid_utf8_rejected_before_str_construction() {
    assert!(Deserializer::from_slice(b"\"\xff\"")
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

#[test]
fn escaped_string_and_wide_dom_nodebuf_soundness() {
    let s: String = from_str(r#""hello\nworld\t\"quoted\"0123456789abcdef""#).unwrap();
    assert_eq!(s, "hello\nworld\t\"quoted\"0123456789abcdef");

    let wide = format!(
        "[{}]",
        (0..200)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );
    let v: Value = from_str(&wide).unwrap();
    assert_eq!(v[199], 199);

    // Truncated deep nesting must produce deterministic error regardless of TLS capacity history
    let truncated = "[".repeat(40);
    let e1 = from_str::<Value>(&truncated).unwrap_err();
    let e2 = from_str::<Value>(&truncated).unwrap_err();
    assert_eq!(format!("{e1}"), format!("{e2}"));
}
