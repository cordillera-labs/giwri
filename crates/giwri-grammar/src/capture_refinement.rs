//! Whether an explicit Capture selection refines the project's Capture grant
//! or quietly widens past it.
//!
//! A boundary Summon names a `source` subtree and, optionally, its own
//! `include` and `exclude` entries. Those entries are **not** re-based onto the
//! subtree: they stay project-relative, exactly as authored, and the walk that
//! consumes them anchors at the subtree while carrying the project-relative
//! prefix along. That choice is what keeps two things true at once — the
//! subtree root needs no pattern spelling it does not have, and a nested
//! engine-reserved name beneath the source is treated exactly as a whole-project
//! Capture treats it.
//!
//! What is left for this module is therefore pure algebra over
//! [`crate::capture_disposition::disposition`] and
//! [`crate::path_overlap::capture_containment`], with no filesystem anywhere in
//! it and no pattern synthesized from another. It answers one question:
//!
//! > Can this selection observe anything the project's own `[capture]` grant
//! > does not already authorize?
//!
//! # Narrowing is free, widening is a refusal
//!
//! A selection that observes *less* than the grant needs no permission: that is
//! what a selection is for. Three shapes observe more, and each is a located
//! refusal naming the authored entry that caused it:
//!
//! - a `source` outside the grant's effective boundary, which includes every
//!   source under an intentionally empty `include = []` grant, since that grant
//!   authorizes nothing at all;
//! - a `source` or `include` the project `exclude`s, which would re-import
//!   content the project deliberately removed;
//! - an `include` outside the grant while still inside the source. This one
//!   exists only because a source may legitimately sit *above* a granted node
//!   (grant `include = ["a/b"]`, `source = "a"`): the source is a traversal
//!   toward the grant rather than a claim on the whole of `a`, so `a/c` is
//!   inside the source and outside the grant at the same time.
//!
//! # What is checked against the source rather than the grant
//!
//! A selection entry that cannot possibly apply to its own `source` is an
//! authoring mistake rather than an inert entry. It differs from a project-level
//! `[capture]` entry that narrows nothing — which is a warning, because the
//! project boundary is written once and read against content that changes —
//! since a Summon's entries are written in the same table as the `source` they
//! are about, and an entry that cannot reach it says the author meant a
//! different source.
//!
//! # What this module deliberately does not do
//!
//! It does not state the boundary. The one statement of the Capture boundary
//! relation is [`crate::capture_disposition`], in this crate, and both
//! predicates below are that relation read on the domain the pre-checks
//! establish. The effective selection is the relation composed with itself —
//! the grant's answer and the selection's answer conjoined by the walk that
//! traverses them — never a third implementation of the include/exclude
//! algebra written here.

use crate::capture_disposition::{NodeDisposition, disposition};
use crate::path_overlap::{capture_containment, covers};
use crate::project::Capture;
use crate::scope::CapturePattern;
use crate::vocabulary::reserved::ReservedPaths;
use std::fmt;

/// Why an explicit Capture selection is not a refinement of its project grant.
///
/// Every variant carries the authored pattern it is about, because the reader's
/// next action is to open `giwri.toml` or the Ritual document and look at that
/// entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefinementError {
    /// The `source` subtree lies outside everything the project grant includes.
    SourceOutsideGrant {
        /// The offending `source`.
        source: CapturePattern,
    },
    /// The `source` subtree is one the project grant excludes.
    SourceExcluded {
        /// The offending `source`.
        source: CapturePattern,
        /// The project `exclude` entry that removes it.
        exclude: CapturePattern,
    },
    /// A selection `include` cannot be reached from the `source` it accompanies.
    IncludeOutsideSource {
        /// The offending `include`.
        include: CapturePattern,
        /// The `source` it was written beside.
        source: CapturePattern,
    },
    /// A selection `include` would re-import a path the project excludes.
    IncludeExcluded {
        /// The offending `include`.
        include: CapturePattern,
        /// The project `exclude` entry that removes it.
        exclude: CapturePattern,
    },
    /// A selection `include` lies inside the `source` but outside the grant.
    IncludeOutsideGrant {
        /// The offending `include`.
        include: CapturePattern,
    },
    /// A selection `exclude` cannot apply to the `source` it accompanies.
    ExcludeOutsideSource {
        /// The offending `exclude`.
        exclude: CapturePattern,
        /// The `source` it was written beside.
        source: CapturePattern,
    },
}

