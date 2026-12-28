use sonic_rs::{from_str, get_by_schema, json, Value};

#[test]
fn wide_schema_with_repeated_input_keys() {
    let fields = (0..1024)
        .map(|i| format!(r#""k{i}":0"#))
        .collect::<Vec<_>>()
        .join(",");
    let schema = from_str::<Value>(&format!(r#"{{{fields},"nested":{{"keep":0}}}}"#)).unwrap();
    let input = r#"{"k1023":42,"nested":1,"nest\u0065d":{"keep":2,"extra":3},"unknown":1}"#;
    for out in [
        get_by_schema(input, schema.clone()).unwrap(),
        get_by_schema(input.as_bytes(), schema).unwrap(),
    ] {
        assert_eq!(out["k1023"], json!(42));
        assert_eq!(out["k0"], json!(0));
        assert_eq!(out["nested"], json!({"keep":2}));
        assert_eq!(out["unknown"], json!(null));
    }
}
