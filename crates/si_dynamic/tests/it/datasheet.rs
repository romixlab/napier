//! Every shape of row in a real board's datasheet: minimum, typical value, maximum, unit.

use si_dynamic::{Interval, Value};

/// A cell with its unit; an empty one is missing. `8 M` in a row of Bd is 8 MBd.
fn cell(text: &str, unit: &str) -> Option<Value> {
    let space = if text.ends_with('M') { "" } else { " " };
    let text = format!("{text}{space}{unit}");
    (!text.trim().is_empty() && !text.starts_with(' ')).then(|| Value::parse(&text).unwrap())
}

fn end(x: Option<&si_dynamic::Num>) -> String {
    x.map_or("-".into(), |x| x.to_string())
}

/// `min`, `typ` and `max` in coherent SI, `-` for a missing one.
fn si(value: &Value) -> [String; 3] {
    let [interval]: &[Interval; 1] = value.ranges().intervals().try_into().unwrap();
    [end(interval.min()), end(value.typ()), end(interval.max())]
}

#[test]
fn rows_with_min_typ_max() {
    // min, typ, max, unit | min, typ, max in SI | canonical text
    let rows = [
        // absolute maximum ratings
        ("−0.3", "", "22", "V", ["-0.3", "-", "22"], "−0.3..22 V"),
        ("", "", "5", "A", ["-", "-", "5"], "≤ 5 A"),
        ("−22", "", "22", "V", ["-22", "-", "22"], "−22..22 V"),
        (
            "−40",
            "",
            "85",
            "°C",
            ["233.15", "-", "358.15"],
            "−40..85 °C",
        ),
        // operating conditions
        (
            "4.5",
            "5.0",
            "20",
            "V",
            ["4.5", "5", "20"],
            "4.5..20 V typ 5 V",
        ),
        ("1.2", "", "3.3", "V", ["1.2", "-", "3.3"], "1.2..3.3 V"),
        ("0", "", "20", "V", ["0", "-", "20"], "0..20 V"),
        ("−20", "", "30", "mA", ["-0.02", "-", "0.03"], "−20..30 mA"),
        ("", "", "300", "mA", ["-", "-", "0.3"], "≤ 300 mA"),
        ("0", "", "50", "°C", ["273.15", "-", "323.15"], "0..50 °C"),
        // switch and meter
        (
            "5.45",
            "6.2",
            "6.9",
            "A",
            ["5.45", "6.2", "6.9"],
            "5.45..6.9 A typ 6.2 A",
        ),
        ("", "23", "", "mΩ", ["-", "0.023", "-"], "typ 23 mΩ"),
        ("", "16", "", "µs", ["-", "0.000016", "-"], "typ 16 μs"),
        ("3", "", "18", "ms", ["0.003", "-", "0.018"], "3..18 ms"),
        ("0", "", "60", "s", ["0", "-", "60"], "0..60 s"),
        ("−6.6", "", "6.6", "A", ["-6.6", "-", "6.6"], "−6.6..6.6 A"),
        ("", "5.8", "", "mV", ["-", "0.0058", "-"], "typ 5.8 mV"),
        ("", "2.2", "", "kΩ", ["-", "2200", "-"], "typ 2.2 kΩ"),
        // interfaces
        (
            "",
            "480",
            "",
            "Mbit/s",
            ["-", "480000000", "-"],
            "typ 480 Mbit/s",
        ),
        ("", "", "3", "MHz", ["-", "-", "3000000"], "≤ 3 MHz"),
        (
            "9",
            "10",
            "11.5",
            "mA",
            ["0.009", "0.01", "0.0115"],
            "9..11.5 mA typ 10 mA",
        ),
        (
            "",
            "13",
            "",
            "pF",
            ["-", "0.000000000013", "-"],
            "typ 13 pF",
        ),
        ("", "2", "", "", ["-", "2", "-"], "typ 2"),
        ("4", "", "8 M", "Bd", ["4", "-", "8000000"], "4 Bd..8 MBd"),
        ("7", "", "8", "", ["7", "-", "8"], "7..8"),
        ("", "8", "", "KiB", ["-", "65536", "-"], "typ 8 KiB"),
        (
            "10",
            "",
            "400",
            "kHz",
            ["10000", "-", "400000"],
            "10..400 kHz",
        ),
        ("4", "", "16", "bit", ["4", "-", "16"], "4..16 bit"),
        ("", "", "1", "Mbit/s", ["-", "-", "1000000"], "≤ 1 Mbit/s"),
    ];
    for (min, typ, max, unit, expected, text) in rows {
        let [min, typ, max] = [min, typ, max].map(|c| cell(c, unit));
        let value = Value::from_min_typ_max(min.as_ref(), typ.as_ref(), max.as_ref()).unwrap();
        // 13 pF is below the plain decimal range
        let si = si(&value).map(|x| x.replace("1.3e-11", "0.000000000013"));
        assert_eq!(si, expected, "{text}");
        assert_eq!(value.to_string(), text);
        assert_eq!(Value::parse(text).unwrap(), value, "{text}");
    }
}

#[test]
fn values_in_notes_and_other_tables() {
    let rows = [
        ("±8 kV", ["-8000", "-", "8000"]),
        ("0.7 V ±5 %", ["0.665", "-", "0.735"]),
        (">= 2.2 kΩ", ["2200", "-", "-"]),
        ("> 1 MΩ", ["", "", ""]),
        ("5.1 kΩ", ["5100", "-", "5100"]),
        ("0.1..3 MHz", ["100000", "-", "3000000"]),
        ("1608 /s", ["1608", "-", "1608"]),
        ("120 kB/s", ["960000", "-", "960000"]),
        ("2.5 MSa/s", ["2500000", "-", "2500000"]),
        ("0..55 °C", ["273.15", "-", "328.15"]),
    ];
    for (text, expected) in rows {
        match Value::parse(text) {
            Ok(value) => assert_eq!(si(&value), expected, "{text}"),
            // a strict limit has no closed interval, so the notation has no `>`
            Err(e) => assert_eq!((text, e.span()), ("> 1 MΩ", Some(0..1))),
        }
    }
}
