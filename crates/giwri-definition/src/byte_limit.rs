//! The authored byte-count grammar, which a stream slot's `limit` is the first
//! and so far only user of.
//!
//! A stream slot names a semantic value assembled from bytes the payload
//! writes, and a value assembled from an unbounded stream is not a value: it is
//! a promise to consume whatever a payload chooses to produce. So the slot
//! contract carries a finite ceiling, and the ceiling is settled here, at parse
//! time, for the same reason [`crate::AuthoredDuration`] settles `"15m"` there:
//! an executor that interpreted `"64MiB"` at run time would be deciding
//! authored meaning, and two executors could decide differently.
//!
//! # The grammar
//!
//! ```text
//! limit := count unit
//! count := "1" .. "9" digit*        one or more ASCII digits, no leading zero
//! unit  := "B" | "KiB" | "MiB" | "GiB"
//! ```
//!
//! Deliberately minimal and deliberately closed. There is no whitespace, no
//! sign, no fraction, no compound `1MiB512KiB`, no bare number, and no decimal
//! `kB` / `MB` beside the binary units — a surface offering both would make
//! `1MB` a question rather than a ceiling. Each of those is a decision a later
//! schema version may take additively; none can be taken by an implementation
//! that merely accepts more than it documents.
//!
//! # A separate scanner, on purpose
//!
//! [`crate::AuthoredDuration`] splits its text at the final character, because
//! every duration unit is one character. A byte unit is one or three, so this
//! scans the digits forward and takes the remainder as the unit. Sharing one
//! scanner would mean a unit-length parameter threaded through a routine whose
//! two callers each know their own answer, which is a generalization neither of
//! them asked for.
//!
//! # One authoring per ceiling
//!
//! A leading zero and a zero count are both rejected, so the accepted text and
//! [`ByteLimit`]'s own rendering are byte-identical. That is what lets the
//! normalized record — which digests the authored document — state the ceiling
//! rather than a copy of the raw string, without the two identities ever being
//! able to disagree. `1024B` and `1KiB` are the same ceiling and remain two
//! authorings, exactly as `60s` and `1m` do.

use std::fmt;
use std::str::FromStr;

/// The closed unit vocabulary an authored byte count is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ByteUnit {
    Bytes,
    Kibibytes,
    Mebibytes,
    Gibibytes,
}

impl ByteUnit {
    /// Every unit, coarsest last, in the order the grammar states them.
    pub const ALL: [Self; 4] = [
        Self::Bytes,
        Self::Kibibytes,
        Self::Mebibytes,
        Self::Gibibytes,
    ];

    /// The authored suffix this unit is written as, and the spelling every
    /// canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Bytes => "B",
            Self::Kibibytes => "KiB",
            Self::Mebibytes => "MiB",
            Self::Gibibytes => "GiB",
        }
    }

    /// The unit an authored suffix names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.keyword() == value)
    }

    /// How many bytes one of this unit is.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        match self {
            Self::Bytes => 1,
            Self::Kibibytes => 1 << 10,
            Self::Mebibytes => 1 << 20,
            Self::Gibibytes => 1 << 30,
        }
    }
}

impl fmt::Display for ByteUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Why an authored byte count is not one.
///
/// Each variant names the one thing that was wrong, because "invalid limit"
/// sends an author to re-read a grammar rather than to fix a character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ByteLimitError {
    /// The text is empty.
    Empty,
    /// The text carries a count but no unit suffix.
    MissingUnit,
    /// The suffix is not one of the four units.
    UnknownUnit(String),
    /// The text carries a unit but no count before it.
    MissingCount,
    /// The count is written with a leading zero, which would give one ceiling
    /// two authorings.
    LeadingZero(String),
    /// The count is zero. A ceiling of no bytes is not a ceiling.
    ZeroCount,
    /// The count does not fit the bytes this build can represent.
    Unrepresentable(String),
}

impl fmt::Display for ByteLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("byte limit must not be empty"),
            Self::MissingUnit => f.write_str(
                "byte limit must end in a unit; the grammar is a positive count followed by \
                 'B', 'KiB', 'MiB', or 'GiB'",
            ),
            Self::UnknownUnit(unit) => write!(
                f,
                "'{unit}' is not a byte unit; expected one of \"B\", \"KiB\", \"MiB\", \"GiB\""
            ),
            Self::MissingCount => f.write_str("byte limit must state a count before its unit"),
            Self::LeadingZero(count) => write!(
                f,
                "'{count}' is written with a leading zero, which would give one ceiling two \
                 authorings"
            ),
            Self::ZeroCount => {
                f.write_str("byte limit must be positive; a ceiling of no bytes is not a ceiling")
            }
            Self::Unrepresentable(text) => {
                write!(f, "'{text}' is more bytes than this build can represent")
            }
        }
    }
}

