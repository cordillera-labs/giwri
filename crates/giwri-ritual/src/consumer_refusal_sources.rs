//! How each stage's own error becomes a located refusal.

use crate::consumer_predicate_validation::NAMES_COHORT_MEMBER;
use crate::{
    ConsumerCohortError, ConsumerCohortModelError, ConsumerGraphError, ConsumerGraphNode,
    ConsumerInputError, ConsumerLoopValidationError, ConsumerPredicateError, ConsumerRefusal,
    ConsumerRefusalCode as Code, ConsumerWorkError, ExactReuseError, GroupAdmissionError,
    LoopForestError, MAX_ADMISSION_ALTERNATIVES, MAX_CONSUMER_ACTIVATIONS, MAX_CONSUMER_LOOP_DEPTH,
    MAX_RESULT_CLASSES, ResultAlphabetError, SkeletonError, StateContractError,
};

fn location(node: &ConsumerGraphNode) -> String {
    match node {
        ConsumerGraphNode::Named(name) | ConsumerGraphNode::Exhaustion(name) => {
            format!("ritual.summon.{name}")
        }
    }
}

fn describe(node: &ConsumerGraphNode) -> String {
    match node {
        ConsumerGraphNode::Named(name) => format!("'{name}'"),
        ConsumerGraphNode::Exhaustion(name) => format!("the exhaustion of '{name}'"),
    }
}

fn input(consumer: &giwri_grammar::Name, index: usize) -> String {
    format!("ritual.summon.{consumer}.input[{index}]")
}

impl From<ConsumerGraphError> for ConsumerRefusal {
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive table from each graph error to its located refusal"
    )]
    fn from(error: ConsumerGraphError) -> Self {
        use ConsumerGraphError as Graph;
        match error {
            Graph::UnknownNode(node) => Self::new(
                Code::UnknownProducer,
                "ritual",
                format!("{} is not declared", describe(&node)),
            ),
            Graph::DuplicateNode(name) => Self::new(
                Code::DuplicateProducer,
                "ritual",
                format!("'{name}' is declared more than once"),
            ),
            Graph::MissingVisitBudget(name) => Self::new(
                Code::BackEdgeWithoutMaxVisits,
                format!("ritual.summon.{name}"),
                "again and state need max_visits",
            ),
            Graph::InvalidLoopBudget(error) => {
                Self::new(Code::InvalidLoopBudget, "ritual", error.to_string())
            }
            Graph::InvalidStateContract(error) => Self::from(error),
            Graph::InvalidInputContract(error) => Self::from(error),
            Graph::InvalidPredicate(error) => Self::from(error),
            Graph::InvalidResults(error) => Self::from(error),
            Graph::InvalidTemplateItem { summon, count } => Self::new(
                Code::InvalidTemplate,
                format!("ritual.summon.{summon}.input"),
                format!(
                    "a template has exactly one expansion.item input and no other Summon has one; this has {count}"
                ),
            ),
            Graph::InvalidExpansionGroup(group) => Self::new(
                Code::GroupOverExpansionWithoutFailFast,
                format!("ritual.group.{group}"),
                "a group over an expansion has that one member and declares fail-fast",
            ),
            Graph::GatherOutcomesUnderFailFast(gather) => Self::new(
                Code::GatherOutcomesUnderFailFast,
                format!("ritual.gather.{gather}.outcomes"),
                "the expansion's fail-fast group decides, so its Gather cannot also declare outcomes",
            ),
            Graph::StoppedGatherOutcome(gather) => Self::new(
                Code::InvalidCohort,
                format!("ritual.gather.{gather}.outcomes"),
                "a Gather cannot be stopped",
            ),
            Graph::InvalidCohort { group, error } => {
                let code = match error {
                    ConsumerCohortError::UnsafeMember(_) => Code::UnsafeFailFastMember,
                    ConsumerCohortError::EffectfulMember(_) => Code::EffectfulFailFastMember,
                    _ => Code::InvalidCohort,
                };
                Self::new(code, format!("ritual.group.{group}"), error.to_string())
            }
            Graph::OverlappingCohort { group, overlap } => Self::new(
                Code::CohortOutcomesOverlap,
                format!("ritual.group.{group}.outcomes"),
                format!(
                    "outcomes '{}' and '{}' can both hold with {} members",
                    overlap.first, overlap.second, overlap.members
                ),
            ),
            Graph::InvalidGate { summon, error } => Self::new(
                Code::InvalidGate,
                format!("ritual.summon.{summon}.outcomes"),
                error.to_string(),
            ),
            Graph::UnknownScope(name) => Self::new(
                Code::ScopeNotConverged,
                format!("ritual.summon.{name}"),
                "a computed scope names no loop",
            ),
            Graph::OuterPrevious {
                consumer,
                index,
                outer,
                inner,
            } => Self::new(
                Code::OuterVisitUnreachable,
                input(&consumer, index),
                format!(
                    "this reads an earlier visit of loop '{outer}', but '{inner}' starts afresh in each of its visits; declare state on '{outer}' and read that"
                ),
            ),
            Graph::LoopForest(error) => Self::from(error),
            Graph::UnresolvedExpansionItem(name) => Self::new(
                Code::InvalidTemplate,
                format!("ritual.summon.{name}.input"),
                "expansion.item is readable only by an expansion template",
            ),
            Graph::InvalidPreviousInput { consumer, index } => Self::new(
                Code::NonOptionalBackEdgeInput,
                input(&consumer, index),
                "an input read from an earlier visit must be optional = true",
            ),
            Graph::UndeliverableInput {
                consumer,
                index,
                producer,
            } => Self::new(
                Code::UndeliverableInput,
                input(&consumer, index),
                format!(
                    "{} is never in the causal history of '{consumer}', so this input could never be delivered",
                    describe(&producer)
                ),
            ),
            Graph::Skeleton(error) => Self::from(error),
        }
    }
}

