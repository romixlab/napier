//! What can be wrong with a value's text or with an operation on values, and where.

use std::fmt::{self, Display, Formatter};
use std::ops::Range;

/// A failed parse or a failed operation on values: what is wrong and, for text, the bytes it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError {
    kind: ValueErrorKind,
    span: Option<Range<usize>>,
    part: Option<Part>,
}

/// One of the three values of [Value::from_min_typ_max](super::Value::from_min_typ_max).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// The minimum.
    Min,
    /// The typical value.
    Typ,
    /// The maximum.
    Max,
}

/// `min`, `typ`, `max`.
impl Display for Part {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Part::Min => "min",
            Part::Typ => "typ",
            Part::Max => "max",
        })
    }
}

/// What is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ValueErrorKind {
    /// The text does not follow the notation: what should stand at the span.
    Syntax { expected: &'static str },
    /// Too long, too many digits, too large an exponent: which limit.
    Limit { what: &'static str },
    /// A word that neither SI nor the registry knows.
    UnknownUnit { word: String },
    /// A known unit used in a way that has no exact meaning: `k%`, an exponent that overflows, an inexact scale.
    BadUnit { unit: String, reason: String },
    /// A prefix without a unit (`100n`): nothing says whether it is farads or henries.
    MissingUnit,
    /// Two units, or a unit and the expected dimension, that can't be compared.
    Mismatch { left: String, right: String },
    /// A relative tolerance on a quantity where it has no single meaning: °C, or one that is itself in % or ppm.
    RelativeTolerance { unit: String },
    /// A range whose lower end is above its upper end, or a set of nothing.
    EmptyRange,
    /// The typical value lies outside the ranges.
    TypOutside,
    /// Two conditions on one name or on one axis.
    DuplicateCondition { name: String },
    /// `from_min_typ_max` wants at least one value, and a single quantity for each.
    NotOneQuantity,
    /// Division by exactly zero.
    DivisionByZero,
}

impl ValueError {
    pub(crate) fn at(kind: ValueErrorKind, span: Range<usize>) -> Self {
        ValueError {
            kind,
            span: Some(span),
            part: None,
        }
    }

    pub(crate) fn of(kind: ValueErrorKind, part: Part) -> Self {
        ValueError {
            kind,
            span: None,
            part: Some(part),
        }
    }

    /// Which of min, typ and max is wrong, for an error of [Value::from_min_typ_max](super::Value::from_min_typ_max).
    /// The kind says how: `Mismatch` by dimension, `EmptyRange` and `TypOutside` by order.
    pub fn part(&self) -> Option<Part> {
        self.part
    }

    /// What is wrong.
    pub fn kind(&self) -> &ValueErrorKind {
        &self.kind
    }

    /// The bytes of the text the error is about, `None` when the error is not about a text.
    pub fn span(&self) -> Option<Range<usize>> {
        self.span.clone()
    }
}

impl From<ValueErrorKind> for ValueError {
    fn from(kind: ValueErrorKind) -> Self {
        ValueError {
            kind,
            span: None,
            part: None,
        }
    }
}

impl Display for ValueErrorKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax { expected } => write!(f, "expected {expected}"),
            Self::Limit { what } => write!(f, "over the limit: {what}"),
            Self::UnknownUnit { word } => write!(f, "unknown unit `{word}`"),
            Self::BadUnit { unit, reason } => write!(f, "unit `{unit}`: {reason}"),
            Self::MissingUnit => f.write_str("a prefix without a unit"),
            Self::Mismatch { left, right } => {
                write!(f, "`{left}` and `{right}` can't be compared")
            }
            Self::RelativeTolerance { unit } => {
                write!(f, "a relative tolerance on `{unit}` has no single meaning")
            }
            Self::EmptyRange => f.write_str("an empty range: the lower end is above the upper end"),
            Self::TypOutside => f.write_str("the typical value is outside the range"),
            Self::DuplicateCondition { name } => write!(f, "two conditions on `{name}`"),
            Self::NotOneQuantity => {
                f.write_str("needs a single quantity for at least one of min, typ and max")
            }
            Self::DivisionByZero => f.write_str("division by zero"),
        }
    }
}

impl Display for ValueError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if let Some(part) = self.part {
            write!(f, "{part}: ")?;
        }
        match &self.span {
            Some(s) => write!(f, "{} (bytes {}..{})", self.kind, s.start, s.end),
            None => write!(f, "{}", self.kind),
        }
    }
}

impl std::error::Error for ValueError {}
