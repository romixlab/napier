//! From text to [Value] and [Datum], strict, with the byte span of every error.

use super::{Condition, Datum, Num, Value, ValueError, ValueErrorKind};
use crate::dim::Dim;
use crate::registry::Registry;

/// The longest text of a value, in bytes.
pub const TEXT_BYTES_MAX: usize = 1024;
/// The deepest nesting of parentheses in a unit.
pub const UNIT_DEPTH_MAX: usize = 16;

const PENDING: ValueErrorKind = ValueErrorKind::Syntax {
    expected: "the parser, which comes with VAL-2",
};

pub(super) struct Cursor<'a> {
    text: &'a str,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Cursor { text }
    }

    pub(super) fn number(&mut self) -> Result<Num, ValueError> {
        Err(ValueError::at(PENDING, 0..self.text.len()))
    }

    pub(super) fn end(&self) -> Result<(), ValueError> {
        Ok(())
    }
}

/// Fails when the canonical text would be too long to read back.
pub(super) fn check_length(value: &Value) -> Result<(), ValueErrorKind> {
    if value.to_string().len() > TEXT_BYTES_MAX {
        let what = "the length of the text";
        return Err(ValueErrorKind::Limit { what });
    }
    Ok(())
}

pub(super) fn value(
    text: &str,
    _units: &Registry,
    _expect: Option<Dim>,
) -> Result<Value, ValueError> {
    Err(ValueError::at(PENDING, 0..text.len()))
}

pub(super) fn datum(text: &str, _units: &Registry) -> Result<Datum, ValueError> {
    Err(ValueError::at(PENDING, 0..text.len()))
}

pub(super) fn condition(text: &str, _units: &Registry) -> Result<Condition, ValueError> {
    Err(ValueError::at(PENDING, 0..text.len()))
}
