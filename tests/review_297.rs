use serde_test::{assert_ser_tokens, Token};
use sonic_rs::{from_value, json, Object, OwnedLazyValue};

#[test]
fn owned_lazy_from_value_round_trip() {
    for input in [json!(null), json!({"a": [1, "x", null]})] {
        let lazy: OwnedLazyValue = from_value(&input).unwrap();
        assert_eq!(
            sonic_rs::to_string(&lazy).unwrap(),
            sonic_rs::to_string(&input).unwrap()
        );
    }
}

#[test]
fn empty_object_has_known_length() {
    assert_ser_tokens(
        &Object::new(),
        &[Token::Map { len: Some(0) }, Token::MapEnd],
    );
}