impl From<SkeletonError<ConsumerGraphNode>> for ConsumerRefusal {
    fn from(error: SkeletonError<ConsumerGraphNode>) -> Self {
        match error {
            SkeletonError::UnknownNode(node) => Self::new(
                Code::UnknownProducer,
                location(&node),
                format!("{} is not declared", describe(&node)),
            ),
            SkeletonError::Cycle(node) => Self::new(
                Code::UnboundedCycle,
                location(&node),
                format!(
                    "{} waits for itself through a cycle no loop closes; make one read optional = true to read an earlier visit's value, or use state with an initial",
                    describe(&node)
                ),
            ),
        }
    }
}

impl From<LoopForestError<ConsumerGraphNode>> for ConsumerRefusal {
    fn from(error: LoopForestError<ConsumerGraphNode>) -> Self {
        match error {
            LoopForestError::UnknownNode(node) => Self::new(
                Code::UnknownProducer,
                location(&node),
                format!("{} is not declared", describe(&node)),
            ),
            LoopForestError::InconsistentSkeletons => Self::new(
                Code::UnboundedCycle,
                "ritual",
                "the required dependencies are not part of the dependency graph",
            ),
            LoopForestError::DuplicateEntry(node) => Self::new(
                Code::OverlappingLoops,
                location(&node),
                "a Summon can enter only one loop",
            ),
            LoopForestError::NoBackDependency { entry } => Self::new(
                Code::MaxVisitsWithoutBackEdge,
                location(&entry),
                "max_visits needs again or state",
            ),
            LoopForestError::BackProducerOutside { entry, producer } => Self::new(
                Code::BackEdgeOnNonMember,
                location(&entry),
                format!(
                    "{} does not run after {}, so it cannot decide or supply its next visit",
                    describe(&producer),
                    describe(&entry)
                ),
            ),
            LoopForestError::Overlapping { first, second } => Self::new(
                Code::OverlappingLoops,
                location(&first),
                format!(
                    "the loops of {} and {} overlap without nesting",
                    describe(&first),
                    describe(&second)
                ),
            ),
            LoopForestError::ParallelSiblings { first, second } => Self::new(
                Code::ParallelSiblingLoops,
                location(&first),
                format!(
                    "the loops of {} and {} are side by side and neither follows the other",
                    describe(&first),
                    describe(&second)
                ),
            ),
        }
    }
}

