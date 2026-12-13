use sonic_rs::{from_str, JsonValueTrait, Value};

#[test]
fn negative_zero_keeps_sign() {
    for s in ["-0", "-0.0", "-0.000", "-0e0", "-0.0e5", "-0E-3", " -0 "] {
        let f: f64 = from_str(s).unwrap();
        assert!(f == 0.0 && f.is_sign_negative(), "{s}: f64 parsed as {f:?}");
        let v: Value = from_str(s).unwrap();
        let g = v.as_f64().unwrap();
        assert!(g.is_sign_negative(), "{s}: Value parsed as {g:?}");
    }
    for s in ["0", "0.0", "0e0"] {
        let f: f64 = from_str(s).unwrap();
        assert!(f.is_sign_positive(), "{s}");
    }
}
