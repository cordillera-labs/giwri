//! Two-level comparison of a working definition against the revision the
//! store has registered for it.
//!
//! The document snapshot and the per-domain normalized identities are
//! different identity roles, so divergence has two levels by construction and
//! never one:
//!
//! - the working text digests to the head revision's snapshot: the file is
//!   **clean**;
//! - the snapshot differs but every normalized domain identity matches: the
//!   file is **textually diverged and semantically identical** — a comment, a
//!   reflowed table, a reordered key. There is nothing to reconcile;
//! - a normalized domain identity differs: the file carries **unregistered
//!   workflow changes**, and the domains that changed are named.
//!
//! A domain that is absent has no identity, and absence is not an empty
//! record: adding or removing a `[fault_overlay]` or `[metadata]` domain is a
//! change of that domain's identity, not a change of nothing.

use crate::revision_records::{DefinitionRevisionRecord, RegisteredRitual};
use giwri_core::ContentDigest;
use giwri_definition::DocumentIdentity;
use std::fmt;

/// One independently normalized semantic domain of a Ritual root document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivergedDomain {
    /// The `[ritual]` domain: the workflow itself.
    Ritual,
    /// The `[fault_overlay]` domain.
    FaultOverlay,
    /// The `[metadata]` domain: descriptive run metadata.
    RunMetadata,
}

impl DivergedDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ritual => "ritual",
            Self::FaultOverlay => "fault_overlay",
            Self::RunMetadata => "run_metadata",
        }
    }
}

impl fmt::Display for DivergedDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a working definition stands against its registered revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergence {
    /// The working bytes are the registered bytes.
    Clean,
    /// The bytes changed; no domain's content identity did.
    TextuallyDiverged,
    /// At least one domain's content identity changed: unregistered workflow
    /// changes, never silently invented lineage. The list is non-empty.
    SemanticallyDiverged(Vec<DivergedDomain>),
}

impl Divergence {
    /// Compares a working document's identities against a registered revision.
    #[must_use]
    pub fn between(head: &DefinitionRevisionRecord, working: &DocumentIdentity) -> Self {
        let mut domains = Vec::new();
        if head.normalized_definition != working.normalized_definition() {
            domains.push(DivergedDomain::Ritual);
        }
        if head.normalized_fault_overlay != working.normalized_fault_overlay() {
            domains.push(DivergedDomain::FaultOverlay);
        }
        if head.normalized_run_metadata != working.normalized_run_metadata() {
            domains.push(DivergedDomain::RunMetadata);
        }
        if !domains.is_empty() {
            return Self::SemanticallyDiverged(domains);
        }
        if head.definition_text == working.definition_text() {
            Self::Clean
        } else {
            Self::TextuallyDiverged
        }
    }

    /// Whether the working bytes are exactly the registered bytes.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        matches!(self, Self::Clean)
    }

    /// The domains whose content identity changed, empty unless the working
    /// definition carries unregistered workflow changes.
    #[must_use]
    pub fn diverged_domains(&self) -> &[DivergedDomain] {
        match self {
            Self::Clean | Self::TextuallyDiverged => &[],
            Self::SemanticallyDiverged(domains) => domains,
        }
    }
}

