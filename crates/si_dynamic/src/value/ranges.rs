//! Closed intervals and their unions, with exact arithmetic.

use super::num::EXPONENT_MAX;
use super::{Num, ValueError, ValueErrorKind};
use std::cmp::Ordering;
use std::ops::{Add, Mul, Neg, Sub};

/// A closed range of numbers, never empty. Each end is a number or unbounded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Interval {
    min: Option<Num>,
    max: Option<Num>,
}

/// A union of closed intervals: sorted, disjoint, touching ones merged, never empty.
///
/// `+`, `-`, `*` and [checked_div](Self::checked_div) treat both operands as independent: the result contains the
/// result for any two points inside, and is too wide where both stand for the same quantity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ranges {
    intervals: Vec<Interval>,
}

/// One end in the arithmetic.
#[derive(Debug, Clone, PartialEq)]
enum End {
    Below,
    At(Num),
    Above,
}

impl End {
    fn order(&self, other: &End) -> Ordering {
        match (self, other) {
            (End::At(a), End::At(b)) => a.order(b),
            (End::Below, End::Below) | (End::Above, End::Above) => Ordering::Equal,
            (End::Below, _) | (_, End::Above) => Ordering::Less,
            (_, End::Below) | (End::Above, _) => Ordering::Greater,
        }
    }

    /// The sign as -1, 0 or 1.
    fn sign(&self) -> i8 {
        match self {
            End::Below => -1,
            End::Above => 1,
            End::At(x) if x.is_negative() => -1,
            End::At(x) if x.exact().is_zero() => 0,
            End::At(_) => 1,
        }
    }

    /// The product at a corner; zero times unbounded is zero, because every point inside is finite.
    fn times(&self, other: &End) -> End {
        if let (End::At(a), End::At(b)) = (self, other) {
            return End::At(a * b);
        }
        match self.sign() * other.sign() {
            0 => End::At(Num::from(0)),
            1 => End::Above,
            _ => End::Below,
        }
    }

    fn number(self) -> Option<Num> {
        match self {
            End::At(x) => Some(x),
            End::Below | End::Above => None,
        }
    }
}

impl Interval {
    /// From the lower to the upper end, `None` for an unbounded one. Fails when the lower is above the upper.
    pub fn new(min: Option<Num>, max: Option<Num>) -> Result<Interval, ValueError> {
        match (&min, &max) {
            (Some(a), Some(b)) if a.order(b).is_gt() => Err(ValueErrorKind::EmptyRange.into()),
            _ => Ok(Interval { min, max }),
        }
    }

    /// A single number: an interval of width zero.
    pub fn point(x: Num) -> Interval {
        Interval {
            min: Some(x.clone()),
            max: Some(x),
        }
    }

    /// Unbounded on both sides.
    pub fn unbounded() -> Interval {
        Interval {
            min: None,
            max: None,
        }
    }

    /// The lower end, `None` when unbounded.
    pub fn min(&self) -> Option<&Num> {
        self.min.as_ref()
    }

    /// The upper end, `None` when unbounded.
    pub fn max(&self) -> Option<&Num> {
        self.max.as_ref()
    }

    /// Whether `x` lies inside or on an end.
    pub fn contains(&self, x: &Num) -> bool {
        self.contains_interval(&Interval::point(x.clone()))
    }

    /// Whether all of `other` lies inside.
    pub fn contains_interval(&self, other: &Interval) -> bool {
        self.low().order(&other.low()).is_le() && self.high().order(&other.high()).is_ge()
    }

    fn low(&self) -> End {
        self.min.clone().map_or(End::Below, End::At)
    }

    fn high(&self) -> End {
        self.max.clone().map_or(End::Above, End::At)
    }

    fn contains_zero(&self) -> bool {
        self.contains(&Num::from(0))
    }

    fn intersection(&self, other: &Interval) -> Option<Interval> {
        let low = pick(self.low(), other.low(), Ordering::Greater);
        let high = pick(self.high(), other.high(), Ordering::Less);
        Interval::new(low.number(), high.number()).ok()
    }

