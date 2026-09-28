//! The authored duration grammar, which `runtime.timeout` is the first and so
//! far only user of.
//!
//! `docs/authored-surface-schema.md` carried `timeout` as uninterpreted text
//! while the grammar was unsettled. Leaving it uninterpreted stopped being
//! tenable the moment a Waking had to run under a wall-clock ceiling: an
//! executor that guessed at `"15m"` would be inventing authored meaning at
//! runtime, and two executors could guess differently. The grammar is therefore
//! settled here, at parse time, where every other authored vocabulary is
//! settled and where a rejection can still name the key that failed.
//!
//! # The grammar
//!
//! ```text
//! duration := count unit
//! count    := "1" .. "9" digit*        one or more ASCII digits, no leading zero
//! unit     := "s" | "m" | "h"
//! ```
//!
//! Deliberately minimal, and deliberately closed. There is no whitespace, no
//! sign, no fraction, no compound `1h30m`, no bare number, and no unit beyond
//! the three. Each of those is a decision a later schema version may take
//! additively; none can be taken by an implementation that merely accepts more
//! than it documents.
//!
//! # One authoring per duration
//!
//! A leading zero is rejected and a zero count is rejected, so the accepted text
//! and [`AuthoredDuration`]'s own rendering are byte-identical. That is what
//! lets the normalized record — which digests the authored document — state the
//! duration rather than a copy of the raw string, without the two identities
//! ever being able to disagree. `05m` and `5m` are not two spellings of one
//! duration here; the first is simply not a duration.
//!
//! A zero ceiling is refused rather than accepted and clamped: the sandbox
//! boundary already refuses a zero wall-clock ceiling as an unrealizable
//! specification, and an author who wrote one meant something the surface does
//! not offer.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

/// The closed unit vocabulary an authored duration is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DurationUnit {
    Seconds,
    Minutes,
    Hours,
}

impl DurationUnit {
    /// Every unit, coarsest last, in the order the grammar states them.
    pub const ALL: [Self; 3] = [Self::Seconds, Self::Minutes, Self::Hours];

    /// The authored suffix this unit is written as, and the spelling every
    /// canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Seconds => "s",
            Self::Minutes => "m",
            Self::Hours => "h",
        }
    }

    /// The unit an authored suffix names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.keyword() == value)
    }

    /// How many seconds one of this unit is.
    #[must_use]
    pub const fn seconds(self) -> u64 {
        match self {
            Self::Seconds => 1,
            Self::Minutes => 60,
            Self::Hours => 3_600,
        }
    }
}

impl fmt::Display for DurationUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Why an authored duration is not one.
///
/// Each variant names the one thing that was wrong, because "invalid duration"
/// sends an author to re-read a grammar rather than to fix a character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthoredDurationError {
    /// The text is empty.
    Empty,
    /// The text carries a count but no unit suffix.
    MissingUnit,
    /// The suffix is not one of the three units.
    UnknownUnit(String),
    /// The text carries a unit but no count before it.
    MissingCount,
    /// The count holds something that is not an ASCII digit.
    MalformedCount(String),
    /// The count is written with a leading zero, which would give one duration
    /// two authorings.
    LeadingZero(String),
    /// The count is zero. A ceiling of no time is not a ceiling.
    ZeroCount,
    /// The duration does not fit the seconds this build can represent.
    Unrepresentable(String),
}

impl fmt::Display for AuthoredDurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("duration must not be empty"),
            Self::MissingUnit => f.write_str(
                "duration must end in a unit; the grammar is a positive count followed by \
                 's', 'm', or 'h'",
            ),
            Self::UnknownUnit(unit) => write!(
                f,
                "'{unit}' is not a duration unit; expected one of \"s\", \"m\", \"h\""
            ),
            Self::MissingCount => f.write_str("duration must state a count before its unit"),
            Self::MalformedCount(count) => write!(
                f,
                "'{count}' is not a count; a duration count is one or more ASCII digits"
            ),
            Self::LeadingZero(count) => write!(
                f,
                "'{count}' is written with a leading zero, which would give one duration two \
                 authorings"
            ),
            Self::ZeroCount => f.write_str(
                "duration must be positive; a ceiling of no time is \
                 not a ceiling",
            ),
            Self::Unrepresentable(text) => {
                write!(
                    f,
                    "'{text}' is longer than this build can represent in seconds"
                )
            }
        }
    }
}

impl std::error::Error for AuthoredDurationError {}

