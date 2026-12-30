//! Exact numbers, and their decimal text.

use super::{ValueError, ValueErrorKind};
use dashu_int::{IBig, Sign, UBig};
use dashu_ratio::RBig;
use std::cmp::Ordering;
use std::fmt::{self, Display, Formatter};
use std::ops::{Add, Mul, Neg, Sub};

/// The most significant digits a number in a text may have.
pub const NUMBER_DIGITS_MAX: usize = 64;
/// The largest power of ten, up or down, a number in a text may reach.
pub const NUMBER_EXPONENT_MAX: i64 = 64;
/// The largest exponent, up or down, of a whole power.
pub const EXPONENT_MAX: u32 = 1024;

/// Decimal text without an exponent is written for a decimal point from here ...
const PLAIN_POINT_MIN: i64 = -8;
/// ... to here, counted in digits from the first one.
const PLAIN_POINT_MAX: i64 = 21;

/// A number that is exact. Further kinds (symbolic factors, proven bounds) join with the functions that need them.
///
/// `==` and the hash compare the number itself: `0.5` is `1/2`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Num {
    /// A rational on big integers: every decimal text, prefix, SI scale and percentage.
    Exact(RBig),
}

/// A number as text: exact where a finite decimal exists, else the nearest `f64`, marked as rounded.
#[derive(Debug, Clone, PartialEq)]
pub enum Decimal {
    /// All digits, with `-` for minus: `0.0047`, `1.5e-30`.
    Exact(String),
    /// No finite decimal exists (1/3): the nearest `f64`.
    Rounded(f64),
}

/// The digits; a rounded number starts with `≈`.
impl Display for Decimal {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Decimal::Exact(text) => f.write_str(text),
            Decimal::Rounded(x) => write!(f, "≈{x}"),
        }
    }
}

impl Num {
    /// Reads decimal text: `4.7`, `-1.5e3`, with `−` or `-` for minus.
    pub fn parse(text: &str) -> Result<Num, ValueError> {
        let mut cursor = super::parse::Cursor::new(text);
        let number = cursor.number()?;
        cursor.end()?;
        Ok(number)
    }

    /// The exact decimal text, or a rounded `f64` that says so.
    pub fn to_decimal(&self) -> Decimal {
        match digits(self.exact()) {
            Some(d) => Decimal::Exact(d.text()),
            None => Decimal::Rounded(self.to_f64()),
        }
    }

    /// The nearest `f64`.
    pub fn to_f64(&self) -> f64 {
        self.exact().to_f64().value()
    }

    /// The quotient, `None` for a division by zero.
    pub fn checked_div(&self, by: &Num) -> Option<Num> {
        let by = by.exact();
        (!by.is_zero()).then(|| Num::Exact(self.exact() / by))
    }

    /// A whole power; 0 to the power of 0 is 1.
    ///
    /// Fails for zero to a negative power and for an exponent beyond [EXPONENT_MAX].
    pub fn powi(&self, exponent: i32) -> Result<Num, ValueError> {
        let n = exponent.unsigned_abs();
        if n > EXPONENT_MAX {
            return Err(ValueErrorKind::Limit {
                what: "an exponent",
            }
            .into());
        }
        let power = Num::Exact(self.exact().pow(n as isize));
        if exponent >= 0 {
            return Ok(power);
        }
        Num::from(1)
            .checked_div(&power)
            .ok_or_else(|| ValueErrorKind::DivisionByZero.into())
    }

    pub(crate) fn exact(&self) -> &RBig {
        let Num::Exact(x) = self;
        x
    }

    pub(crate) fn order(&self, other: &Num) -> Ordering {
        self.exact().cmp(other.exact())
    }

    pub(crate) fn is_negative(&self) -> bool {
        self.exact().sign() == Sign::Negative
    }

    pub(crate) fn abs(&self) -> Num {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }

    /// `digits · 10^exp`, `None` beyond the limits of a number in a text.
    pub(crate) fn from_digits(negative: bool, digits: &str, exp: i64) -> Option<Num> {
        let digits = digits.trim_start_matches('0');
        let significant = digits.trim_end_matches('0');
        if significant.is_empty() {
            return Some(Num::from(0));
        }
        let exp = exp.checked_add((digits.len() - significant.len()) as i64)?;
        let first = exp.checked_add(significant.len() as i64 - 1)?;
        if significant.len() > NUMBER_DIGITS_MAX || first.abs() > NUMBER_EXPONENT_MAX {
            return None;
        }
        let magnitude: UBig = significant.parse().ok()?;
        let sign = if negative {
            Sign::Negative
        } else {
            Sign::Positive
        };
        let whole = RBig::from(IBig::from_parts(sign, magnitude));
        Some(Num::Exact(whole * power_of_ten(exp)))
    }

