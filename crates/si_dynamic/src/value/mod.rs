//! Values with units as people write them: a quantity, a range, a tolerance, limits, a union, with a typical value
//! and conditions. Numbers are exact, ranges are closed intervals in coherent SI.

mod data;
mod error;
mod num;
mod parse;
mod ranges;
mod text;
mod unit;

pub use data::{Applies, Choices, Datum, Distribution, Point, Spread};
pub use error::{Part, ValueError, ValueErrorKind};
pub use num::{Decimal, EXPONENT_MAX, NUMBER_DIGITS_MAX, NUMBER_EXPONENT_MAX, Num};
pub use parse::{TEXT_BYTES_MAX, UNIT_DEPTH_MAX};
pub use ranges::{Interval, Ranges};

use crate::dim::Dim;
use crate::registry::Registry;
use crate::unit::UnitExpr;
use unit::{ExactUnit, is_ratio_sign, same_kind, unit_name};

/// A number or a union of ranges with a unit, an optional typical value and conditions.
///
/// It keeps how it was written, so `1 A ±10 %` is written back as a tolerance and not as `0.9..1.1 A`. `==` and the
/// hash include that form; [same_ranges](Self::same_ranges) compares the meaning alone.
///
/// ```
/// use si_dynamic::Value;
///
/// let supply = Value::parse("9..36 V typ 24 V at T_amb in 0..55 degC")?;
/// assert_eq!(supply.min_in(supply.unit())?.unwrap().to_string(), "9");
/// assert_eq!(supply.to_string(), "9..36 V typ 24 V at T_amb in 0..55 °C");
/// assert!(Value::parse("12 V ±10 %")?.is_within(&supply)?);
/// # Ok::<(), si_dynamic::ValueError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Value {
    ranges: Ranges,
    typ: Option<Num>,
    dim: Dim,
    unit: UnitExpr,
    /// The alternatives as written; none for a typical value alone.
    terms: Vec<Term>,
    typ_written: Option<Written>,
    conditions: Vec<Condition>,
}

/// Where a value holds.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Condition {
    /// `at NAME = value`.
    Equals { name: String, value: Value },
    /// `at NAME in value`.
    In { name: String, value: Value },
    /// `when AXIS = STATE`; the axis may be left out where there is only one.
    When { axis: Option<String>, state: String },
}

impl Condition {
    /// Reads one condition: `T_amb = 25 °C`, `T_amb in 0..55 °C`, with or without `at` before it, or
    /// `when mode = charging`, `when charging`.
    pub fn parse_with(text: &str, units: &Registry) -> Result<Condition, ValueError> {
        parse::condition(text, units)
    }

    /// The name or the axis; the state where the axis is left out.
    pub fn name(&self) -> &str {
        match self {
            Condition::Equals { name, .. } | Condition::In { name, .. } => name,
            Condition::When { axis, state } => axis.as_deref().unwrap_or(state),
        }
    }

    /// What a value may have only one condition on: the name, or the axis.
    fn key(&self) -> (bool, Option<&str>) {
        match self {
            Condition::Equals { name, .. } | Condition::In { name, .. } => (false, Some(name)),
            Condition::When { axis, .. } => (true, axis.as_deref()),
        }
    }
}

/// One quantity as written: a decimal number and its unit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Written {
    number: Num,
    unit: UnitExpr,
}

/// One alternative as written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Term {
    Single(Written),
    Range(Written, Written),
    Tolerance {
        nominal: Written,
        minus: Written,
        plus: Written,
    },
    PlusMinus(Written),
    AtLeast(Written),
    AtMost(Written),
}

impl Written {
    fn to_si(&self) -> Result<Num, ValueErrorKind> {
        Ok(ExactUnit::of(&self.unit)?.to_si(&self.number))
    }

