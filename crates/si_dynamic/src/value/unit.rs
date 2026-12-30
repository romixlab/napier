//! What a unit means exactly: its factor and offset to coherent SI, its dimension, and what it can be compared with.

use super::num::power_of_ten;
use super::{Num, ValueErrorKind};
use crate::dim::{Dim, Scale};
use crate::registry::is_information;
use crate::unit::{BaseUnit, KNOWN_UNITS, Prefix, Unit, UnitExpr};
use dashu_int::ops::BitTest;
use dashu_ratio::RBig;
use std::collections::BTreeMap;

/// The largest numerator or denominator of a unit's factor, in bits: about 600 decimal digits.
// spirit-level: allow(C0033) no dependency on a units crate; the doc names the unit
const FACTOR_BITS_MAX: usize = 2048;
/// An `f64` holds any decimal of this many digits, so a registered factor of more is not taken as exact.
const SCALE_DIGITS_MAX: usize = 15;

/// A unit with exact numbers.
pub(super) struct ExactUnit {
    factor: Num,
    offset: Num,
    kind: UnitKind,
}

/// What has to be equal for two values to be compared: the dimension, and the words that stand for themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnitKind {
    pub(super) dim: Dim,
    /// Registered units without dimension and with a coherent scale (Bd, dB), with their exponents. All units of
    /// information count as `bit`.
    words: BTreeMap<String, i32>,
}

impl ExactUnit {
    pub(super) fn of(unit: &UnitExpr) -> Result<ExactUnit, ValueErrorKind> {
        let bad = |reason: &str| ValueErrorKind::BadUnit {
            unit: unit_name(unit),
            reason: reason.into(),
        };
        let dim = unit
            .dim()
            .ok_or_else(|| bad("no dimension, or an exponent out of range"))?;
        let mut words = BTreeMap::new();
        collect_words(unit, 1, &mut words).ok_or_else(|| bad("an exponent is out of range"))?;
        words.retain(|_, exp| *exp != 0);
        let factor = expr_factor(unit)
            .ok_or_else(|| bad("its scale is not an exact decimal, or too large"))?;
        let offset = match unit.as_unit().map(|u| (u.exp, u.base.scale())) {
            Some((1, Some(Scale::Affine { offset, .. }))) => {
                decimal(offset).ok_or_else(|| bad("its offset is not an exact decimal"))?
            }
            _ => RBig::ZERO,
        };
        Ok(ExactUnit {
            factor: Num::Exact(factor),
            offset: Num::Exact(offset),
            kind: UnitKind { dim, words },
        })
    }

    pub(super) fn kind(&self) -> &UnitKind {
        &self.kind
    }

    pub(super) fn has_offset(&self) -> bool {
        !self.offset.exact().is_zero()
    }

    /// A value in this unit, in coherent SI.
    pub(super) fn to_si(&self, x: &Num) -> Num {
        &self.difference_to_si(x) + &self.offset
    }

    /// A difference in this unit, in coherent SI: the offset of °C does not count.
    pub(super) fn difference_to_si(&self, x: &Num) -> Num {
        x * &self.factor
    }

    /// A value in coherent SI, in this unit.
    pub(super) fn in_this_unit(&self, x: &Num) -> Num {
        (x - &self.offset)
            .checked_div(&self.factor)
            .expect("a unit's factor is above zero, `expr_factor` checks it")
    }
}

/// Both units, or the error that names them.
pub(super) fn same_kind(
    left: &UnitExpr,
    right: &UnitExpr,
) -> Result<(ExactUnit, ExactUnit), ValueErrorKind> {
    let (a, b) = (ExactUnit::of(left)?, ExactUnit::of(right)?);
    if a.kind != b.kind {
        return Err(ValueErrorKind::Mismatch {
            left: unit_name(left),
            right: unit_name(right),
        });
    }
    Ok((a, b))
}

/// The unit for a message: `1` for a plain number.
pub(super) fn unit_name(unit: &UnitExpr) -> String {
    let text = super::text::UnitText(unit).to_string();
    if text.is_empty() { "1".into() } else { text }
}