impl fmt::Display for RefinementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceOutsideGrant { source } => write!(
                f,
                "source '{source}' lies outside everything the project's [capture] include grants"
            ),
            Self::SourceExcluded { source, exclude } => write!(
                f,
                "source '{source}' is removed by the project's [capture] exclude '{exclude}'"
            ),
            Self::IncludeOutsideSource { include, source } => write!(
                f,
                "include '{include}' is not inside its own source '{source}'"
            ),
            Self::IncludeExcluded { include, exclude } => write!(
                f,
                "include '{include}' would re-import content the project's [capture] exclude '{exclude}' removes"
            ),
            Self::IncludeOutsideGrant { include } => write!(
                f,
                "include '{include}' lies outside everything the project's [capture] include grants"
            ),
            Self::ExcludeOutsideSource { exclude, source } => write!(
                f,
                "exclude '{exclude}' cannot apply to its own source '{source}'"
            ),
        }
    }
}

impl std::error::Error for RefinementError {}

/// Whether `pattern` is reachable from `source` — equals it, or sits beneath it.
fn reachable_from(source: &CapturePattern, pattern: &CapturePattern) -> bool {
    covers(source, pattern)
}

/// Whether the project grant's `include` set leaves the *traversal boundary*
/// `source` able to reach anything at all — because `source` is inside an
/// include, or because it is an ancestor of one.
///
/// The symmetric relation is right here and only here. A `source` is where a
/// walk starts, not what it observes: a source above a grant include still
/// observes nothing but what the grant allows, because every entry the walk
/// yields is itself checked against the boundary. Refusing such a source would
/// refuse a Capture that observes exactly what the project authorized, spelled
/// from a directory above it.
///
/// An explicit empty grant leaves nothing observable, and a project-reserved
/// path is reachable whatever the grant's own entries say — which is why the
/// predicate takes the grant's [`ReservedPaths`] rather than deriving a set of
/// its own.
///
/// # Domain
///
/// This is [`disposition`] answering `Included` or `Traverse`, and the two
/// agree **for a source no grant `exclude` covers** — which is exactly the
/// domain [`validate_refinement`] establishes, since its `SourceExcluded`
/// pre-check refuses a covered source before this predicate is consulted. The
/// excludes are deliberately not folded in here: the caller has just scanned
/// them, and a predicate that answered "reachable" by also weighing exclusions
/// would stop being the traversal half of the relation.
fn grant_reaches(grant: &Capture, reserved: &ReservedPaths, source: &CapturePattern) -> bool {
    matches!(
        disposition(grant, reserved, source),
        NodeDisposition::Included | NodeDisposition::Traverse
    )
}

/// Whether the project grant's `include` set *authorizes* `pattern` — the grant
/// equals it or sits above it, and nothing weaker.
///
/// This is the directional half, and the direction is the whole content of it.
/// `docs/boundary-summon-semantics.md` states that an explicit Capture Summon
/// may refine the project's Capture grant and may never widen past it, and a
/// selection `include` is a statement about *what is observed* rather than
/// about where a walk begins. So a grant of `a/b` against a selection include of
/// `a` is not a refinement at all: it is the selection asking for `a` whole,
/// siblings such as `a/c` included, none of which the project granted.
///
/// The symmetric relation would accept it, because `a/b` is contained *by* `a`
/// and containment in either direction is `Some`. That reading is correct for a
/// traversal boundary ([`grant_reaches`]) and wrong for an authorization, and
/// the two are kept apart here rather than left to one predicate that has to
/// mean both.
///
/// An explicit empty grant authorizes nothing. A project-reserved path is
/// authorized whatever the grant's own entries say, which is what lets a
/// Summon select one.
///
/// # Domain
///
/// This is [`disposition`] answering `Included`, and the two agree **for an
/// entry no grant `exclude` covers** — the domain [`validate_refinement`]
/// establishes with its `IncludeExcluded` pre-check, which refuses a covered
/// selection include before this predicate is consulted.
fn grant_authorizes(grant: &Capture, reserved: &ReservedPaths, pattern: &CapturePattern) -> bool {
    disposition(grant, reserved, pattern) == NodeDisposition::Included
}

