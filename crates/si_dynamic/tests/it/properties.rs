//! What holds for any value, any two points inside and any text.

use proptest::prelude::*;
use proptest::sample::select;
use si_dynamic::{Datum, Interval, Num, Ranges, Value};

/// No file of past failures: a failing case becomes a test of its own.
fn config() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn number() -> impl Strategy<Value = String> {
    let plain = (0u64..100_000, 0usize..8).prop_map(|(n, places)| {
        let digits = format!("{n:0>width$}", width = places + 1);
        let (whole, fraction) = digits.split_at(digits.len() - places);
        let dot = if places > 0 { "." } else { "" };
        format!("{whole}{dot}{fraction}")
    });
    let scientific = (1u32..10_000, -60i32..60).prop_map(|(n, e)| format!("{n}e{e}"));
    prop_oneof![4 => plain, 1 => scientific]
}

/// Values of one unit family in every form of the notation.
fn value_text() -> impl Strategy<Value = String> {
    let units = select(vec![
        ["V", "mV", "kV"],
        ["Ω", "kohm", "mΩ"],
        ["", "", ""],
        ["A/us", "mA/ns", "kA/(ms)"],
        ["kbit/s", "bit/s", "Mbit/s"],
        ["m^2", "mm²", "km^2"],
        ["W/(m*K)", "mW/(m·K)", "W/m/K"],
        ["/s", "kHz", "Hz"],
        ["dB", "dB", "dB"],
        ["°C", "K", "degC"],
    ]);
    let numbers = proptest::collection::vec(number(), 4);
    let form = 0usize..11;
    let tail = select(vec![
        "",
        " at T = 25 degC",
        " at I in 1..2 A, u.x = 4k7",
        " when a = b, c",
    ]);
    (units, numbers, form, any::<bool>(), tail).prop_map(|([u, v, w], n, form, minus, tail)| {
        let s = if minus { "-" } else { "" };
        let [a, b, c, d] = [&n[0], &n[1], &n[2], &n[3]];
        let value = match form {
            0 => format!("{s}{a} {u}"),
            1 => format!("{s}{a} {u}..{b} {v}"),
            2 => format!("{s}{a}..{b} {u}"),
            3 => format!("{s}{a} {u} ±{b} %"),
            4 => format!("{s}{a} {u} +-{b} {v}"),
            5 => format!("{s}{a} {u} -{b} {v} +{c} {w}"),
            6 => format!("±{a} {u}"),
            7 => format!(">= {s}{a} {u} or {s}{b} {v}"),
            8 => format!("<= {a} {u} typ {s}{b} {v}"),
            9 => format!("typ {s}{a} {u}"),
            _ => format!("{a} {u} or {b} {v} or {c}..{d} {w}"),
        };
        value + tail
    })
}

/// Pieces of the notation in any order: closer to valid text than random characters.
fn token_soup() -> impl Strategy<Value = String> {
    let tokens = vec![
        "1", "0", "4k7", "3V3", ".", "..", "e9", "e-", "-", "−", "+", "±", "%", "ppm", "V", "Ω",
        "°C", "m", "(", ")", "/", "·", "^", "²", "⁻", "×10", "typ", "at", "in", "when", "or", ">=",
        "≤", "=", ",", "{", "}", "T", " ", "é", "KiB", "ohm", "\u{2126}", "\u{a0}",
    ];
    proptest::collection::vec(select(tokens), 0..24).prop_map(|t| t.concat())
}

fn small() -> impl Strategy<Value = Num> {
    let ratio = (-12i64..=12, 1i64..=7);
    ratio.prop_map(|(n, d)| Num::from(n).checked_div(&Num::from(d)).unwrap())
}

/// Ranges and a point inside them.
fn ranges_with_point() -> impl Strategy<Value = (Ranges, Num)> {
    let interval = (small(), small(), small(), 0u8..8);
    let interval = interval.prop_map(|(a, b, c, open)| {
        let mut sorted = [a, b, c];
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let [min, inside, max] = sorted;
        let min = (open != 0 && open != 2).then_some(min);
        let max = (open != 1 && open != 2).then_some(max);
        (Interval::new(min, max).unwrap(), inside)
    });
    proptest::collection::vec(interval, 1..4).prop_map(|parts| {
        let inside = parts[0].1.clone();
        let ranges = Ranges::new(parts.into_iter().map(|(i, _)| i)).unwrap();
        (ranges, inside)
    })
}

fn check_canonical(value: &Value) -> Result<(), TestCaseError> {
    let text = value.to_string();
    let again = Value::parse(&text);
    prop_assert_eq!(again.as_ref(), Ok(value), "{}", text);
    prop_assert_eq!(again.unwrap().to_string(), text);
    Ok(())
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn canonical_text_parses_to_an_equal_value(text in value_text()) {
        // a reversed range or a typical value outside is refused; too many of them fail the test
        let value = Value::parse(&text).map_err(|e| TestCaseError::reject(e.to_string()))?;
        check_canonical(&value)?;
    }

    #[test]
    fn token_soup_never_panics(text in token_soup()) {
        if let Ok(value) = Value::parse(&text) {
            check_canonical(&value)?;
        }
        if let Err(e) = Datum::parse(&text) {
            let span = e.span().unwrap();
            prop_assert!(text.get(span).is_some());
        }
    }

    #[test]
    fn arbitrary_text_never_panics(text in any::<String>()) {
        if let Err(e) = Datum::parse(&text) {
            prop_assert!(text.get(e.span().unwrap()).is_some());
        }
    }

    #[test]
    fn arithmetic_contains_the_result_of_points_inside(
        (a, x) in ranges_with_point(),
        (b, y) in ranges_with_point(),
        n in -4i32..=4,
        digits in 1u32..5,
    ) {
        prop_assert!(a.contains(&x) && b.contains(&y));
        prop_assert!((&a + &b).contains(&(&x + &y)));
        prop_assert!((&a - &b).contains(&(&x - &y)));
        prop_assert!((&a * &b).contains(&(&x * &y)));
        if let Some(quotient) = x.checked_div(&y) {
            prop_assert!(a.checked_div(&b).unwrap().contains(&quotient));
        }
        if let Ok(power) = x.powi(n) {
            prop_assert!(a.powi(n).unwrap().contains(&power));
        }
        prop_assert!(a.is_within(&a.round_outward(digits)));
        prop_assert!(a.union(&b).contains(&y));
        let both = a.intersection(&b);
        prop_assert_eq!(b.contains(&x), both.is_some_and(|both| both.contains(&x)));
    }
}
