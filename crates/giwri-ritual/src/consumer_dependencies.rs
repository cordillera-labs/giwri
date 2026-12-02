//! Dependency references extracted from consumer declarations.

use giwri_grammar::{
    AdmissionAtom, AdmissionPredicate, AdmissionValueSource, BoundarySummon, ConsumerControl,
    ConsumerInputSource, ConsumerSummon, Name,
};

/// The producer of a dependency. Expansion items are resolved to their site
/// only when template membership is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerDependencySource {
    Node(Name),
    Exhaustion(Name),
    ExpansionItem,
}

impl ConsumerDependencySource {
    /// The graph node this source names. An expansion item names none until
    /// its template's site is known.
    pub(crate) fn graph_node(self) -> Option<crate::ConsumerGraphNode> {
        match self {
            Self::Node(name) => Some(crate::ConsumerGraphNode::Named(name)),
            Self::Exhaustion(name) => Some(crate::ConsumerGraphNode::Exhaustion(name)),
            Self::ExpansionItem => None,
        }
    }
}

/// Why a consumer names a source. Input indices remain attached for later
/// previous-visit classification and located diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsumerDependencyUse {
    Input {
        index: usize,
        optional: bool,
    },
    /// A selected source is required only when its classifier label holds;
    /// never interpret this as an optional historical read.
    GuardedInput {
        index: usize,
    },
    /// Classifier proof must settle even when guarded source is excluded.
    InputGuard {
        index: usize,
    },
    Stdin,
    /// The resolved value a Publish Summon writes out.
    Publish,
    When,
    Again,
    Initial(Name),
    Previous(Name),
    Collection,
    Template,
    CohortMember,
    GatherSite,
    Exhaustion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerDependency {
    pub source: ConsumerDependencySource,
    pub usage: ConsumerDependencyUse,
}

/// Every reference of one Summon: its control declarations plus, for a Publish
/// boundary, the value it publishes. A Publish declares no inputs, so without
/// this its source would not order it at all.
#[must_use]
pub fn summon_dependencies(summon: &ConsumerSummon) -> Vec<ConsumerDependency> {
    let mut dependencies = consumer_dependencies(&summon.control);
    if let Some(BoundarySummon::Publish(publish)) = &summon.boundary
        && !publish.from.producer.is_reserved_producer()
    {
        dependencies.push(ConsumerDependency {
            source: ConsumerDependencySource::Node(publish.from.producer.clone()),
            usage: ConsumerDependencyUse::Publish,
        });
    }
    dependencies
}

/// Extract a Summon's references without guessing scope, previous-visit
/// classification, or template site. External invocation and Capture values
/// have no graph producer and are omitted. Self-references remain visible to
/// classification; the graph builder decides which are back dependencies.
#[must_use]
pub fn consumer_dependencies(control: &ConsumerControl) -> Vec<ConsumerDependency> {
    let mut dependencies = Vec::new();
    for (index, input) in control.inputs.iter().enumerate() {
        let source = match &input.source {
            ConsumerInputSource::Semantic(path) => source(&path.source),
            ConsumerInputSource::Evidence(slot) => {
                Some(ConsumerDependencySource::Node(slot.producer.clone()))
            }
        };
        push(
            &mut dependencies,
            source,
            if input.when.is_some() {
                ConsumerDependencyUse::GuardedInput { index }
            } else {
                ConsumerDependencyUse::Input {
                    index,
                    optional: input.optional(),
                }
            },
        );
        // Selection depends on the classifier's current occurrence, even
        // when the guarded value itself is proven absent.
        if let Some(guard) = &input.when {
            predicate_dependencies(
                guard,
                ConsumerDependencyUse::InputGuard { index },
                &mut dependencies,
            );
        }
    }
    if let Some(stdin) = &control.stdin {
        push(
            &mut dependencies,
            source(&stdin.source.source),
            ConsumerDependencyUse::Stdin,
        );
    }
    if let Some(predicate) = control.effective_when() {
        predicate_dependencies(&predicate, ConsumerDependencyUse::When, &mut dependencies);
    }
    if let Some(predicate) = &control.again {
        predicate_dependencies(predicate, ConsumerDependencyUse::Again, &mut dependencies);
    }
    for (name, state) in &control.state {
        push(
            &mut dependencies,
            source(&state.initial.source),
            ConsumerDependencyUse::Initial(name.clone()),
        );
        push(
            &mut dependencies,
            source(&state.previous.source),
            ConsumerDependencyUse::Previous(name.clone()),
        );
    }
    dependencies
}

fn source(source: &AdmissionValueSource) -> Option<ConsumerDependencySource> {
    match source {
        AdmissionValueSource::Invocation(_) | AdmissionValueSource::ProjectCapture => None,
        AdmissionValueSource::ExpansionItem => Some(ConsumerDependencySource::ExpansionItem),
        AdmissionValueSource::Slot(slot) => {
            Some(ConsumerDependencySource::Node(slot.producer.clone()))
        }
        AdmissionValueSource::Disposition(producer)
        | AdmissionValueSource::State {
            entry: producer, ..
        }
        | AdmissionValueSource::Iteration {
            entry: producer, ..
        } => Some(ConsumerDependencySource::Node(producer.clone())),
    }
}

fn predicate_dependencies(
    predicate: &AdmissionPredicate,
    usage: ConsumerDependencyUse,
    out: &mut Vec<ConsumerDependency>,
) {
    match predicate {
        AdmissionPredicate::Atom(atom) => {
            let producer = match atom {
                AdmissionAtom::Outcome { producer, .. }
                | AdmissionAtom::Disposition { producer, .. } => {
                    Some(ConsumerDependencySource::Node(producer.clone()))
                }
                AdmissionAtom::Value { path, .. } => source(&path.source),
                AdmissionAtom::Exhausted(entry) => {
                    Some(ConsumerDependencySource::Exhaustion(entry.clone()))
                }
            };
            push(out, producer, usage);
        }
        AdmissionPredicate::All(children) | AdmissionPredicate::Any(children) => {
            for child in children {
                predicate_dependencies(child, usage.clone(), out);
            }
        }
    }
}

fn push(
    out: &mut Vec<ConsumerDependency>,
    source: Option<ConsumerDependencySource>,
    usage: ConsumerDependencyUse,
) {
    if let Some(source) = source {
        out.push(ConsumerDependency { source, usage });
    }
}
