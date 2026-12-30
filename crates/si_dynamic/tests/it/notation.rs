//! The notation: what each form means, its canonical text, and what is refused and where.

use si_dynamic::{
    BaseUnit, Condition, Datum, Dim, NamedUnit, Prefix, Registry, Scale, Unit, Value,
    ValueErrorKind,
};

fn dim(unit: BaseUnit) -> Dim {
    unit.dim().unwrap()
}

/// The ranges in SI: `a..b`, `-` for an unbounded end, `|` between intervals.
fn ranges(value: &Value) -> String {
    let end = |x: Option<&si_dynamic::Num>| x.map_or("-".into(), |x| x.to_string());
    let intervals = value.ranges().intervals().iter();
    let texts: Vec<String> = intervals
        .map(|i| format!("{}..{}", end(i.min()), end(i.max())))
        .collect();
    texts.join("|")
}

#[test]
fn accepted_forms() {
    // text, ranges in SI, canonical text
    let forms = [
        ("4.7 kΩ", "4700..4700", "4.7 kΩ"),
        ("4k7", "4700..4700", "4.7 kΩ"),
        ("4M7", "4700000..4700000", "4.7 MΩ"),
        ("4R7", "4.7..4.7", "4.7 Ω"),
        ("4.7kohm", "4700..4700", "4.7 kΩ"),
        ("3V3", "3.3..3.3", "3.3 V"),
        ("4u7F", "0.0000047..0.0000047", "4.7 μF"),
        ("9..36 V", "9..36", "9..36 V"),
        ("9 V .. 36 V", "9..36", "9..36 V"),
        ("900 mA..1.1 A", "0.9..1.1", "900 mA..1.1 A"),
        ("100n..1 uF", "0.0000001..0.000001", "100 nF..1 μF"),
        ("4k7..10 kΩ", "4700..10000", "4.7..10 kΩ"),
        ("1 A ±10 %", "0.9..1.1", "1 A ±10 %"),
        ("1A+-10%", "0.9..1.1", "1 A ±10 %"),
        ("10 V -20 % +80 %", "8..18", "10 V −20 % +80 %"),
        ("10 V +80 % -20 %", "8..18", "10 V −20 % +80 %"),
        ("5 V -5 % +5 %", "4.75..5.25", "5 V ±5 %"),
        ("5 V -100 mV +1 %", "4.9..5.05", "5 V −100 mV +1 %"),
        ("-12 V ±5 %", "-12.6..-11.4", "−12 V ±5 %"),
        ("1 ±10 %", "0.9..1.1", "1 ±10 %"),
        ("25 °C ±5 °C", "293.15..303.15", "25 °C ±5 °C"),
        ("25 degC +- 5 K", "293.15..303.15", "25 °C ±5 K"),
        ("±20 V", "-20..20", "±20 V"),
        (">= 1 kohm", "1000..-", "≥ 1 kΩ"),
        ("<= 5 A", "-..5", "≤ 5 A"),
        ("3.3 V or 5 V", "3.3..3.3|5..5", "3.3 V or 5 V"),
        ("4..5 V or 0..1 V", "0..1|4..5", "4..5 V or 0..1 V"),
        ("0..2 V or 2..5 V", "0..5", "0..2 V or 2..5 V"),
        ("9..36 V typ 24 V", "9..36", "9..36 V typ 24 V"),
        ("typ 23 mΩ", "-..-", "typ 23 mΩ"),
        ("50 ppm", "0.00005..0.00005", "50 ppm"),
        ("1 %", "0.01..0.01", "1 %"),
        ("50 ppm/degC", "0.00005..0.00005", "50 ppm/°C"),
        ("10 V/us", "10000000..10000000", "10 V/μs"),
        ("2 W/(m*K)", "2..2", "2 W/(m·K)"),
        ("2 kg*m/s^2", "2..2", "2 kg·m/s²"),
        ("3 m*s^-1", "3..3", "3 m·s⁻¹"),
        ("2 (m/s)^2", "2..2", "2 (m/s)²"),
        ("20 dB ±1 dB", "19..21", "20 dB ±1 dB"),
        ("1.5e-30 F", "1.5e-30..1.5e-30", "1.5e−30 F"),
    ];
    for (text, si, canonical) in forms {
        let value = Value::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(ranges(&value), si, "{text}");
        assert_eq!(value.to_string(), canonical);
        assert_eq!(Value::parse(canonical).unwrap(), value, "{text}");
    }
}