impl std::error::Error for ByteLimitError {}

/// One authored byte ceiling: a positive count of one closed unit.
///
/// The count and the unit are both kept rather than being collapsed into bytes,
/// because the authored surface is what a normalized record digests and
/// `1024B` and `1KiB` are two authorings a definition identity must be able to
/// tell apart. [`ByteLimit::bytes`] is where the collapse happens, at the one
/// boundary that wants a ceiling rather than a declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ByteLimit {
    count: u64,
    unit: ByteUnit,
}

impl ByteLimit {
    /// The ceiling `text` authors.
    ///
    /// # Errors
    ///
    /// Returns the [`ByteLimitError`] naming the one thing that was wrong with
    /// `text`.
    pub fn parse(text: &str) -> Result<Self, ByteLimitError> {
        if text.is_empty() {
            return Err(ByteLimitError::Empty);
        }
        // The digits are scanned forward rather than the unit being split off
        // the end: a unit here is one or three characters, so there is no
        // fixed boundary to split at.
        let boundary = text
            .find(|character: char| !character.is_ascii_digit())
            .unwrap_or(text.len());
        let (count, unit) = text.split_at(boundary);
        if count.is_empty() {
            // A text that starts with a unit has no count; a text that starts
            // with anything else has neither, and the unit is what names it.
            if ByteUnit::from_keyword(unit).is_some() {
                return Err(ByteLimitError::MissingCount);
            }
            return Err(ByteLimitError::UnknownUnit(unit.to_owned()));
        }
        if unit.is_empty() {
            return Err(ByteLimitError::MissingUnit);
        }
        let Some(unit) = ByteUnit::from_keyword(unit) else {
            return Err(ByteLimitError::UnknownUnit(unit.to_owned()));
        };
        if count.starts_with('0') && count.len() > 1 {
            return Err(ByteLimitError::LeadingZero(count.to_owned()));
        }

        let count: u64 = count
            .parse()
            .map_err(|_| ByteLimitError::Unrepresentable(text.to_owned()))?;
        if count == 0 {
            return Err(ByteLimitError::ZeroCount);
        }
        // The bytes are computed here, at the one place a rejection can still
        // name the authored text, so no later caller has to decide what an
        // unrepresentable ceiling means.
        count
            .checked_mul(unit.bytes())
            .ok_or_else(|| ByteLimitError::Unrepresentable(text.to_owned()))?;

        Ok(Self { count, unit })
    }

    /// How many of the unit were authored.
    #[must_use]
    pub const fn count(self) -> u64 {
        self.count
    }

    /// Which unit was authored.
    #[must_use]
    pub const fn unit(self) -> ByteUnit {
        self.unit
    }

    /// This ceiling in bytes.
    ///
    /// Total rather than fallible: [`Self::parse`] is the only constructor and
    /// it already refused every count whose bytes overflow.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        self.count.saturating_mul(self.unit.bytes())
    }
}

impl fmt::Display for ByteLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.count, self.unit.keyword())
    }
}

impl FromStr for ByteLimit {
    type Err = ByteLimitError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unit_round_trips_its_authored_suffix_and_its_bytes() {
        let cases = [
            (ByteUnit::Bytes, "B", 1),
            (ByteUnit::Kibibytes, "KiB", 1_024),
            (ByteUnit::Mebibytes, "MiB", 1_048_576),
            (ByteUnit::Gibibytes, "GiB", 1_073_741_824),
        ];
        assert_eq!(cases.len(), ByteUnit::ALL.len());
        for (unit, keyword, bytes) in cases {
            assert!(ByteUnit::ALL.contains(&unit));
            assert_eq!(unit.keyword(), keyword);
            assert_eq!(unit.to_string(), keyword);
            assert_eq!(unit.bytes(), bytes);
            assert_eq!(ByteUnit::from_keyword(keyword), Some(unit));
        }
        assert_eq!(ByteUnit::from_keyword("kB"), None);
        assert_eq!(ByteUnit::from_keyword("MB"), None);
        assert_eq!(ByteUnit::from_keyword(""), None);
        assert!(ByteUnit::Bytes < ByteUnit::Gibibytes);
        assert!(format!("{:?}", ByteUnit::Mebibytes).contains("Mebibytes"));
    }

