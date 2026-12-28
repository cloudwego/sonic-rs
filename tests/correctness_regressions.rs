#![forbid(unsafe_code)]
//! Regression tests for pure-safe correctness, panic, OOM, macro, error, and RFC 8259 fixes.

use std::{collections::HashMap, fmt, io::BufWriter};

use serde::{Deserialize, Serialize};
use sonic_rs::{
    format::{Formatter, PrettyFormatter},
    from_str, from_value, get, get_by_schema, get_many, json, object, to_lazyvalue, to_string,
    to_string_pretty, to_value, to_writer, Array, Deserializer, JsonNumberTrait, JsonValueMutTrait,
    JsonValueTrait, Number, Object, OwnedLazyValue, PointerTree, RawNumber, Serializer, Value,
};

#[test]
fn bufwriter_preserves_json_order() {
    let mut bw = BufWriter::new(Vec::new());
    to_writer(&mut bw, &json!({"a": "hello", "b": 123, "c": [1, 2, 3]})).unwrap();
    let bytes = bw.into_inner().unwrap();
    let v: Value = from_str(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(v, json!({"a": "hello", "b": 123, "c": [1, 2, 3]}));
}

#[test]
fn pretty_formatter_indent_underflow_and_seq_some0_valid_json() {
    struct BadSeq;
    impl Serialize for BadSeq {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeSeq;
            let mut seq = s.serialize_seq(Some(0))?;
            seq.serialize_element(&1)?;
            seq.end()
        }
    }
    assert_eq!(to_string(&BadSeq).unwrap(), "[1]");
    assert_eq!(
        from_str::<Value>(&to_string_pretty(&BadSeq).unwrap()).unwrap(),
        json!([1])
    );

    let mut f = PrettyFormatter::new();
    let mut out = Vec::new();
    f.end_array(&mut out).unwrap();
    f.end_object(&mut out).unwrap();
    assert_eq!(out, b"]}");
}