/// Checks that an explicit Capture selection refines `grant` rather than
/// widening past it.
///
/// # Errors
///
/// Returns the located [`RefinementError`] naming the first authored entry that
/// would observe content the project grant does not authorize, or that cannot
/// apply to the `source` it was written beside.
pub fn validate_refinement(
    grant: &Capture,
    reserved: &ReservedPaths,
    source: &CapturePattern,
    include: &[CapturePattern],
    exclude: &[CapturePattern],
) -> Result<(), RefinementError> {
    if let Some(removed) = grant.exclude.iter().find(|scope| covers(scope, source)) {
        return Err(RefinementError::SourceExcluded {
            source: source.clone(),
            exclude: removed.clone(),
        });
    }
    if !grant_reaches(grant, reserved, source) {
        return Err(RefinementError::SourceOutsideGrant {
            source: source.clone(),
        });
    }

    for entry in include {
        if !reachable_from(source, entry) {
            return Err(RefinementError::IncludeOutsideSource {
                include: entry.clone(),
                source: source.clone(),
            });
        }
        if let Some(removed) = grant.exclude.iter().find(|scope| covers(scope, entry)) {
            return Err(RefinementError::IncludeExcluded {
                include: entry.clone(),
                exclude: removed.clone(),
            });
        }
        if !grant_authorizes(grant, reserved, entry) {
            return Err(RefinementError::IncludeOutsideGrant {
                include: entry.clone(),
            });
        }
    }

    for entry in exclude {
        if capture_containment(source, entry).is_none() {
            return Err(RefinementError::ExcludeOutsideSource {
                exclude: entry.clone(),
                source: source.clone(),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::capture_disposition::{ExcludeIndex, NodeDisposition, cases, disposition, reserved};
    use crate::capture_refinement::{
        RefinementError, grant_authorizes, grant_reaches, validate_refinement,
    };
    use crate::project::Capture;
    use crate::scope::CapturePattern;
    use crate::vocabulary::reserved::ReservedPaths;

    fn pattern(value: &str) -> CapturePattern {
        CapturePattern::new(value).expect("the fixture pattern is a portable scope")
    }

    fn patterns(values: &[&str]) -> Vec<CapturePattern> {
        values.iter().map(|value| pattern(value)).collect()
    }

    fn grant(include: &[&str], exclude: &[&str]) -> Capture {
        Capture {
            include: patterns(include),
            exclude: patterns(exclude),
            unmapped: crate::project::UnmappedPolicy::Warn,
        }
    }

    /// The reserved set a grant with no tracked documents carries. Most cases
    /// here are about the authored table alone, so they read this.
    fn none() -> ReservedPaths {
        ReservedPaths::empty()
    }

    /// A source the grant includes refines rather than widens, and so does a
    /// selection narrowing it further.
    #[test]
    fn a_source_inside_the_grant_is_accepted() {
        let grant = grant(&["results"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("results"), &[], &[]),
            Ok(())
        );
        assert_eq!(
            validate_refinement(
                &grant,
                &none(),
                &pattern("results"),
                &patterns(&["results/reports"]),
                &patterns(&["results/reports/scratch"]),
            ),
            Ok(())
        );
    }

    /// A source strictly inside an explicit grant include is the ordinary
    /// narrowing case.
    #[test]
    fn a_source_beneath_an_explicit_include_is_accepted() {
        let grant = grant(&["a"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a/b"), &[], &[]),
            Ok(())
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &[], &[]),
            Ok(())
        );
    }

    /// Settled decision 6: a source broader than a grant include is valid. The
    /// grant is what bounds the result, so the composed walk yields exactly the
    /// granted part of the subtree rather than the whole of it.
    #[test]
    fn a_source_above_a_grant_include_traverses_rather_than_widens() {
        let grant = grant(&["a/b"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &[], &[]),
            Ok(())
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["a/b"]), &[]),
            Ok(())
        );
    }

    #[test]
    fn a_source_outside_the_grant_entirely_is_refused_naming_it() {
        let grant = grant(&["a"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("elsewhere"), &[], &[]),
            Err(RefinementError::SourceOutsideGrant {
                source: pattern("elsewhere")
            })
        );
    }

    /// An intentionally empty project Capture grants nothing, so there is no
    /// subtree any Summon can select out of it.
    #[test]
    fn an_empty_grant_refuses_every_source() {
        let grant = grant(&[], &[]);
        for source in ["a", "a/b", "results"] {
            assert_eq!(
                validate_refinement(&grant, &none(), &pattern(source), &[], &[]),
                Err(RefinementError::SourceOutsideGrant {
                    source: pattern(source)
                })
            );
        }
    }

    #[test]
    fn a_source_the_project_excludes_is_refused_naming_both_patterns() {
        let grant = grant(&["a"], &["a/secrets"]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a/secrets/keys"), &[], &[]),
            Err(RefinementError::SourceExcluded {
                source: pattern("a/secrets/keys"),
                exclude: pattern("a/secrets"),
            })
        );
    }

    #[test]
    fn a_selection_include_outside_its_own_source_is_refused() {
        let grant = grant(&["a", "b"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["b/c"]), &[]),
            Err(RefinementError::IncludeOutsideSource {
                include: pattern("b/c"),
                source: pattern("a"),
            })
        );
    }

    /// Re-importing a project-excluded path is the widening the grant exists to
    /// prevent, and it is refused whether it is spelled as the source or as one
    /// entry beneath it.
    #[test]
    fn a_selection_include_re_importing_a_project_exclude_is_refused() {
        let grant = grant(&["a"], &["a/secrets"]);
        assert_eq!(
            validate_refinement(
                &grant,
                &none(),
                &pattern("a"),
                &patterns(&["a/secrets"]),
                &[]
            ),
            Err(RefinementError::IncludeExcluded {
                include: pattern("a/secrets"),
                exclude: pattern("a/secrets"),
            })
        );
        assert_eq!(
            validate_refinement(
                &grant,
                &none(),
                &pattern("a"),
                &patterns(&["a/secrets/keys"]),
                &[]
            ),
            Err(RefinementError::IncludeExcluded {
                include: pattern("a/secrets/keys"),
                exclude: pattern("a/secrets"),
            })
        );
    }

    /// The `Traverse` case is where a selection include can still leave the
    /// grant: the source is above the granted node, so a sibling beneath the
    /// source is inside the source and outside the grant.
    #[test]
    fn a_selection_include_outside_the_grant_is_refused_even_inside_the_source() {
        let grant = grant(&["a/b"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["a/c"]), &[]),
            Err(RefinementError::IncludeOutsideGrant {
                include: pattern("a/c")
            })
        );
    }

    /// The ancestor spelling of the same widening, which the sibling case does
    /// not cover. A grant of `a/b` and a selection include of `a` asks for `a`
    /// whole — `a/c` and every other sibling included — and the containment
    /// relation says `Some` in that direction as readily as in the other. What
    /// distinguishes them is which one is the authority and which one is the
    /// request, and only the source is allowed to sit above the grant.
    #[test]
    fn a_selection_include_above_the_grant_is_refused_rather_than_widening_it() {
        let grant = grant(&["a/b"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["a"]), &[]),
            Err(RefinementError::IncludeOutsideGrant {
                include: pattern("a")
            }),
            "a selection may refine the project grant and may never widen past it"
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["a/b"]), &[]),
            Ok(()),
            "the grant itself is still selectable, and so is anything beneath it"
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &patterns(&["a/b/c"]), &[]),
            Ok(())
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &[], &[]),
            Ok(()),
            "a source above the grant is a traversal boundary, not a widening"
        );
    }

    #[test]
    fn a_selection_exclude_that_cannot_apply_to_its_source_is_refused() {
        let grant = grant(&["a"], &[]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &[], &patterns(&["b"])),
            Err(RefinementError::ExcludeOutsideSource {
                exclude: pattern("b"),
                source: pattern("a"),
            })
        );
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("a"), &[], &patterns(&["a"])),
            Ok(()),
            "an exclude that empties its own source is inert, not incoherent"
        );
    }

    /// Every refusal states which authored pattern it is about, because the
    /// author's next action is to go and look at that entry.
    #[test]
    fn every_refusal_reads_as_a_located_sentence() {
        let refusals = [
            RefinementError::SourceOutsideGrant {
                source: pattern("elsewhere"),
            },
            RefinementError::SourceExcluded {
                source: pattern("secrets/keys"),
                exclude: pattern("secrets"),
            },
            RefinementError::IncludeOutsideSource {
                include: pattern("b/c"),
                source: pattern("a"),
            },
            RefinementError::IncludeExcluded {
                include: pattern("a/secrets"),
                exclude: pattern("a/secrets"),
            },
            RefinementError::IncludeOutsideGrant {
                include: pattern("a/c"),
            },
            RefinementError::ExcludeOutsideSource {
                exclude: pattern("b"),
                source: pattern("a"),
            },
        ];
        for refusal in refusals {
            let text = refusal.to_string();
            assert!(
                text.contains('\'') && text.len() > 20,
                "a refusal quotes the entry it is about: {text}"
            );
            assert!(std::error::Error::source(&refusal).is_none());
            assert!(!format!("{refusal:?}").is_empty());
        }
    }

    /// The proper ancestors of `node`, nearest first, as authored patterns.
    fn ancestors(node: &CapturePattern) -> Vec<CapturePattern> {
        let body = node.path().as_str().to_owned();
        let mut out = Vec::new();
        let mut remaining = body.as_str();
        while let Some((head, _)) = remaining.rsplit_once('/') {
            out.push(pattern(head));
            remaining = head;
        }
        out
    }

    /// The two private predicates are the relation, read on the domain the
    /// `SourceExcluded`/`IncludeExcluded` pre-checks establish before either is
    /// consulted: a node no grant `exclude` covers.
    ///
    /// Off that domain the predicates are simply not asked — the pre-checks
    /// refuse first — which is why the excludes are not folded into them.
    #[test]
    fn the_predicates_are_the_relation_on_the_domain_the_pre_checks_establish() {
        for (grant, reserved, node, expected) in cases() {
            if let NodeDisposition::Excluded {
                by: ExcludeIndex::Authored(index),
            } = expected
            {
                let removed = grant.exclude[index].clone();
                assert_eq!(
                    validate_refinement(&grant, &reserved, &node, &[], &[]),
                    Err(RefinementError::SourceExcluded {
                        source: node.clone(),
                        exclude: removed.clone(),
                    }),
                    "a covered source is refused before grant_reaches is asked"
                );
                for ancestor in ancestors(&node) {
                    if !matches!(
                        disposition(&grant, &reserved, &ancestor),
                        NodeDisposition::Included | NodeDisposition::Traverse
                    ) {
                        continue;
                    }
                    assert_eq!(
                        validate_refinement(
                            &grant,
                            &reserved,
                            &ancestor,
                            std::slice::from_ref(&node),
                            &[]
                        ),
                        Err(RefinementError::IncludeExcluded {
                            include: node.clone(),
                            exclude: removed,
                        }),
                        "a covered selection include is refused before grant_authorizes \
is asked: {node} beneath {ancestor}"
                    );
                    break;
                }
                continue;
            }

            assert_eq!(
                grant_reaches(&grant, &reserved, &node),
                matches!(
                    expected,
                    NodeDisposition::Included | NodeDisposition::Traverse
                ),
                "grant_reaches is the traversal half of the relation: {node}"
            );
            assert_eq!(
                grant_authorizes(&grant, &reserved, &node),
                expected == NodeDisposition::Included,
                "grant_authorizes is the authorization half of the relation: {node}"
            );
        }
    }

    /// The two refusals the reserved rule deliberately removes, both of them
    /// for a selection naming a project-reserved path under a grant that does
    /// not name it.
    ///
    /// `grant_reaches` is symmetric containment, so a **source** that is a
    /// reserved path is `SourceOutsideGrant` without the rule;
    /// `grant_authorizes` is directional, so a selection **include** naming a
    /// reserved path beneath an already-reachable source is
    /// `IncludeOutsideGrant` without it. Both now validate, and they are the
    /// whole of what decision 8 permits to move.
    #[test]
    fn a_selection_naming_a_reserved_path_validates_where_it_once_widened() {
        let grant = grant(&["src/"], &[]);
        let bound = reserved(&["rituals/ci.toml"]);
        let unreserved = ReservedPaths::empty();

        assert_eq!(
            validate_refinement(&grant, &unreserved, &pattern("rituals/ci.toml"), &[], &[]),
            Err(RefinementError::SourceOutsideGrant {
                source: pattern("rituals/ci.toml"),
            }),
            "without the reserved rule the source is outside the grant"
        );
        assert_eq!(
            validate_refinement(&grant, &bound, &pattern("rituals/ci.toml"), &[], &[]),
            Ok(()),
            "a reserved source is reachable whatever the grant's own entries say"
        );

        assert_eq!(
            validate_refinement(
                &grant,
                &unreserved,
                &pattern("rituals"),
                &patterns(&["rituals/ci.toml"]),
                &[]
            ),
            Err(RefinementError::SourceOutsideGrant {
                source: pattern("rituals"),
            }),
            "and without it the source above one is outside the grant too"
        );
        assert_eq!(
            validate_refinement(
                &grant,
                &bound,
                &pattern("rituals"),
                &patterns(&["rituals/ci.toml"]),
                &[]
            ),
            Ok(()),
            "a selection include naming a reserved path is authorized"
        );
    }

    /// An exclude that refines an include rather than emptying it leaves the
    /// selection valid and is enforced by the walk, not by the validator.
    #[test]
    fn a_selection_equal_to_a_grant_include_with_a_narrower_exclude_validates() {
        let grant = grant(&["src/"], &["src/generated/"]);
        assert_eq!(
            validate_refinement(&grant, &none(), &pattern("src"), &patterns(&["src/"]), &[]),
            Ok(()),
            "the selection asks for exactly what the grant grants"
        );
    }
}
