//! The one statement of the Capture boundary relation: what an authored
//! `[capture]` table says about one project-relative node.
//!
//! `giwri.toml` is the single authority for the project Capture boundary
//! (`docs/boundary-summon-semantics.md` §0), so the boundary's meaning is
//! stated here, beside the table that carries it, rather than beside any one
//! consumer of it — §3.1 of that document records the decision. Three
//! consumers ask [`disposition`] and none of them restates it: refinement
//! validation ([`crate::validate_refinement`]), the executor's admission walk,
//! which composes this answer with a descent policy of its own, and the
//! authoring feedback [`Capture::useless_narrowing`] reports.
//!
//! The relation is pure: it reads the authored table and the node, touches no
//! filesystem, and synthesizes no pattern from another.
//!
//! # The rules, in the order they are tested
//!
//! 1. An `exclude` equal to or containing the node removes it, and the
//!    **first** such entry in authored order is the one named. Excludes are
//!    read first and unconditionally, which is what makes a narrower exclude
//!    refine a broader include at every level.
//! 2. An omitted `include` is the preservation-first whole-root default, and
//!    everything the excludes leave participates.
//! 3. An explicit `include = []` is an intentionally empty Capture and leaves
//!    nothing.
//! 4. An `include` equal to or containing the node takes it.
//! 5. A node that is a proper ancestor of an `include` is traversed toward it,
//!    not taken.
//! 6. Anything else is [`NodeDisposition::Unmapped`]: the grant says nothing
//!    about it at all.
//!
//! Engine-reserved names never reach here. The walk answers them before it
//! asks, because they are a fact about every project root rather than
//! something an authored table may govern.
//!
//! # Authored order is the index
//!
//! [`ExcludeIndex::Authored`] is a position into `capture.exclude` exactly as
//! parsed: the authored entries are pushed in order with no sort and no
//! dedupe, so the index the relation carries is the one the `capture.exclude[i]`
//! warning locations already name and the entry `capture.exclude[i]` resolves
//! to.

use crate::path_overlap::{Containment, capture_containment, covers};
use crate::project::Capture;
use crate::scope::CapturePattern;

/// Why a node is outside the boundary: which authored `exclude` entry removed
/// it, or that no authored entry is responsible for it at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExcludeIndex {
    /// The position of the entry in `capture.exclude`, in authored order.
    Authored(usize),
    /// No authored `exclude` entry is responsible: the grant authorizes
    /// nothing here. An explicit `include = []` is the authored spelling of
    /// that, and a composed boundary reports a node neither side maps the same
    /// way, because no single authored entry removed it either.
    EmptyGrant,
}

/// What the authored boundary says about one project-relative node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeDisposition {
    /// The node participates, along with everything beneath it no narrower
    /// exclude removes.
    Included,
    /// The node does not participate, but an include sits beneath it.
    Traverse,
    /// The grant removes the node.
    Excluded {
        /// The authored entry that removed it.
        by: ExcludeIndex,
    },
    /// The grant says nothing about the node at all.
    Unmapped,
}

/// What `capture` says about the node `node` names.
///
/// The rules are tested in the order the module documentation states them.
#[must_use]
pub fn disposition(capture: &Capture, node: &CapturePattern) -> NodeDisposition {
    if let Some(index) = capture.exclude.iter().position(|scope| covers(scope, node)) {
        return NodeDisposition::Excluded {
            by: ExcludeIndex::Authored(index),
        };
    }
    let Some(include) = capture.include.as_ref() else {
        return NodeDisposition::Included;
    };
    if include.is_empty() {
        return NodeDisposition::Excluded {
            by: ExcludeIndex::EmptyGrant,
        };
    }
    if include.iter().any(|scope| covers(scope, node)) {
        return NodeDisposition::Included;
    }
    if include
        .iter()
        .any(|scope| capture_containment(scope, node) == Some(Containment::ContainedBy))
    {
        return NodeDisposition::Traverse;
    }
    NodeDisposition::Unmapped
}

#[cfg(test)]
pub(crate) fn pattern(value: &str) -> CapturePattern {
    CapturePattern::new(value).expect("the fixture pattern is a portable scope")
}

#[cfg(test)]
pub(crate) fn capture(include: Option<&[&str]>, exclude: &[&str]) -> Capture {
    Capture {
        include: include.map(|entries| entries.iter().map(|e| pattern(e)).collect()),
        exclude: exclude.iter().map(|e| pattern(e)).collect(),
    }
}