#[test]
fn conditions() {
    let forms = [
        (
            "23 mΩ at T_amb = 25 degC, I = 3 A",
            "23 mΩ at T_amb = 25 °C, I = 3 A",
        ),
        ("10 mA at T_amb in 0..55 °C", "10 mA at T_amb in 0..55 °C"),
        ("0.5 W when charging", "0.5 W when charging"),
        ("0.5 W when mode=charging", "0.5 W when mode = charging"),
        (
            "<= 1 W typ 500 mW at u1.vin = 5 V ±5 % when mode = on, fan = off",
            "≤ 1 W typ 500 mW at u1.vin = 5 V ±5 % when mode = on, fan = off",
        ),
    ];
    for (text, canonical) in forms {
        let value = Value::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(value.to_string(), canonical);
        assert_eq!(Value::parse(canonical).unwrap(), value);
        for condition in value.conditions() {
            let text = condition.to_string();
            let again = Condition::parse_with(&text, Registry::electronics()).unwrap();
            assert_eq!(&again, condition, "{text}");
        }
    }
    let parse = |text| Condition::parse_with(text, Registry::electronics());
    assert_eq!(parse("at I = 3 A").unwrap().name(), "I");
    assert_eq!(parse("I 3 A").unwrap_err().span(), Some(2..3));
    // a state needs `when`, or it would read as a value
    assert!(parse("charging").is_err());
}

#[test]
fn an_expected_dimension_completes_a_prefix() {
    let farad = dim(BaseUnit::Farad);
    let value = Value::parse_as("100n ±10 %", farad).unwrap();
    assert_eq!(value.to_string(), "100 nF ±10 %");
    let volt = dim(BaseUnit::Volt);
    // `m` is the metre unless a voltage is expected
    assert_eq!(Value::parse_as("100m", volt).unwrap().to_string(), "100 mV");
    assert_eq!(Value::parse("100 m").unwrap().dim(), dim(BaseUnit::Meter));
    assert_eq!(Value::parse_as("4k7", volt).unwrap().to_string(), "4.7 kV");
    let e = Value::parse_as("100 nH", farad).unwrap_err();
    assert!(matches!(e.kind(), ValueErrorKind::Mismatch { .. }), "{e}");
}

#[test]
fn refused_with_the_place() {
    use ValueErrorKind as K;
    let mismatch = |left: &str, right: &str| K::Mismatch {
        left: left.into(),
        right: right.into(),
    };
    let relative = |unit: &str| K::RelativeTolerance { unit: unit.into() };
    let word = |word: &str| K::UnknownUnit { word: word.into() };
    let cases = [
        ("100n", K::MissingUnit, 0..4),
        ("4u7", K::MissingUnit, 0..3),
        ("9 V..36 A", mismatch("V", "A"), 5..9),
        ("9 V..36", mismatch("V", "1"), 5..7),
        ("1 A ±1 V", mismatch("A", "V"), 4..9),
        ("3 V or 5 A", mismatch("V", "A"), 7..10),
        ("9..36 V typ 1 A", mismatch("V", "A"), 12..15),
        ("8 KiB..9", mismatch("KiB", "1"), 7..8),
        ("8 kB..1 kBd", mismatch("kB", "kBd"), 6..11),
        ("25 °C ±10 %", relative("°C"), 7..13),
        ("50 % ±5 %", relative("%"), 5..10),
        ("5..3 V", K::EmptyRange, 0..6),
        ("9..36 V typ 40 V", K::TypOutside, 12..16),
        ("12 VDC", word("VDC"), 3..6),
        (
            "1 A at T = 1 K, T = 2 K",
            K::DuplicateCondition { name: "T".into() },
            16..23,
        ),
    ];
    for (text, kind, span) in cases {
        let e = Value::parse(text).unwrap_err();
        assert_eq!((e.kind(), e.span()), (&kind, Some(span)), "{text}: {e}");
    }
    let syntax = [
        ("", 0),
        ("V", 0),
        (".5 V", 0),
        ("5. V", 1),
        ("1 A 2", 4),
        ("1 A or", 6),
        ("5 V/", 4),
        ("1 A ±-1 A", 6),
        ("5 V -1 V", 8),
        ("1 A at", 6),
        ("1 A at T", 8),
        ("1 A when", 8),
        ("2 (m/s", 6),
        ("+5 V", 0),
    ];
    for (text, start) in syntax {
        let e = Value::parse(text).unwrap_err();
        assert!(matches!(e.kind(), K::Syntax { .. }), "{text}: {e}");
        assert_eq!(e.span().unwrap().start, start, "{text}: {e}");
    }
}