#[test]
fn sort_map_keys_struct_enum_and_object_serialize() {
    #[derive(Serialize)]
    enum E {
        V { b: i32, a: i32 },
    }
    let mut ser = Serializer::new(Vec::new()).sort_map_keys();
    E::V { b: 2, a: 1 }.serialize(&mut ser).unwrap();
    let s = String::from_utf8(ser.into_inner()).unwrap();
    assert_eq!(s, r#"{"V":{"a":1,"b":2}}"#);

    let mut ser2 = Serializer::new(Vec::new()).sort_map_keys();
    let obj: Object = from_str(r#"{"z":1,"a":2}"#).unwrap();
    obj.serialize(&mut ser2).unwrap();
    assert_eq!(
        String::from_utf8(ser2.into_inner()).unwrap(),
        r#"{"a":2,"z":1}"#
    );
}

#[test]
fn number_from_parser_number_and_rawnumber_invariants() {
    let z = Number::from(sonic_number::ParserNumber::Signed(0));
    assert_eq!(z, Number::from(0u64));
    assert_eq!(z, Number::from(0i64));
    assert!(z.is_u64());
    for f in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(Number::from_f64(f).is_none());
        assert!(std::panic::catch_unwind(|| {
            let _ = Number::from(sonic_number::ParserNumber::Float(f));
        })
        .is_err());
    }

    let rn: RawNumber = from_str("123").unwrap();
    assert!(!rn.is_f64());
    assert!(rn.is_u64());
}

#[test]
fn to_lazyvalue_bool_null_empty_raw_and_display() {
    let b = to_lazyvalue(&true).unwrap();
    assert!(b.is_boolean());
    assert_eq!(b.as_bool(), Some(true));
    assert!(!b.is_false());
    assert_eq!(format!("{b}"), "true");

    let n = to_lazyvalue(&()).unwrap();
    assert!(n.is_null());
    assert!(!n.is_false());

    #[derive(Serialize)]
    #[serde(rename = "$sonic_rs::LazyValue")]
    struct EmptyRaw {}
    assert!(to_lazyvalue(&EmptyRaw {}).is_err());

    let num: OwnedLazyValue = from_str(r#"{"a": 123  }"#).unwrap();
    assert_eq!(
        num.get("a").unwrap().as_raw_number().unwrap().as_str(),
        "123"
    );
    let cloned = num.clone();
    assert_eq!(
        cloned.get("a").unwrap().as_raw_number().unwrap().as_str(),
        "123"
    );
}

#[test]
fn error_syntax_utf8_boundary_depth_255_and_line0() {
    let e1 = from_str::<Value>("[x, \"哈啊\"]").unwrap_err();
    assert!(!format!("{e1}").contains('\u{FFFD}'));
    let e2 = from_str::<Value>("[x, \"a哈哈\"]").unwrap_err();
    assert!(!format!("{e2}").contains('\u{FFFD}'));

    let deep = format!("{}1{}", "[".repeat(300), "]".repeat(300));
    let e_depth = std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(move || from_str::<Value>(&deep).unwrap_err())
        .unwrap()
        .join()
        .unwrap();
    assert!(format!("{e_depth}").contains("255"), "got: {e_depth}");

    let e_custom: sonic_rs::Error = serde::de::Error::custom("bad at line 0 column 5");
    assert_eq!(format!("{e_custom}"), "bad at line 0 column 5");

    assert!(from_str::<Value>("").unwrap_err().is_eof());
}

#[test]
fn macros_temporary_keys_and_collect_str_and_option_map_key() {
    let v = json!({ format!("k_{}", 1): 123, String::from("a"): true });
    assert_eq!(v["k_1"], 123);
    let obj = object! { "a".to_string(): 1 };
    assert_eq!(obj[&"a"], 1);

    struct BadDisplay;
    impl fmt::Display for BadDisplay {
        fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    struct BadKey;
    impl Serialize for BadKey {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_str(&BadDisplay)
        }
    }
    struct BadMap;
    impl Serialize for BadMap {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut m = s.serialize_map(Some(1))?;
            m.serialize_entry(&BadKey, &1)?;
            m.end()
        }
    }
    let mut ser = Serializer::new(Vec::new()).sort_map_keys();
    assert!(BadMap.serialize(&mut ser).is_err());

    let mut m = HashMap::new();
    m.insert(Some("key1"), 1);
    assert_eq!(to_value(&m).unwrap(), json!({"key1": 1}));
}

#[test]
fn get_get_many_and_get_by_schema_correctness() {
    // Reject leading garbage before first key
    assert!(get(r#"{ GARBAGE 123 "a": 42 }"#, ["a"]).is_err());

    // Mixed key & index in PointerTree does not panic
    let mut tree = PointerTree::new();
    tree.add_path(["a"]);
    tree.add_path([0]);
    assert!(get_many("123", &tree).is_err());
    let object = get_many(r#"{"a":42}"#, &tree).unwrap();
    assert_eq!(object[0].as_ref().unwrap().as_raw_str(), "42");
    assert!(object[1].is_none());
    let array = get_many("[7]", &tree).unwrap();
    assert!(array[0].is_none());
    assert_eq!(array[1].as_ref().unwrap().as_raw_str(), "7");

    // Duplicate keys + parent/child path in get_many preserves complete parent JSON
    let mut tree2 = PointerTree::new();
    tree2.add_path(["a"]);
    tree2.add_path(["a", "b"]);
    let got = get_many(r#"{"a":{"b":1,"b":2,"c":3}}"#, &tree2).unwrap();
    assert_eq!(
        got[0].as_ref().unwrap().as_raw_str(),
        r#"{"b":1,"b":2,"c":3}"#
    );
    assert!(from_str::<Value>(got[0].as_ref().unwrap().as_raw_str()).is_ok());

    // get_by_schema duplicate key scalar->object must NOT leak undeclared secret field
    let schema = json!({"a": {"public": 0}});
    let out = get_by_schema(
        r#"{"a": 1, "a": {"public": 2, "secret": "leaked"}}"#,
        schema,
    )
    .unwrap();
    assert_eq!(out["a"]["public"], 2);
    assert!(out["a"].get("secret").is_none());
    assert!(get_by_schema(r#"{"a": 1} TRAILING"#, json!({"a": 0})).is_err());
}

#[test]
fn value_object_array_serde_edge_cases() {
    // PartialEq symmetry on duplicate keys
    let o1: Value = from_str(r#"{"x":1,"x":2}"#).unwrap();
    let o2: Value = from_str(r#"{"x":1,"y":2}"#).unwrap();
    assert_eq!(o1 == o2, o2 == o1);
    assert_ne!(o1, o2);

    // is_false only true for Bool(false)
    assert!(!json!(null).is_false());
    assert!(!json!(0).is_false());
    assert!(json!(false).is_false());

    // pointer_mut(&[]) returns root without panicking
    let mut root = json!({"a": 1});
    assert_eq!(root.pointer_mut::<[&str; 0]>([]).unwrap(), &json!({"a": 1}));

    // Array::with_capacity(0) and IntoIter::as_slice
    let empty = Array::with_capacity(0);
    assert_eq!(empty.capacity(), 0);
    assert!(empty.into_iter().as_slice().is_empty());

    // Escaped numeric/bool map keys and i128 strictness
    let m: HashMap<i32, i32> = from_str(r#"{"\u0031": 42}"#).unwrap();
    assert_eq!(m[&1], 42);
    let mb: HashMap<bool, i32> = from_str(r#"{"\u0074rue": 7}"#).unwrap();
    assert_eq!(mb[&true], 7);
    assert!(Deserializer::from_str("123.45")
        .deserialize::<i128>()
        .is_err());
    assert!(from_str::<u128>("-abc").unwrap_err().is_syntax());

    // from_value empty tuple variant
    #[derive(Debug, PartialEq, Deserialize)]
    enum TupleEnum {
        Empty(),
    }
    let te: TupleEnum = from_value(&json!({"Empty": []})).unwrap();
    assert_eq!(te, TupleEnum::Empty());

    // utf8_lossy cursor does not underflow on trailing invalid byte
    let mut de = Deserializer::from_slice(b"1\xff").utf8_lossy();
    let v: Value = de.deserialize().unwrap();
    assert_eq!(v, 1);

    // Value::as_mut() on root string does not recurse infinitely
    let mut s: Value = from_str("\"hello\"").unwrap();
    assert!(s.as_object_mut().is_none());
}