/// Every case the grammar crate reads the relation against, one or more per
/// rule, in the order the relation tests them.
#[cfg(test)]
pub(crate) fn cases() -> Vec<(Capture, CapturePattern, NodeDisposition)> {
    use ExcludeIndex::{Authored, EmptyGrant};
    use NodeDisposition::{Excluded, Included, Traverse, Unmapped};
    vec![
        // Rule 2: an exclude equal to or containing the node wins outright.
        (
            capture(Some(&["src/"]), &["src/generated/"]),
            pattern("src/generated"),
            Excluded { by: Authored(0) },
        ),
        (
            capture(Some(&["src/"]), &["src/generated/"]),
            pattern("src/generated/parser.rs"),
            Excluded { by: Authored(0) },
        ),
        // Rule 2 tie-break: the first covering exclude in authored order.
        (
            capture(Some(&["src/lib.rs"]), &["src/", "src/lib.rs"]),
            pattern("src/lib.rs"),
            Excluded { by: Authored(0) },
        ),
        (
            capture(Some(&["src/lib.rs"]), &["docs/", "src/", "src/lib.rs"]),
            pattern("src/lib.rs"),
            Excluded { by: Authored(1) },
        ),
        // Rule 2 before rule 3: the whole-root default does not outrank it.
        (
            capture(None, &["secrets/"]),
            pattern("secrets/keys"),
            Excluded { by: Authored(0) },
        ),
        // Rule 2 before rule 4: an empty grant does not outrank it either.
        (
            capture(Some(&[]), &["target/"]),
            pattern("target/debug"),
            Excluded { by: Authored(0) },
        ),
        // Rule 3: `include` absent is the whole-root default.
        (capture(None, &[]), pattern("src/lib.rs"), Included),
        (
            capture(None, &["secrets/"]),
            pattern("src/lib.rs"),
            Included,
        ),
        (capture(None, &["secrets/"]), pattern("elsewhere"), Included),
        // Rule 4: an explicit `include = []` removes everything it does not
        // exclude, and no authored entry is responsible.
        (
            capture(Some(&[]), &[]),
            pattern("src"),
            Excluded { by: EmptyGrant },
        ),
        (
            capture(Some(&[]), &["target/"]),
            pattern("src/lib.rs"),
            Excluded { by: EmptyGrant },
        ),
        // Rule 5: an include equal to or containing the node.
        (capture(Some(&["src/"]), &[]), pattern("src"), Included),
        (
            capture(Some(&["src/"]), &[]),
            pattern("src/lib.rs"),
            Included,
        ),
        (
            capture(Some(&["docs/", "src/"]), &[]),
            pattern("docs/guide.md"),
            Included,
        ),
        // Rule 6: a proper ancestor of an include is traversed, not taken.
        (capture(Some(&["a/b"]), &[]), pattern("a"), Traverse),
        (capture(Some(&["a/b/c"]), &[]), pattern("a/b"), Traverse),
        // Rule 7: the grant says nothing at all.
        (capture(Some(&["src/"]), &[]), pattern("docs"), Unmapped),
        (capture(Some(&["a/b"]), &[]), pattern("a/c"), Unmapped),
        // Containment compares bytes, so a differently cased node is neither
        // included by `src/` nor excluded by `target/`.
        (
            capture(Some(&["src/"]), &["target/"]),
            pattern("Target"),
            Unmapped,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{ExcludeIndex, NodeDisposition, capture, cases, disposition, pattern};

    /// Every rule of the relation, one row or more per rule, read from the one
    /// case list the crate's other modules read too.
    #[test]
    fn the_relation_answers_every_case_in_the_definition_list() {
        for (grant, node, expected) in cases() {
            assert_eq!(
                disposition(&grant, &node),
                expected,
                "grant {grant:?} against node {node}"
            );
        }
    }

    /// The index an `Excluded` answer carries is the authored position, and it
    /// is the first authored position that covers the node.
    #[test]
    fn an_excluded_answer_names_the_first_covering_authored_exclude() {
        for (grant, node, expected) in cases() {
            let NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(index),
            } = expected
            else {
                continue;
            };
            let named = grant
                .exclude
                .get(index)
                .expect("the index is an authored position in capture.exclude");
            assert_eq!(
                super::disposition(&capture(None, &[named.to_string().as_str()]), &node),
                NodeDisposition::Excluded {
                    by: ExcludeIndex::Authored(0)
                },
                "the entry at capture.exclude[{index}] covers {node} on its own"
            );
            for earlier in &grant.exclude[..index] {
                assert_ne!(
                    super::disposition(&capture(None, &[earlier.to_string().as_str()]), &node),
                    NodeDisposition::Excluded {
                        by: ExcludeIndex::Authored(0)
                    },
                    "no exclude authored before capture.exclude[{index}] covers {node}"
                );
            }
        }
    }

    /// An exclude that covers nothing the node names leaves the rest of the
    /// relation to answer, so the tie-break above is about covering entries
    /// only.
    #[test]
    fn a_narrower_exclude_inside_an_include_removes_only_what_it_covers() {
        let grant = capture(Some(&["src/"]), &["src/generated/"]);
        assert_eq!(
            disposition(&grant, &pattern("src/lib.rs")),
            NodeDisposition::Included
        );
        assert_eq!(
            disposition(&grant, &pattern("src/generated/parser.rs")),
            NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(0)
            }
        );
    }
}
