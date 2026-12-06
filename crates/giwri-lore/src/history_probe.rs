//! Fixtures the facade's own tests build histories from.
//!
//! The probe exists so a test can say what it is about — a stale frontier, a
//! rival succession, a forged identity claim — without first spelling out six
//! record constructions. It builds only through the ordinary public operations,
//! so a fixture can never establish a history the engine itself could not.

use crate::lore_store::{IdenticalContentPolicy, LoreStore, RecordIntent, RivalPolicy};
use giwri_domain::{
    Assurance, AuthorityContext, ClockQuality, Interface, InvocationCause, ObservationTimestamp,
    PrincipalRef, PrincipalUse, SelectionSource,
};
use giwri_grammar::{Name, RitualBinding};
use giwri_history::{
    BloodlineId, GrimoireId, HistoryIdentity, RitualRevision, RitualRevisionId, scion,
};
use giwri_ritual::DocumentIdentity;
use tempfile::TempDir;

/// The identity of one working document, which every divergence comparison is
/// taken against.
pub(crate) fn identity(text: &str) -> DocumentIdentity {
    DocumentIdentity::compute(text)
        .expect("the probe's fixtures are documents")
        .0
}

/// An ordinary direct-invocation authority context.
///
/// Fixed rather than observed, so a test that compares two record bodies is
/// comparing what the test is about rather than two clock readings.
pub(crate) fn authority() -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(1_700_000_000_000, ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        ),
        InvocationCause::Direct {
            interface: Interface::Cli,
        },
        "01920000-0000-7000-8000-000000000001"
            .parse()
            .expect("the probe spells a version 7 UUID"),
    )
}

pub(crate) fn name(value: &str) -> Name {
    Name::new(value).expect("the probe names are authored names")
}

/// A project with one tracked Ritual, and the identities its binding names.
pub(crate) struct Probe {
    pub(crate) directory: TempDir,
    pub(crate) store: LoreStore,
    pub(crate) grimoire: GrimoireId,
    pub(crate) bloodline: BloodlineId,
    pub(crate) root: RitualRevisionId,
}

impl Probe {
    /// A minimal Ritual root document.
    pub(crate) const BASE: &'static str = concat!(
        giwri_grammar::schema_line!(),
        "\n",
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"ci\"\nentries = [\"only\"]\n\n",
        "[ritual.summon.only]\ncommand = [\"make\"]\n",
    );

    /// The same workflow with a comment: different bytes, identical semantics.
    pub(crate) fn commented() -> String {
        format!("# a note\n{}", Self::BASE)
    }

    /// A changed workflow: the `[ritual]` domain's identity moves.
    pub(crate) fn edited() -> String {
        Self::BASE.replace("[\"make\"]", "[\"make\", \"release\"]")
    }

    /// A tracked project: a Grimoire, its Root, a Bloodline, and its first
    /// selection.
    pub(crate) fn new() -> Self {
        let directory = TempDir::new().expect("a temporary project root");
        let mut store = LoreStore::initialize(directory.path()).expect("the substrate initializes");
        let registration = store
            .track(&authority(), &name("ci"), "ci.toml", Self::BASE)
            .expect("tracking establishes a Grimoire");
        let continuation = registration
            .continuation
            .clone()
            .expect("tracking establishes a continuation");
        Self {
            grimoire: registration.grimoire,
            bloodline: continuation.bloodline,
            root: registration.root_revision.id(),
            directory,
            store,
        }
    }

    /// An empty project: a substrate with no history at all.
    pub(crate) fn bare() -> (TempDir, LoreStore) {
        let directory = TempDir::new().expect("a temporary project root");
        let store = LoreStore::initialize(directory.path()).expect("the substrate initializes");
        (directory, store)
    }

    /// The binding a project would declare to consume this Grimoire.
    pub(crate) fn binding(&self) -> RitualBinding {
        RitualBinding {
            path: giwri_domain::LogicalPath::new("ci.toml").expect("a portable path"),
            grimoire: Some(self.grimoire.as_record_id()),
            default_bloodline: Some(self.bloodline.as_record_id()),
            fill: std::collections::BTreeMap::new(),
        }
    }

    /// The same binding with no maintained continuation named.
    pub(crate) fn binding_without_bloodline(&self) -> RitualBinding {
        RitualBinding {
            default_bloodline: None,
            ..self.binding()
        }
    }

    pub(crate) fn bound(&self) -> crate::divergence::BoundRitual {
        self.store
            .resolve("ci", &self.binding())
            .expect("the probe's own binding resolves")
    }

    /// One ordinary authoring event against the current Scion.
    pub(crate) fn record(&mut self, text: &str) -> RitualRevisionId {
        let bound = self.bound();
        let outcome = self
            .store
            .record(
                &authority(),
                &bound,
                "ci.toml",
                text,
                &RecordIntent {
                    expected: None,
                    identical: IdenticalContentPolicy::Refuse,
                    rivals: RivalPolicy::Refuse,
                },
            )
            .expect("an ordinary authoring event is recorded");
        assert!(
            outcome.is_complete(),
            "the probe's ordinary recording also advances"
        );
        outcome.revision.id()
    }

    /// The revision this project's Bloodline currently nominates.
    pub(crate) fn scion(&self) -> giwri_history::Selection {
        scion(self.store.history(), self.bloodline)
    }

    /// A `RitualRevision` carrying one document's identities, for comparisons
    /// that need a revision rather than a whole history.
    ///
    /// It is the Root of its own Grimoire, so a comparison against it is a
    /// comparison against one authoring observation and nothing else.
    pub(crate) fn revision(&mut self, text: &str) -> RitualRevision {
        let registration = self
            .store
            .track(&authority(), &name("probe"), "probe.toml", text)
            .expect("tracking establishes a Grimoire");
        *registration.root_revision
    }
}
