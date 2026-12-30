//! From text to [Value], [Condition] and [Datum]: strict, with the byte span of every error.

use super::data::is_choice_char;
use super::unit::{ExactUnit, same_kind, unit_name, unit_of};
use super::{Choices, Condition, Datum, Num, Term, Value, ValueError, ValueErrorKind, Written};
use crate::dim::Dim;
use crate::registry::Registry;
use crate::unit::{BaseUnit, Prefix, Unit, UnitExpr};
use std::ops::Range;

/// The longest text of a value, in bytes.
// spirit-level: allow(C0033) no dependency on a units crate; the doc names the unit
pub const TEXT_BYTES_MAX: usize = 1024;
/// The deepest nesting of parentheses in a unit.
pub const UNIT_DEPTH_MAX: usize = 16;

/// Words of the notation, which are neither units nor names.
const KEYWORDS: [&str; 5] = ["or", "typ", "at", "in", "when"];

/// ASCII spellings of unit symbols, also behind a prefix (`kohm`).
const ASCII_UNITS: [(&str, &str); 5] = [
    ("ohms", "Ω"),
    ("Ohms", "Ω"),
    ("ohm", "Ω"),
    ("Ohm", "Ω"),
    ("degC", "°C"),
];

/// Unit letters that may stand in place of the decimal point: `3V3`, `4R7`.
const POINT_UNITS: [(char, BaseUnit); 8] = [
    ('R', BaseUnit::Ohm),
    ('Ω', BaseUnit::Ohm),
    ('\u{2126}', BaseUnit::Ohm),
    ('V', BaseUnit::Volt),
    ('A', BaseUnit::Ampere),
    ('W', BaseUnit::Watt),
    ('F', BaseUnit::Farad),
    ('H', BaseUnit::Henry),
];

fn syntax(expected: &'static str, span: Range<usize>) -> ValueError {
    ValueError::at(ValueErrorKind::Syntax { expected }, span)
}

fn limit(what: &'static str) -> ValueErrorKind {
    ValueErrorKind::Limit { what }
}

/// A place in the text. The reading functions skip the space before what they read.
pub(super) struct Cursor<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        Cursor { text, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn skip_space(&mut self) {
        self.take_while(char::is_whitespace);
    }