impl From<StateContractError> for ConsumerRefusal {
    fn from(error: StateContractError) -> Self {
        let (StateContractError::UnknownSource { entry, state, .. }
        | StateContractError::InvalidProjection { entry, state, .. }
        | StateContractError::Incompatible { entry, state, .. }) = &error;
        Self::new(
            Code::InvalidState,
            format!("ritual.summon.{entry}.state.{state}"),
            error.to_string(),
        )
    }
}

impl From<ConsumerInputError> for ConsumerRefusal {
    fn from(error: ConsumerInputError) -> Self {
        let location = error.input.map_or_else(
            || format!("ritual.summon.{}.stdin", error.consumer),
            |index| input(&error.consumer, index),
        );
        Self::new(Code::InvalidInput, location, error.reason)
    }
}

impl From<ConsumerPredicateError> for ConsumerRefusal {
    fn from(error: ConsumerPredicateError) -> Self {
        let code = if error.reason == NAMES_COHORT_MEMBER {
            Code::PredicateNamesCohortMember
        } else {
            Code::InvalidPredicate
        };
        Self::new(
            code,
            format!("ritual.summon.{}.{}", error.consumer, error.predicate),
            error.reason,
        )
    }
}

impl From<ResultAlphabetError> for ConsumerRefusal {
    fn from(error: ResultAlphabetError) -> Self {
        match error {
            ResultAlphabetError::TooManyClasses(name) => Self::new(
                Code::ResultAlphabetTooLarge,
                format!("ritual.summon.{name}"),
                format!(
                    "the Ritual distinguishes more than {MAX_RESULT_CLASSES} results of '{name}'; test fewer of its fields or details"
                ),
            ),
            ResultAlphabetError::UncomparableField(name) => Self::new(
                Code::InvalidPredicate,
                format!("ritual.summon.{name}"),
                format!("a comparison names a field of '{name}' that declares no scalar shape"),
            ),
        }
    }
}

impl From<GroupAdmissionError> for ConsumerRefusal {
    fn from(error: GroupAdmissionError) -> Self {
        match error {
            GroupAdmissionError::Graph(error) => Self::from(error),
            GroupAdmissionError::AlternativeLimit { member } => Self::new(
                Code::TooManyAlternatives,
                format!("ritual.summon.{member}"),
                format!(
                    "its predicates expand to more than {MAX_ADMISSION_ALTERNATIVES} alternatives"
                ),
            ),
            GroupAdmissionError::DifferentAdmission {
                group,
                first,
                second,
            } => Self::new(
                Code::GroupMembersNotCoAdmitted,
                format!("ritual.group.{group}.members"),
                format!(
                    "members '{first}' and '{second}' are not admitted by identical alternatives"
                ),
            ),
            GroupAdmissionError::MemberAncestor {
                group,
                first,
                second,
            } => Self::new(
                Code::GroupMemberAncestor,
                format!("ritual.group.{group}.members"),
                format!("member '{first}' runs before member '{second}'"),
            ),
        }
    }
}

impl From<ConsumerCohortModelError> for ConsumerRefusal {
    fn from(error: ConsumerCohortModelError) -> Self {
        let (location, message) = match error {
            ConsumerCohortModelError::UnknownSite(site) => (
                "ritual.gather".to_owned(),
                format!("'{site}' is not an expansion"),
            ),
            ConsumerCohortModelError::InvalidExpansionGroup(group) => (
                format!("ritual.group.{group}"),
                "a group over an expansion has that one member and declares fail-fast".to_owned(),
            ),
            ConsumerCohortModelError::TemplateMember(template) => (
                "ritual.group".to_owned(),
                format!("template '{template}' must be grouped through its expansion"),
            ),
            ConsumerCohortModelError::Member(error) => {
                ("ritual.group".to_owned(), error.to_string())
            }
        };
        Self::new(Code::InvalidCohort, location, message)
    }
}

