use serde::{de::IgnoredAny, Deserialize};
use sonic_rs::{from_slice, Deserializer, LazyValue};

#[test]
fn ignored_utf8_is_checked_before_returning() {
    #[derive(Deserialize)]
    struct Record {
        #[serde(rename = "id")]
        _id: u32,
    }
    let mut de = Deserializer::from_slice(b"\"\x80\"");
    assert!(de.deserialize::<IgnoredAny>().is_err());
    let mut de = Deserializer::from_slice(b"{\"id\":7,\"unused\":[\"\x80\"]}");
    assert!(de.deserialize::<Record>().is_err());
}

#[test]
fn stream_checks_only_the_current_value() {
    let mut stream = Deserializer::from_slice(b"0 \"\x80\" 1").into_stream::<IgnoredAny>();
    assert!(stream.next().unwrap().is_ok());
    assert!(stream.next().unwrap().is_err());
    assert!(stream.next().is_none());
}

#[test]
fn bytes_allow_invalid_utf8_only_in_their_own_field() {
    #[cfg(not(feature = "utf8_lossy"))]
    assert!(from_slice::<(IgnoredAny, &[u8])>(b"[\"\x80\",\"@\"]").is_err());
    let (_, bytes) = from_slice::<(IgnoredAny, &[u8])>(b"[{},\"\x80\"]").unwrap();
    assert_eq!(bytes, &[0x80]);
    let mut de = Deserializer::from_slice(b"\"\xff\" \"\x80\"");
    assert_eq!(de.deserialize::<&[u8]>().unwrap(), &[0xff]);
    assert!(de.deserialize::<IgnoredAny>().is_err());
}

#[test]
fn lossy_skip_preserves_later_bytes_and_checks_escape_syntax() {
    let mut de = Deserializer::from_slice(b"[\"\xff\",\"\x80\"]").utf8_lossy();
    let (_, bytes) = de.deserialize::<(IgnoredAny, &[u8])>().unwrap();
    assert_eq!(bytes, &[0x80]);
    de.end().unwrap();
    let mut de = Deserializer::from_slice(br#""\q""#).utf8_lossy();
    assert!(de.deserialize::<IgnoredAny>().is_err());
}

#[test]
fn raw_lazy_string_requires_utf8() {
    let mut de = Deserializer::from_slice(b"\"\xff\"").utf8_lossy();
    assert!(de.deserialize::<LazyValue<'_>>().is_err());
    let mut de = Deserializer::from_slice(b"\"ok\" \"\xff\"");
    assert!(de.deserialize::<LazyValue<'_>>().is_ok());
    assert!(de.deserialize::<LazyValue<'_>>().is_err());
}

#[cfg(feature = "utf8_lossy")]
#[test]
fn lossy_document_accepts_ignored_invalid_utf8() {
    let (_, id) = from_slice::<(IgnoredAny, u32)>(b"[\"\x80\",7]").unwrap();
    assert_eq!(id, 7);
}

#[test]
fn repeated_lossy_fields_stop_at_the_next_invalid_byte() {
    let mut input = Vec::from(&b"["[..]);
    for _ in 0..4096 {
        input.extend_from_slice(b"\"\xff\",");
    }
    input.extend_from_slice(b"0] \"\x80\"");
    let mut de = Deserializer::from_slice(&input).utf8_lossy();
    let values = de.deserialize::<Vec<IgnoredAny>>().unwrap();
    assert_eq!(values.len(), 4097);
    assert!(de.deserialize::<LazyValue<'_>>().is_err());
}