/// Whether the unit is a ratio written with a sign: `%`, `‰`, `ppm`.
pub(super) fn is_ratio_sign(unit: &UnitExpr) -> bool {
    unit.as_unit()
        .is_some_and(|u| u.base == BaseUnit::Ratio && u.prefix != Prefix::Unit)
}

/// The SI unit of a dimension, to complete a bare prefix. The first of several wins: Hz for s⁻¹, K for temperature.
pub(super) fn unit_of(dim: Dim) -> Option<BaseUnit> {
    KNOWN_UNITS
        .into_iter()
        .find(|u| !dim.is_one() && u.dim() == Some(dim))
}

fn collect_words(unit: &UnitExpr, exp: i32, words: &mut BTreeMap<String, i32>) -> Option<()> {
    match unit {
        UnitExpr::Unit(u) => {
            let word = match &u.base {
                base if is_information(base) => Some("bit"),
                BaseUnit::Named {
                    symbol,
                    dim: Dim::ONE,
                    scale: Scale::Coherent,
                    ..
                } => Some(symbol.as_str()),
                _ => None,
            };
            if let Some(word) = word {
                let sum = words.entry(word.to_string()).or_default();
                *sum = sum.checked_add(exp.checked_mul(i32::from(u.exp))?)?;
            }
        }
        UnitExpr::Mul(a, b) => {
            collect_words(a, exp, words)?;
            collect_words(b, exp, words)?;
        }
        UnitExpr::Div(a, b) => {
            collect_words(a, exp, words)?;
            collect_words(b, exp.checked_neg()?, words)?;
        }
        UnitExpr::Pow(a, n) => collect_words(a, exp.checked_mul(i32::from(*n))?, words)?,
    }
    Some(())
}

fn expr_factor(unit: &UnitExpr) -> Option<RBig> {
    let factor = match unit {
        UnitExpr::Unit(u) => unit_factor(u)?,
        UnitExpr::Mul(a, b) => expr_factor(a)? * expr_factor(b)?,
        UnitExpr::Div(a, b) => expr_factor(a)? / expr_factor(b)?,
        UnitExpr::Pow(a, n) => power(expr_factor(a)?, *n)?,
    };
    (bits(&factor) <= FACTOR_BITS_MAX).then_some(factor)
}

fn unit_factor(unit: &Unit) -> Option<RBig> {
    let scale = match unit.base.scale()? {
        Scale::Coherent => RBig::ONE,
        Scale::Pow10(exp) => power_of_ten(i64::from(exp)),
        Scale::Factor(factor) | Scale::Affine { factor, .. } => decimal(factor)?,
    };
    if scale <= RBig::ZERO {
        return None;
    }
    power(
        scale * power_of_ten(i64::from(unit.prefix.exp10())),
        unit.exp,
    )
}

// spirit-level: allow(C0033) no dependency on a units crate; the name is the unit
fn bits(x: &RBig) -> usize {
    x.numerator().bit_len().max(x.denominator().bit_len())
}

fn power(x: RBig, n: i8) -> Option<RBig> {
    let count = n.unsigned_abs();
    // 1 has one bit and every power of it too, so the ratio of a plain unit always passes
    if x.is_one() || n == 0 {
        return Some(RBig::ONE);
    }
    if bits(&x).checked_mul(usize::from(count))? > FACTOR_BITS_MAX {
        return None;
    }
    let power = x.pow(isize::from(count));
    Some(if n < 0 { RBig::ONE / power } else { power })
}

/// The decimal an `f64` was written as, `None` when it has more digits than an `f64` keeps.
fn decimal(x: f64) -> Option<RBig> {
    let text = format!("{x:e}");
    let (mantissa, exp) = text.split_once('e')?;
    let (negative, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, mantissa),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    if digits.len() > SCALE_DIGITS_MAX {
        return None;
    }
    let exp = exp.parse::<i64>().ok()? - fraction.len() as i64;
    Some(Num::from_digits(negative, &digits, exp)?.exact().clone())
}
