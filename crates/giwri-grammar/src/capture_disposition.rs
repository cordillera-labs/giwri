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
//! 1. The **project-reserved manifest** participates whatever the authored
//!    table says, and a proper ancestor of it is traversed to reach it. This
//!    is read before the excludes, because a Capture that omitted the manifest
//!    could not be read back against the grant that produced it
//!    (`docs/boundary-summon-semantics.md` §0). No *parsed* configuration can
//!    put an `exclude` in front of this rule — one that reaches the manifest
//!    does not parse — but [`Capture`]'s fields are public, so the precedence
//!    is stated rather than assumed. Bound Ritual documents are ordinary grant
//!    paths and have no exception here.
//! 2. An `exclude` equal to or containing the node removes it, and the
//!    **first** such entry in authored order is the one named. Excludes are
//!    read before the includes, which is what makes a narrower exclude
//!    refine a broader include at every level.
//! 3. An explicit `include = []` is an intentionally empty Capture and leaves
//!    nothing. It is the authored spelling of "capture no project content",
//!    and it is the *only* way to reach it: `include` is required, so a
//!    manifest that states no grant is refused rather than defaulted.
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
use crate::vocabulary::reserved::ReservedPaths;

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

/// What `capture`, under the project-reserved set `reserved`, says about the
/// node `node` names.
///
/// The rules are tested in the order the module documentation states them.
/// `reserved` is a property of the **grant**: a selection side is asked with
/// [`ReservedPaths::empty`], because a Summon reserves nothing of its own and
/// captures a reserved path only when it names one.
#[must_use]
pub fn disposition(
    capture: &Capture,
    reserved: &ReservedPaths,
    node: &CapturePattern,
) -> NodeDisposition {
    if reserved.paths().iter().any(|scope| covers(scope, node)) {
        return NodeDisposition::Included;
    }
    if reserved
        .paths()
        .iter()
        .any(|scope| capture_containment(scope, node) == Some(Containment::ContainedBy))
    {
        return NodeDisposition::Traverse;
    }
    if let Some(index) = capture.exclude.iter().position(|scope| covers(scope, node)) {
        return NodeDisposition::Excluded {
            by: ExcludeIndex::Authored(index),
        };
    }
    if capture.include.is_empty() {
        return NodeDisposition::Excluded {
            by: ExcludeIndex::EmptyGrant,
        };
    }
    if capture.include.iter().any(|scope| covers(scope, node)) {
        return NodeDisposition::Included;
    }
    if capture
        .include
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
pub(crate) fn capture(include: &[&str], exclude: &[&str]) -> Capture {
    Capture {
        include: include.iter().map(|e| pattern(e)).collect(),
        exclude: exclude.iter().map(|e| pattern(e)).collect(),
        unmapped: crate::project::UnmappedPolicy::Warn,
    }
}

/// A project-reserved set spelled directly, for the rows whose subject is the
/// reserved rule rather than the authored table.
#[cfg(test)]
pub(crate) fn reserved(paths: &[&str]) -> ReservedPaths {
    ReservedPaths::of(paths.iter().map(|e| pattern(e)))
}

/// Every case the grammar crate reads the relation against, one or more per
/// rule, in the order the relation tests them.
#[cfg(test)]
#[allow(
    clippy::too_many_lines,
    reason = "one case list, read as a table; splitting it would hide which rule a row belongs to"
)]
pub(crate) fn cases() -> Vec<(Capture, ReservedPaths, CapturePattern, NodeDisposition)> {
    use ExcludeIndex::{Authored, EmptyGrant};
    use NodeDisposition::{Excluded, Included, Traverse, Unmapped};
    let none = ReservedPaths::empty;
    vec![
        // Rule 1: the project-reserved manifest participates whatever the
        // grant says, because a Capture that omitted it could not be read back
        // against the grant that produced it.
        (
            capture(&["src/"], &[]),
            reserved(&["giwri.toml"]),
            pattern("giwri.toml"),
            Included,
        ),
        (
            capture(&["src/"], &[]),
            reserved(&["rituals/ci.toml"]),
            pattern("rituals/ci.toml"),
            Included,
        ),
        // Synthetic nested scopes pin the generic relation's subtree rule;
        // ProjectConfig itself reserves only the fixed manifest.
        (
            capture(&["src/"], &[]),
            reserved(&["rituals"]),
            pattern("rituals/notes/deep.md"),
            Included,
        ),
        // A proper ancestor of a synthetic reserved path is traversed to reach
        // it, even when the grant maps the ancestor to nothing at all.
        (
            capture(&["src/"], &[]),
            reserved(&["rituals/ci.toml"]),
            pattern("rituals"),
            Traverse,
        ),
        // Rule 1 before rule 2. No parsed configuration reaches these rows —
        // an `exclude` that reaches a reserved path does not parse — but
        // `ProjectConfig`'s fields are public and a hand-built value can put
        // one here, so the precedence is stated where the rule is.
        (
            capture(&["src/"], &["rituals/ci.toml"]),
            reserved(&["rituals/ci.toml"]),
            pattern("rituals/ci.toml"),
            Included,
        ),
        (
            capture(&["src/"], &["rituals/"]),
            reserved(&["rituals/ci.toml"]),
            pattern("rituals"),
            Traverse,
        ),
        // Rule 2: an exclude equal to or containing the node wins outright.
        (
            capture(&["src/"], &["src/generated/"]),
            none(),
            pattern("src/generated"),
            Excluded { by: Authored(0) },
        ),
        (
            capture(&["src/"], &["src/generated/"]),
            none(),
            pattern("src/generated/parser.rs"),
            Excluded { by: Authored(0) },
        ),
        // Rule 2 tie-break: the first covering exclude in authored order.
        (
            capture(&["src/lib.rs"], &["src/", "src/lib.rs"]),
            none(),
            pattern("src/lib.rs"),
            Excluded { by: Authored(0) },
        ),
        (
            capture(&["src/lib.rs"], &["docs/", "src/", "src/lib.rs"]),
            none(),
            pattern("src/lib.rs"),
            Excluded { by: Authored(1) },
        ),
        // Rule 2 before rule 3: an empty grant does not outrank it.
        (
            capture(&[], &["target/"]),
            none(),
            pattern("target/debug"),
            Excluded { by: Authored(0) },
        ),
        // Rule 3: an explicit `include = []` removes everything it does not
        // exclude, and no authored entry is responsible.
        (
            capture(&[], &[]),
            none(),
            pattern("src"),
            Excluded { by: EmptyGrant },
        ),
        (
            capture(&[], &["target/"]),
            none(),
            pattern("src/lib.rs"),
            Excluded { by: EmptyGrant },
        ),
        // Rule 4: an include equal to or containing the node.
        (capture(&["src/"], &[]), none(), pattern("src"), Included),
        (
            capture(&["src/"], &[]),
            none(),
            pattern("src/lib.rs"),
            Included,
        ),
        (
            capture(&["docs/", "src/"], &[]),
            none(),
            pattern("docs/guide.md"),
            Included,
        ),
        // Rule 5: a proper ancestor of an include is traversed, not taken.
        (capture(&["a/b"], &[]), none(), pattern("a"), Traverse),
        (capture(&["a/b/c"], &[]), none(), pattern("a/b"), Traverse),
        // Rule 6: the grant says nothing at all.
        (capture(&["src/"], &[]), none(), pattern("docs"), Unmapped),
        (capture(&["a/b"], &[]), none(), pattern("a/c"), Unmapped),
        // Containment compares bytes, so a differently cased node is neither
        // included by `src/` nor excluded by `target/`.
        (
            capture(&["src/"], &["target/"]),
            none(),
            pattern("Target"),
            Unmapped,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{
        ExcludeIndex, NodeDisposition, ReservedPaths, capture, cases, disposition, pattern,
        reserved,
    };

    /// Every rule of the relation, one row or more per rule, read from the one
    /// case list the crate's other modules read too.
    #[test]
    fn the_relation_answers_every_case_in_the_definition_list() {
        for (grant, reserved, node, expected) in cases() {
            assert_eq!(
                disposition(&grant, &reserved, &node),
                expected,
                "grant {grant:?} with reserved {reserved:?} against node {node}"
            );
        }
    }

    /// The index an `Excluded` answer carries is the authored position, and it
    /// is the first authored position that covers the node.
    #[test]
    fn an_excluded_answer_names_the_first_covering_authored_exclude() {
        for (grant, _, node, expected) in cases() {
            let NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(index),
            } = expected
            else {
                continue;
            };
            // The node is granted on its own, so what the one-entry fixture
            // below answers is the exclude's doing and nothing else's.
            let alone = node.to_authored();
            let named = grant
                .exclude
                .get(index)
                .expect("the index is an authored position in capture.exclude");
            assert_eq!(
                super::disposition(
                    &capture(&[alone.as_str()], &[named.to_string().as_str()]),
                    &ReservedPaths::empty(),
                    &node
                ),
                NodeDisposition::Excluded {
                    by: ExcludeIndex::Authored(0)
                },
                "the entry at capture.exclude[{index}] covers {node} on its own"
            );
            for earlier in &grant.exclude[..index] {
                assert_ne!(
                    super::disposition(
                        &capture(&[alone.as_str()], &[earlier.to_string().as_str()]),
                        &ReservedPaths::empty(),
                        &node
                    ),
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
        let grant = capture(&["src/"], &["src/generated/"]);
        let none = ReservedPaths::empty();
        assert_eq!(
            disposition(&grant, &none, &pattern("src/lib.rs")),
            NodeDisposition::Included
        );
        assert_eq!(
            disposition(&grant, &none, &pattern("src/generated/parser.rs")),
            NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(0)
            }
        );
    }

    /// The reserved rule is read before the excludes and before the grant, so
    /// a tracked document beneath a directory the grant never names still
    /// participates and its parent is still entered.
    #[test]
    fn a_reserved_path_participates_whatever_the_grant_and_the_excludes_say() {
        let grant = capture(&["src/"], &["rituals/"]);
        let bound = reserved(&["rituals/ci.toml"]);
        assert_eq!(
            disposition(&grant, &bound, &pattern("rituals/ci.toml")),
            NodeDisposition::Included
        );
        assert_eq!(
            disposition(&grant, &bound, &pattern("rituals")),
            NodeDisposition::Traverse
        );
        assert_eq!(
            disposition(&grant, &bound, &pattern("rituals/notes")),
            NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(0)
            },
            "the exclude still governs everything the reserved rule does not reach"
        );
    }
}