impl From<ConsumerLoopValidationError> for ConsumerRefusal {
    fn from(error: ConsumerLoopValidationError) -> Self {
        use ConsumerLoopValidationError as Loop;
        let (entry, state, message) = match error {
            Loop::Graph(error) => return Self::from(error),
            Loop::Group(error) => return Self::from(error),
            Loop::StateOutsideLoop { entry, state } => {
                (entry, state, "state belongs to a loop entry".to_owned())
            }
            Loop::InitialInsideLoop {
                entry,
                state,
                producer,
            } => (
                entry,
                state,
                format!("initial must come from outside the loop, and '{producer}' is inside it"),
            ),
            Loop::PreviousOutsideLoop {
                entry,
                state,
                producer,
            } => (
                entry,
                state,
                format!("previous must come from inside the loop, and '{producer}' is outside it"),
            ),
        };
        Self::new(
            Code::InvalidState,
            format!("ritual.summon.{entry}.state.{state}"),
            message,
        )
    }
}

impl From<ExactReuseError> for ConsumerRefusal {
    fn from(error: ExactReuseError) -> Self {
        match error {
            ExactReuseError::Graph(error) => Self::from(error),
            ExactReuseError::InvalidConditionalInput { consumer, index } => Self::new(
                Code::PreviousVisitUnstable,
                input(&consumer, index),
                "this input is not read from an earlier visit",
            ),
            ExactReuseError::WithoutVaryingInput { member, entry } => Self::new(
                Code::ExactReuseWithoutVaryingInput,
                format!("ritual.summon.{member}.reuse"),
                format!(
                    "'{member}' feeds the again of loop '{entry}', so exact reuse would replay one result on every visit; give it a varying input such as {entry}.iteration.number"
                ),
            ),
        }
    }
}

impl From<ConsumerWorkError> for ConsumerRefusal {
    fn from(error: ConsumerWorkError) -> Self {
        let (location, message) = match error {
            ConsumerWorkError::Budget(error) => {
                return Self::new(Code::InvalidLoopBudget, "ritual", error.to_string());
            }
            ConsumerWorkError::NestingLimit { entry } => (
                format!("ritual.summon.{entry}"),
                format!("loops nest more than {MAX_CONSUMER_LOOP_DEPTH} deep"),
            ),
            ConsumerWorkError::CeilingExceeded => (
                "ritual".to_owned(),
                format!(
                    "the declared budgets allow more than {MAX_CONSUMER_ACTIVATIONS} Activations"
                ),
            ),
            ConsumerWorkError::MissingScope(name)
            | ConsumerWorkError::UnknownScope(name)
            | ConsumerWorkError::MissingExpansionCeiling(name)
            | ConsumerWorkError::UnknownTemplate(name) => (
                "ritual".to_owned(),
                format!("the worst-case work of '{name}' cannot be bounded"),
            ),
            ConsumerWorkError::InvalidForest => (
                "ritual".to_owned(),
                "the worst-case work of the loop forest cannot be bounded".to_owned(),
            ),
        };
        Self::new(Code::WorkCeilingExceeded, location, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CohortOverlap, ConsumerGateError, LoopBudgetError, StateSourceSide};
    use giwri_grammar::{Name, SlotKind, ValueContractCompatibilityError};

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }

    fn node(text: &str) -> ConsumerGraphNode {
        ConsumerGraphNode::Named(name(text))
    }