/// One authored duration: a positive count of one closed unit.
///
/// The count and the unit are both kept rather than being collapsed into
/// seconds, because the authored surface is what a normalized record digests
/// and `60s` and `1m` are two authorings a definition identity must be able to
/// tell apart. [`AuthoredDuration::to_duration`] is where the collapse happens,
/// at the one boundary that wants a ceiling rather than a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AuthoredDuration {
    count: u64,
    unit: DurationUnit,
}

impl AuthoredDuration {
    /// The duration `text` authors.
    ///
    /// # Errors
    ///
    /// Returns the [`AuthoredDurationError`] naming the one thing that was
    /// wrong with `text`.
    pub fn parse(text: &str) -> Result<Self, AuthoredDurationError> {
        if text.is_empty() {
            return Err(AuthoredDurationError::Empty);
        }
        // The unit is the final character, so a multi-byte final character is
        // reported as the unknown unit it is rather than split mid-codepoint.
        let boundary = text
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index);
        let (count, unit) = text.split_at(boundary);
        let Some(unit) = DurationUnit::from_keyword(unit) else {
            if unit.chars().all(|character| character.is_ascii_digit()) {
                return Err(AuthoredDurationError::MissingUnit);
            }
            return Err(AuthoredDurationError::UnknownUnit(unit.to_owned()));
        };

        if count.is_empty() {
            return Err(AuthoredDurationError::MissingCount);
        }
        if !count.chars().all(|character| character.is_ascii_digit()) {
            return Err(AuthoredDurationError::MalformedCount(count.to_owned()));
        }
        if count.starts_with('0') && count.len() > 1 {
            return Err(AuthoredDurationError::LeadingZero(count.to_owned()));
        }

        let count: u64 = count
            .parse()
            .map_err(|_| AuthoredDurationError::Unrepresentable(text.to_owned()))?;
        if count == 0 {
            return Err(AuthoredDurationError::ZeroCount);
        }
        // The seconds are computed here, at the one place a rejection can still
        // name the authored text, so no later caller has to decide what an
        // unrepresentable ceiling means.
        count
            .checked_mul(unit.seconds())
            .ok_or_else(|| AuthoredDurationError::Unrepresentable(text.to_owned()))?;

        Ok(Self { count, unit })
    }

    /// How many of the unit were authored.
    #[must_use]
    pub const fn count(self) -> u64 {
        self.count
    }

    /// Which unit was authored.
    #[must_use]
    pub const fn unit(self) -> DurationUnit {
        self.unit
    }

    /// This duration in seconds.
    ///
    /// Total rather than fallible: [`Self::parse`] is the only constructor and
    /// it already refused every count whose seconds overflow.
    #[must_use]
    pub const fn seconds(self) -> u64 {
        self.count.saturating_mul(self.unit.seconds())
    }

    /// This duration as a wall-clock ceiling.
    #[must_use]
    pub const fn to_duration(self) -> Duration {
        Duration::from_secs(self.seconds())
    }
}

impl fmt::Display for AuthoredDuration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.count, self.unit.keyword())
    }
}

impl FromStr for AuthoredDuration {
    type Err = AuthoredDurationError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unit_round_trips_its_authored_suffix_and_its_seconds() {
        let cases = [
            (DurationUnit::Seconds, "s", 1),
            (DurationUnit::Minutes, "m", 60),
            (DurationUnit::Hours, "h", 3_600),
        ];
        assert_eq!(cases.len(), DurationUnit::ALL.len());
        for (unit, keyword, seconds) in cases {
            assert!(DurationUnit::ALL.contains(&unit));
            assert_eq!(unit.keyword(), keyword);
            assert_eq!(unit.to_string(), keyword);
            assert_eq!(unit.seconds(), seconds);
            assert_eq!(DurationUnit::from_keyword(keyword), Some(unit));
        }
        assert_eq!(DurationUnit::from_keyword("d"), None);
        assert_eq!(DurationUnit::from_keyword(""), None);
        assert!(DurationUnit::Seconds < DurationUnit::Hours);
        assert!(format!("{:?}", DurationUnit::Minutes).contains("Minutes"));
    }

    #[test]
    fn an_authored_duration_is_a_positive_count_of_one_unit() {
        let quarter_hour = AuthoredDuration::parse("15m").unwrap();
        assert_eq!(quarter_hour.count(), 15);
        assert_eq!(quarter_hour.unit(), DurationUnit::Minutes);
        assert_eq!(quarter_hour.seconds(), 900);
        assert_eq!(quarter_hour.to_duration(), Duration::from_secs(900));

        assert_eq!(AuthoredDuration::parse("1s").unwrap().seconds(), 1);
        assert_eq!(AuthoredDuration::parse("2h").unwrap().seconds(), 7_200);
        assert_eq!(
            AuthoredDuration::from_str("30s").unwrap(),
            AuthoredDuration::parse("30s").unwrap()
        );
        assert!(format!("{quarter_hour:?}").contains("AuthoredDuration"));
    }

