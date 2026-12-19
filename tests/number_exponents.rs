use sonic_rs::from_str;

#[test]
fn signed_zero_bits() {
    for text in [
        "0", "0.0", "0e1", "0.00e-5", "-0", "-0.0", "-0e1", "-0.00e-5",
    ] {
        assert_eq!(
            from_str::<f64>(text).unwrap().to_bits(),
            text.parse::<f64>().unwrap().to_bits()
        );
        assert_eq!(
            from_str::<f32>(text).unwrap().to_bits(),
            text.parse::<f32>().unwrap().to_bits()
        );
    }
}

#[test]
fn exponent_cancels_decimal_displacement() {
    for n in [9999, 10000, 10001] {
        for text in [
            format!("0.{}1e+{n}", "0".repeat(n - 1)),
            format!("1{}E-{n}", "0".repeat(n)),
        ] {
            assert_eq!(from_str::<f64>(&text).unwrap(), 1.0);
            assert_eq!(from_str::<f32>(&text).unwrap(), 1.0);
        }
    }
}

#[test]
fn midpoint_rounding_after_exponent_cancellation() {
    // Exact halfway values between 1 and its successor, with shifted decimal points.
    let zeros = "0".repeat(655359);
    let single = format!("0.{zeros}1000000059604644775390625e655360");
    let double = format!("0.{zeros}100000000000000011102230246251565404236316680908203125e655360");
    assert_eq!(from_str::<f32>(&single).unwrap(), 1.0);
    assert_eq!(from_str::<f64>(&double).unwrap(), 1.0);
}