    /// Takes the characters `f` accepts, without skipping space.
    fn take_while(&mut self, f: impl Fn(char) -> bool) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c| !f(c)).unwrap_or(rest.len());
        self.pos += end;
        &rest[..end]
    }

    /// Takes the first of `options` the text goes on with, without skipping space.
    fn take_here(&mut self, options: &[&str]) -> bool {
        let found = options.iter().find(|o| self.rest().starts_with(**o));
        self.pos += found.map_or(0, |o| o.len());
        found.is_some()
    }

    /// Takes one of `options` after any space.
    fn take(&mut self, options: &[&str]) -> bool {
        let start = self.pos;
        self.skip_space();
        let found = self.take_here(options);
        if !found {
            self.pos = start;
        }
        found
    }

    /// The word at the cursor, as names and keywords have it.
    fn word(&self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'));
        &rest[..end.unwrap_or(rest.len())]
    }

    fn take_keyword(&mut self, keyword: &str) -> bool {
        let start = self.pos;
        self.skip_space();
        if self.word() == keyword {
            self.pos += keyword.len();
            return true;
        }
        self.pos = start;
        false
    }

    /// The error that something else should stand here.
    fn expected(&self, expected: &'static str) -> ValueError {
        let mut here = Cursor {
            text: self.text,
            pos: self.pos,
        };
        here.skip_space();
        let len = here.peek().map_or(0, char::len_utf8);
        syntax(expected, here.pos..here.pos + len)
    }

    pub(super) fn end(&mut self) -> Result<(), ValueError> {
        self.skip_space();
        if self.rest().is_empty() {
            Ok(())
        } else {
            Err(self.expected("the end of the value"))
        }
    }

    /// A decimal number with an optional sign and exponent.
    pub(super) fn number(&mut self) -> Result<Num, ValueError> {
        self.digits(false).map(|(number, _)| number)
    }

    /// A number; with `letters` also one with a prefix or a unit letter in place of the decimal point (`4k7`, `3V3`).
    fn digits(&mut self, letters: bool) -> Result<(Num, Option<PointLetter>), ValueError> {
        self.skip_space();
        let start = self.pos;
        let negative = self.take_here(&["-", "\u{2212}"]);
        let digit = |c: char| c.is_ascii_digit();
        let whole = self.take_while(digit);
        if whole.is_empty() {
            return Err(self.expected("a number"));
        }
        let mut fraction = "";
        let mut letter = None;
        let next_is_digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
        if let Some(rest) = self.rest().strip_prefix('.')
            && next_is_digit(rest)
        {
            self.pos += 1;
            fraction = self.take_while(digit);
        } else if letters
            && let Some(c) = self.peek()
            && next_is_digit(&self.rest()[c.len_utf8()..])
            && let Some(found) = PointLetter::from_letter(c)
        {
            self.pos += c.len_utf8();
            fraction = self.take_while(digit);
            letter = Some(found);
        }
        let exp = if letter.is_none() {
            self.exponent()
        } else {
            Some(0)
        };
        let digits = format!("{whole}{fraction}");
        let number = exp
            .filter(|e| e.abs() <= super::NUMBER_EXPONENT_MAX)
            .and_then(|e| Num::from_digits(negative, &digits, e - fraction.len() as i64))
            .ok_or_else(|| {
                let what = "a number has at most 64 digits and an exponent from -64 to 64";
                ValueError::at(limit(what), start..self.pos)
            })?;
        Ok((number, letter))
    }

    /// `e-3`, 0 when there is none; `None` when it is out of any range.
    fn exponent(&mut self) -> Option<i64> {
        let rest = self.rest();
        let Some(after) = rest.strip_prefix(['e', 'E']) else {
            return Some(0);
        };
        let digits = after.trim_start_matches(['-', '+', '\u{2212}']);
        let sign = &after[..after.len() - digits.len()];
        if sign.chars().count() > 1 || !digits.starts_with(|c: char| c.is_ascii_digit()) {
            return Some(0);
        }
        self.pos += 1 + sign.len();
        let digits = self.take_while(|c| c.is_ascii_digit());
        let exp: i64 = digits.parse().ok()?;
        Some(if matches!(sign, "-" | "\u{2212}") {
            -exp
        } else {
            exp
        })
    }

    /// A dotted name: `T_amb`, `u3.vout`.
    fn name(&mut self) -> Result<String, ValueError> {
        self.skip_space();
        let start = self.pos;
        loop {
            let word = self.word();
            let starts_well = word.starts_with(|c: char| c.is_alphabetic() || c == '_');
            if !starts_well || KEYWORDS.contains(&word) {
                return Err(self.expected("a name"));
            }
            self.pos += word.len();
            let more = self.rest().strip_prefix('.');
            if !more.is_some_and(|m| m.starts_with(|c: char| c.is_alphabetic() || c == '_')) {
                return Ok(self.text[start..self.pos].to_string());
            }
            self.pos += 1;
        }
    }
}

/// What stood in place of the decimal point.
enum PointLetter {
    Prefix(Prefix),
    Unit(BaseUnit),
}

impl PointLetter {
    fn from_letter(c: char) -> Option<PointLetter> {
        let unit = POINT_UNITS.iter().find(|(letter, _)| *letter == c);
        unit.map(|(_, unit)| PointLetter::Unit(unit.clone()))
            .or_else(|| bare_prefix(c.encode_utf8(&mut [0; 4])).map(PointLetter::Prefix))
    }
}

