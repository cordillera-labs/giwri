//! Distribution of admission predicates into alternatives.

use crate::ConsumerGraphNode;
use giwri_domain::Disposition;
use giwri_grammar::{
    AdmissionAtom, AdmissionValuePath, AdmissionValueSource, Name, RouteAttempt, RouteComparison,
    RouteDetail,
};
use std::collections::BTreeSet;

/// An admission predicate with application-specific settled-fact atoms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionPredicate<A> {
    Atom(A),
    All(Vec<Self>),
    Any(Vec<Self>),
}

/// Normalization would exceed the caller's analysis budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlternativeLimitExceeded;

/// Distributes conjunction over disjunction, retaining authored atom and
/// alternative order. Duplicate alternatives remain distinct for validation.
///
/// # Errors
///
/// Returns [`AlternativeLimitExceeded`] before constructing more alternatives
/// than `limit`, including intermediate expansions.
pub fn normalize_admission<A: Clone>(
    predicate: &AdmissionPredicate<A>,
    limit: usize,
) -> Result<Vec<Vec<A>>, AlternativeLimitExceeded> {
    match predicate {
        AdmissionPredicate::Atom(atom) => {
            if limit == 0 {
                return Err(AlternativeLimitExceeded);
            }
            Ok(vec![vec![atom.clone()]])
        }
        AdmissionPredicate::Any(children) => {
            let mut output = Vec::new();
            for child in children {
                let alternatives = normalize_admission(child, limit)?;
                if alternatives.len() > limit.saturating_sub(output.len()) {
                    return Err(AlternativeLimitExceeded);
                }
                output.extend(alternatives);
            }
            Ok(output)
        }
        AdmissionPredicate::All(children) => {
            let mut output = vec![Vec::new()];
            for child in children {
                // An empty factor makes the whole product empty, regardless
                // of the remaining factors or the alternative budget.
                if output.is_empty() {
                    return Ok(output);
                }
                let alternatives = normalize_admission(child, limit)?;
                let count = output
                    .len()
                    .checked_mul(alternatives.len())
                    .filter(|count| *count <= limit)
                    .ok_or(AlternativeLimitExceeded)?;
                let mut product = Vec::with_capacity(count);
                for prefix in &output {
                    for suffix in &alternatives {
                        let mut combined = prefix.clone();
                        combined.extend_from_slice(suffix);
                        product.push(combined);
                    }
                }
                output = product;
            }
            if output.len() > limit {
                return Err(AlternativeLimitExceeded);
            }
            Ok(output)
        }
    }
}

/// One settled-fact test of a normalized alternative.
///
/// It differs from [`giwri_grammar::AdmissionAtom`] in one respect: an
/// outcome test carries the set of labels it accepts. A disjunction of labels
/// of one completed classifier is a single membership test over that
/// classifier's immutable outcome set, so labels that hold together cannot
/// become competing alternatives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmissionCondition {
    /// The producer resolved with at least one of these labels.
    Outcome {
        producer: Name,
        any_of: BTreeSet<Name>,
    },
    Disposition {
        producer: Name,
        disposition: Disposition,
        detail: Option<RouteDetail>,
        attempt: Option<RouteAttempt>,
    },
    Value {
        path: AdmissionValuePath,
        comparison: RouteComparison,
    },
    Exhausted(Name),
}

impl From<&AdmissionAtom> for AdmissionCondition {
    fn from(atom: &AdmissionAtom) -> Self {
        match atom {
            AdmissionAtom::Outcome { producer, outcome } => Self::Outcome {
                producer: producer.clone(),
                any_of: BTreeSet::from([outcome.clone()]),
            },
            AdmissionAtom::Disposition {
                producer,
                disposition,
                detail,
                attempt,
            } => Self::Disposition {
                producer: producer.clone(),
                disposition: *disposition,
                detail: detail.clone(),
                attempt: *attempt,
            },
            AdmissionAtom::Value { path, comparison } => Self::Value {
                path: path.clone(),
                comparison: comparison.clone(),
            },
            AdmissionAtom::Exhausted(entry) => Self::Exhausted(entry.clone()),
        }
    }
}

impl AdmissionCondition {
    /// The graph node whose settlement this condition tests. Values supplied
    /// before any Summon runs have none.
    #[must_use]
    pub fn node(&self) -> Option<ConsumerGraphNode> {
        match self {
            Self::Outcome { producer, .. } | Self::Disposition { producer, .. } => {
                Some(ConsumerGraphNode::Named(producer.clone()))
            }
            Self::Exhausted(name) => Some(ConsumerGraphNode::Exhaustion(name.clone())),
            Self::Value { path, .. } => match &path.source {
                AdmissionValueSource::Slot(slot) => {
                    Some(ConsumerGraphNode::Named(slot.producer.clone()))
                }
                AdmissionValueSource::Disposition(name)
                | AdmissionValueSource::State { entry: name, .. }
                | AdmissionValueSource::Iteration { entry: name, .. } => {
                    Some(ConsumerGraphNode::Named(name.clone()))
                }
                AdmissionValueSource::Invocation(_)
                | AdmissionValueSource::ProjectCapture
                | AdmissionValueSource::ExpansionItem => None,
            },
        }
    }
}

/// The one membership test a disjunction of one classifier's labels denotes.
fn one_classifier(children: &[giwri_grammar::AdmissionPredicate]) -> Option<AdmissionCondition> {
    let mut classifier: Option<&Name> = None;
    let mut any_of = BTreeSet::new();
    for child in children {
        let giwri_grammar::AdmissionPredicate::Atom(AdmissionAtom::Outcome { producer, outcome }) =
            child
        else {
            return None;
        };
        if classifier.is_some_and(|first| first != producer) {
            return None;
        }
        classifier = Some(producer);
        any_of.insert(outcome.clone());
    }
    classifier.map(|producer| AdmissionCondition::Outcome {
        producer: producer.clone(),
        any_of,
    })
}

/// Normalize the grammar's settled-fact predicate to alternatives.
///
/// # Errors
///
/// Returns [`AlternativeLimitExceeded`] if distribution exceeds `limit`.
pub fn normalize_authored_admission(
    predicate: &giwri_grammar::AdmissionPredicate,
    limit: usize,
) -> Result<Vec<Vec<AdmissionCondition>>, AlternativeLimitExceeded> {
    fn convert(
        predicate: &giwri_grammar::AdmissionPredicate,
    ) -> AdmissionPredicate<AdmissionCondition> {
        match predicate {
            giwri_grammar::AdmissionPredicate::Atom(atom) => {
                AdmissionPredicate::Atom(AdmissionCondition::from(atom))
            }
            giwri_grammar::AdmissionPredicate::All(children) => {
                AdmissionPredicate::All(children.iter().map(convert).collect())
            }
            giwri_grammar::AdmissionPredicate::Any(children) => one_classifier(children)
                .map_or_else(
                    || AdmissionPredicate::Any(children.iter().map(convert).collect()),
                    AdmissionPredicate::Atom,
                ),
        }
    }
    normalize_admission(&convert(predicate), limit)
}