    fn assert_refuses(cases: Vec<(ConsumerRefusal, Code, &str)>) {
        for (refusal, code, location) in cases {
            assert_eq!((refusal.code(), refusal.location()), (code, location));
            assert!(
                refusal
                    .to_string()
                    .starts_with(&format!("{location}: {}", refusal.message()))
            );
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive table of graph errors"
    )]
    fn every_graph_error_is_located() {
        use ConsumerGraphError as Graph;
        let a = || name("a");
        assert_refuses(
            [
                (
                    Graph::UnknownNode(node("a")),
                    Code::UnknownProducer,
                    "ritual",
                ),
                (
                    Graph::UnknownNode(ConsumerGraphNode::Exhaustion(a())),
                    Code::UnknownProducer,
                    "ritual",
                ),
                (Graph::DuplicateNode(a()), Code::DuplicateProducer, "ritual"),
                (
                    Graph::MissingVisitBudget(a()),
                    Code::BackEdgeWithoutMaxVisits,
                    "ritual.summon.a",
                ),
                (
                    Graph::InvalidLoopBudget(LoopBudgetError::MissingArgument {
                        entry: a(),
                        argument: name("n"),
                    }),
                    Code::InvalidLoopBudget,
                    "ritual",
                ),
                (
                    Graph::InvalidStateContract(StateContractError::UnknownSource {
                        entry: a(),
                        state: name("s"),
                        side: StateSourceSide::Initial,
                    }),
                    Code::InvalidState,
                    "ritual.summon.a.state.s",
                ),
                (
                    Graph::InvalidInputContract(ConsumerInputError {
                        consumer: a(),
                        input: Some(1),
                        reason: "why",
                    }),
                    Code::InvalidInput,
                    "ritual.summon.a.input[1]",
                ),
                (
                    Graph::InvalidPredicate(ConsumerPredicateError {
                        consumer: a(),
                        predicate: "when",
                        reason: "why",
                    }),
                    Code::InvalidPredicate,
                    "ritual.summon.a.when",
                ),
                (
                    Graph::InvalidResults(ResultAlphabetError::UncomparableField(a())),
                    Code::InvalidPredicate,
                    "ritual.summon.a",
                ),
                (
                    Graph::InvalidResults(ResultAlphabetError::TooManyClasses(a())),
                    Code::ResultAlphabetTooLarge,
                    "ritual.summon.a",
                ),
                (
                    Graph::InvalidTemplateItem {
                        summon: a(),
                        count: 2,
                    },
                    Code::InvalidTemplate,
                    "ritual.summon.a.input",
                ),
                (
                    Graph::UnresolvedExpansionItem(a()),
                    Code::InvalidTemplate,
                    "ritual.summon.a.input",
                ),
                (
                    Graph::InvalidExpansionGroup(a()),
                    Code::GroupOverExpansionWithoutFailFast,
                    "ritual.group.a",
                ),
                (
                    Graph::GatherOutcomesUnderFailFast(a()),
                    Code::GatherOutcomesUnderFailFast,
                    "ritual.gather.a.outcomes",
                ),
                (
                    Graph::StoppedGatherOutcome(a()),
                    Code::InvalidCohort,
                    "ritual.gather.a.outcomes",
                ),
                (
                    Graph::OverlappingCohort {
                        group: a(),
                        overlap: CohortOverlap {
                            members: 2,
                            first: name("x"),
                            second: name("y"),
                        },
                    },
                    Code::CohortOutcomesOverlap,
                    "ritual.group.a.outcomes",
                ),
                (
                    Graph::InvalidGate {
                        summon: a(),
                        error: ConsumerGateError::MixedSelectorKinds,
                    },
                    Code::InvalidGate,
                    "ritual.summon.a.outcomes",
                ),
                (
                    Graph::UnknownScope(a()),
                    Code::ScopeNotConverged,
                    "ritual.summon.a",
                ),
                (
                    Graph::OuterPrevious {
                        consumer: a(),
                        index: 2,
                        outer: name("o"),
                        inner: name("i"),
                    },
                    Code::OuterVisitUnreachable,
                    "ritual.summon.a.input[2]",
                ),
                (
                    Graph::InvalidPreviousInput {
                        consumer: a(),
                        index: 0,
                    },
                    Code::NonOptionalBackEdgeInput,
                    "ritual.summon.a.input[0]",
                ),
                (
                    Graph::UndeliverableInput {
                        consumer: a(),
                        index: 0,
                        producer: node("b"),
                    },
                    Code::UndeliverableInput,
                    "ritual.summon.a.input[0]",
                ),
                (
                    Graph::Skeleton(SkeletonError::UnknownNode(node("a"))),
                    Code::UnknownProducer,
                    "ritual.summon.a",
                ),
                (
                    Graph::Skeleton(SkeletonError::Cycle(node("a"))),
                    Code::UnboundedCycle,
                    "ritual.summon.a",
                ),
            ]
            .map(|(error, code, location)| (error.into(), code, location))
            .into(),
        );
    }

