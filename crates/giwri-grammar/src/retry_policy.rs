//! A command Summon's authored `retry`: which failures are temporary, and how
//! often the Activation may be attempted.

use crate::error::DefinitionErrorKind;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::retry;
use crate::{AttemptTest, AuthoredDuration};

/// How many Wakings a policy may permit one Activation, the first included.
const ATTEMPTS: std::ops::RangeInclusive<u32> = 2..=10;

/// One Summon's retry policy.
///
/// Its failures are never empty and never name exit code 0, and its total is
/// in range: parsing is the only constructor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicy {
    on: Vec<AttemptTest>,
    attempts: u32,
    delay: Option<AuthoredDuration>,
}

impl RetryPolicy {
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let refused = |at: &ValueReader<'_>, message: String| {
            at.error(DefinitionErrorKind::InvalidRetry(message))
        };
        let mut reader = value.table()?;
        let on = reader.required(retry::ON)?;
        let tests = if on.value().is_array() {
            on.non_empty_array()?
        } else {
            vec![on]
        };
        let on = tests
            .iter()
            .map(|test| {
                let parsed = AttemptTest::from_authored(test.value(), test.location())?;
                if parsed == AttemptTest::Exited(0) {
                    return Err(refused(test, "exit code 0 is not a failure".to_owned()));
                }
                Ok(parsed)
            })
            .collect::<Result<Vec<_>>>()?;
        let attempts = reader.required(retry::ATTEMPTS)?;
        let attempts = u32::try_from(attempts.integer()?)
            .ok()
            .filter(|count| ATTEMPTS.contains(count))
            .ok_or_else(|| refused(&attempts, "attempts must be from 2 to 10".to_owned()))?;
        let delay = reader
            .optional(retry::DELAY)
            .map(|entry| {
                AuthoredDuration::parse(entry.string()?)
                    .map_err(|error| refused(&entry, error.to_string()))
            })
            .transpose()?;
        reader.finish()?;
        Ok(Self {
            on,
            attempts,
            delay,
        })
    }

    /// The failures another attempt may follow, as authored.
    #[must_use]
    pub fn on(&self) -> &[AttemptTest] {
        &self.on
    }

    /// How many Wakings the Activation may have in all.
    #[must_use]
    pub const fn attempts(&self) -> u32 {
        self.attempts
    }

    /// The wait before each retry, absent when there is none.
    #[must_use]
    pub const fn delay(&self) -> Option<AuthoredDuration> {
        self.delay
    }
}
