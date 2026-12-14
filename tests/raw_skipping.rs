use serde::Deserialize;
use serde_json::value::RawValue;
use sonic_rs::{self as json, LazyValue};

#[derive(Debug, Deserialize)]
struct Envelope<'a, T> {
    id: &'a str,
    data: T,
    tail: u64,
}

fn compare(frame: &str) {
    let before = serde_json::from_str::<Envelope<'_, &RawValue>>(frame);
    let after = json::from_str::<Envelope<'_, LazyValue<'_>>>(frame);
    assert_eq!(before.is_ok(), after.is_ok(), "{frame:.200}");
    assert_eq!(
        serde_json::from_str::<Envelope<'_, serde::de::IgnoredAny>>(frame).is_ok(),
        json::from_str::<Envelope<'_, serde::de::IgnoredAny>>(frame).is_ok(),
        "ignored: {frame:.200}",
    );
    if let (Ok(before), Ok(after)) = (before, after) {
        assert_eq!(before.id, after.id);
        assert_eq!(before.tail, after.tail);
        assert_eq!(before.data.get(), after.data.as_raw_str());
    }
}

#[test]
fn deeply_nested_raw_and_ignored_values_use_the_normal_test_stack() {
    for depth in [0, 1, 2, 32, 160, 256, 1024, 10_000] {
        for (open, close) in [("[", "]"), (r#"{"a":"#, "}"), (r#"[{"a":"#, "}]")] {
            let token = format!("{}1e400{}", open.repeat(depth), close.repeat(depth));
            for (data, ignored) in [(token.as_str(), "null"), ("[]", token.as_str())] {
                let frame = format!(r#"{{"id":"ok","data":{data},"unknown":{ignored},"tail":7}}"#);
                compare(&frame);
                let decoded: Envelope<'_, LazyValue<'_>> = json::from_str(&frame).unwrap();
                assert_eq!(decoded.tail, 7);
            }
        }
    }
}

#[test]
fn mixed_nesting_across_skip_stack_words_matches_serde() {
    // Arrays and objects in an irregular order, each followed by a sibling, so a container
    // taken from the wrong level of the skip stack fails to parse or closes with the wrong
    // bracket. The depths straddle the 64th and 127th container, where the stack spills a word.
    let brackets = |level: usize| {
        if (level.wrapping_mul(0x9E37_79B9) >> 13) & 1 == 1 {
            (r#"{"a":"#, r#","b":1}"#)
        } else {
            ("[", ",1]")
        }
    };
    for depth in (62..=67).chain(126..=131) {
        let opens = (0..depth).map(|level| brackets(level).0);
        let closes = (0..depth).rev().map(|level| brackets(level).1);
        let token: String = opens.chain(["0"]).chain(closes).collect();
        let frame = format!(r#"{{"id":"ok","data":{token},"tail":7}}"#);
        compare(&frame);
        for (at, closer) in frame.bytes().enumerate() {
            if closer == b']' || closer == b'}' {
                let mut swapped = frame.clone().into_bytes();
                swapped[at] = if closer == b']' { b'}' } else { b']' };
                compare(std::str::from_utf8(&swapped).unwrap());
            }
        }
    }
}

#[test]
fn a_missing_separator_is_reported_for_the_innermost_container() {
    for (raw, expected) in [
        ("[1 2]", "',' or a ']'"),
        (r#"{"a":1 2}"#, "',' or a '}'"),
        (r#"{"a":[1 2]}"#, "',' or a ']'"),
        (r#"[{"a":1 2}]"#, "',' or a '}'"),
    ] {
        let error = json::from_str::<LazyValue<'_>>(raw)
            .unwrap_err()
            .to_string();
        assert!(error.contains(expected), "{raw}: {error}");
    }
}

#[test]
fn shallow_get_many_skips_deeply_nested_unrelated_values() {
    let mut tree = json::PointerTree::new();
    tree.add_path(["wanted"]);
    for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
        let nested = format!("{}0{}", open.repeat(10_000), close.repeat(10_000));
        let frame = format!(r#"{{"ignored":{nested},"wanted":1}}"#);
        let values = json::get_many(&frame, &tree).unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].as_ref().unwrap().as_raw_str(), "1");
    }
}

#[test]
fn malformed_nested_json_and_truncated_prefixes_match_serde() {
    for raw in [
        "[]",
        "{}",
        "[{},[],[true,false,null],1e400]",
        r#"{"a":[],"b":{"c":["a\u0062","中"]}}"#,
        "[1,]",
        "[,1]",
        "[}",
        "{]",
        r#"{"a" 1}"#,
        r#"{"a":1,}"#,
        r#"{"a":}"#,
        r#"["\uD800"]"#,
        r#"["\uD800\uDC00"]"#,
        "[01]",
        "[1.]",
        "[1e+]",
        "[1 2]",
        "[+1]",
        "[tru]",
        "[truefalse]",
        "[nul]",
    ] {
        let frame = format!(r#"{{"id":"ok","data":{raw},"tail":7}}"#);
        for n in 0..=frame.len() {
            if frame.is_char_boundary(n) {
                compare(&frame[..n]);
            }
        }
    }
}

#[test]
fn mutated_raw_subtrees_match_serde() {
    let values = [
        r#"{"a":[{"b":1.2e+4},null,true,false,"str"]}"#,
        r#"[[],{},0,-1,"a\\\"b"]"#,
    ];
    for raw in values {
        for index in 0..raw.len() {
            for replacement in b"{}[]:,\"\\0129aetufnl+- .\n\t" {
                let mut bytes = raw.as_bytes().to_vec();
                bytes[index] = *replacement;
                let token = std::str::from_utf8(&bytes).unwrap();
                let frame = format!(r#"{{"id":"ok","data":{token},"tail":7}}"#);
                compare(&frame);
            }
        }
    }
}

#[test]
fn typed_values_return_a_depth_error_on_the_normal_stack() {
    for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
        let nested = format!("{}0{}", open.repeat(1000), close.repeat(1000));
        assert!(serde_json::from_str::<serde_json::Value>(&nested).is_err());
        let error = json::from_str::<serde_json::Value>(&nested).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Encountered nesting of JSON maps and arrays"),
            "{error}"
        );
    }
    for depth in 0..=127 {
        for (open, close) in [("[", "]"), (r#"{"a":"#, "}")] {
            let frame = format!("{}0{}", open.repeat(depth), close.repeat(depth));
            let before = serde_json::from_str::<serde_json::Value>(&frame);
            let after = json::from_str::<serde_json::Value>(&frame);
            assert_eq!(before.is_ok(), after.is_ok(), "depth: {depth}");
            if let (Ok(before), Ok(after)) = (before, after) {
                assert_eq!(before, after);
            }
        }
    }
}

#[test]
#[cfg(not(target_family = "wasm"))]
fn typed_depth_boundary_fits_a_two_megabyte_stack() {
    std::thread::Builder::new()
        .name("typed-depth-boundary".into())
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            // The parser budget allows 254 containers. Test both container visitors and
            // their alternation; the explicit stack size is independent of RUST_MIN_STACK.
            for depth in [254, 255, 1000] {
                for shape in 0..3 {
                    let mut input = String::new();
                    for level in 0..depth {
                        input.push_str(if shape == 0 || (shape == 2 && level % 2 == 0) {
                            "["
                        } else {
                            r#"{"a":"#
                        });
                    }
                    input.push('0');
                    for level in (0..depth).rev() {
                        input.push(if shape == 0 || (shape == 2 && level % 2 == 0) {
                            ']'
                        } else {
                            '}'
                        });
                    }
                    let result = json::from_str::<serde_json::Value>(&input);
                    if depth == 254 {
                        assert!(result.is_ok(), "shape={shape}: {result:?}");
                    } else {
                        assert!(result
                            .unwrap_err()
                            .to_string()
                            .contains("Encountered nesting of JSON maps and arrays"));
                    }
                }
            }
        })
        .unwrap()
        .join()
        .unwrap();
}