    #[test]
    fn every_cohort_error_is_located() {
        use ConsumerCohortModelError as Model;

        let member = |error| ConsumerGraphError::InvalidCohort {
            group: name("g"),
            error,
        };
        let a = || name("a");
        assert_refuses(
            [
                (
                    ConsumerCohortError::UnsafeMember(a()),
                    Code::UnsafeFailFastMember,
                ),
                (
                    ConsumerCohortError::EffectfulMember(a()),
                    Code::EffectfulFailFastMember,
                ),
                (
                    ConsumerCohortError::MissingRuntime(a()),
                    Code::InvalidCohort,
                ),
            ]
            .map(|(error, code)| (member(error).into(), code, "ritual.group.g"))
            .into(),
        );
        assert_refuses(
            [
                (Model::UnknownSite(a()), "ritual.gather"),
                (Model::InvalidExpansionGroup(a()), "ritual.group.a"),
                (Model::TemplateMember(a()), "ritual.group"),
                (
                    Model::Member(ConsumerCohortError::MissingRuntime(a())),
                    "ritual.group",
                ),
            ]
            .map(|(error, location)| (error.into(), Code::InvalidCohort, location))
            .into(),
        );
        assert_refuses(
            [
                (
                    GroupAdmissionError::Graph(ConsumerGraphError::UnknownScope(a())),
                    Code::ScopeNotConverged,
                    "ritual.summon.a",
                ),
                (
                    GroupAdmissionError::AlternativeLimit { member: a() },
                    Code::TooManyAlternatives,
                    "ritual.summon.a",
                ),
                (
                    GroupAdmissionError::DifferentAdmission {
                        group: name("g"),
                        first: a(),
                        second: name("b"),
                    },
                    Code::GroupMembersNotCoAdmitted,
                    "ritual.group.g.members",
                ),
                (
                    GroupAdmissionError::MemberAncestor {
                        group: name("g"),
                        first: a(),
                        second: name("b"),
                    },
                    Code::GroupMemberAncestor,
                    "ritual.group.g.members",
                ),
            ]
            .map(|(error, code, location)| (error.into(), code, location))
            .into(),
        );
    }

    #[test]
    fn every_loop_error_is_located() {
        use ConsumerLoopValidationError as Loop;
        let a = || node("a");
        let forest = |error| ConsumerRefusal::from(ConsumerGraphError::LoopForest(error));
        assert_refuses(vec![
            (
                forest(LoopForestError::UnknownNode(a())),
                Code::UnknownProducer,
                "ritual.summon.a",
            ),
            (
                forest(LoopForestError::InconsistentSkeletons),
                Code::UnboundedCycle,
                "ritual",
            ),
            (
                forest(LoopForestError::DuplicateEntry(a())),
                Code::OverlappingLoops,
                "ritual.summon.a",
            ),
            (
                forest(LoopForestError::NoBackDependency { entry: a() }),
                Code::MaxVisitsWithoutBackEdge,
                "ritual.summon.a",
            ),
            (
                forest(LoopForestError::BackProducerOutside {
                    entry: a(),
                    producer: node("b"),
                }),
                Code::BackEdgeOnNonMember,
                "ritual.summon.a",
            ),
            (
                forest(LoopForestError::Overlapping {
                    first: a(),
                    second: node("b"),
                }),
                Code::OverlappingLoops,
                "ritual.summon.a",
            ),
            (
                forest(LoopForestError::ParallelSiblings {
                    first: a(),
                    second: ConsumerGraphNode::Exhaustion(name("b")),
                }),
                Code::ParallelSiblingLoops,
                "ritual.summon.a",
            ),
            (
                Loop::Graph(ConsumerGraphError::DuplicateNode(name("a"))).into(),
                Code::DuplicateProducer,
                "ritual",
            ),
            (
                Loop::Group(GroupAdmissionError::AlternativeLimit { member: name("a") }).into(),
                Code::TooManyAlternatives,
                "ritual.summon.a",
            ),
            (
                Loop::StateOutsideLoop {
                    entry: name("a"),
                    state: name("s"),
                }
                .into(),
                Code::InvalidState,
                "ritual.summon.a.state.s",
            ),
            (
                Loop::InitialInsideLoop {
                    entry: name("a"),
                    state: name("s"),
                    producer: name("b"),
                }
                .into(),
                Code::InvalidState,
                "ritual.summon.a.state.s",
            ),
            (
                Loop::PreviousOutsideLoop {
                    entry: name("a"),
                    state: name("s"),
                    producer: name("b"),
                }
                .into(),
                Code::InvalidState,
                "ritual.summon.a.state.s",
            ),
        ]);
    }

