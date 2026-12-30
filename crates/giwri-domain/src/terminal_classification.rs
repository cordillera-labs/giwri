//! Shared, closed vocabulary for terminal classifications.
//!
//! Authored conditions and recorded execution facts must consult this
//! one registry. Payload-specific evidence values remain in the engine.

use std::fmt;

/// The terminal disposition selected after an Activation settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Disposition {
    Resolved,
    ExecutionFailed,
    ContractFailed,
    Abandoned,
    PublishAmbiguous,
    /// A merge Publish whose operands disagree: the destination is unchanged.
    PublishConflict,
    Cancelled,
}

impl Disposition {
    /// All registered dispositions, in stable vocabulary order.
    pub const ALL: [Self; 7] = [
        Self::Resolved,
        Self::ExecutionFailed,
        Self::ContractFailed,
        Self::Abandoned,
        Self::PublishAmbiguous,
        Self::PublishConflict,
        Self::Cancelled,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::ExecutionFailed => "execution_failed",
            Self::ContractFailed => "contract_failed",
            Self::Abandoned => "abandoned",
            Self::PublishAmbiguous => "publish_ambiguous",
            Self::PublishConflict => "publish_conflict",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.key() == key)
    }
}

/// The typed evidence shape carried by one registered detail code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EvidenceShape {
    Absent,
    ExitCode,
    Signal,
    Slot,
    GroupStop,
    /// The zero-based index of one element of an expansion's collection.
    Element,
    /// How many elements an expansion's collection holds.
    Members,
}

/// Registered terminal detail codes, never arbitrary text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DetailCode {
    NonzeroExit,
    Signalled,
    Timeout,
    SpawnFailed,
    SlotMissing,
    SlotKindMismatch,
    SlotAdapterFailed,
    AmbiguousRetryUnsafe,
    RetryLimitExhausted,
    SecretUnresolved,
    StdioCaptureLimitExceeded,
    CaptureUnenforceable,
    GroupStop,
    OutcomeUnmatched,
    UnclaimedExit,
    ScratchLimitExceeded,
    ScratchUnmeasurable,
    /// An element of an expansion's collection has no usable key.
    MappedKeyInvalid,
    /// An element of an expansion's collection repeats an earlier key.
    MappedKeyDuplicate,
    /// An expansion's collection holds more elements than a population may.
    PopulationLimitExceeded,
}