    fn plus(&self, other: &Interval) -> Interval {
        let add = |a: &Option<Num>, b: &Option<Num>| Some(a.as_ref()? + b.as_ref()?);
        Interval {
            min: add(&self.min, &other.min),
            max: add(&self.max, &other.max),
        }
    }

    fn times(&self, other: &Interval) -> Interval {
        let (a, b) = ([self.low(), self.high()], [other.low(), other.high()]);
        let corner = |i: usize, j: usize| a[i].times(&b[j]);
        let (mut low, mut high) = (corner(0, 0), corner(0, 0));
        for (i, j) in [(0, 1), (1, 0), (1, 1)] {
            low = pick(low, corner(i, j), Ordering::Less);
            high = pick(high, corner(i, j), Ordering::Greater);
        }
        Interval {
            min: low.number(),
            max: high.number(),
        }
    }

    /// One over the interval: one part, or two when zero lies inside; none for exactly zero.
    fn reciprocals(&self) -> Vec<Interval> {
        // one over an unbounded end comes as close to zero as wanted, and the closed range includes it
        let over = |end: &Option<Num>| match end {
            Some(x) => Num::from(1).checked_div(x),
            None => Some(Num::from(0)),
        };
        if !self.contains_zero() {
            return vec![Interval {
                min: over(&self.max),
                max: over(&self.min),
            }];
        }
        let mut parts = Vec::new();
        if self.low().sign() < 0 {
            parts.push(Interval {
                min: None,
                max: over(&self.min),
            });
        }
        if self.high().sign() > 0 {
            parts.push(Interval {
                min: over(&self.max),
                max: None,
            });
        }
        parts
    }

    /// The power `n > 0`.
    fn power(&self, n: i32) -> Result<Interval, ValueError> {
        let raise = |end: &Option<Num>| end.as_ref().map(|x| x.powi(n)).transpose();
        let (min, max) = (raise(&self.min)?, raise(&self.max)?);
        if n % 2 == 1 || self.low().sign() >= 0 {
            return Ok(Interval { min, max });
        }
        if self.high().sign() <= 0 {
            return Ok(Interval { min: max, max: min });
        }
        let max = match (min, max) {
            (Some(a), Some(b)) => Some(if a.order(&b).is_gt() { a } else { b }),
            _ => None,
        };
        Ok(Interval {
            min: Some(Num::from(0)),
            max,
        })
    }
}

/// `a`, or `b` where it compares to `a` as `wanted`.
fn pick(a: End, b: End, wanted: Ordering) -> End {
    if b.order(&a) == wanted { b } else { a }
}

impl From<Interval> for Ranges {
    fn from(interval: Interval) -> Self {
        Ranges {
            intervals: vec![interval],
        }
    }
}

impl Ranges {
    /// The union of the intervals, in any order. Fails for none.
    pub fn new(intervals: impl IntoIterator<Item = Interval>) -> Result<Ranges, ValueError> {
        Self::merged(intervals.into_iter().collect()).ok_or(ValueErrorKind::EmptyRange.into())
    }

    fn merged(mut parts: Vec<Interval>) -> Option<Ranges> {
        parts.sort_by(|a, b| a.low().order(&b.low()));
        let mut intervals: Vec<Interval> = Vec::with_capacity(parts.len());
        for part in parts {
            match intervals.last_mut() {
                Some(last) if part.low().order(&last.high()).is_le() => {
                    last.max = pick(last.high(), part.high(), Ordering::Greater).number();
                }
                _ => intervals.push(part),
            }
        }
        (!intervals.is_empty()).then_some(Ranges { intervals })
    }

    /// The union of `f` over every pair of intervals. The result of two non-empty operands is not empty.
    fn pairs(&self, other: &Ranges, f: impl Fn(&Interval, &Interval) -> Interval) -> Ranges {
        let parts = self
            .intervals
            .iter()
            .flat_map(|a| other.intervals.iter().map(|b| f(a, b)).collect::<Vec<_>>())
            .collect();
        Self::merged(parts).expect("both operands have an interval, so there is a pair")
    }

    /// The disjoint intervals, from the lowest to the highest; at least one.
    pub fn intervals(&self) -> &[Interval] {
        &self.intervals
    }

