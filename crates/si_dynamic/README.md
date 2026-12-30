# si_dynamic

Parse SI quantities and units from text at runtime.

```rust
use si_dynamic::{BaseUnit, OhmF32, Prefix, Quantity, Unit};

let q = Quantity::parse("4.7 uF")?;
assert_eq!(q.unit.as_unit(), Some(&Unit::new(Prefix::Micro, BaseUnit::Farad, 1)));
assert_eq!(q.base_decimal()?, "0.0000047");

let q = Quantity::parse("10 V/us")?; // a unit expression
assert_eq!(q.unit.to_string(), "V/μs");

let r = OhmF32::parse("4k7")?; // 4700 Ω
assert_eq!(r.0, 4700.0);
# Ok::<(), si_dynamic::Error>(())
```

All SI base and derived units and prefixes, exponents (`m^2`, `m²`), unit expressions (`m/s²`, `ppm/°C`,
`W/(m·K)`), `%`, `‰`, `ppm`, unknown units kept by name (`10mVDC`), and the resistance shorthand used on schematics
and BOMs (`4k7`, `499kR`, `12 kOhms`). Each unit has its dimension and scale to coherent SI (the model follows
wire_weaver's ww_si); units beyond SI (`rpm`, `°F`) are registered at runtime in a `Registry`.

## Values

A `Value` is a quantity as a requirement or a datasheet gives it. Numbers are exact, ranges are closed.

```rust
use si_dynamic::Value;

let supply = Value::parse("9..36 V typ 24 V")?;
assert!(Value::parse("12 V ±10 %")?.is_within(&supply)?);

// 0.55..0.75 V over 0.62 Ω ±1 %
let volts = Value::parse("0.55..0.75 V")?;
let ohms = Value::parse("0.62 ohm +-1 %")?;
let amps = volts.ranges().checked_div(ohms.ranges())?.round_outward(3);
assert_eq!(amps.hull().max().unwrap().to_string(), "1.23");
# Ok::<(), si_dynamic::ValueError>(())
```

| Text | Means |
|---|---|
| `4.7 kΩ`, `4k7`, `3V3`, `4u7F` | one quantity; `4k7` without a unit is in Ω |
| `9..36 V`, `900 mA..1.1 A` | a range; a left end without a unit takes the right one's |
| `1 A ±10 %`, `10 pF ±0.5 pF`, `10 V -20 % +80 %` | a tolerance |
| `±20 V` | −20..20 V |
| `>= 1 kΩ`, `<= 5 A` | one limit only, the other side has none |
| `3.3 V or 5 V` | a union |
| `9..36 V typ 24 V`, `typ 23 mΩ` | a typical value, with a range or alone |
| `23 mΩ at T_amb = 25 °C, I in 0..3 A` | conditions |
| `0.5 W when charging`, `0.5 W when mode = charging` | a state |
| `{0402, 0603}` | choices, read by `Datum::parse` |

ASCII works for every symbol: `+-`, `ohm`, `u`, `degC`, `-`. `100n` alone is an error, because nothing says farads or
henries; `Value::parse_as` takes the dimension from the caller. An error has the byte span of what is wrong.

Besides SI, `Value::parse` knows the words of `Registry::electronics`: bit, B, KiB, MiB, Bd, Sa (samples), dB and dBm.
1 KiB equals 1024 B and 8 bit equal 1 B, also in `kB/s`. The others compare only with themselves. `Value` serializes as its canonical text.

## Serde stability

`Prefix`, `Unit` and `UnitExpr` (with `BaseUnit`, `Dim` and `Scale` inside) are stored by users of this crate, so
their serde shape is part of the API: it changes only with a new major version (0.x: a new minor version), and the
CHANGELOG says how. [tests/golden/units.json](tests/golden/units.json) holds the shape and `tests/golden.rs` checks
it both ways.

What works, known bugs and plans: [FEATURES.md](FEATURES.md). Changes: [CHANGELOG.md](CHANGELOG.md).

License: MIT.
