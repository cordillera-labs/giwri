//! One located reason a consumer-declared Ritual is refused.

use std::fmt;

/// Every rule a consumer-declared Ritual can break, by stable name.
///
/// The rules the reference model also implements carry its names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConsumerRefusalCode {
    // Declarations and references.
    UndeclaredRuntime,
    UnselectedRuntime,
    EffectfulExactReuse,
    DuplicateInput,
    DeclaredScopeConflict,
    OverlappingInputTargets,
    OverlappingCacheScope,
    SlotAtFreshDirectory,
    GatherSlotsDeclared,
    InvalidBoundary,
    InvalidRetry,
    InvalidEntry,
    InvalidExpansion,
    InvalidGather,
    InvalidGroup,
    UnknownProducer,
    DuplicateProducer,
    InvalidLoopBudget,
    InvalidState,
    InvalidInput,
    InvalidPredicate,
    PredicateNamesCohortMember,
    InvalidTemplate,
    InvalidGate,
    InvalidCohort,
    ResultAlphabetTooLarge,
    TooManyAlternatives,
    // Constructs this validator cannot analyze soundly.
    UnsupportedValueTest,
    UnsupportedOptionalSource,
    UnsupportedTemplate,
    UnsupportedGroupMember,
    UnsupportedGuardedInput,
    // Loop structure.
    UnboundedCycle,
    MaxVisitsWithoutBackEdge,
    BackEdgeWithoutMaxVisits,
    BackEdgeOnNonMember,
    OverlappingLoops,
    ParallelSiblingLoops,
    NonOptionalBackEdgeInput,
    GuardedSelfRead,
    OuterVisitUnreachable,
    UndeliverableInput,
    PreviousVisitUnstable,
    PreviousNotAdmitted,
    WorkCeilingExceeded,
    // Cohorts.
    MemberReadNotUnderAll,
    TemplateSlotReadOutside,
    UnproducibleCohortLabel,
    GroupOverExpansionWithoutFailFast,
    GatherOutcomesUnderFailFast,
    EffectfulFailFastMember,
    UnsafeFailFastMember,
    GroupMembersNotCoAdmitted,
    GroupMemberAncestor,
    TemplateInputNotAncestor,
    // Computed scopes.
    ScopeNotConverged,
    ScopesNotOnOneChain,
    ScopeInconsistent,
    UniformLiftingViolated,
    // Reachable states.
    StateSpaceTooLarge,
    UnsatisfiableAdmission,
    NonExclusiveAlternatives,
    UndecidedOptionalInput,
    UndecidedBackEdgeInput,
    ExitNotExclusiveWithAgain,
    // Gates, exits, and reuse.
    AgainNamesNestedGate,
    UngatedAgain,
    ExitNotGated,
    AutomaticRepublish,
    ExactReuseWithoutVaryingInput,
    // Acknowledged reports.
    StaleAcknowledgement,
}

/// A located refusal of one consumer-declared Ritual.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerRefusal {
    code: ConsumerRefusalCode,
    location: String,
    message: String,
}

impl ConsumerRefusal {
    pub(crate) fn new(
        code: ConsumerRefusalCode,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            location: location.into(),
            message: message.into(),
        }
    }

    /// Which rule was broken.
    /// The same refusal, located at `location`: composition relocates a
    /// refusal about its flattened graph into the file that wrote it.
    #[must_use]
    pub(crate) fn with_location(self, location: String) -> Self {
        Self { location, ..self }
    }

    #[must_use]
    pub const fn code(&self) -> ConsumerRefusalCode {
        self.code
    }

    /// The authored key path carrying the broken rule.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// What is wrong, without the location.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ConsumerRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location, self.message)
    }
}

impl std::error::Error for ConsumerRefusal {}