    /// The single number, when the ranges are one interval of width zero.
    pub fn as_point(&self) -> Option<&Num> {
        match self.intervals.as_slice() {
            [one] if one.min == one.max => one.min(),
            _ => None,
        }
    }

    /// Whether `x` lies in one of the intervals.
    pub fn contains(&self, x: &Num) -> bool {
        self.intervals.iter().any(|i| i.contains(x))
    }

    /// Whether every point of these ranges lies in `limits`.
    pub fn is_within(&self, limits: &Ranges) -> bool {
        let inside = |i: &Interval| limits.intervals.iter().any(|l| l.contains_interval(i));
        self.intervals.iter().all(inside)
    }

    /// The points in both, `None` when they have nothing in common.
    pub fn intersection(&self, other: &Ranges) -> Option<Ranges> {
        let parts = self
            .intervals
            .iter()
            .flat_map(|a| other.intervals.iter().filter_map(|b| a.intersection(b)))
            .collect();
        Self::merged(parts)
    }

    /// The points in either.
    pub fn union(&self, other: &Ranges) -> Ranges {
        let parts = [self.intervals(), other.intervals()].concat();
        Self::merged(parts).expect("both operands have an interval")
    }

    /// The one interval from the lowest to the highest end, gaps included.
    pub fn hull(&self) -> Interval {
        let first = self.intervals.first().expect("never empty");
        let last = self.intervals.last().expect("never empty");
        Interval {
            min: first.min.clone(),
            max: last.max.clone(),
        }
    }

    /// The quotient. A divisor that contains zero gives the union of the two sides; fails for exactly zero.
    pub fn checked_div(&self, by: &Ranges) -> Result<Ranges, ValueError> {
        let parts = by.intervals.iter().flat_map(Interval::reciprocals);
        let over = Self::merged(parts.collect()).ok_or(ValueErrorKind::DivisionByZero)?;
        Ok(self * &over)
    }

    /// A whole power of one quantity: `-2..3` squared is `0..9`. The power of 0 is 1.
    ///
    /// Fails for exactly zero to a negative power and for an exponent beyond [EXPONENT_MAX].
    pub fn powi(&self, exponent: i32) -> Result<Ranges, ValueError> {
        if exponent.unsigned_abs() > EXPONENT_MAX {
            return Err(ValueErrorKind::Limit {
                what: "an exponent",
            }
            .into());
        }
        let one = Ranges::from(Interval::point(Num::from(1)));
        if exponent == 0 {
            return Ok(one);
        }
        let n = exponent.abs();
        let parts = self.intervals.iter().map(|i| i.power(n));
        let power = Ranges::new(parts.collect::<Result<Vec<_>, _>>()?)?;
        if exponent > 0 {
            Ok(power)
        } else {
            one.checked_div(&power)
        }
    }

    /// Every end cut to `digits` significant decimal digits, away from the inside: the result contains these ranges.
    /// 0 digits count as 1.
    pub fn round_outward(&self, digits: u32) -> Ranges {
        let round = |i: &Interval| Interval {
            min: i.min.as_ref().map(|x| x.round(digits, false)),
            max: i.max.as_ref().map(|x| x.round(digits, true)),
        };
        Self::merged(self.intervals.iter().map(round).collect()).expect("never empty")
    }
}

impl Add for &Ranges {
    type Output = Ranges;

    fn add(self, other: &Ranges) -> Ranges {
        self.pairs(other, Interval::plus)
    }
}

impl Sub for &Ranges {
    type Output = Ranges;

    fn sub(self, other: &Ranges) -> Ranges {
        self + &-other
    }
}

impl Mul for &Ranges {
    type Output = Ranges;

    fn mul(self, other: &Ranges) -> Ranges {
        self.pairs(other, Interval::times)
    }
}

impl Neg for &Ranges {
    type Output = Ranges;

    fn neg(self) -> Ranges {
        let intervals = self.intervals.iter().rev();
        let flip = |end: &Option<Num>| end.as_ref().map(|x| -x);
        Ranges {
            intervals: intervals
                .map(|i| Interval {
                    min: flip(&i.max),
                    max: flip(&i.min),
                })
                .collect(),
        }
    }
}