    /// The width of this tolerance around `nominal`, in coherent SI.
    fn tolerance_of(&self, nominal: &Written) -> Result<Num, ValueErrorKind> {
        if !is_ratio_sign(&self.unit) {
            let (_, unit) = same_kind(&nominal.unit, &self.unit)?;
            return Ok(unit.difference_to_si(&self.number));
        }
        let base = ExactUnit::of(&nominal.unit)?;
        if base.has_offset() || is_ratio_sign(&nominal.unit) {
            return Err(ValueErrorKind::RelativeTolerance {
                unit: unit_name(&nominal.unit),
            });
        }
        Ok(&base.to_si(&nominal.number).abs() * &self.to_si()?)
    }
}

impl Term {
    /// The quantity that gives the value its unit: the right end of a range, the nominal value of a tolerance.
    fn main(&self) -> &Written {
        match self {
            Term::Range(_, q)
            | Term::Tolerance { nominal: q, .. }
            | Term::Single(q)
            | Term::PlusMinus(q)
            | Term::AtLeast(q)
            | Term::AtMost(q) => q,
        }
    }

    fn interval(&self) -> Result<Interval, ValueErrorKind> {
        let (min, max) = match self {
            Term::Single(q) => return Ok(Interval::point(q.to_si()?)),
            Term::Range(a, b) => {
                let (left, right) = same_kind(&a.unit, &b.unit)?;
                (Some(left.to_si(&a.number)), Some(right.to_si(&b.number)))
            }
            Term::Tolerance {
                nominal,
                minus,
                plus,
            } => {
                let (minus, plus) = (minus.tolerance_of(nominal)?, plus.tolerance_of(nominal)?);
                let middle = nominal.to_si()?;
                (Some(&middle - &minus), Some(&middle + &plus))
            }
            Term::PlusMinus(q) => {
                let unit = ExactUnit::of(&q.unit)?;
                (Some(unit.to_si(&-&q.number)), Some(unit.to_si(&q.number)))
            }
            Term::AtLeast(q) => (Some(q.to_si()?), None),
            Term::AtMost(q) => (None, Some(q.to_si()?)),
        };
        Interval::new(min, max).map_err(|e| e.kind().clone())
    }
}

impl Value {
    /// Reads a value with the SI units and those of [Registry::electronics].
    pub fn parse(text: &str) -> Result<Value, ValueError> {
        Value::parse_with(text, Registry::electronics(), None)
    }

    /// Reads a value of a known dimension, so a prefix may stand without a unit: `100n` as farads.
    pub fn parse_as(text: &str, dim: Dim) -> Result<Value, ValueError> {
        Value::parse_with(text, Registry::electronics(), Some(dim))
    }

    /// Reads a value with the units of `units`. With `expect`, a prefix may stand without a unit, and another
    /// dimension is an error.
    pub fn parse_with(
        text: &str,
        units: &Registry,
        expect: Option<Dim>,
    ) -> Result<Value, ValueError> {
        parse::value(text, units, expect)
    }

    /// The value of a table row with a minimum, a typical value and a maximum, each a single quantity or missing.
    ///
    /// A missing limit is unbounded, and conditions of all three are joined. Fails when all are missing. The error's
    /// [part](ValueError::part) says which of the three is wrong.
    pub fn from_min_typ_max(
        min: Option<&Value>,
        typ: Option<&Value>,
        max: Option<&Value>,
    ) -> Result<Value, ValueError> {
        let single = |v: Option<&Value>, part| {
            let written = v.map(Value::as_single).transpose();
            written.map_err(|kind| ValueError::of(kind, part))
        };
        let (a, t, b) = (
            single(min, Part::Min)?,
            single(typ, Part::Typ)?,
            single(max, Part::Max)?,
        );
        check_parts(&a, &t, &b)?;
        let term = match (a, b) {
            (Some(a), Some(b)) => {
                let a = a
                    .beside(&b)
                    .map_err(|kind| ValueError::of(kind, Part::Min))?;
                Some(Term::Range(a, b))
            }
            (Some(a), None) => Some(Term::AtLeast(a)),
            (None, Some(b)) => Some(Term::AtMost(b)),
            (None, None) => None,
        };
        let conditions = merge_conditions([min, typ, max].into_iter().flatten());
        let value = Value::build(term.into_iter().collect(), t, conditions)?;
        parse::check_length(&value)?;
        Ok(value)
    }

