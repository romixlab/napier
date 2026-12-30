//! What stands beside a value: choices, a parameter of any kind, a named random variable, a point of conditions.

use super::{Condition, Num, Value, ValueError, ValueErrorKind};
use crate::Registry;
use std::collections::{BTreeMap, BTreeSet};

/// A finite set of words or of booleans, never empty: packages in `{0402, 0603}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Choices(Set);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Set {
    Words(BTreeSet<String>),
    Bools(BTreeSet<bool>),
}

impl Choices {
    /// A set of words. Fails for none, and for a word the notation can't hold: empty, `true`, `false`, or with a
    /// character other than letters, digits and `_ - + . /`.
    pub fn from_words(words: impl IntoIterator<Item = String>) -> Result<Choices, ValueError> {
        let words: BTreeSet<String> = words.into_iter().collect();
        if words.is_empty() {
            return Err(ValueErrorKind::EmptyRange.into());
        }
        let allowed = |w: &String| {
            !w.is_empty() && w.chars().all(is_choice_char) && w != "true" && w != "false"
        };
        if !words.iter().all(allowed) {
            let expected = "words of letters, digits and _ - + . /";
            return Err(ValueErrorKind::Syntax { expected }.into());
        }
        Ok(Choices(Set::Words(words)))
    }

    /// A set of booleans. Fails for none.
    pub fn from_bools(bools: impl IntoIterator<Item = bool>) -> Result<Choices, ValueError> {
        let bools: BTreeSet<bool> = bools.into_iter().collect();
        if bools.is_empty() {
            return Err(ValueErrorKind::EmptyRange.into());
        }
        Ok(Choices(Set::Bools(bools)))
    }

    /// The words, `None` for booleans.
    pub fn words(&self) -> Option<&BTreeSet<String>> {
        match &self.0 {
            Set::Words(words) => Some(words),
            Set::Bools(_) => None,
        }
    }

    /// The booleans, `None` for words.
    pub fn bools(&self) -> Option<&BTreeSet<bool>> {
        match &self.0 {
            Set::Bools(bools) => Some(bools),
            Set::Words(_) => None,
        }
    }

    /// Whether every choice is one of `limits`; words and booleans have nothing in common.
    pub fn is_within(&self, limits: &Choices) -> bool {
        self.intersection(limits).as_ref() == Some(self)
    }

    /// The choices in both, `None` when they have nothing in common.
    pub fn intersection(&self, other: &Choices) -> Option<Choices> {
        let set = match (&self.0, &other.0) {
            (Set::Words(a), Set::Words(b)) => Set::Words(a & b),
            (Set::Bools(a), Set::Bools(b)) => Set::Bools(a & b),
            _ => return None,
        };
        let empty = match &set {
            Set::Words(words) => words.is_empty(),
            Set::Bools(bools) => bools.is_empty(),
        };
        (!empty).then_some(Choices(set))
    }
}

pub(super) fn is_choice_char(c: char) -> bool {
    c.is_alphanumeric() || "_-+./".contains(c)
}

/// What a parameter of any kind holds: a value with a unit, or a set of choices.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[expect(
    clippy::large_enum_variant,
    reason = "nearly every datum is a value, so a box would cost more than it saves"
)]
pub enum Datum {
    /// A number, a range, a tolerance, with a unit.
    Value(Value),
    /// Words or booleans in braces.
    Choices(Choices),
}

impl Datum {
    /// Reads choices from text that starts with `{`, else a value, with the units of [Value::parse].
    pub fn parse(text: &str) -> Result<Datum, ValueError> {
        Datum::parse_with(text, Registry::electronics())
    }

    /// Like [parse](Self::parse), with the units of `units`.
    pub fn parse_with(text: &str, units: &Registry) -> Result<Datum, ValueError> {
        super::parse::datum(text, units)
    }
}