impl DetailCode {
    /// All registered codes in stable vocabulary order.
    pub const ALL: [Self; 20] = [
        Self::NonzeroExit,
        Self::Signalled,
        Self::Timeout,
        Self::SpawnFailed,
        Self::SlotMissing,
        Self::SlotKindMismatch,
        Self::SlotAdapterFailed,
        Self::AmbiguousRetryUnsafe,
        Self::RetryLimitExhausted,
        Self::SecretUnresolved,
        Self::StdioCaptureLimitExceeded,
        Self::CaptureUnenforceable,
        Self::GroupStop,
        Self::OutcomeUnmatched,
        Self::UnclaimedExit,
        Self::ScratchLimitExceeded,
        Self::ScratchUnmeasurable,
        Self::MappedKeyInvalid,
        Self::MappedKeyDuplicate,
        Self::PopulationLimitExceeded,
    ];

    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::NonzeroExit => "nonzero_exit",
            Self::Signalled => "signalled",
            Self::Timeout => "timeout",
            Self::SpawnFailed => "spawn_failed",
            Self::SlotMissing => "slot_missing",
            Self::SlotKindMismatch => "slot_kind_mismatch",
            Self::SlotAdapterFailed => "slot_adapter_failed",
            Self::AmbiguousRetryUnsafe => "ambiguous_retry_unsafe",
            Self::RetryLimitExhausted => "retry_limit_exhausted",
            Self::SecretUnresolved => "secret_unresolved",
            Self::StdioCaptureLimitExceeded => "stdio_capture_limit_exceeded",
            Self::CaptureUnenforceable => "capture_unenforceable",
            Self::GroupStop => "group_stop",
            Self::OutcomeUnmatched => "outcome_unmatched",
            Self::UnclaimedExit => "unclaimed_exit",
            Self::ScratchLimitExceeded => "scratch_limit_exceeded",
            Self::ScratchUnmeasurable => "scratch_unmeasurable",
            Self::MappedKeyInvalid => "mapped_key_invalid",
            Self::MappedKeyDuplicate => "mapped_key_duplicate",
            Self::PopulationLimitExceeded => "population_limit_exceeded",
        }
    }

    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|code| code.keyword() == value)
    }

    #[must_use]
    pub const fn disposition(self) -> Disposition {
        match self {
            Self::NonzeroExit
            | Self::Signalled
            | Self::Timeout
            | Self::SpawnFailed
            | Self::SecretUnresolved
            | Self::StdioCaptureLimitExceeded
            | Self::CaptureUnenforceable
            | Self::UnclaimedExit
            | Self::ScratchLimitExceeded
            | Self::ScratchUnmeasurable => Disposition::ExecutionFailed,
            Self::SlotMissing
            | Self::SlotKindMismatch
            | Self::SlotAdapterFailed
            | Self::OutcomeUnmatched
            | Self::MappedKeyInvalid
            | Self::MappedKeyDuplicate
            | Self::PopulationLimitExceeded => Disposition::ContractFailed,
            Self::GroupStop => Disposition::Cancelled,
            Self::AmbiguousRetryUnsafe | Self::RetryLimitExhausted => Disposition::Abandoned,
        }
    }

    #[must_use]
    pub const fn evidence_shape(self) -> EvidenceShape {
        match self {
            Self::NonzeroExit | Self::UnclaimedExit => EvidenceShape::ExitCode,
            Self::Signalled => EvidenceShape::Signal,
            Self::SlotMissing | Self::SlotKindMismatch | Self::SlotAdapterFailed => {
                EvidenceShape::Slot
            }
            Self::GroupStop => EvidenceShape::GroupStop,
            Self::MappedKeyInvalid | Self::MappedKeyDuplicate => EvidenceShape::Element,
            Self::PopulationLimitExceeded => EvidenceShape::Members,
            Self::Timeout
            | Self::SpawnFailed
            | Self::SecretUnresolved
            | Self::StdioCaptureLimitExceeded
            | Self::CaptureUnenforceable
            | Self::ScratchLimitExceeded
            | Self::ScratchUnmeasurable
            | Self::AmbiguousRetryUnsafe
            | Self::RetryLimitExhausted
            | Self::OutcomeUnmatched => EvidenceShape::Absent,
        }
    }

    /// Whether only an expansion site ends with this code. Every other code
    /// belongs to an Activation, and no Activation ends with one of these.
    #[must_use]
    pub const fn is_of_expansion_site(self) -> bool {
        matches!(
            self.evidence_shape(),
            EvidenceShape::Element | EvidenceShape::Members
        )
    }
}

impl fmt::Display for DetailCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The physical-outcome kind recorded by one governing `WakingResult`.
/// Numeric details and pre-launch reasons are validated by the execution
/// adapter; authored attempt tests use this shared closed vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttemptKind {
    Exited,
    Signalled,
    TimedOut,
    NeverLaunched,
}

impl AttemptKind {
    pub const ALL: [Self; 4] = [
        Self::Exited,
        Self::Signalled,
        Self::TimedOut,
        Self::NeverLaunched,
    ];

    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Exited => "exited",
            Self::Signalled => "signalled",
            Self::TimedOut => "timed_out",
            Self::NeverLaunched => "never_launched",
        }
    }

    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn terminal_registry_keywords_and_ownership_are_unique() {
        assert_eq!(
            DetailCode::ALL
                .into_iter()
                .map(DetailCode::keyword)
                .collect::<BTreeSet<_>>()
                .len(),
            DetailCode::ALL.len()
        );
        for code in DetailCode::ALL {
            assert_eq!(DetailCode::of_keyword(code.keyword()), Some(code));
            assert_ne!(code.disposition(), Disposition::Resolved);
        }
        let of_a_site: Vec<_> = DetailCode::ALL
            .into_iter()
            .filter(|code| code.is_of_expansion_site())
            .collect();
        assert_eq!(
            of_a_site,
            [
                DetailCode::MappedKeyInvalid,
                DetailCode::MappedKeyDuplicate,
                DetailCode::PopulationLimitExceeded,
            ]
        );
        for kind in AttemptKind::ALL {
            assert_eq!(AttemptKind::of_keyword(kind.keyword()), Some(kind));
        }
    }
}