    /// Whether the number can stand in a text as it is.
    pub(crate) fn fits_text(&self) -> bool {
        digits(self.exact()).is_some_and(|d| {
            d.digits.len() <= NUMBER_DIGITS_MAX && (d.point - 1).abs() <= NUMBER_EXPONENT_MAX
        })
    }

    /// Cut to `count` significant digits (at least one), down or up.
    pub(crate) fn round(&self, count: u32, up: bool) -> Num {
        let x = self.exact();
        if x.is_zero() {
            return self.clone();
        }
        let len = |n: String| n.trim_start_matches('-').len() as i64;
        let mut exp = len(x.numerator().to_string()) - len(x.denominator().to_string());
        if *self.abs().exact() < power_of_ten(exp) {
            exp -= 1;
        }
        let scale = power_of_ten(i64::from(count.max(1)) - 1 - exp);
        let scaled = x * &scale;
        let whole = if up { scaled.ceil() } else { scaled.floor() };
        Num::Exact(RBig::from(whole) / scale)
    }
}

/// The exact decimal text, else `≈` and the nearest `f64`.
impl Display for Num {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_decimal())
    }
}

impl From<i64> for Num {
    fn from(n: i64) -> Self {
        Num::Exact(RBig::from(n))
    }
}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.order(other))
    }
}

impl Add for &Num {
    type Output = Num;

    fn add(self, other: &Num) -> Num {
        Num::Exact(self.exact() + other.exact())
    }
}

impl Sub for &Num {
    type Output = Num;

    fn sub(self, other: &Num) -> Num {
        Num::Exact(self.exact() - other.exact())
    }
}

impl Mul for &Num {
    type Output = Num;

    fn mul(self, other: &Num) -> Num {
        Num::Exact(self.exact() * other.exact())
    }
}

impl Neg for &Num {
    type Output = Num;

    fn neg(self) -> Num {
        Num::Exact(-self.exact())
    }
}

/// `10^exp`, exact.
pub(super) fn power_of_ten(exp: i64) -> RBig {
    let power = UBig::from(10u8).pow(exp.unsigned_abs() as usize);
    if exp < 0 {
        RBig::from_parts(IBig::ONE, power)
    } else {
        RBig::from(power)
    }
}

/// A finite decimal: its significant digits and the place of the decimal point, counted from the first digit.
struct Digits {
    negative: bool,
    digits: String,
    point: i64,
}

/// The digits of a finite decimal, `None` when the denominator has a factor other than 2 and 5.
fn digits(x: &RBig) -> Option<Digits> {
    let mut rest = x.denominator().clone();
    let twos = rest.trailing_zeros().unwrap_or(0);
    rest >>= twos;
    let five = UBig::from(5u8);
    let mut fives = 0;
    while !rest.is_one() {
        if !(&rest % &five).is_zero() {
            return None;
        }
        rest /= &five;
        fives += 1;
    }
    let places = twos.max(fives);
    let whole = (x * power_of_ten(places as i64)).numerator().to_string();
    let (negative, all) = match whole.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, whole.as_str()),
    };
    let point = all.len() as i64 - places as i64;
    let significant = all.trim_end_matches('0');
    if significant.is_empty() {
        return Some(Digits {
            negative: false,
            digits: "0".into(),
            point: 1,
        });
    }
    Some(Digits {
        negative,
        digits: significant.into(),
        point,
    })
}

impl Digits {
    fn text(&self) -> String {
        let sign = if self.negative { "-" } else { "" };
        let (digits, len) = (&self.digits, self.digits.len() as i64);
        if !(PLAIN_POINT_MIN..=PLAIN_POINT_MAX).contains(&self.point) {
            let (first, rest) = digits.split_at(1);
            let dot = if rest.is_empty() { "" } else { "." };
            return format!("{sign}{first}{dot}{rest}e{}", self.point - 1);
        }
        if self.point <= 0 {
            let zeros = "0".repeat(self.point.unsigned_abs() as usize);
            format!("{sign}0.{zeros}{digits}")
        } else if self.point >= len {
            let zeros = "0".repeat((self.point - len) as usize);
            format!("{sign}{digits}{zeros}")
        } else {
            let (whole, fraction) = digits.split_at(self.point as usize);
            format!("{sign}{whole}.{fraction}")
        }
    }
}