    #[test]
    fn an_authored_limit_is_a_positive_count_of_one_unit() {
        let bounded = ByteLimit::parse("64MiB").unwrap();
        assert_eq!(bounded.count(), 64);
        assert_eq!(bounded.unit(), ByteUnit::Mebibytes);
        assert_eq!(bounded.bytes(), 67_108_864);

        assert_eq!(ByteLimit::parse("1B").unwrap().bytes(), 1);
        assert_eq!(ByteLimit::parse("2GiB").unwrap().bytes(), 2_147_483_648);
        assert_eq!(
            ByteLimit::from_str("8KiB").unwrap(),
            ByteLimit::parse("8KiB").unwrap()
        );
        assert!(format!("{bounded:?}").contains("ByteLimit"));
        assert!(ByteLimit::parse("1B").unwrap() < ByteLimit::parse("2B").unwrap());
    }

    /// The authoring survives the parse rather than being collapsed into
    /// bytes, so a definition identity can still tell `1024B` from `1KiB`.
    #[test]
    fn equal_byte_counts_written_in_different_units_stay_distinct() {
        let bytes = ByteLimit::parse("1024B").unwrap();
        let kibibyte = ByteLimit::parse("1KiB").unwrap();

        assert_eq!(bytes.bytes(), kibibyte.bytes());
        assert_ne!(bytes, kibibyte);
        assert_eq!(bytes.to_string(), "1024B");
        assert_eq!(kibibyte.to_string(), "1KiB");
    }

    /// Rendering is byte-identical to the accepted text, which is what lets a
    /// normalized record state the ceiling instead of the raw string.
    #[test]
    fn rendering_reproduces_the_accepted_text_exactly() {
        for text in ["1B", "9KiB", "10MiB", "64MiB", "4096B", "1GiB"] {
            let parsed = ByteLimit::parse(text).unwrap();
            assert_eq!(parsed.to_string(), text, "for {text}");
            assert_eq!(ByteLimit::parse(&parsed.to_string()), Ok(parsed));
        }
    }

    #[test]
    fn every_way_of_not_being_a_limit_is_named_individually() {
        let cases = [
            ("", ByteLimitError::Empty),
            ("64", ByteLimitError::MissingUnit),
            ("0", ByteLimitError::MissingUnit),
            ("MiB", ByteLimitError::MissingCount),
            ("B", ByteLimitError::MissingCount),
            ("64mib", ByteLimitError::UnknownUnit("mib".to_owned())),
            ("64MB", ByteLimitError::UnknownUnit("MB".to_owned())),
            ("64 MiB", ByteLimitError::UnknownUnit(" MiB".to_owned())),
            ("1.5MiB", ByteLimitError::UnknownUnit(".5MiB".to_owned())),
            ("-1B", ByteLimitError::UnknownUnit("-1B".to_owned())),
            (
                "1MiB512KiB",
                ByteLimitError::UnknownUnit("MiB512KiB".to_owned()),
            ),
            ("064MiB", ByteLimitError::LeadingZero("064".to_owned())),
            ("0B", ByteLimitError::ZeroCount),
            ("0MiB", ByteLimitError::ZeroCount),
            (
                "99999999999999999999B",
                ByteLimitError::Unrepresentable("99999999999999999999B".to_owned()),
            ),
            (
                "18446744073709551615GiB",
                ByteLimitError::Unrepresentable("18446744073709551615GiB".to_owned()),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(
                ByteLimit::parse(text),
                Err(expected.clone()),
                "for {text:?}"
            );
            assert!(
                !expected.to_string().is_empty(),
                "every refusal says what was wrong"
            );
        }
        assert!(
            ByteLimitError::MissingUnit
                .to_string()
                .contains("'B', 'KiB', 'MiB', or 'GiB'")
        );
        assert!(
            ByteLimitError::UnknownUnit("MB".to_owned())
                .to_string()
                .contains("not a byte unit")
        );
        assert!(
            ByteLimitError::LeadingZero("064".to_owned())
                .to_string()
                .contains("two")
        );
        assert!(ByteLimitError::ZeroCount.to_string().contains("positive"));
        assert!(
            ByteLimitError::Unrepresentable("x".to_owned())
                .to_string()
                .contains("represent")
        );
        assert!(ByteLimitError::Empty.to_string().contains("empty"));
        assert!(ByteLimitError::MissingCount.to_string().contains("count"));
        assert!(format!("{:?}", ByteLimitError::Empty).contains("Empty"));
        assert!(std::error::Error::source(&ByteLimitError::Empty).is_none());
    }
}
