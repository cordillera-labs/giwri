//! Exact count comparisons shared by cohort validation and execution.

use std::cmp::Ordering;

/// A count, a rational fraction, or an exact decimal percentage of full membership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountThreshold(Threshold);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Threshold {
    Count(u64),
    Fraction {
        numerator: u64,
        denominator: u64,
    },
    Percent {
        digits: String,
        fractional_digits: usize,
    },
}

impl CountThreshold {
    #[must_use]
    pub const fn count(value: u64) -> Self {
        Self(Threshold::Count(value))
    }

    /// A rational fraction of full membership; a zero denominator is invalid.
    #[must_use]
    pub const fn fraction(numerator: u64, denominator: u64) -> Option<Self> {
        if denominator == 0 {
            None
        } else {
            Some(Self(Threshold::Fraction {
                numerator,
                denominator,
            }))
        }
    }

    /// An arbitrary-precision decimal percentage, including its `%` suffix.
    #[must_use]
    pub fn percentage(text: &str) -> Option<Self> {
        let percent = text.strip_suffix('%')?;
        let (whole, fraction) = percent.split_once('.').unwrap_or((percent, ""));
        if whole.is_empty()
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || (percent.contains('.') && fraction.is_empty())
        {
            return None;
        }
        let fraction = fraction.trim_end_matches('0');
        let digits = format!("{whole}{fraction}");
        Some(Self(Threshold::Percent {
            digits,
            fractional_digits: fraction.len(),
        }))
    }

    /// Whether the count meets or exceeds the threshold. A fraction or
    /// percentage of membership also implies at least one member, so it never
    /// holds for an empty cohort.
    #[must_use]
    pub fn at_least(&self, count: u64, membership: u64) -> bool {
        (membership > 0 || matches!(self.0, Threshold::Count(_)))
            && self.compare(count, membership) != Ordering::Less
    }

    /// Whether the threshold is zero: `0`, `0/d`, or `"0%"`.
    #[must_use]
    pub fn is_zero(&self) -> bool {
        match &self.0 {
            Threshold::Count(value) => *value == 0,
            Threshold::Fraction { numerator, .. } => *numerator == 0,
            Threshold::Percent { digits, .. } => digits.bytes().all(|digit| digit == b'0'),
        }
    }

    /// The exact complement of [`Self::at_least`], including empty cohorts.
    #[must_use]
    pub fn fewer_than(&self, count: u64, membership: u64) -> bool {
        !self.at_least(count, membership)
    }

    /// Whether the count strictly exceeds the threshold, for fail-fast tolerance.
    #[must_use]
    pub fn exceeded(&self, count: u64, membership: u64) -> bool {
        self.compare(count, membership) == Ordering::Greater
    }

    fn compare(&self, count: u64, membership: u64) -> Ordering {
        match &self.0 {
            Threshold::Count(value) => count.cmp(value),
            Threshold::Fraction {
                numerator,
                denominator,
            } => (u128::from(count) * u128::from(*denominator))
                .cmp(&(u128::from(membership) * u128::from(*numerator))),
            Threshold::Percent {
                digits,
                fractional_digits,
            } => {
                let mut left = (u128::from(count) * 100).to_string();
                left.extend(std::iter::repeat_n('0', *fractional_digits));
                let right = multiply_decimal(digits, membership);
                compare_decimal(&left, &right)
            }
        }
    }
}

fn multiply_decimal(digits: &str, factor: u64) -> String {
    let mut carry = 0_u128;
    let mut reversed = Vec::with_capacity(digits.len() + 20);
    for digit in digits.bytes().rev() {
        let product = u128::from(digit - b'0') * u128::from(factor) + carry;
        reversed.push(b'0' + u8::try_from(product % 10).expect("decimal digit"));
        carry = product / 10;
    }
    while carry != 0 {
        reversed.push(b'0' + u8::try_from(carry % 10).expect("decimal digit"));
        carry /= 10;
    }
    reversed.reverse();
    String::from_utf8(reversed).expect("decimal digits are UTF-8")
}

fn compare_decimal(left: &str, right: &str) -> Ordering {
    let left = left.trim_start_matches('0');
    let right = right.trim_start_matches('0');
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}