    fn as_single(&self) -> Result<Written, ValueErrorKind> {
        match (self.terms.as_slice(), &self.typ_written) {
            ([Term::Single(q)], None) => Ok(q.clone()),
            _ => Err(ValueErrorKind::NotOneQuantity),
        }
    }

    /// The one place a value is put together, so its parts always agree.
    fn build(
        terms: Vec<Term>,
        typ_written: Option<Written>,
        conditions: Vec<Condition>,
    ) -> Result<Value, ValueErrorKind> {
        let main = terms.first().map(Term::main).or(typ_written.as_ref());
        let unit = main.ok_or(ValueErrorKind::NotOneQuantity)?.unit.clone();
        for other in terms.iter().map(Term::main).chain(&typ_written) {
            same_kind(&unit, &other.unit)?;
        }
        let intervals = terms.iter().map(Term::interval);
        let intervals = intervals.collect::<Result<Vec<_>, _>>()?;
        let ranges = if intervals.is_empty() {
            Interval::unbounded().into()
        } else {
            Ranges::new(intervals).map_err(|e| e.kind().clone())?
        };
        let typ = typ_written.as_ref().map(Written::to_si).transpose()?;
        if typ.as_ref().is_some_and(|x| !ranges.contains(x)) {
            return Err(ValueErrorKind::TypOutside);
        }
        for (i, condition) in conditions.iter().enumerate() {
            if conditions[..i].iter().any(|c| c.key() == condition.key()) {
                let name = condition.name().to_string();
                return Err(ValueErrorKind::DuplicateCondition { name });
            }
        }
        Ok(Value {
            ranges,
            typ,
            dim: ExactUnit::of(&unit)?.kind().dim,
            unit,
            terms,
            typ_written,
            conditions,
        })
    }

    /// The ranges in coherent SI.
    pub fn ranges(&self) -> &Ranges {
        &self.ranges
    }

    /// The typical value in coherent SI.
    pub fn typ(&self) -> Option<&Num> {
        self.typ.as_ref()
    }

    /// The SI dimension.
    pub fn dim(&self) -> Dim {
        self.dim
    }

    /// The unit the value is shown in.
    pub fn unit(&self) -> &UnitExpr {
        &self.unit
    }

    /// The unit as the canonical text has it: `kΩ`, `m/s²`; empty for a plain number.
    pub fn unit_text(&self) -> String {
        text::UnitText(&self.unit).to_string()
    }

    /// Where the value holds: every `at` in written order, then every `when`.
    pub fn conditions(&self) -> &[Condition] {
        &self.conditions
    }

    /// The lowest end in `unit`, `None` when unbounded. Fails for a unit of another dimension.
    pub fn min_in(&self, unit: &UnitExpr) -> Result<Option<Num>, ValueError> {
        self.in_unit(self.ranges.hull().min(), unit)
    }

    /// The typical value in `unit`, `None` without one. Fails for a unit of another dimension.
    pub fn typ_in(&self, unit: &UnitExpr) -> Result<Option<Num>, ValueError> {
        self.in_unit(self.typ(), unit)
    }

    /// The highest end in `unit`, `None` when unbounded. Fails for a unit of another dimension.
    pub fn max_in(&self, unit: &UnitExpr) -> Result<Option<Num>, ValueError> {
        self.in_unit(self.ranges.hull().max(), unit)
    }

