//! What values and ranges do.

use si_dynamic::{
    Applies, BaseUnit, Datum, Decimal, Distribution, Interval, Num, Part, Point, Ranges, Spread,
    Value, ValueErrorKind,
};
use std::collections::HashSet;

fn value(text: &str) -> Value {
    Value::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn num(text: &str) -> Num {
    Num::parse(text).unwrap()
}

fn ranges(text: &str) -> Ranges {
    value(text).ranges().clone()
}

#[test]
fn current_limiter() {
    let current = ranges("0.55..0.75 V")
        .checked_div(&ranges("0.62 ohm ±1 %"))
        .unwrap();
    // 0.55 / 0.6262 and 0.75 / 0.6138 are no finite decimals, but exact
    let hull = current.hull();
    let max = num("0.75").checked_div(&num("0.6138")).unwrap();
    assert_eq!(hull.max(), Some(&max));
    assert!(matches!(max.to_decimal(), Decimal::Rounded(x) if (x - 1.2219).abs() < 1e-4));
    assert_eq!(current.round_outward(2), ranges("0.87..1.3"));
    assert_eq!(current.round_outward(3), ranges("0.878..1.23"));
}

#[test]
fn numbers() {
    assert_eq!(num("0.1").to_decimal(), Decimal::Exact("0.1".into()));
    assert_eq!(&num("0.1") + &num("0.2"), num("0.3"));
    assert_eq!(num("−1.50e3").to_string(), "-1500");
    let third = num("1").checked_div(&num("3")).unwrap();
    assert!(third.to_string().starts_with("≈0.333"));
    assert_eq!(num("1").checked_div(&num("0")), None);
    assert_eq!(num("0.5").powi(-3).unwrap(), num("8"));
    assert!(num("0").powi(-1).is_err());
    assert!(num("2").powi(i32::MIN).is_err());
}

#[test]
fn ranges_as_sets() {
    let a = ranges("0..2 or 4..6");
    assert_eq!(
        a.intersection(&ranges("1..5")),
        Some(ranges("1..2 or 4..5"))
    );
    assert_eq!(a.intersection(&ranges("2.5..3")), None);
    assert_eq!(a.union(&ranges("2..4")), ranges("0..6"));
    assert_eq!(Ranges::from(a.hull()), ranges("0..6"));
    assert_eq!(a.intersection(&ranges(">= 5")), Some(ranges("5..6")));
    assert!(ranges("1..2").is_within(&a) && !ranges("1..5").is_within(&a));
    assert!(Ranges::new([]).is_err());
    assert!(Interval::new(Some(num("2")), Some(num("1"))).is_err());
}

#[test]
fn division_by_a_range_with_zero() {
    let one = ranges("1");
    let both = one.checked_div(&ranges("-2..4")).unwrap();
    assert_eq!(both, ranges("<= -0.5 or >= 0.25"));
    assert_eq!(one.checked_div(&ranges("0..4")).unwrap(), ranges(">= 0.25"));
    let e = one.checked_div(&ranges("0")).unwrap_err();
    assert_eq!(e.kind(), &ValueErrorKind::DivisionByZero);
}

#[test]
fn powers_of_ranges() {
    assert_eq!(ranges("-2..3").powi(2).unwrap(), ranges("0..9"));
    assert_eq!(ranges("-3..-2").powi(2).unwrap(), ranges("4..9"));
    assert_eq!(ranges("-2..3").powi(3).unwrap(), ranges("-8..27"));
    assert_eq!(ranges("<= 3").powi(2).unwrap(), ranges(">= 0"));
    assert_eq!(
        ranges("-2..4").powi(-1).unwrap(),
        ranges("<= -0.5 or >= 0.25")
    );
    assert_eq!(ranges("2..5").powi(0).unwrap(), ranges("1"));
    assert!(ranges("0").powi(-2).is_err());
}

#[test]
fn rounding_outward_only_widens() {
    assert_eq!(
        ranges("-1.234..1.234").round_outward(2),
        ranges("-1.3..1.3")
    );
    assert_eq!(ranges("999.5..1000").round_outward(3), ranges("999..1000"));
    assert_eq!(ranges("0..0.00987").round_outward(1), ranges("0..0.01"));
}

#[test]
fn units_and_limits() {
    let supply = value("9..36 V typ 24 V");
    let milli = value("1 mV");
    assert_eq!(supply.min_in(milli.unit()).unwrap(), Some(num("9000")));
    assert_eq!(supply.typ_in(milli.unit()).unwrap(), Some(num("24000")));
    assert_eq!(supply.max_in(milli.unit()).unwrap(), Some(num("36000")));
    assert!(supply.min_in(&BaseUnit::Ampere.into()).is_err());
    assert_eq!(
        value("<= 5 A").min_in(&BaseUnit::Ampere.into()).unwrap(),
        None
    );
    let kelvin = value("0..55 °C").max_in(&BaseUnit::Kelvin.into()).unwrap();
    assert_eq!(kelvin, Some(num("328.15")));
    let celsius = value("298.15 K")
        .min_in(&BaseUnit::DegreeCelsius.into())
        .unwrap();
    assert_eq!(celsius, Some(num("25")));

    assert!(value("12 V ±10 %").is_within(&supply).unwrap());
    assert!(!value("<= 12 V").is_within(&supply).unwrap());
    assert!(value("1 A").is_within(&supply).is_err());
}

#[test]
fn unit_text_is_the_canonical_one() {
    let units = [
        ("2 m^2", "m²"),
        ("1..2 kg*m/s^2", "kg·m/s²"),
        ("typ 3 W/(m*K)", "W/(m·K)"),
        ("4k7", "kΩ"),
        ("5 %", "%"),
        ("5", ""),
    ];
    for (text, unit) in units {
        let value = value(text);
        assert_eq!(value.unit_text(), unit);
        assert!(value.to_string().ends_with(unit), "{value}");
    }
}

#[test]
fn information_is_one_kind() {
    let same = [
        ("1 KiB", "1024 B"),
        ("1 MiB", "1024 KiB"),
        ("8 bit", "1 B"),
        ("1 kB", "8 kbit"),
        ("1 kB/s", "8 kbit/s"),
        ("1 Mbit/s", "125 kB/s"),
        ("1 KiB/ms", "1024 kB/s"),
    ];
    for (a, b) in same {
        assert!(value(a).same_ranges(&value(b)), "{a} = {b}");
    }
    let bytes = value("4 KiB").min_in(value("1 B").unit()).unwrap();
    assert_eq!(bytes, Some(num("4096")));
    let apart = [
        ("1 B", "8"),
        ("1 B", "800 %"),
        ("1 bit", "1"),
        ("1 Mbit/s", "1 MHz"),
        ("1 kB/s", "8 kBd"),
        ("1 Sa", "1"),
        ("1 dB", "1 dBm"),
    ];
    for (a, b) in apart {
        assert!(value(a).is_within(&value(b)).is_err(), "{a} and {b}");
    }
}

#[test]
fn equality_and_meaning() {
    let (tolerance, range) = (value("1 A ±10 %"), value("0.9..1.1 A"));
    assert_ne!(tolerance, range);
    assert!(tolerance.same_ranges(&range));
    assert!(!value("1 V").same_ranges(&value("1 A")));
    assert!(value("4k7").same_ranges(&value("4700 ohm")));
    let set: HashSet<Value> = [value("4k7"), value("4.7 kΩ"), range].into();
    assert_eq!(set.len(), 2);
}

#[test]
fn min_typ_max_says_which_is_wrong() {
    let row = |min: &str, typ: &str, max: &str| {
        let [min, typ, max] = [min, typ, max].map(|t| (!t.is_empty()).then(|| value(t)));
        Value::from_min_typ_max(min.as_ref(), typ.as_ref(), max.as_ref())
    };
    let wrong = |min, typ, max| {
        let e = row(min, typ, max).unwrap_err();
        let by_unit = matches!(e.kind(), ValueErrorKind::Mismatch { .. });
        (e.part(), by_unit)
    };
    assert_eq!(wrong("1 A", "2 V", "3 V"), (Some(Part::Min), true));
    assert_eq!(wrong("1 V", "2 A", "3 V"), (Some(Part::Typ), true));
    assert_eq!(wrong("1 V", "2 V", "3 A"), (Some(Part::Max), true));
    assert_eq!(wrong("1 V", "", "3 A"), (Some(Part::Max), true));
    assert_eq!(wrong("1 V", "4 V", "3 V"), (Some(Part::Typ), false));
    assert_eq!(wrong("1 V", "0 V", ""), (Some(Part::Typ), false));
    assert_eq!(wrong("4 V", "2 V", "3 V"), (Some(Part::Min), false));
    assert_eq!(wrong("4 V", "5 V", "3 V"), (Some(Part::Max), false));
    assert_eq!(wrong("1..2 V", "", "3 V"), (Some(Part::Min), false));
    assert_eq!(wrong("", "", ""), (None, false));

    let joined = row("1 V at T = 25 °C", "", "3 V when on").unwrap();
    assert_eq!(joined.to_string(), "1..3 V at T = 25 °C when on");
    assert!(row("1 V at T = 25 °C", "", "3 V at T = 30 °C").is_err());
    // a plain number beside a percentage keeps its meaning
    assert_eq!(row("0.1", "", "50 %").unwrap().to_string(), "10..50 %");
}

#[test]
fn conditions_at_a_point() {
    let v = value("23 mΩ at T in 0..55 °C, I = 3 A when mode = on");
    let point = Point::new().with_value("T", value("25 °C"));
    let unknown = |names: &[&str]| Applies::Unknown(names.iter().map(|n| n.to_string()).collect());
    assert_eq!(v.applies_at(&point), unknown(&["I", "mode"]));
    let point = point
        .with_value("I", value("3000 mA"))
        .with_only_state("on");
    assert_eq!(v.applies_at(&point), Applies::Yes);
    assert_eq!(
        v.applies_at(&point.clone().with_state("fan", "off")),
        unknown(&["mode"])
    );
    assert_eq!(
        v.applies_at(&point.clone().with_only_state("off")),
        Applies::No
    );
    let hot = point.clone().with_value("T", value("60 °C"));
    assert_eq!(v.applies_at(&hot), Applies::No);
    let partly = point.with_value("T", value("25..85 °C"));
    assert_eq!(v.applies_at(&partly), unknown(&["T"]));
    assert_eq!(value("1 V").applies_at(&Point::new()), Applies::Yes);
}

#[test]
fn a_spread_used_twice_is_only_data() {
    let sigmas = num("3");
    let r = Spread::new("r1", value("1 kΩ ±1 %"))
        .with_group("reel")
        .with_distribution(Distribution::Normal { sigmas });
    assert_eq!((r.id(), r.group()), ("r1", Some("reel")));
    assert!(r.distribution().is_some());
    // the ranges know nothing of the id, so the difference to itself is not zero
    let difference = r.value().ranges() - r.value().ranges();
    assert_eq!(difference, ranges("±20"));
}

#[test]
fn serde_as_text() {
    let v = value("4k7 at T = 25 degC");
    let json = serde_json::to_string(&v).unwrap();
    assert_eq!(json, "\"4.7 kΩ at T = 25 °C\"");
    assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), v);
    let datum = Datum::parse("{b, a}").unwrap();
    let json = serde_json::to_string(&datum).unwrap();
    assert_eq!(json, "\"{a, b}\"");
    assert_eq!(serde_json::from_str::<Datum>(&json).unwrap(), datum);
    let e = serde_json::from_str::<Value>("\"5 X\"").unwrap_err();
    assert!(e.to_string().contains("unknown unit `X`"), "{e}");
}