#[test]
fn limits() {
    let digits = "1".repeat(64);
    assert!(Value::parse(&format!("0.{digits} V")).is_ok());
    assert!(Value::parse("1e64 V").is_ok());
    let deep = |n: usize| format!("1 {}m{}", "(".repeat(n), ")".repeat(n));
    assert!(Value::parse(&deep(16)).is_ok());
    let over = [
        format!("{digits}1 V"),
        "1e65 V".into(),
        "0.1e-64 V".into(),
        "1e99999999999999999999 V".into(),
        deep(17),
        format!("1 {}", "m".repeat(1100)),
    ];
    for text in over {
        let e = Value::parse(&text).unwrap_err();
        assert!(
            matches!(e.kind(), ValueErrorKind::Limit { .. }),
            "{text}: {e}"
        );
    }
    // an exponent that no number of bits should be spent on
    let e = Value::parse("1 (%^127)^127").unwrap_err();
    assert!(matches!(e.kind(), ValueErrorKind::BadUnit { .. }), "{e}");
}

#[test]
fn units_of_a_registry() {
    let mut units = Registry::electronics().clone();
    let mut add = |symbol: &str, scale| {
        units
            .register(NamedUnit {
                name: symbol.into(),
                symbol: symbol.into(),
                dim: Dim::new(0, 1, 0, 0, 0, 0, 0),
                scale,
                aliases: Vec::new(),
            })
            .unwrap();
    };
    add("inch", Scale::Factor(0.0254));
    add("odd", Scale::Factor(1.0 / 3.0));
    let ppb = Unit::new(Prefix::Nano, BaseUnit::Ratio, 1);
    units.alias("ppb", ppb).unwrap();
    let parse = |text| Value::parse_with(text, &units, None);
    assert_eq!(ranges(&parse("0.1..1 inch").unwrap()), "0.00254..0.0254");
    // the text of an alias is the unit it stands for
    let value = parse("5 ppb").unwrap();
    assert_eq!(value.to_string(), "5 ×10⁻⁹");
    assert_eq!(parse("5 ×10⁻⁹").unwrap(), value);
    // a third is no decimal, so nothing exact can be said
    let e = parse("1 odd").unwrap_err();
    assert!(matches!(e.kind(), ValueErrorKind::BadUnit { .. }), "{e}");
    assert!(Value::parse_with("1 bit", &Registry::new(), None).is_err());
}

#[test]
fn choices() {
    let datum = Datum::parse("{0603, 0402,0402}").unwrap();
    assert_eq!(datum.to_string(), "{0402, 0603}");
    let Datum::Choices(packages) = datum else {
        panic!("choices expected")
    };
    let Datum::Choices(one) = Datum::parse("{ 0402 }").unwrap() else {
        panic!("choices expected")
    };
    assert!(one.is_within(&packages) && !packages.is_within(&one));
    assert_eq!(packages.intersection(&one), Some(one));
    let Datum::Choices(yes) = Datum::parse("{true}").unwrap() else {
        panic!("choices expected")
    };
    assert_eq!(yes.bools().unwrap().len(), 1);
    assert_eq!(yes.intersection(&packages), None);
    assert!(matches!(Datum::parse("5 V").unwrap(), Datum::Value(_)));
    for text in ["{}", "{a", "{a,}", "{a b}", "{true, a}", "{a} b"] {
        assert!(Datum::parse(text).is_err(), "{text}");
    }
}
