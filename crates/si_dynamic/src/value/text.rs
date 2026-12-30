//! The canonical text of values, and serde as that text.

use super::{Choices, Condition, Datum, Num, Term, Value, ValueError, Written};
use crate::dim::write_superscript;
use crate::unit::{BaseUnit, Prefix, Unit, UnitExpr};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt::{self, Display, Formatter};

/// A unit as the canonical text has it: superscripts, and parentheses only where they change the meaning.
pub(super) struct UnitText<'a>(pub(super) &'a UnitExpr);

impl Display for UnitText<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            UnitExpr::Unit(u) => write_unit(u, f),
            UnitExpr::Mul(a, b) => write!(f, "{}·{}", UnitText(a), Operand(b)),
            UnitExpr::Div(a, b) => write!(f, "{}/{}", UnitText(a), Operand(b)),
            UnitExpr::Pow(a, n) => {
                write!(f, "({})", UnitText(a))?;
                write_superscript(f, *n)
            }
        }
    }
}

struct Operand<'a>(&'a UnitExpr);

impl Display for Operand<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            UnitExpr::Mul(..) | UnitExpr::Div(..) => write!(f, "({})", UnitText(self.0)),
            _ => write!(f, "{}", UnitText(self.0)),
        }
    }
}

fn write_unit(unit: &Unit, f: &mut Formatter<'_>) -> fmt::Result {
    let base = Unit {
        exp: 1,
        ..unit.clone()
    };
    write!(f, "{base}")?;
    let is_power_of_ten = unit.base == BaseUnit::Ratio
        && !matches!(
            unit.prefix,
            Prefix::Unit | Prefix::Centi | Prefix::Milli | Prefix::Micro
        );
    if is_power_of_ten && unit.exp != 1 {
        // `×10⁻⁹` ends in a superscript already
        write!(f, "^{}", unit.exp)?;
    } else if unit.exp != 1 {
        write_superscript(f, unit.exp)?;
    }
    Ok(())
}

/// A number with `−` for minus.
struct NumText<'a>(&'a Num);

impl Display for NumText<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_string().replace('-', "\u{2212}"))
    }
}

/// `5 V`; a plain number has no unit.
impl Display for Written {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", NumText(&self.number))?;
        if is_plain(&self.unit) {
            return Ok(());
        }
        write!(f, " {}", UnitText(&self.unit))
    }
}

pub(super) fn is_plain(unit: &UnitExpr) -> bool {
    unit.as_unit()
        .is_some_and(|u| u.base == BaseUnit::Ratio && u.prefix == Prefix::Unit)
}

impl Display for Term {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Term::Single(q) => write!(f, "{q}"),
            Term::Range(a, b) if a.unit == b.unit => write!(f, "{}..{b}", NumText(&a.number)),
            Term::Range(a, b) => write!(f, "{a}..{b}"),
            Term::Tolerance {
                nominal,
                minus,
                plus,
            } if minus == plus => write!(f, "{nominal} ±{plus}"),
            Term::Tolerance {
                nominal,
                minus,
                plus,
            } => write!(f, "{nominal} \u{2212}{minus} +{plus}"),
            Term::PlusMinus(q) => write!(f, "±{q}"),
            Term::AtLeast(q) => write!(f, "≥ {q}"),
            Term::AtMost(q) => write!(f, "≤ {q}"),
        }
    }
}

/// The canonical text, with symbols where ASCII is accepted too. Parsing it with the same units gives an equal value.
impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (i, term) in self.terms.iter().enumerate() {
            let or = if i > 0 { " or " } else { "" };
            write!(f, "{or}{term}")?;
        }
        if let Some(typ) = &self.typ_written {
            let space = if self.terms.is_empty() { "" } else { " " };
            write!(f, "{space}typ {typ}")?;
        }
        // the parser and `merge_conditions` keep every `at` before every `when`
        let (mut at, mut when) = (" at ", " when ");
        for condition in &self.conditions {
            match condition {
                Condition::When { .. } => f.write_str(std::mem::replace(&mut when, ", "))?,
                _ => f.write_str(std::mem::replace(&mut at, ", "))?,
            }
            condition.write_inner(f)?;
        }
        Ok(())
    }
}

/// As [Condition::parse_with] reads it: `T_amb = 25 °C`, `T_amb in 0..55 °C`, `when mode = charging`.
impl Display for Condition {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if matches!(self, Condition::When { .. }) {
            f.write_str("when ")?;
        }
        self.write_inner(f)
    }
}

impl Condition {
    /// Without `at` or `when`, which a value writes once for all.
    fn write_inner(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Condition::Equals { name, value } => write!(f, "{name} = {value}"),
            Condition::In { name, value } => write!(f, "{name} in {value}"),
            Condition::When { axis, state } => {
                if let Some(axis) = axis {
                    write!(f, "{axis} = ")?;
                }
                f.write_str(state)
            }
        }
    }
}

/// `{0402, 0603}`, sorted.
impl Display for Choices {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let words: Vec<String> = match (self.words(), self.bools()) {
            (Some(words), _) => words.iter().cloned().collect(),
            (_, Some(bools)) => bools.iter().map(bool::to_string).collect(),
            _ => Vec::new(),
        };
        write!(f, "{{{}}}", words.join(", "))
    }
}

/// The canonical text of the value or the choices.
impl Display for Datum {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Datum::Value(value) => write!(f, "{value}"),
            Datum::Choices(choices) => write!(f, "{choices}"),
        }
    }
}

/// As the canonical text.
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// From text, with the units of [Value::parse].
impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        from_text(deserializer, Value::parse)
    }
}

/// As the canonical text.
impl Serialize for Datum {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// From text, with the units of [Value::parse].
impl<'de> Deserialize<'de> for Datum {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        from_text(deserializer, Datum::parse)
    }
}

fn from_text<'de, D: Deserializer<'de>, T>(
    deserializer: D,
    parse: impl Fn(&str) -> Result<T, ValueError>,
) -> Result<T, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse(&text).map_err(serde::de::Error::custom)
}