/// The prefixes that may stand without a unit or as a decimal point.
fn bare_prefix(word: &str) -> Option<Prefix> {
    Some(match word {
        "f" => Prefix::Femto,
        "p" => Prefix::Pico,
        "n" => Prefix::Nano,
        "u" | "\u{00B5}" | "\u{03BC}" => Prefix::Micro,
        "m" => Prefix::Milli,
        "k" | "K" => Prefix::Kilo,
        "M" => Prefix::Mega,
        "G" => Prefix::Giga,
        "T" => Prefix::Tera,
        _ => return None,
    })
}

/// A quantity before its unit is settled.
struct Raw {
    number: Num,
    unit: RawUnit,
    span: Range<usize>,
}

enum RawUnit {
    /// No unit: a plain number, or a left end that takes the right one's.
    None,
    /// A prefix alone; `ohms` for `4k7`, which is a resistance when nothing says otherwise.
    Prefix {
        prefix: Prefix,
        ohms: bool,
    },
    Given(UnitExpr),
}

fn is_unit_char(c: char) -> bool {
    c.is_ascii_alphabetic() || "Ω\u{2126}\u{00B5}\u{03BC}°\u{2103}".contains(c)
}

fn is_superscript(c: char) -> bool {
    "⁻⁰¹²³⁴⁵⁶⁷⁸⁹".contains(c)
}