/// What the store knows about one working definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RitualStatus {
    /// A Ritual is registered at this path.
    Tracked {
        /// The registration, including the head this divergence was taken
        /// against.
        ritual: RegisteredRitual,
        /// The head revision record itself.
        head: Box<DefinitionRevisionRecord>,
        /// How the working definition stands against that head.
        divergence: Divergence,
    },
    /// No Ritual is registered at this path.
    Untracked {
        /// The revision whose exact authored bytes these are, when the store
        /// already holds them. Copy/paste transport is provenance-neutral, so
        /// exact content identity may recover a known origin without any
        /// import command having been invoked.
        recovered_origin: Option<Box<DefinitionRevisionRecord>>,
        /// The working definition's own snapshot identity, whether or not it
        /// recovered an origin.
        definition_text: ContentDigest,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_core::{DefinitionRevisionId, DigestDomain, LogicalPath, WorkflowLineageId};
    use giwri_definition::Name;

    const BASE: &str = concat!(
        "giwri_schema = \"0.0.1\"\n\n",
        "[ritual]\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );

    fn identity(text: &str) -> DocumentIdentity {
        DocumentIdentity::compute(text)
            .expect("the fixture is a document")
            .0
    }

    fn record(text: &str) -> DefinitionRevisionRecord {
        let identity = identity(text);
        DefinitionRevisionRecord {
            revision: DefinitionRevisionId::generate(),
            lineage: WorkflowLineageId::generate(),
            parents: Vec::new(),
            binding: crate::revision_records::BindingStatus::Bound,
            origin: crate::revision_records::RevisionOrigin::Registered,
            definition_text: identity.definition_text(),
            normalized_definition: identity.normalized_definition(),
            normalized_fault_overlay: identity.normalized_fault_overlay(),
            normalized_run_metadata: identity.normalized_run_metadata(),
            definition_schema_version: giwri_definition::SCHEMA_VERSION.to_owned(),
            provenance_note: None,
        }
    }

    #[test]
    fn identical_bytes_are_clean() {
        let divergence = Divergence::between(&record(BASE), &identity(BASE));

        assert_eq!(divergence, Divergence::Clean);
        assert!(divergence.is_clean());
        assert_eq!(divergence.diverged_domains(), &[]);
    }

    #[test]
    fn a_comment_only_edit_is_textual_divergence_alone() {
        let commented = format!("# the pipeline that builds everything\n{BASE}");
        let divergence = Divergence::between(&record(BASE), &identity(&commented));

        assert_eq!(divergence, Divergence::TextuallyDiverged);
        assert!(!divergence.is_clean());
        assert_eq!(divergence.diverged_domains(), &[]);
    }

    #[test]
    fn a_changed_workflow_names_the_ritual_domain() {
        let edited = BASE.replace("[\"make\"]", "[\"make\", \"release\"]");
        let divergence = Divergence::between(&record(BASE), &identity(&edited));

        assert_eq!(
            divergence,
            Divergence::SemanticallyDiverged(vec![DivergedDomain::Ritual])
        );
        assert_eq!(divergence.diverged_domains(), &[DivergedDomain::Ritual]);
    }

    #[test]
    fn appearing_and_disappearing_optional_domains_are_semantic_divergence() {
        let faulted = format!(
            "{BASE}\n[fault_overlay]\nroot_seed = \"b7f2a6e1c9d84f3aa210e5c7b8914d02\"\nderivation = \"giwri-fault-prng-v1\"\n\n[[fault_overlay.rule]]\ntarget = \"only\"\nfamily = \"process-kill\"\nprobability = 0.05\n"
        );
        let described = format!("{BASE}\n[metadata]\nowner = \"platform\"\n");

        assert_eq!(
            Divergence::between(&record(BASE), &identity(&faulted)),
            Divergence::SemanticallyDiverged(vec![DivergedDomain::FaultOverlay])
        );
        assert_eq!(
            Divergence::between(&record(&faulted), &identity(BASE)),
            Divergence::SemanticallyDiverged(vec![DivergedDomain::FaultOverlay])
        );
        assert_eq!(
            Divergence::between(&record(BASE), &identity(&described)),
            Divergence::SemanticallyDiverged(vec![DivergedDomain::RunMetadata])
        );
    }

    #[test]
    fn every_diverged_domain_can_be_reported_at_once() {
        let everything = format!(
            "{}\n[fault_overlay]\nroot_seed = \"b7f2a6e1c9d84f3aa210e5c7b8914d02\"\nderivation = \"giwri-fault-prng-v1\"\n\n[[fault_overlay.rule]]\ntarget = \"only\"\nfamily = \"process-kill\"\nprobability = 0.05\n\n[metadata]\nowner = \"platform\"\n",
            BASE.replace("[\"make\"]", "[\"make\", \"release\"]")
        );
        let divergence = Divergence::between(&record(BASE), &identity(&everything));

        assert_eq!(
            divergence,
            Divergence::SemanticallyDiverged(vec![
                DivergedDomain::Ritual,
                DivergedDomain::FaultOverlay,
                DivergedDomain::RunMetadata,
            ])
        );
    }

    #[test]
    fn every_domain_renders_its_stable_word() {
        let cases = [
            (DivergedDomain::Ritual, "ritual"),
            (DivergedDomain::FaultOverlay, "fault_overlay"),
            (DivergedDomain::RunMetadata, "run_metadata"),
        ];
        for (domain, word) in cases {
            assert_eq!(domain.to_string(), word);
            assert_eq!(domain.as_str(), word);
        }
    }

    #[test]
    fn a_status_carries_either_a_registration_or_a_recovered_origin() {
        let head = record(BASE);
        let tracked = RitualStatus::Tracked {
            ritual: RegisteredRitual {
                lineage: head.lineage,
                name: Name::new("ci").expect("valid name"),
                tracked_path: LogicalPath::new("ci.toml").expect("valid path"),
                head: head.revision,
            },
            head: Box::new(head.clone()),
            divergence: Divergence::Clean,
        };
        let untracked = RitualStatus::Untracked {
            recovered_origin: Some(Box::new(head.clone())),
            definition_text: head.definition_text,
        };

        assert_ne!(tracked, untracked);
        assert_eq!(tracked.clone(), tracked);
        assert!(format!("{untracked:?}").contains("Untracked"));
        assert_eq!(head.definition_text.domain(), DigestDomain::DefinitionText);
    }
}
