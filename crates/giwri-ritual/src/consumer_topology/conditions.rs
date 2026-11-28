//! Conditions, as the topology spells and orders them.

use super::{TopologyCondition, TopologyTest};
use crate::condition_normalization::{attempt_record, detail_record, exact_comparison_record};
use crate::document_normalization::member;
use crate::{AdmissionCondition, ConsumerGraphNode};
use giwri_domain::CanonicalJson;

/// The id of a dependency-graph node.
pub(crate) fn graph_id(node: &ConsumerGraphNode) -> String {
    match node {
        ConsumerGraphNode::Named(name) => name.to_string(),
        ConsumerGraphNode::Exhaustion(name) => format!("{name}.exhaustion"),
    }
}

/// One normalized condition. A condition on a value fixed before any node
/// runs has no producer; contract validation refuses those.
pub(crate) fn condition(condition: &AdmissionCondition) -> Option<TopologyCondition> {
    let producer = graph_id(&condition.node()?);
    let test = match condition {
        AdmissionCondition::Outcome { any_of, .. } => TopologyTest::Outcome {
            any_of: any_of.iter().cloned().collect(),
        },
        AdmissionCondition::Disposition {
            disposition,
            detail,
            attempt,
            ..
        } => TopologyTest::Disposition {
            disposition: *disposition,
            detail: detail.as_ref().map(detail_record),
            attempt: attempt.map(attempt_record),
        },
        AdmissionCondition::Value { path, comparison } => TopologyTest::Value {
            path: path.to_string(),
            comparison: exact_comparison_record(comparison),
        },
        AdmissionCondition::Exhausted(_) => TopologyTest::Exhausted,
    };
    Some(TopologyCondition { producer, test })
}

/// The canonical record of a condition, which orders conditions.
pub(crate) fn record(condition: &TopologyCondition) -> CanonicalJson {
    let mut members = vec![member(
        "producer",
        CanonicalJson::string(condition.producer.as_str()),
    )];
    let test = |name: &str| member("test", CanonicalJson::string(name));
    match &condition.test {
        TopologyTest::Outcome { any_of } => {
            members.push(test("outcome"));
            members.push(member(
                "any_of",
                CanonicalJson::array(
                    any_of
                        .iter()
                        .map(|label| CanonicalJson::string(label.as_str())),
                ),
            ));
        }
        TopologyTest::Disposition {
            disposition,
            detail,
            attempt,
        } => {
            members.push(test("disposition"));
            members.push(member(
                "disposition",
                CanonicalJson::string(disposition.key()),
            ));
            members.extend(detail.iter().map(|detail| member("detail", detail.clone())));
            members.extend(
                attempt
                    .iter()
                    .map(|attempt| member("attempt", attempt.clone())),
            );
        }
        TopologyTest::Value { path, comparison } => {
            members.push(test("value"));
            members.push(member("path", CanonicalJson::string(path.as_str())));
            members.push(member("comparison", comparison.clone()));
        }
        TopologyTest::Exhausted => members.push(test("exhausted")),
    }
    CanonicalJson::object_of_distinct_members(members)
}

/// The bytes that order a list of conditions.
pub(crate) fn key(conditions: &[TopologyCondition]) -> Vec<u8> {
    CanonicalJson::array(conditions.iter().map(record)).to_canonical_bytes()
}