    #[test]
    fn every_remaining_error_is_located() {
        let a = || name("a");
        let work = |error: ConsumerWorkError| {
            (
                ConsumerRefusal::from(error),
                Code::WorkCeilingExceeded,
                "ritual",
            )
        };
        assert_refuses(vec![
            (
                StateContractError::InvalidProjection {
                    entry: a(),
                    state: name("s"),
                    side: StateSourceSide::Initial,
                }
                .into(),
                Code::InvalidState,
                "ritual.summon.a.state.s",
            ),
            (
                StateContractError::Incompatible {
                    entry: a(),
                    state: name("s"),
                    side: StateSourceSide::Previous,
                    reason: ValueContractCompatibilityError::KindMismatch {
                        source: SlotKind::File,
                        target: SlotKind::Json,
                    },
                }
                .into(),
                Code::InvalidState,
                "ritual.summon.a.state.s",
            ),
            (
                ConsumerInputError {
                    consumer: a(),
                    input: None,
                    reason: "why",
                }
                .into(),
                Code::InvalidInput,
                "ritual.summon.a.stdin",
            ),
            (
                ConsumerPredicateError {
                    consumer: a(),
                    predicate: "again",
                    reason: NAMES_COHORT_MEMBER,
                }
                .into(),
                Code::PredicateNamesCohortMember,
                "ritual.summon.a.again",
            ),
            (
                ExactReuseError::Graph(ConsumerGraphError::DuplicateNode(a())).into(),
                Code::DuplicateProducer,
                "ritual",
            ),
            (
                ExactReuseError::InvalidConditionalInput {
                    consumer: a(),
                    index: 0,
                }
                .into(),
                Code::PreviousVisitUnstable,
                "ritual.summon.a.input[0]",
            ),
            (
                ExactReuseError::WithoutVaryingInput {
                    member: a(),
                    entry: name("e"),
                }
                .into(),
                Code::ExactReuseWithoutVaryingInput,
                "ritual.summon.a.reuse",
            ),
            (
                ConsumerWorkError::Budget(LoopBudgetError::InvalidShape {
                    entry: a(),
                    argument: name("n"),
                })
                .into(),
                Code::InvalidLoopBudget,
                "ritual",
            ),
            (
                ConsumerWorkError::NestingLimit { entry: a() }.into(),
                Code::WorkCeilingExceeded,
                "ritual.summon.a",
            ),
            work(ConsumerWorkError::CeilingExceeded),
            work(ConsumerWorkError::MissingScope(a())),
            work(ConsumerWorkError::UnknownScope(a())),
            work(ConsumerWorkError::MissingExpansionCeiling(a())),
            work(ConsumerWorkError::UnknownTemplate(a())),
            work(ConsumerWorkError::InvalidForest),
        ]);
    }
}