    fn in_unit(&self, si: Option<&Num>, unit: &UnitExpr) -> Result<Option<Num>, ValueError> {
        let (_, unit) = same_kind(&self.unit, unit)?;
        Ok(si.map(|x| unit.in_this_unit(x)))
    }

    /// Whether the ranges lie in those of `limits`. The conditions and typical values of both are not looked at.
    pub fn is_within(&self, limits: &Value) -> Result<bool, ValueError> {
        same_kind(&self.unit, &limits.unit)?;
        Ok(self.ranges.is_within(&limits.ranges))
    }

    /// Whether both have the same ranges in comparable units, however they are written. Typical values and
    /// conditions are not looked at.
    pub fn same_ranges(&self, other: &Value) -> bool {
        self.ranges == other.ranges && same_kind(&self.unit, &other.unit).is_ok()
    }

    /// Whether the conditions hold at `point`. A value without conditions applies everywhere.
    pub fn applies_at(&self, point: &Point) -> Applies {
        point.applies(&self.conditions)
    }
}

impl Written {
    /// As the left end of a range up to `right`: a plain number would read as one in the right end's unit, so it is
    /// written in that unit.
    fn beside(self, right: &Written) -> Result<Written, ValueErrorKind> {
        if !text::is_plain(&self.unit) || text::is_plain(&right.unit) {
            return Ok(self);
        }
        let (left, unit) = same_kind(&self.unit, &right.unit)?;
        let number = unit.in_this_unit(&left.to_si(&self.number));
        if !number.fits_text() {
            let what = "a number's digits";
            return Err(ValueErrorKind::Limit { what });
        }
        Ok(Written {
            number,
            unit: right.unit.clone(),
        })
    }
}

/// Finds the one of min, typ and max that has another dimension or breaks the order.
fn check_parts(
    min: &Option<Written>,
    typ: &Option<Written>,
    max: &Option<Written>,
) -> Result<(), ValueError> {
    let given = [(Part::Min, min), (Part::Typ, typ), (Part::Max, max)];
    let given: Vec<(Part, &Written)> = given
        .into_iter()
        .filter_map(|(part, q)| Some((part, q.as_ref()?)))
        .collect();
    let mismatch = |a: &Written, b: &Written| same_kind(&a.unit, &b.unit).err();
    if let [(first, a), (_, b), (_, c)] = given.as_slice()
        && let Some(kind) = mismatch(b, a)
        && mismatch(b, c).is_none()
    {
        // two agree against the first
        return Err(ValueError::of(kind, *first));
    }
    if let Some(((_, a), rest)) = given.split_first() {
        for (part, q) in rest {
            if let Some(kind) = mismatch(a, q) {
                return Err(ValueError::of(kind, *part));
            }
        }
    }
    let si = |q: &Option<Written>| q.as_ref().map(Written::to_si).transpose();
    let (min, typ, max) = (si(min)?, si(typ)?, si(max)?);
    let above = |a: &Option<Num>, b: &Option<Num>| matches!((a, b), (Some(a), Some(b)) if a > b);
    if above(&min, &max) {
        // a typical value at or below the maximum speaks for the maximum
        let typ_below_max = typ.is_some() && !above(&typ, &max);
        let part = if typ_below_max { Part::Min } else { Part::Max };
        return Err(ValueError::of(ValueErrorKind::EmptyRange, part));
    }
    if above(&min, &typ) || above(&typ, &max) {
        return Err(ValueError::of(ValueErrorKind::TypOutside, Part::Typ));
    }
    Ok(())
}

/// The conditions of all values, equal ones once, every `at` before every `when`.
fn merge_conditions<'a>(values: impl Iterator<Item = &'a Value>) -> Vec<Condition> {
    let mut all: Vec<Condition> = Vec::new();
    for condition in values.flat_map(|v| &v.conditions) {
        if !all.contains(condition) {
            all.push(condition.clone());
        }
    }
    all.sort_by_key(|c| matches!(c, Condition::When { .. }));
    all
}