struct Parser<'a> {
    at: Cursor<'a>,
    units: &'a Registry,
    expect: Option<Dim>,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str, units: &'a Registry, expect: Option<Dim>) -> Result<Self, ValueError> {
        if text.len() > TEXT_BYTES_MAX {
            let what = "the length of the text";
            return Err(ValueError::at(limit(what), 0..text.len()));
        }
        Ok(Parser {
            at: Cursor::new(text),
            units,
            expect,
        })
    }

    /// The whole text of a value.
    fn value(&mut self) -> Result<Value, ValueError> {
        let (terms, first) = if self.at.take_keyword("typ") {
            (Vec::new(), None)
        } else {
            let (terms, first) = self.alternatives()?;
            (terms, Some(first))
        };
        let start = self.at.pos;
        let typ = if first.is_none() || self.at.take_keyword("typ") {
            let raw = self.raw_quantity()?;
            let span = raw.span.clone();
            Some((self.settle(raw, None)?, span))
        } else {
            None
        };
        if let (Some(first), Some((typ, span))) = (&first, &typ) {
            same_kind(first, &typ.unit).map_err(|kind| ValueError::at(kind, span.clone()))?;
        }
        let span = typ
            .as_ref()
            .map_or(start..self.at.pos, |(_, span)| span.clone());
        let conditions = self.conditions()?;
        self.at.end()?;
        // the ranges and the conditions are sound by now, so what is left is about the typical value
        let value = Value::build(terms, typ.map(|(typ, _)| typ), conditions)
            .map_err(|kind| ValueError::at(kind, span))?;
        let all = 0..self.at.text.len();
        if let Some(dim) = self.expect.filter(|dim| *dim != value.dim()) {
            let kind = ValueErrorKind::Mismatch {
                left: dim.to_string(),
                right: unit_name(value.unit()),
            };
            return Err(ValueError::at(kind, all));
        }
        check_length(&value).map_err(|kind| ValueError::at(kind, all))?;
        Ok(value)
    }

    /// Terms joined by `or`, and the unit of the first.
    fn alternatives(&mut self) -> Result<(Vec<Term>, UnitExpr), ValueError> {
        let (first, _) = self.term()?;
        let unit = first.main().unit.clone();
        let mut terms = vec![first];
        while self.at.take_keyword("or") {
            let (term, span) = self.term()?;
            same_kind(&unit, &term.main().unit).map_err(|kind| ValueError::at(kind, span))?;
            terms.push(term);
        }
        Ok((terms, unit))
    }

    /// One alternative with its span, checked to be an interval.
    fn term(&mut self) -> Result<(Term, Range<usize>), ValueError> {
        self.at.skip_space();
        let start = self.at.pos;
        let (term, blame) = if self.at.take(&["±", "+-", "+/-"]) {
            let (q, span) = self.magnitude()?;
            (Term::PlusMinus(q), span)
        } else if self.at.take(&[">=", "≥"]) {
            let (q, span) = self.settled()?;
            (Term::AtLeast(q), span)
        } else if self.at.take(&["<=", "≤"]) {
            let (q, span) = self.settled()?;
            (Term::AtMost(q), span)
        } else {
            self.quantity_term()?
        };
        term.interval()
            .map_err(|kind| ValueError::at(kind, blame))?;
        Ok((term, start..self.at.pos))
    }

    /// A term that starts with a quantity, and the span to blame when it is no interval.
    fn quantity_term(&mut self) -> Result<(Term, Range<usize>), ValueError> {
        let raw = self.raw_quantity()?;
        if self.at.take(&[".."]) {
            let (right, span) = self.settled()?;
            let start = raw.span.start;
            let left = self.settle(raw, Some(&right.unit))?;
            // a unit that differs is the right end's fault, a wrong order the whole range's
            let differs = same_kind(&left.unit, &right.unit).is_err();
            let blame = if differs { span } else { start..span.end };
            return Ok((Term::Range(left, right), blame));
        }
        let first = raw.span.clone();
        let nominal = self.settle(raw, None)?;
        self.at.skip_space();
        let start = self.at.pos;
        let (minus, plus) = if self.at.take(&["±", "+-", "+/-"]) {
            let (both, _) = self.magnitude()?;
            (both.clone(), both)
        } else if self.at.take(&["-", "\u{2212}"]) {
            let (minus, _) = self.magnitude()?;
            if !self.at.take(&["+"]) {
                return Err(self.at.expected("`+` and the upper tolerance"));
            }
            (minus, self.magnitude()?.0)
        } else if self.at.take(&["+"]) {
            let (plus, _) = self.magnitude()?;
            if !self.at.take(&["-", "\u{2212}"]) {
                return Err(self.at.expected("`-` and the lower tolerance"));
            }
            (self.magnitude()?.0, plus)
        } else {
            return Ok((Term::Single(nominal), first));
        };
        let term = Term::Tolerance {
            nominal,
            minus,
            plus,
        };
        Ok((term, start..self.at.pos))
    }

    /// A quantity after a sign of the notation, so it has none of its own.
    fn magnitude(&mut self) -> Result<(Written, Range<usize>), ValueError> {
        let (q, span) = self.settled()?;
        if self.at.text[span.clone()].starts_with(['-', '\u{2212}']) {
            return Err(syntax("a number without a sign", span));
        }
        Ok((q, span))
    }

    fn settled(&mut self) -> Result<(Written, Range<usize>), ValueError> {
        let raw = self.raw_quantity()?;
        let span = raw.span.clone();
        Ok((self.settle(raw, None)?, span))
    }

    /// Gives a quantity its unit; `right` is the right end's, for a left end without one.
    fn settle(&self, raw: Raw, right: Option<&UnitExpr>) -> Result<Written, ValueError> {
        let unit = match raw.unit {
            RawUnit::Given(unit) => unit,
            RawUnit::None => right.cloned().unwrap_or_else(UnitExpr::one),
            RawUnit::Prefix { prefix, ohms } => {
                let base = match (right, self.expect) {
                    (Some(right), _) => right
                        .as_unit()
                        .filter(|u| u.exp == 1 && u.base != BaseUnit::Ratio)
                        .map(|u| u.base.clone()),
                    (None, Some(dim)) => unit_of(dim),
                    (None, None) => ohms.then_some(BaseUnit::Ohm),
                };
                let base = base
                    .ok_or_else(|| ValueError::at(ValueErrorKind::MissingUnit, raw.span.clone()))?;
                Unit::new(prefix, base, 1).into()
            }
        };
        ExactUnit::of(&unit).map_err(|kind| ValueError::at(kind, raw.span))?;
        Ok(Written {
            number: raw.number,
            unit,
        })
    }

    fn raw_quantity(&mut self) -> Result<Raw, ValueError> {
        self.at.skip_space();
        let start = self.at.pos;
        let (number, point) = self.at.digits(true)?;
        let number_end = self.at.pos;
        let unit = match point {
            Some(PointLetter::Unit(unit)) => RawUnit::Given(unit.into()),
            Some(PointLetter::Prefix(prefix)) if !self.unit_follows() => {
                // `4k7` is a resistance; nobody writes `4u7` for one
                let ohms = matches!(
                    prefix,
                    Prefix::Kilo | Prefix::Mega | Prefix::Giga | Prefix::Tera
                );
                RawUnit::Prefix { prefix, ohms }
            }
            Some(PointLetter::Prefix(prefix)) => {
                let unit = self.unit(0)?;
                let span = start..self.at.pos;
                match unit.as_unit() {
                    Some(u) if takes_prefix(u) => {
                        RawUnit::Given(Unit::new(prefix, u.base.clone(), 1).into())
                    }
                    _ => return Err(syntax("one unit without a prefix", span)),
                }
            }
            None if !self.unit_follows() => RawUnit::None,
            None => match self.lone_prefix() {
                Some(prefix) => RawUnit::Prefix {
                    prefix,
                    ohms: false,
                },
                None => RawUnit::Given(self.unit(0)?),
            },
        };
        // without a unit the space after the number is not part of the quantity
        if matches!(unit, RawUnit::None) {
            self.at.pos = number_end;
        }
        Ok(Raw {
            number,
            unit,
            span: start..self.at.pos,
        })
    }

    /// Whether a unit comes next, and not a keyword.
    fn unit_follows(&self) -> bool {
        let rest = self.at.rest().trim_start();
        let word = Cursor::new(rest).word();
        rest.starts_with(|c| is_unit_char(c) || "%‰/(×".contains(c)) && !KEYWORDS.contains(&word)
    }

    /// Takes a prefix that stands alone. `m` and `T` are units too: they are prefixes only where the expected
    /// dimension is another one.
    fn lone_prefix(&mut self) -> Option<Prefix> {
        let start = self.at.pos;
        self.at.skip_space();
        let word = self
            .at
            .take_while(|c| is_unit_char(c) || c.is_ascii_digit());
        let alone = !self
            .at
            .rest()
            .starts_with(|c| is_superscript(c) || c == '^')
            && !self
                .at
                .rest()
                .trim_start()
                .starts_with(['*', '·', '\u{22C5}', '/']);
        let prefix = bare_prefix(word).filter(|_| alone);
        let is_unit = self.units.lookup(word).is_some_and(|u| {
            let dim = u.dim();
            self.expect.is_none_or(|expected| dim == Some(expected))
        });
        if prefix.is_none() || is_unit {
            self.at.pos = start;
            return None;
        }
        prefix
    }

    /// A unit expression, left associative; `/s` is one over a second.
    fn unit(&mut self, depth: usize) -> Result<UnitExpr, ValueError> {
        let mut unit = if self.at.take(&["/"]) {
            UnitExpr::one() / self.operand(depth)?
        } else {
            self.operand(depth)?
        };
        loop {
            if self.at.take(&["*", "·", "\u{22C5}"]) {
                unit = unit * self.operand(depth)?;
            } else if self.at.take(&["/"]) {
                unit = unit / self.operand(depth)?;
            } else {
                return Ok(unit);
            }
        }
    }

    fn operand(&mut self, depth: usize) -> Result<UnitExpr, ValueError> {
        self.at.skip_space();
        let start = self.at.pos;
        if !self.at.take_here(&["("]) {
            return self.unit_word().map(UnitExpr::from);
        }
        if depth >= UNIT_DEPTH_MAX {
            let what = "the depth of parentheses in a unit";
            return Err(ValueError::at(limit(what), start..self.at.pos));
        }
        let inner = self.unit(depth + 1)?;
        if !self.at.take(&[")"]) {
            return Err(self.at.expected("`)`"));
        }
        let exp_start = self.at.pos;
        let exponent = self.take_exponent()?;
        if exponent.is_empty() {
            return Ok(inner);
        }
        // the unit parser reads the exponent, on a unit that stands in for the group
        let one = self.parse_word(&format!("m{exponent}"), exp_start..self.at.pos)?;
        Ok(inner.pow(one.exp))
    }

    /// The text of an exponent: `^-2`, `⁻²`, or nothing.
    fn take_exponent(&mut self) -> Result<&'a str, ValueError> {
        let start = self.at.pos;
        if self.at.take_here(&["^"]) {
            self.at.take_here(&["-", "\u{2212}"]);
            if self.at.take_while(|c| c.is_ascii_digit()).is_empty() {
                return Err(self.at.expected("a whole exponent"));
            }
        } else {
            self.at.take_while(is_superscript);
        }
        Ok(&self.at.text[start..self.at.pos])
    }

    /// One unit with its prefix and exponent.
    fn unit_word(&mut self) -> Result<Unit, ValueError> {
        let start = self.at.pos;
        if self.at.take_here(&["×10"]) {
            return self.power_of_ten(start);
        }
        if !self.at.take_here(&["%", "‰"]) {
            if !self.at.peek().is_some_and(is_unit_char) {
                return Err(self.at.expected("a unit"));
            }
            self.at
                .take_while(|c| is_unit_char(c) || c.is_ascii_digit());
        }
        let word = &self.at.text[start..self.at.pos];
        let exponent = self.take_exponent()?;
        let span = start..self.at.pos;
        let unit = self.parse_word(&format!("{word}{exponent}"), span.clone())?;
        if !matches!(unit.base, BaseUnit::Unknown(_)) {
            return Ok(unit);
        }
        for (ascii, symbol) in ASCII_UNITS {
            if let Some(prefix) = word.strip_suffix(ascii) {
                let text = format!("{prefix}{symbol}{exponent}");
                let unit = self.parse_word(&text, span.clone())?;
                if !matches!(unit.base, BaseUnit::Unknown(_)) {
                    return Ok(unit);
                }
            }
        }
        let word = word.to_string();
        let span = start..start + word.len();
        Err(ValueError::at(ValueErrorKind::UnknownUnit { word }, span))
    }

    /// `×10⁻⁹`, a ratio whose prefix has no sign of its own.
    fn power_of_ten(&mut self, start: usize) -> Result<Unit, ValueError> {
        let exponent = self.at.take_while(is_superscript);
        let span = start..self.at.pos;
        let exp = self.parse_word(&format!("m{exponent}"), span.clone())?.exp;
        let prefix = Prefix::from_exp10(exp).filter(|p| *p != Prefix::Unit);
        let prefix = prefix.ok_or_else(|| syntax("a power of ten with a prefix", span))?;
        let mut unit = Unit::new(prefix, BaseUnit::Ratio, 1);
        if self.at.peek() == Some('^') {
            let start = self.at.pos;
            let exponent = self.take_exponent()?;
            unit.exp = self
                .parse_word(&format!("m{exponent}"), start..self.at.pos)?
                .exp;
        }
        Ok(unit)
    }

    /// Reads one unit word with its exponent through the registry's own parser.
    fn parse_word(&self, text: &str, span: Range<usize>) -> Result<Unit, ValueError> {
        let bad = |reason: String| {
            let unit = self.at.text[span.clone()].to_string();
            ValueError::at(ValueErrorKind::BadUnit { unit, reason }, span.clone())
        };
        let unit = self
            .units
            .parse_unit(text)
            .map_err(|e| bad(e.to_string()))?;
        unit.as_unit()
            .cloned()
            .ok_or_else(|| bad("not a single unit".into()))
    }

    /// `at` conditions, then `when` conditions, each separated by commas.
    fn conditions(&mut self) -> Result<Vec<Condition>, ValueError> {
        let mut all: Vec<Condition> = Vec::new();
        for (keyword, is_state) in [("at", false), ("when", true)] {
            if !self.at.take_keyword(keyword) {
                continue;
            }
            loop {
                self.at.skip_space();
                let start = self.at.pos;
                let condition = if is_state {
                    self.state()?
                } else {
                    self.at_condition()?
                };
                if all.iter().any(|c| c.key() == condition.key()) {
                    let name = condition.name().to_string();
                    let kind = ValueErrorKind::DuplicateCondition { name };
                    return Err(ValueError::at(kind, start..self.at.pos));
                }
                all.push(condition);
                if !self.at.take(&[","]) {
                    break;
                }
            }
        }
        Ok(all)
    }

    /// `NAME = value` or `NAME in value`.
    fn at_condition(&mut self) -> Result<Condition, ValueError> {
        let name = self.at.name()?;
        let equals = self.at.take(&["="]);
        if !equals && !self.at.take_keyword("in") {
            return Err(self.at.expected("`=` or `in`"));
        }
        // the expected dimension is the value's, not the condition's
        let expect = self.expect.take();
        let start = self.at.pos;
        let terms = self.alternatives();
        self.expect = expect;
        let value = Value::build(terms?.0, None, Vec::new())
            .map_err(|kind| ValueError::at(kind, start..self.at.pos))?;
        Ok(if equals {
            Condition::Equals { name, value }
        } else {
            Condition::In { name, value }
        })
    }

    /// `AXIS = STATE` or `STATE`.
    fn state(&mut self) -> Result<Condition, ValueError> {
        let first = self.at.name()?;
        Ok(if self.at.take(&["="]) {
            Condition::When {
                axis: Some(first),
                state: self.at.name()?,
            }
        } else {
            Condition::When {
                axis: None,
                state: first,
            }
        })
    }

    /// `{0402, 0603}`, after the brace.
    fn choices(&mut self) -> Result<Choices, ValueError> {
        let mut words = Vec::new();
        self.at.skip_space();
        let start = self.at.pos;
        loop {
            self.at.skip_space();
            let word = self.at.take_while(is_choice_char);
            if word.is_empty() {
                return Err(self.at.expected("a word"));
            }
            words.push(word.to_string());
            if !self.at.take(&[","]) {
                break;
            }
        }
        let span = start..self.at.pos;
        if !self.at.take(&["}"]) {
            return Err(self.at.expected("`,` or `}`"));
        }
        self.at.end()?;
        let bools = words.iter().filter_map(|w| w.parse::<bool>().ok());
        let bools: Vec<bool> = bools.collect();
        if bools.is_empty() {
            Choices::from_words(words)
        } else if bools.len() == words.len() {
            Choices::from_bools(bools)
        } else {
            return Err(syntax("either words or booleans", span));
        }
        .map_err(|e| ValueError::at(e.kind().clone(), span))
    }
}

