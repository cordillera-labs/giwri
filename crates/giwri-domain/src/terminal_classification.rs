//! Shared, closed vocabulary for terminal classifications.
//!
//! Authored route predicates and recorded execution facts must consult this
//! one registry. Payload-specific evidence values remain in the engine.

use std::fmt;

/// The terminal disposition selected after an Activation settles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Disposition {
    Resolved,
    ExecutionFailed,
    ContractFailed,
    InputConflicted,
    Abandoned,
    Skipped,
    PublishAmbiguous,
    Cancelled,
}

impl Disposition {
    /// All registered dispositions, in stable vocabulary order.
    pub const ALL: [Self; 8] = [
        Self::Resolved,
        Self::ExecutionFailed,
        Self::ContractFailed,
        Self::InputConflicted,
        Self::Abandoned,
        Self::Skipped,
        Self::PublishAmbiguous,
        Self::Cancelled,
    ];

    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::ExecutionFailed => "execution_failed",
            Self::ContractFailed => "contract_failed",
            Self::InputConflicted => "input_conflicted",
            Self::Abandoned => "abandoned",
            Self::Skipped => "skipped",
            Self::PublishAmbiguous => "publish_ambiguous",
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
    Bindings,
    GroupStop,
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
    InputConflicted,
    AmbiguousRetryUnsafe,
    RetryLimitExhausted,
    UpstreamNotActivated,
    SecretUnresolved,
    StdioCaptureLimitExceeded,
    CaptureUnenforceable,
    GroupStop,
    OutcomeUnmatched,
    GroupOutcomeUnmatched,
    GatherOutcomeUnmatched,
    UnclaimedExit,
}

impl DetailCode {
    /// All registered codes in stable vocabulary order.
    pub const ALL: [Self; 19] = [
        Self::NonzeroExit,
        Self::Signalled,
        Self::Timeout,
        Self::SpawnFailed,
        Self::SlotMissing,
        Self::SlotKindMismatch,
        Self::SlotAdapterFailed,
        Self::InputConflicted,
        Self::AmbiguousRetryUnsafe,
        Self::RetryLimitExhausted,
        Self::UpstreamNotActivated,
        Self::SecretUnresolved,
        Self::StdioCaptureLimitExceeded,
        Self::CaptureUnenforceable,
        Self::GroupStop,
        Self::OutcomeUnmatched,
        Self::GroupOutcomeUnmatched,
        Self::GatherOutcomeUnmatched,
        Self::UnclaimedExit,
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
            Self::InputConflicted => "input_conflicted",
            Self::AmbiguousRetryUnsafe => "ambiguous_retry_unsafe",
            Self::RetryLimitExhausted => "retry_limit_exhausted",
            Self::UpstreamNotActivated => "upstream_not_activated",
            Self::SecretUnresolved => "secret_unresolved",
            Self::StdioCaptureLimitExceeded => "stdio_capture_limit_exceeded",
            Self::CaptureUnenforceable => "capture_unenforceable",
            Self::GroupStop => "group_stop",
            Self::OutcomeUnmatched => "outcome_unmatched",
            Self::GroupOutcomeUnmatched => "group_outcome_unmatched",
            Self::GatherOutcomeUnmatched => "gather_outcome_unmatched",
            Self::UnclaimedExit => "unclaimed_exit",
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
            | Self::UnclaimedExit => Disposition::ExecutionFailed,
            Self::SlotMissing
            | Self::SlotKindMismatch
            | Self::SlotAdapterFailed
            | Self::OutcomeUnmatched
            | Self::GroupOutcomeUnmatched
            | Self::GatherOutcomeUnmatched => Disposition::ContractFailed,
            Self::GroupStop => Disposition::Cancelled,
            Self::InputConflicted => Disposition::InputConflicted,
            Self::AmbiguousRetryUnsafe | Self::RetryLimitExhausted => Disposition::Abandoned,
            Self::UpstreamNotActivated => Disposition::Skipped,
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
            Self::InputConflicted => EvidenceShape::Bindings,
            Self::GroupStop => EvidenceShape::GroupStop,
            Self::Timeout
            | Self::SpawnFailed
            | Self::SecretUnresolved
            | Self::StdioCaptureLimitExceeded
            | Self::CaptureUnenforceable
            | Self::AmbiguousRetryUnsafe
            | Self::RetryLimitExhausted
            | Self::UpstreamNotActivated
            | Self::OutcomeUnmatched
            | Self::GroupOutcomeUnmatched
            | Self::GatherOutcomeUnmatched => EvidenceShape::Absent,
        }
    }
}

impl fmt::Display for DetailCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The physical-outcome kind recorded by one governing `WakingResult`.
/// Numeric details and pre-launch reasons are validated by the execution
/// adapter; route predicates use this shared closed vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttemptKind {
    Exited,
    Signalled,
    TimedOut,
    NeverLaunched,
    Cancelled,
}

impl AttemptKind {
    pub const ALL: [Self; 5] = [
        Self::Exited,
        Self::Signalled,
        Self::TimedOut,
        Self::NeverLaunched,
        Self::Cancelled,
    ];

    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Exited => "exited",
            Self::Signalled => "signalled",
            Self::TimedOut => "timed_out",
            Self::NeverLaunched => "never_launched",
            Self::Cancelled => "cancelled",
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
        for kind in AttemptKind::ALL {
            assert_eq!(AttemptKind::of_keyword(kind.keyword()), Some(kind));
        }
    }
}
