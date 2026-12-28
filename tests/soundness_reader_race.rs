#![forbid(unsafe_code)]
//! Regression tests for `Read<&FastStr>` UAF, `JsonInput` UTF-8 soundness, and
//! `OwnedLazyValue` multi-thread `Acquire` synchronization.

use bytes::Bytes;
use faststr::FastStr;
use sonic_rs::{
    from_slice, from_str, get, to_object_iter, ArrayJsonIter, Deserializer, JsonInput,
    JsonValueTrait, ObjectJsonIter, OwnedLazyValue, Read, Value,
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
fn json_input_invalid_utf8_no_ub() {
    let bad = Bytes::from_static(&[0xff, 0xfe]);
    let slice = (&bad).to_json_slice();
    assert_eq!(slice.as_ref(), &[0xff, 0xfe]);
    assert!(from_slice::<Value>(&bad).is_err());
}

#[test]
fn reader_and_iters_preserve_send_sync_and_owned_move() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Read<'static>>();
    assert_send_sync::<ArrayJsonIter<'static>>();
    assert_send_sync::<ObjectJsonIter<'static>>();

    // Move an `OwnedFastStr`-backed iterator across a function boundary and consume it.
    let fs = FastStr::new(r#"{"a":{"k":"v"}}"#);
    let lv = get(&fs, ["a"]).unwrap();
    let iter = lv.into_object_iter().unwrap();
    let consume = |it: ObjectJsonIter<'_>| {
        it.map(|r| {
            let (k, v) = r.unwrap();
            (k.into_owned(), v.as_raw_str().to_owned())
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(consume(iter), vec![("k".to_string(), "\"v\"".to_string())]);
}