/// Whether a unit can take the prefix that stood as the decimal point.
fn takes_prefix(unit: &Unit) -> bool {
    unit.prefix == Prefix::Unit && unit.exp == 1 && unit.base != BaseUnit::Ratio
}

/// Fails when the canonical text would be too long to read back.
pub(super) fn check_length(value: &Value) -> Result<(), ValueErrorKind> {
    if value.to_string().len() > TEXT_BYTES_MAX {
        return Err(limit("the length of the text"));
    }
    Ok(())
}

pub(super) fn value(
    text: &str,
    units: &Registry,
    expect: Option<Dim>,
) -> Result<Value, ValueError> {
    Parser::new(text, units, expect)?.value()
}

pub(super) fn condition(text: &str, units: &Registry) -> Result<Condition, ValueError> {
    let mut parser = Parser::new(text, units, None)?;
    let condition = if parser.at.take_keyword("when") {
        parser.state()?
    } else {
        parser.at.take_keyword("at");
        parser.at_condition()?
    };
    parser.at.end()?;
    Ok(condition)
}

pub(super) fn datum(text: &str, units: &Registry) -> Result<Datum, ValueError> {
    let mut parser = Parser::new(text, units, None)?;
    if parser.at.take(&["{"]) {
        parser.choices().map(Datum::Choices)
    } else {
        parser.value().map(Datum::Value)
    }
}