/// A value that is a named random variable: two uses of one id are the same variable.
///
/// Only data: arithmetic on [Ranges](super::Ranges) treats its operands as independent, and an evaluator that knows
/// the ids can do better.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Spread {
    value: Value,
    id: String,
    group: Option<String>,
    distribution: Option<Distribution>,
}

/// How a spread's values are distributed over its range.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Distribution {
    /// Every value in the range is as likely as any other.
    Uniform,
    /// A normal distribution whose range ends lie `sigmas` standard deviations from its mean.
    Normal { sigmas: Num },
}

impl Spread {
    /// The variable `id` with its value, without group and distribution.
    pub fn new(id: impl Into<String>, value: Value) -> Spread {
        Spread {
            value,
            id: id.into(),
            group: None,
            distribution: None,
        }
    }

    /// In a correlation group: spreads that move together, such as resistors of one reel.
    pub fn with_group(self, group: impl Into<String>) -> Spread {
        Spread {
            group: Some(group.into()),
            ..self
        }
    }

    /// With a distribution.
    pub fn with_distribution(self, distribution: Distribution) -> Spread {
        Spread {
            distribution: Some(distribution),
            ..self
        }
    }

    /// The value.
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The name of the variable.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The correlation group.
    pub fn group(&self) -> Option<&str> {
        self.group.as_deref()
    }

    /// The distribution.
    pub fn distribution(&self) -> Option<&Distribution> {
        self.distribution.as_ref()
    }
}

/// Conditions with their values and states: the place [Value::applies_at] asks about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Point {
    values: BTreeMap<String, Value>,
    states: BTreeMap<Option<String>, String>,
}

/// Whether a value's conditions hold at a [Point].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applies {
    /// Every condition holds.
    Yes,
    /// A condition does not hold, whatever is missing.
    No,
    /// The point does not decide: it lacks these names, or its value there is only partly inside the condition or
    /// has another dimension. A state without an axis is named by the state.
    Unknown(Vec<String>),
}

impl Point {
    /// A point that names nothing.
    pub fn new() -> Point {
        Point::default()
    }

    /// With the value of a name, for `at NAME ...`; replaces an earlier one.
    pub fn with_value(mut self, name: impl Into<String>, value: Value) -> Point {
        self.values.insert(name.into(), value);
        self
    }

    /// With the state of an axis, for `when AXIS = STATE`; replaces an earlier one.
    pub fn with_state(mut self, axis: impl Into<String>, state: impl Into<String>) -> Point {
        self.states.insert(Some(axis.into()), state.into());
        self
    }

    /// With the state of the only axis, for `when STATE`; replaces an earlier one.
    pub fn with_only_state(mut self, state: impl Into<String>) -> Point {
        self.states.insert(None, state.into());
        self
    }

    /// The state on an axis. An axis left out, here or in the condition, stands for the only one there is.
    fn state(&self, axis: &Option<String>) -> Option<&String> {
        self.states.get(axis).or_else(|| {
            let (named, state) = self.states.first_key_value()?;
            let left_out = axis.is_none() || named.is_none();
            (left_out && self.states.len() == 1).then_some(state)
        })
    }

    /// Whether the condition holds, `None` when the point does not decide.
    fn meets(&self, condition: &Condition) -> Option<bool> {
        match condition {
            Condition::Equals { name, value } | Condition::In { name, value } => {
                let here = self.values.get(name)?;
                if here.is_within(value).ok()? {
                    return Some(true);
                }
                let apart = here.ranges().intersection(value.ranges()).is_none();
                apart.then_some(false)
            }
            Condition::When { axis, state } => Some(self.state(axis)? == state),
        }
    }

    pub(super) fn applies(&self, conditions: &[Condition]) -> Applies {
        let mut open = Vec::new();
        for condition in conditions {
            match self.meets(condition) {
                Some(true) => {}
                Some(false) => return Applies::No,
                None => open.push(condition.name().to_string()),
            }
        }
        if open.is_empty() {
            Applies::Yes
        } else {
            Applies::Unknown(open)
        }
    }
}