    /// The authoring survives the parse rather than being collapsed into
    /// seconds, so a definition identity can still tell `60s` from `1m`.
    #[test]
    fn equal_seconds_written_in_different_units_stay_distinct() {
        let seconds = AuthoredDuration::parse("60s").unwrap();
        let minute = AuthoredDuration::parse("1m").unwrap();

        assert_eq!(seconds.seconds(), minute.seconds());
        assert_ne!(seconds, minute);
        assert_eq!(seconds.to_string(), "60s");
        assert_eq!(minute.to_string(), "1m");
    }

    /// Rendering is byte-identical to the accepted text, which is what lets a
    /// normalized record state the duration instead of the raw string.
    #[test]
    fn rendering_reproduces_the_accepted_text_exactly() {
        for text in ["1s", "9m", "10h", "15m", "3600s", "1000000h"] {
            let parsed = AuthoredDuration::parse(text).unwrap();
            assert_eq!(parsed.to_string(), text, "for {text}");
            assert_eq!(AuthoredDuration::parse(&parsed.to_string()), Ok(parsed));
        }
    }

    #[test]
    fn every_way_of_not_being_a_duration_is_named_individually() {
        let cases = [
            ("", AuthoredDurationError::Empty),
            ("15", AuthoredDurationError::MissingUnit),
            ("0", AuthoredDurationError::MissingUnit),
            ("15d", AuthoredDurationError::UnknownUnit("d".to_owned())),
            (
                "15 m",
                AuthoredDurationError::MalformedCount("15 ".to_owned()),
            ),
            ("m", AuthoredDurationError::MissingCount),
            ("s", AuthoredDurationError::MissingCount),
            (
                "1.5m",
                AuthoredDurationError::MalformedCount("1.5".to_owned()),
            ),
            (
                "-5m",
                AuthoredDurationError::MalformedCount("-5".to_owned()),
            ),
            (
                "1h30m",
                AuthoredDurationError::MalformedCount("1h30".to_owned()),
            ),
            ("05m", AuthoredDurationError::LeadingZero("05".to_owned())),
            ("0m", AuthoredDurationError::ZeroCount),
            ("0s", AuthoredDurationError::ZeroCount),
            (
                "99999999999999999999s",
                AuthoredDurationError::Unrepresentable("99999999999999999999s".to_owned()),
            ),
            (
                "9223372036854775807h",
                AuthoredDurationError::Unrepresentable("9223372036854775807h".to_owned()),
            ),
        ];

        for (text, expected) in cases {
            assert_eq!(AuthoredDuration::parse(text), Err(expected), "for {text:?}");
        }
    }

    /// A multi-byte final character is reported as the unit it is not, rather
    /// than splitting the text mid-codepoint.
    #[test]
    fn a_multibyte_suffix_is_an_unknown_unit_rather_than_a_panic() {
        assert_eq!(
            AuthoredDuration::parse("15\u{2603}"),
            Err(AuthoredDurationError::UnknownUnit("\u{2603}".to_owned()))
        );
        assert_eq!(
            AuthoredDuration::parse("\u{2603}"),
            Err(AuthoredDurationError::UnknownUnit("\u{2603}".to_owned()))
        );
    }

    #[test]
    fn every_duration_rejection_has_a_stable_message() {
        let cases = [
            (AuthoredDurationError::Empty, "duration must not be empty"),
            (
                AuthoredDurationError::MissingUnit,
                "duration must end in a unit; the grammar is a positive count followed by 's', \
                 'm', or 'h'",
            ),
            (
                AuthoredDurationError::UnknownUnit("d".to_owned()),
                "'d' is not a duration unit; expected one of \"s\", \"m\", \"h\"",
            ),
            (
                AuthoredDurationError::MissingCount,
                "duration must state a count before its unit",
            ),
            (
                AuthoredDurationError::MalformedCount("1.5".to_owned()),
                "'1.5' is not a count; a duration count is one or more ASCII digits",
            ),
            (
                AuthoredDurationError::LeadingZero("05".to_owned()),
                "'05' is written with a leading zero, which would give one duration two authorings",
            ),
            (
                AuthoredDurationError::ZeroCount,
                "duration must be positive; a ceiling of no time is not a ceiling",
            ),
            (
                AuthoredDurationError::Unrepresentable("9999h".to_owned()),
                "'9999h' is longer than this build can represent in seconds",
            ),
        ];

        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
    }
}
