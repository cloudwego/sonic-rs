#![forbid(unsafe_code)]
//! Regression tests for `OccupiedEntry::remove` Stacked Borrows UB, `parse_with_padding`
//! and `Deserializer::deserialize_value` Tree Borrows aliasing UB, sentinel padding leak,
//! `#[repr(C)] RootSlot`, and `Meta` 29-bit DOM index bounds.

use sonic_rs::{
    from_str, json,
    value::object::{Entry, OccupiedEntry},
    Deserializer, JsonValueTrait, Object, Value,
};

#[test]
fn occupied_entry_remove_and_modify_no_borrows_ub() {
    let mut obj = Object::new();
    obj.insert("k", json!(123));
    if let Entry::Occupied(mut e) = obj.entry("k") {
        assert_eq!(e.get().as_i64(), Some(123));
        assert_eq!(e.insert(json!(456)).as_i64(), Some(123));
        assert_eq!(e.remove().as_i64(), Some(456));
    } else {
        panic!("expected occupied entry");
    }
    assert!(obj.get(&"k").is_none());

    obj.insert("m", json!(1));
    obj.entry("m").and_modify(|v| *v = json!(2));
    assert_eq!(obj.get(&"m").and_then(|v| v.as_i64()), Some(2));
}

#[test]
fn parse_value_and_multi_value_deser_no_tree_borrows_ub() {
    let v: Value = from_str(r#"{"a":[1,"hello",{"b":true}]}"#).unwrap();
    let cloned = v.clone();
    drop(v);
    assert_eq!(cloned["a"][1].as_str(), Some("hello"));
    assert_eq!(cloned["a"][2]["b"].as_bool(), Some(true));

    // Multiple `Value` deserializations from one `Deserializer` must not create
    // `&mut Shared` aliasing an already-returned `Arc<Shared>`. Three values ensure
    // both the initial `index > 0` allocation and subsequent reallocation when `v2`
    // still holds `self.shared` are exercised.
    let mut de = Deserializer::from_str(r#"{"x":"first"} {"y":["second","third"]} {"z":"fourth"}"#);
    let v1: Value = de.deserialize().unwrap();
    let v2: Value = de.deserialize().unwrap();
    let v3: Value = de.deserialize().unwrap();
    assert_eq!(v1["x"].as_str(), Some("first"));
    assert_eq!(v2["y"][1].as_str(), Some("third"));
    assert_eq!(v3["z"].as_str(), Some("fourth"));
    drop(v1);
    assert_eq!(v2["y"][0].as_str(), Some("second"));
    drop(v2);
    assert_eq!(v3["z"].as_str(), Some("fourth"));
}

#[test]
fn parse_with_padding_never_leaks_sentinel_bytes() {
    assert!(Deserializer::from_str("\"").deserialize::<Value>().is_err());
    assert!(Deserializer::from_str("\"abc")
        .deserialize::<Value>()
        .is_err());
    assert!(Deserializer::from_str("\"abc\\")
        .deserialize::<Value>()
        .is_err());
}

#[test]
fn truncated_nested_input_returns_err_without_oom_or_ub() {
    // 16 open arrays push 17 nodes (> old `(16 / 2) + 2 = 10` reservation) while
    // staying well within the default debug thread stack.
    let truncated = "[".repeat(16);
    assert!(from_str::<Value>(&truncated).is_err());
}

#[test]
fn entry_preserves_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<OccupiedEntry<'static>>();
    assert_send_sync::<Entry<'static>>();
}

#[test]
fn stream_shared_arena_concurrent_read_and_drop_no_data_race() {
    let mut input = String::new();
    for i in 0..16 {
        input.push_str(&format!(
            r#"{{"id":{i},"msg":"hello_{i}","arr":[1,2,{i}]}} "#
        ));
    }

    let (tx, rx) = std::sync::mpsc::channel::<(usize, Value)>();
    let consumer = std::thread::spawn(move || {
        let mut retained_child = None;
        for (i, val) in rx {
            assert_eq!(val["id"].as_u64(), Some(i as u64));
            assert_eq!(val["msg"].as_str(), Some(format!("hello_{i}").as_str()));
            assert_eq!(val["arr"][2].as_u64(), Some(i as u64));
            if i == 1 {
                // Clone a nested child so it outlives both its root and the Deserializer.
                retained_child = Some(val["arr"].clone());
            }
            drop(val);
        }
        retained_child.unwrap()
    });

    {
        let mut de = Deserializer::from_str(&input);
        for i in 0..16 {
            let v: Value = serde::Deserialize::deserialize(&mut de).unwrap();
            tx.send((i, v)).unwrap();
        }
        // Drop Deserializer before joining so the cloned child outlives the Deserializer.
    }
    drop(tx);
    let child = consumer.join().unwrap();
    assert_eq!(child[2].as_u64(), Some(1));
}
