//! Capture: the ordinary ingress from a mutable project root into immutable
//! GIWRI state.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §1:
//!
//! > **Capture** observes a mutable filesystem state, canonicalizes it as
//! > immutable logical content, preserves any novel content, and records a
//! > durable Capture observation/reference.
//! >
//! > Capture therefore inherently composes preservation and recording.
//! >
//! > Capture does not require a Ritual, GraphInstance, Activation, or Waking. A
//! > standalone user operation must be possible so manually edited files can
//! > enter GIWRI history without running a workflow.
//!
//! [`capture`] is that operation and takes no execution identity at all. There
//! is no `GraphInstance` parameter to leave `None` and no Activation to invent:
//! `docs/persistence-schema-freeze-requirements.md` §11's "Standalone Capture
//! must not require fake GraphInstance/Activation/Waking identities" is a
//! property of this signature rather than a rule somebody has to keep.
//!
//! # Preserve, then Record, in that order and no other
//!
//! > **Preserve values before recording facts that name them.**
//!
//! The walk preserves every observed value bottom-up and hands back a
//! [`giwri_store::Preserved`] proof for the root tree; only then is the record
//! body preserved, and only then does the registry admit the observation.
//! [`giwri_store::RecordTransaction::admit`] accepts nothing but that proof, so
//! the order is the type system's rather than this module's good intentions.
//! What an interruption leaves is therefore always readable: unreferenced
//! content in the store proves nothing was recorded, while a recorded Capture
//! always names a tree the store can produce.
//!
//! # An observation is not its content
//!
//! §11 again:
//!
//! > A capture observation should be distinct from content identity. Two
//! > captures at different times may point to the same `TreeDigest` without
//! > duplicating bytes or falsely becoming one historical observation.
//!
//! So [`CaptureRecord`] carries a fresh [`CaptureObservationId`] every time,
//! while the tree it names converges by content. Capturing an unchanged project
//! twice preserves no new bytes and creates two genuinely distinct historical
//! facts — which is the whole point, because *when it was observed, by whom, and
//! from where* is exactly what a tree digest cannot say.
//!
//! # What rides along, and what it may never do
//!
//! Git provenance is annotation on the observation. It explains where a Captured
//! state came from; it never participates in what was Captured. A Capture with
//! no Git anywhere is complete, and two roots at different revisions holding
//! identical content still converge on one `TreeDigest`.
//!
//! # Deliberately not here
//!
//! No Publish, no project-state lineage, no Chronicle or Quill, and no
//! incremental Capture. Recording a Capture never nominates it as anything: a
//! Chronicle's Quill moves by an explicit selection that is a separate record
//! family, and this one has no opinion about it.

use crate::capture_walk::{
    CaptureBoundary, CaptureError, Classification, RefinedBoundary, UnmatchedPattern,
    classify_root_at, preserve_root_at, preserve_subtree_at, stage_root_at,
};
use crate::git_provenance::{GitProvenance, observe_git_at};
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, member, parsed, record_identity, string_array,
};
use crate::reserved_name_policy::ReservedNamePolicy;
use giwri_domain::{
    AuthorityContext, CaptureObservationId, ContentDigest, DigestDomain, RecordId, RecordKind,
};
use giwri_domain::{
    AuthorityEnvelopeError, CanonicalJson, authority_envelope, read_authority_envelope,
};
use giwri_grammar::{
    Capture, CaptureSummon, CaptureWarning, ProjectConfig, RefinementError, ReservedPaths,
    UnmappedPolicy, validate_refinement,
};
use giwri_store::{
    ContentStore, Finalized, PhysicalObjectStore, RecordRegistry, RecordTransaction, StoreError,
};
use giwri_threshold::anchored_walk::Directory;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Where the Captured content was observed, and under which authored boundary.
///
/// This is the "portable external source/root/scope evidence"
/// `docs/persistence-schema-freeze-requirements.md` §11 requires, and it is
/// evidence rather than identity: a project moved to another machine has a
/// different root and the same `TreeDigest`. The boundary travels with it in the
/// spelling the author wrote, because a reader asking *why is this file not
/// here* is asking about the authored entries rather than about a set this
/// module derived from them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRootEvidence {
    root: PathBuf,
    include: Option<Vec<String>>,
    exclude: Vec<String>,
    reserved: Option<Vec<String>>,
}

impl SourceRootEvidence {
    /// The evidence for observing `root` under `config`'s authored boundary,
    /// resolved against the project-reserved set `reserved` the walk used.
    ///
    /// `reserved` is taken rather than re-derived from `config` so that the
    /// array a record carries is the set its own walk was given, by
    /// construction rather than by two derivations agreeing.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>, config: &ProjectConfig, reserved: &ReservedPaths) -> Self {
        Self {
            root: root.into(),
            include: Some(
                config
                    .capture
                    .include
                    .iter()
                    .map(giwri_grammar::CapturePattern::to_authored)
                    .collect(),
            ),
            exclude: config
                .capture
                .exclude
                .iter()
                .map(giwri_grammar::CapturePattern::to_authored)
                .collect(),
            reserved: Some(reserved.to_authored()),
        }
    }

    /// The external mutable root that was observed.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The authored `include` entries. Always present on a record written at
    /// `0.5.0` or later, where `include` is the required grant; absent only on
    /// a record written before it, whose author relied on the whole-root
    /// default the surface no longer has. Absence and an empty list are
    /// different boundaries and stay different here.
    #[must_use]
    pub fn include(&self) -> Option<&[String]> {
        self.include.as_deref()
    }

    /// The resolved project-reserved paths the walk always captured. In the
    /// current project surface this is the fixed `giwri.toml` manifest; bound
    /// Ritual documents are captured only through the explicit Capture grant.
    ///
    /// Always present on a record written at `0.5.0` or later, so a reader
    /// re-derives the boundary from the record alone rather than from a
    /// `giwri.toml` that may since have been edited. Absent on a record
    /// written before the member existed.
    #[must_use]
    pub fn reserved(&self) -> Option<&[String]> {
        self.reserved.as_deref()
    }

    /// The authored `exclude` entries.
    #[must_use]
    pub fn exclude(&self) -> &[String] {
        &self.exclude
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            (
                "exclude".to_owned(),
                CanonicalJson::array(self.exclude.iter().map(CanonicalJson::string)),
            ),
            (
                "root".to_owned(),
                CanonicalJson::string(self.root.to_string_lossy()),
            ),
        ];
        if let Some(include) = &self.include {
            members.push((
                "include".to_owned(),
                CanonicalJson::array(include.iter().map(CanonicalJson::string)),
            ));
        }
        if let Some(reserved) = &self.reserved {
            members.push((
                "reserved".to_owned(),
                CanonicalJson::array(reserved.iter().map(CanonicalJson::string)),
            ));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The evidence one recorded `source` object states.
    ///
    /// Absence and an empty list stay different across the round trip, because
    /// they are different boundaries: an absent `include` is a record written
    /// before the allowlist, under the whole-root default the surface has
    /// since retired, and an empty one authorizes nothing.
    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            root: PathBuf::from(reader.text("root")?),
            include: match reader.optional_member("include") {
                None => None,
                Some(_) => Some(string_array(reader, "include")?),
            },
            exclude: string_array(reader, "exclude")?,
            reserved: match reader.optional_member("reserved") {
                None => None,
                Some(_) => Some(string_array(reader, "reserved")?),
            },
        })
    }
}

/// One durable observation that a mutable project root became immutable GIWRI
/// state.
///
/// Its identity is its own `UUIDv7`, minted per observation; the tree it names
/// is content-derived and shared with every other Capture of that content. The
/// two identity classes never substitute for one another, which is why this
/// record can converge on a digest without converging on a fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRecord {
    observation: CaptureObservationId,
    tree: ContentDigest,
    source: SourceRootEvidence,
    selection: Option<SelectionEvidence>,
    git: Option<GitProvenance>,
    authority: AuthorityContext,
}

/// The effective authored selection used by an explicit boundary Capture.
///
/// This is absent, rather than an empty object, for a whole-project Capture:
/// those established records retain their exact canonical bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionEvidence {
    source: String,
    include: Vec<String>,
    exclude: Vec<String>,
}

impl SelectionEvidence {
    /// The authored source this Capture Summon named.
    ///
    /// Spelled as the author wrote it. The evidence exists to say what the
    /// boundary was *asked for*, so a reader comparing a record against a
    /// definition compares the same strings rather than a normalization of one
    /// against the other.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The authored `include` patterns, empty when the author wrote none — in
    /// which case the boundary observed the source's own scope.
    #[must_use]
    pub fn include(&self) -> &[String] {
        &self.include
    }

    /// The authored `exclude` patterns, empty when the author wrote none.
    #[must_use]
    pub fn exclude(&self) -> &[String] {
        &self.exclude
    }

    fn from_summon(summon: &CaptureSummon) -> Self {
        Self {
            source: summon.source.to_authored(),
            include: summon
                .include
                .iter()
                .map(giwri_grammar::CapturePattern::to_authored)
                .collect(),
            exclude: summon
                .exclude
                .iter()
                .map(giwri_grammar::CapturePattern::to_authored)
                .collect(),
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            (
                "exclude".to_owned(),
                CanonicalJson::array(self.exclude.iter().map(CanonicalJson::string)),
            ),
            (
                "include".to_owned(),
                CanonicalJson::array(self.include.iter().map(CanonicalJson::string)),
            ),
            ("source".to_owned(), CanonicalJson::string(&self.source)),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        Ok(Self {
            source: reader.text("source")?.to_owned(),
            include: string_array(reader, "include")?,
            exclude: string_array(reader, "exclude")?,
        })
    }
}

impl CaptureRecord {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::Capture;

    /// The record for one observation of `tree`.
    #[must_use]
    pub const fn new(
        observation: CaptureObservationId,
        tree: ContentDigest,
        source: SourceRootEvidence,
        git: Option<GitProvenance>,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            observation,
            tree,
            source,
            selection: None,
            git,
            authority,
        }
    }

    /// This observation's own identity.
    #[must_use]
    pub const fn observation(&self) -> CaptureObservationId {
        self.observation
    }

    /// The identity the registry admits this observation under.
    ///
    /// A Capture observation and its record identity are one `UUIDv7` seen from
    /// two vocabularies rather than two identities to keep in agreement, so the
    /// record identity is derived here instead of being carried beside the
    /// observation identity.
    ///
    /// # Panics
    ///
    /// Cannot panic: a [`CaptureObservationId`] is a validated version 7 UUID,
    /// which is exactly what [`RecordId::new`] requires.
    #[must_use]
    pub fn id(&self) -> RecordId {
        RecordId::new(RecordKind::Capture, self.observation.as_uuid())
            .expect("an observation identity is already a version 7 UUID")
    }

    /// The immutable project state this Capture preserved.
    #[must_use]
    pub const fn tree(&self) -> ContentDigest {
        self.tree
    }

    /// Where the content was observed, and under which authored boundary.
    #[must_use]
    pub const fn source(&self) -> &SourceRootEvidence {
        &self.source
    }

    /// The boundary Summon's authored selection, for a subtree Capture.
    #[must_use]
    pub const fn selection(&self) -> Option<&SelectionEvidence> {
        self.selection.as_ref()
    }

    /// What Git said, if anything did.
    #[must_use]
    pub const fn git(&self) -> Option<&GitProvenance> {
        self.git.as_ref()
    }

    /// Whose authority was exercised, when, and why.
    #[must_use]
    pub const fn authority(&self) -> &AuthorityContext {
        &self.authority
    }

    /// The canonical RFC 8785 bytes of this record body.
    ///
    /// # Errors
    ///
    /// Returns [`AuthorityEnvelopeError`] when the envelope's wall-clock reading
    /// has no exact canonical JSON number. Nothing else here can fail.
    pub fn to_canonical_bytes(&self) -> Result<Vec<u8>, AuthorityEnvelopeError> {
        let mut members = vec![
            member("authority", authority_envelope(&self.authority)?),
            member("id", CanonicalJson::string(self.id().to_string())),
            member("source", self.source.to_canonical_value()),
            member("tree", CanonicalJson::string(self.tree.to_string())),
        ];
        if let Some(git) = &self.git {
            members.push(member("git", git.to_canonical_value()));
        }
        if let Some(selection) = &self.selection {
            members.push(member("selection", selection.to_canonical_value()));
        }
        Ok(body(members))
    }

    /// The observation one recorded body states.
    ///
    /// Beside [`CaptureRecord::to_canonical_bytes`], which it inverts exactly:
    /// the identity is read back out of `id` and the observation identity is
    /// derived from it by the same one-identity-two-vocabularies rule
    /// [`CaptureRecord::id`] writes it under. The authority envelope is read by
    /// the one canonical reader that sits beside the encoder that wrote it.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing,
    /// is the wrong shape, or names nothing this build admits — an `id` from
    /// another record family included.
    ///
    /// # Panics
    ///
    /// Cannot panic: a [`RecordId`] that parsed is already a validated version
    /// 7 UUID, which is exactly what [`CaptureObservationId::from_uuid`]
    /// requires.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        BodyReader::of_record(&parsed_body, |reader| {
            let id: RecordId = record_identity(reader, RecordKind::Capture)?;
            let observation = CaptureObservationId::from_uuid(id.as_uuid())
                .expect("a record identity is already a version 7 UUID");
            Ok(Self {
                observation,
                tree: reader.digest("tree", DigestDomain::Tree)?,
                source: reader.object("source", SourceRootEvidence::decode)?,
                selection: match reader.optional_member("selection") {
                    None => None,
                    Some(_) => Some(reader.object("selection", SelectionEvidence::decode)?),
                },
                git: match reader.optional_member("git") {
                    None => None,
                    Some(_) => Some(reader.object("git", GitProvenance::decode)?),
                },
                authority: read_authority_envelope(reader, "authority")?,
            })
        })
    }
}

/// One observation of the *host* the walk made, rather than of the authored
/// surface.
///
/// Separated from [`CaptureWarning`] by type because the two are answerable
/// from different places: an authored narrowing is a fact about `giwri.toml`
/// alone, and this is a fact about what was actually beneath the project root
/// when the walk ran. A caller that merged them would be free to print a host
/// observation about a node the host was never asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostWarning {
    /// The shallowest node the project's Capture grant neither includes nor
    /// excludes. It is the one root reported for that unmapped subtree.
    /// Admission treats it as a leaf; the read-only classifier may list names
    /// beneath it to resolve reachable grant entries, but never inspects or
    /// captures that content.
    UnmappedRoot {
        /// The project-relative node, as the walk composed it.
        path: String,
    },
    /// One reachable authored Capture pattern that has no matching host node.
    UnmatchedPattern {
        /// The authored table, index and entry that did not match.
        entry: UnmatchedPattern,
    },
}

impl Classification {
    /// The host observations this report carries, in the same order as its
    /// unmapped roots followed by its unmatched authored entries.
    #[must_use]
    pub fn host_warnings(&self) -> Vec<HostWarning> {
        self.unmapped
            .iter()
            .cloned()
            .map(|path| HostWarning::UnmappedRoot { path })
            .chain(
                self.unmatched
                    .iter()
                    .cloned()
                    .map(|entry| HostWarning::UnmatchedPattern { entry }),
            )
            .collect()
    }
}

/// What one completed Capture produced.
#[derive(Debug, Clone)]
pub struct CaptureOutcome {
    record: CaptureRecord,
    warnings: Vec<CaptureWarning>,
    host_warnings: Vec<HostWarning>,
    finalized: Finalized,
}

impl CaptureOutcome {
    /// The admitted observation.
    #[must_use]
    pub const fn record(&self) -> &CaptureRecord {
        &self.record
    }

    /// The immutable project state, for a caller that wants only the identity.
    #[must_use]
    pub const fn tree(&self) -> ContentDigest {
        self.record.tree
    }

    /// Every authored narrowing that is valid but narrows nothing.
    ///
    /// A useless narrowing is a loud warning and never a rejection, so these
    /// accompany a Capture that succeeded rather than explaining one that did
    /// not. They are the definition layer's own diagnosis, carried rather than
    /// re-derived.
    #[must_use]
    pub fn warnings(&self) -> &[CaptureWarning] {
        &self.warnings
    }

    /// Every observation of the host this Capture's own walk made.
    ///
    /// Derived from what the admission walk stopped at, never from the
    /// configuration, which is why it is a separate family from
    /// [`Self::warnings`]. An explicit Capture Summon derives none: a
    /// selection conjoined with the grant answers `Excluded` wherever the
    /// grant alone would answer `Unmapped`, so a classification of a selection
    /// is not a thing and the empty list is the only honest value.
    #[must_use]
    pub fn host_warnings(&self) -> &[HostWarning] {
        &self.host_warnings
    }

    /// The registry admissions this Capture finalized.
    #[must_use]
    pub const fn finalized(&self) -> &Finalized {
        &self.finalized
    }
}

/// Why a Capture did not complete.
#[derive(Debug)]
pub enum CaptureFailure {
    /// An explicit selection would observe content the project's own Capture
    /// grant does not authorize. Refused before anything is observed at all.
    Refinement(RefinementError),
    /// The mutable root could not be observed truthfully.
    Observation(CaptureError),
    /// The observation could not be canonicalized.
    Encoding(AuthorityEnvelopeError),
    /// The observation could not become durable or authoritative.
    Storage(StoreError),
    /// The project root pathname stopped naming the directory this Capture
    /// anchored itself to.
    Displaced {
        /// The pathname that no longer names the anchored root.
        root: PathBuf,
    },
}

/// Why an **admission** Capture did not complete.
///
/// A superset of [`CaptureFailure`] by exactly one variant, and the type split
/// is what keeps that variant off the explicit-Summon path: [`capture_within`]
/// and [`capture_within_at`] keep returning [`CaptureFailure`], which cannot
/// express a refusal, so a boundary Summon's catch-all can never be handed one
/// to record as a durable `BoundaryFailure`.
#[derive(Debug)]
pub enum AdmissionCaptureFailure {
    /// Every way a Capture of either family can fail.
    Capture(CaptureFailure),
    /// The effective unmapped policy is `refuse` and the grant left at least
    /// one node beneath the project root unspoken for.
    ///
    /// The walk stages observed content in an unlinked temporary file until
    /// this policy is known, so this refusal discards the staged bytes without
    /// writing them to CAS or admitting a record.
    UnmappedRefused {
        /// The shallowest unmapped node of each unspoken subtree.
        roots: Vec<String>,
    },
}

impl fmt::Display for AdmissionCaptureFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capture(error) => error.fmt(f),
            Self::UnmappedRefused { roots } => write!(
                f,
                "the project's Capture grant neither includes nor excludes {} \
                 ({}), and the effective unmapped policy is \"refuse\", so this \
                 admission Capture was refused before observed content was \
                 written to the object store or any record was admitted",
                if roots.len() == 1 {
                    "one node"
                } else {
                    "several nodes"
                },
                roots.join(", ")
            ),
        }
    }
}

impl std::error::Error for AdmissionCaptureFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Capture(error) => Some(error),
            Self::UnmappedRefused { .. } => None,
        }
    }
}

impl From<CaptureFailure> for AdmissionCaptureFailure {
    fn from(error: CaptureFailure) -> Self {
        Self::Capture(error)
    }
}

impl From<CaptureError> for AdmissionCaptureFailure {
    fn from(error: CaptureError) -> Self {
        Self::Capture(CaptureFailure::Observation(error))
    }
}

/// The spelling a durable refusal uses where a host pathname would otherwise go.
///
/// A refusal reaches `BoundaryFailure.refusal`, which is durable and portable —
/// the same artifact on every machine that reads the project's history — so a
/// pathname composed on one operator's host is the one thing in it that means
/// nothing to anyone else. Where the statement is *about* the project root
/// there is no project-relative spelling to reduce to, because the root is the
/// thing being spoken of, so it is named generically instead. The pathname
/// itself stays on the variant for the operator-facing channel; what crosses
/// into history is this token.
///
/// Spelled as one word rather than two: a refusal is read back by whatever
/// splits a message on whitespace — a log filter, a grep, a report column — and
/// a token that breaks into `<project` and `root>` under any of them stops
/// being one thing to match on.
pub(crate) const PROJECT_ROOT_TOKEN: &str = "<project_root>";

impl fmt::Display for CaptureFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refinement(error) => error.fmt(f),
            Self::Observation(error) => error.fmt(f),
            Self::Encoding(error) => error.fmt(f),
            Self::Storage(error) => error.fmt(f),
            // `root` is deliberately not written: see [`PROJECT_ROOT_TOKEN`].
            Self::Displaced { .. } => write!(
                f,
                "{PROJECT_ROOT_TOKEN} stopped naming the directory this Capture anchored \
                 itself to, so nothing it observed can be stated as that project's state"
            ),
        }
    }
}

impl std::error::Error for CaptureFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refinement(error) => Some(error),
            Self::Observation(error) => Some(error),
            Self::Encoding(error) => Some(error),
            Self::Storage(error) => Some(error),
            Self::Displaced { .. } => None,
        }
    }
}

impl From<RefinementError> for CaptureFailure {
    fn from(error: RefinementError) -> Self {
        Self::Refinement(error)
    }
}

impl From<CaptureError> for CaptureFailure {
    fn from(error: CaptureError) -> Self {
        Self::Observation(error)
    }
}

impl From<AuthorityEnvelopeError> for CaptureFailure {
    fn from(error: AuthorityEnvelopeError) -> Self {
        Self::Encoding(error)
    }
}

impl From<StoreError> for CaptureFailure {
    fn from(error: StoreError) -> Self {
        Self::Storage(error)
    }
}

/// Captures the mutable project state at `root` under `config`'s boundary,
/// preserving every observed value and then recording one observation of it.
///
/// No execution identity is involved or accepted. This is the standalone
/// operation a person invokes over a manually edited project, and the same
/// operation graph-instance initialization will call to obtain its `R0`.
///
/// `unmapped` is the **already-resolved** effective policy for nodes the grant
/// neither includes nor excludes, and it is the only answer this layer has:
/// `config.capture.unmapped` is the project scope's *input* to a resolution the
/// caller takes, and is never read here. The parameter is taken even though
/// this entry has no production caller, because [`capture`] and [`capture_at`]
/// are one pair and an asymmetric pair would make a policy bypass
/// representable.
///
/// # Errors
///
/// Returns [`CaptureFailure::Observation`] when the root cannot be observed
/// truthfully — an unreadable, unnameable, unlocatable, or unrepresentable
/// entry is refused rather than silently omitted — [`CaptureFailure::Encoding`]
/// when the authority envelope has no canonical spelling, and
/// [`CaptureFailure::Storage`] when preservation or admission did not complete.
/// A useless authored narrowing is never among them: it is a warning on a
/// Capture that succeeded. Under [`UnmappedPolicy::Refuse`] an unmapped node is
/// [`AdmissionCaptureFailure::UnmappedRefused`], raised before anything is
/// recorded.
pub fn capture<P, R>(
    root: &Path,
    config: &ProjectConfig,
    unmapped: UnmappedPolicy,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<CaptureOutcome, AdmissionCaptureFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let anchored = ProjectAnchor::open(root).map_err(|source| {
        CaptureFailure::Observation(CaptureError::Unreadable {
            path: root.to_path_buf(),
            source,
        })
    })?;
    capture_at(&anchored, config, unmapped, authority, content, registry)
}

/// One held project root, and the pathname it was opened by.
///
/// A Capture has several stages, and more than one of them can only be given a
/// *pathname*: the engine substrate opens its own files beneath the root, and
/// Git is an external program that takes a directory argument. A pathname is
/// re-resolved at every one of those stages, and a component of it renamed or
/// replaced in between makes each stage describe a different directory — so the
/// configuration that says what may be observed, the substrate the observation
/// is written to, and the bytes actually walked need not be one project at all.
///
/// A held descriptor cannot be redirected, so this is what the stages are bound
/// to. Names beneath the root are read through it; the walk resolves through it;
/// and where a pathname has to be handed out anyway, [`Self::confirm`] states
/// that the path still names this directory on both sides of that stage. What
/// remains is the instant *inside* such a stage, which nothing short of the
/// external interface taking a descriptor could close — and which is stated here
/// rather than left to be assumed away.
#[derive(Debug)]
pub struct ProjectAnchor {
    held: Directory,
    path: PathBuf,
}

impl ProjectAnchor {
    /// Opens `path` and holds it.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the root cannot be opened.
    pub fn open(path: &Path) -> io::Result<Self> {
        Ok(Self {
            held: Directory::open(path)?,
            path: path.to_path_buf(),
        })
    }

    /// The pathname this root was opened by, for the stages that can take
    /// nothing else and for locating a refusal.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// A pathname that resolves *through* the held descriptor, for the stages
    /// that can take nothing but a path.
    ///
    /// Several things an invocation must do beneath the project root are
    /// external interfaces that accept a pathname and nothing else: the content
    /// index and the object store compose their own layout beneath a root, the
    /// materialization cache derives its locations from one, and the engine's
    /// runtime cache is anchored beneath one. Handing those the pathname the
    /// operator spelled reopens the very seam this type exists to close — every
    /// one of them resolves it again, and a component renamed in between sends
    /// engine-private state into a directory that stopped being this project.
    ///
    /// A `/proc/self/fd/<n>` name is the resolution those interfaces can be
    /// given instead. It is a pathname in the only sense they need — it can be
    /// joined, created beneath, and opened — and it resolves to the object this
    /// anchor holds rather than to whatever the operator's spelling means now.
    /// There is no directory entry in it for anything to rename, which is the
    /// same property [`Directory::descriptor_path`] is handed to a child
    /// process for.
    ///
    /// Two things follow, and both are the caller's to respect. The name is
    /// only meaningful while this anchor is alive, so anything opened through
    /// it must not outlive the anchor — the borrow says so, and every consumer
    /// in this workspace holds the anchor for the whole invocation. And it is
    /// not a name to *record*: [`Self::path`] is what an operator spelled and
    /// what a durable record or a refusal should say, because a record naming a
    /// file descriptor of a process that has since exited explains nothing.
    ///
    /// Nor is it a name to hand to another *program*. Every path derived from
    /// it — the materialization cache's, the runtime cache's — inherits the
    /// `/proc/self` prefix, and a separately executed program resolves that
    /// against its own descriptor table. It happened twice: the sandbox helper
    /// was handed an OCI runtime root to project, and `nix build` was handed
    /// an `--out-link` beneath the held roots. A name another program will
    /// read is [`giwri_threshold::anchored_walk::Directory::exported_path`]'s
    /// instead. `SandboxSpec::validate` refuses a `/proc/self` host path, and
    /// every start through `giwri_threshold::process` refuses one among a
    /// command's arguments and environment values
    /// ([`giwri_threshold::process_relative`]). A working directory is the
    /// exception, and is relied on: `chdir` happens before `exec`, in this
    /// process's descriptor table.
    #[must_use]
    pub fn descriptor_path(&self) -> PathBuf {
        self.held.descriptor_path()
    }

    /// Reads one file directly beneath the held root.
    ///
    /// This is how `giwri.toml` is read: the project's own statement of what
    /// may be observed has to come from the project that is about to be
    /// observed, and reading it by pathname would let the authority and the
    /// content come from two different directories.
    ///
    /// `name` is one entry directly beneath the root and is checked to be one.
    /// The held descriptor bounds every component it *resolves*, and a name is
    /// not a component: `openat` given `../elsewhere/secret` resolves it from
    /// the parent of the held directory, and given an absolute path ignores the
    /// descriptor altogether. Both read a file this anchor was never opened
    /// over, and the regular-file check that follows does not put it back
    /// inside. Since this is public and the caller's string travels to the
    /// syscall unchanged, the containment the anchor exists for is only real if
    /// the name is proved to be a single ordinary component first.
    ///
    /// # Errors
    ///
    /// Returns an `InvalidInput` refusal for a name that is not exactly one
    /// ordinary component — a traversal, a separator, `.` or `..`, an absolute
    /// path, or nothing at all — and the operating system's refusal otherwise,
    /// including a refusal to read a name that is a symbolic link or is not a
    /// regular file.
    pub fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let mut components = Path::new(name).components();
        let (Some(std::path::Component::Normal(single)), None) =
            (components.next(), components.next())
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a name read through a project anchor is one entry directly beneath the held \
                 root, and this one is not",
            ));
        };
        self.held.read_file(single).map(|(bytes, _)| bytes)
    }

    /// The held root itself, for the walk that resolves through it.
    pub(crate) const fn held(&self) -> &Directory {
        &self.held
    }

    /// States that the pathname still names the held root, or refuses.
    ///
    /// # Errors
    ///
    /// Returns [`CaptureFailure::Displaced`] when it does not.
    pub fn confirm(&self) -> Result<(), CaptureFailure> {
        if self.held.still_names(&self.path) {
            Ok(())
        } else {
            Err(CaptureFailure::Displaced {
                root: self.path.clone(),
            })
        }
    }
}

/// Classifies the project root held by `anchored` against `config`'s Capture
/// grant, deriving its reserved set exactly once at this boundary.
///
/// Keeping this adapter beside [`ProjectAnchor`] leaves the lower-level walk
/// independent of project anchoring and configuration ownership.
///
/// # Errors
///
/// Returns the refusals [`classify_root_at`] returns.
pub fn classify_project_at(
    anchored: &ProjectAnchor,
    config: &ProjectConfig,
) -> Result<Classification, CaptureError> {
    let reserved = ReservedPaths::from(config);
    classify_root_at(
        anchored.held(),
        anchored.path(),
        CaptureBoundary::new(&config.capture, &reserved),
    )
}

/// [`capture`] against a project root the caller already holds.
///
/// The caller that read `giwri.toml` and opened the engine substrate is the one
/// that must prove those were the same project as the bytes this walks, so it
/// keeps the anchor across all of it rather than handing over a pathname each
/// stage resolves for itself.
///
/// # Errors
///
/// The failures [`capture`] returns, plus [`CaptureFailure::Displaced`] when the
/// anchored root's pathname stops naming it around the Git observation — which
/// is the one stage here that an external program can only be given a path.
pub fn capture_at<P, R>(
    anchored: &ProjectAnchor,
    config: &ProjectConfig,
    unmapped: UnmappedPolicy,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<CaptureOutcome, AdmissionCaptureFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let root = anchored.path();
    // Git is asked before the walk, so the provenance describes the state the
    // walk is about to observe rather than one it has already finished reading.
    // It never decides what participates: `giwri.toml` alone does that.
    //
    // Git is an external program and cannot be handed a descriptor by its
    // interface — but it can be *run inside one*, and it is: the observation
    // changes into the held root through the kernel's own name for that
    // descriptor, so the pathname this anchor was opened by never reaches the
    // subprocess and nothing it resolves can be renamed out from under it.
    //
    // The confirmations stay, and they are now defence in depth rather than the
    // binding. What they still say is worth saying: that the pathname this
    // Capture will *record* as the source root, and which the substrate was
    // opened by, has not come to mean a different directory while the
    // observation was being taken. Provenance and content are bound to each
    // other by the descriptor; these bind the recorded name to both.
    anchored.confirm()?;
    let git = observe_git_at(anchored.held());
    anchored.confirm()?;

    // The reporting base is empty, not the project root: the paths this walk
    // composes are only ever used to build refusals, and a refusal reaches
    // `BoundaryFailure.refusal`, which is durable and portable. Seeding it with
    // the host root put one operator's home directory into history every other
    // machine reads. Project-relative is the same rule `location` already
    // states for itself, and the observation itself runs through the held
    // descriptor, so nothing resolves this path.
    // One derivation, here, for this grant-side boundary: the walk and the
    // record take the same value, so the `reserved` array an observation
    // carries is the set its own walk used rather than a second derivation
    // that could disagree with it.
    let reserved = ReservedPaths::from(config);
    let boundary = CaptureBoundary::new(&config.capture, &reserved);
    // The resolved policy is the only answer this layer consults;
    // `config.capture.unmapped` was merely an input to the resolution above.
    // A refusing walk stages to an unlinked temporary spool so even a late
    // unmapped node cannot leave source bytes durably persisted in CAS or
    // retain the complete selected tree in process memory.
    let (tree, observed) = match unmapped {
        UnmappedPolicy::Warn => {
            preserve_root_at(content, anchored.held(), Path::new(""), boundary)?
        }
        UnmappedPolicy::Refuse => {
            let (staged, observed) = stage_root_at(anchored.held(), Path::new(""), boundary)?;
            if !observed.unmapped.is_empty() {
                return Err(AdmissionCaptureFailure::UnmappedRefused {
                    roots: observed.unmapped,
                });
            }
            (staged.preserve(content)?, observed)
        }
    };

    Ok(record_observation(
        root,
        config,
        &reserved,
        git,
        tree.digest(),
        authority,
        content,
        registry,
        None,
        observed
            .unmapped
            .into_iter()
            .map(|path| HostWarning::UnmappedRoot { path })
            .collect(),
    )?)
}

/// Captures the node `selection` names beneath the mutable project state at
/// `root`, under the project grant refined by that selection, and records one
/// ordinary observation of it.
///
/// The source names a node without saying which kind it is: a directory source
/// observes its subtree, and a file source observes the single-entry tree
/// holding exactly that file. §4.1 of the boundary semantics fixes both, and
/// [`crate::preserve_subtree`] is where the distinction is drawn.
///
/// This is the engine-side half of an explicit Capture boundary Summon, and it
/// is [`capture`] with a narrower boundary rather than a second Capture. The
/// selection's `include`/`exclude` entries stay project-relative — nothing is
/// re-based onto the subtree — and the effective boundary is the conjunction of
/// the project's grant and the selection's own, so a selection can only ever
/// observe less than the project already authorizes.
///
/// The recorded [`CaptureRecord`] retains the ordinary [`SourceRootEvidence`]
/// and additionally states the boundary Summon's effective authored selection.
/// A caller with no
/// project configuration to speak for — merge and force Publish, preserving a
/// destination's pre-state — wants
/// [`crate::preserve_subtree`], which records nothing.
///
/// # Errors
///
/// Returns [`CaptureFailure::Refinement`] when the selection would widen past
/// the project grant — refused before the filesystem is touched at all — and
/// otherwise the same failures as [`capture`].
pub fn capture_within<P, R>(
    root: &Path,
    config: &ProjectConfig,
    selection: &CaptureSummon,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<CaptureOutcome, CaptureFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let anchored = ProjectAnchor::open(root).map_err(|source| {
        CaptureFailure::Observation(CaptureError::Unreadable {
            path: root.to_path_buf(),
            source,
        })
    })?;
    capture_within_at(&anchored, config, selection, authority, content, registry)
}

/// [`capture_within`] against a project root the caller already holds.
///
/// This is the shape an engine uses. A refined Capture arriving from a boundary
/// Summon happens inside an execution that already opened the project root,
/// read `giwri.toml` through it, and opened its substrate beneath it; handing
/// this stage a pathname would make the one observation that names a project
/// resolve that name a second time, and a rename in between would let the grant
/// come from one directory and the content from another.
///
/// # Errors
///
/// The failures [`capture_within`] returns, plus [`CaptureFailure::Displaced`]
/// when the anchored root's pathname stops naming it around the Git
/// observation.
pub fn capture_within_at<P, R>(
    anchored: &ProjectAnchor,
    config: &ProjectConfig,
    selection: &CaptureSummon,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
) -> Result<CaptureOutcome, CaptureFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let root = anchored.path();
    // The grant's own reserved set, derived once for the grant-side half of
    // the boundary below and handed to the record with it.
    let reserved = ReservedPaths::from(config);
    validate_refinement(
        &config.capture,
        &reserved,
        &selection.source,
        &selection.include,
        &selection.exclude,
    )?;

    // An authored selection with no `include` means the whole named subtree,
    // which is the source's own scope. That is not the definition layer's
    // "explicitly empty" — a boundary Summon that captured nothing would be a
    // Summon with nothing to say — so the source stands in for the entries the
    // author did not need to write.
    let selected = Capture {
        include: if selection.include.is_empty() {
            vec![selection.source.clone()]
        } else {
            selection.include.clone()
        },
        exclude: selection.exclude.clone(),
        unmapped: UnmappedPolicy::default(),
    };
    // The same bracket, and the same reason, as the whole-project Capture: the
    // observation itself runs inside the held descriptor, and the confirmations
    // state that the pathname about to be *recorded* as the source root still
    // names the directory the subtree was read out of.
    anchored.confirm()?;
    let git = observe_git_at(anchored.held());
    anchored.confirm()?;

    // Empty for the reason the whole-project Capture states above: this path
    // names entries in refusals and nothing else resolves it.
    let tree = preserve_subtree_at(
        content,
        anchored.held(),
        Path::new(""),
        &selection.source,
        RefinedBoundary::new(&config.capture, &reserved, &selected),
        ReservedNamePolicy::FirstSegment,
    )?;
    record_observation(
        root,
        config,
        &reserved,
        git,
        tree.digest(),
        authority,
        content,
        registry,
        Some(SelectionEvidence::from_summon(selection)),
        // Constructed empty rather than derived from the walk, because that is
        // what a refined boundary means: `conjoin` collapses `Unmapped` to
        // `Excluded` on either side, so the accumulator this walk filled is
        // empty by construction. Saying so at the site is the design; deriving
        // it would imply a classification of a *selection*, which is not a
        // thing.
        Vec::new(),
    )
}

/// Records one observation of `tree`, whichever boundary produced it.
///
/// This is the whole of "Capture inherently composes preservation and
/// recording", and it is one function so that a whole-project Capture and a
/// subtree Capture cannot drift into two record shapes.
#[expect(
    clippy::too_many_arguments,
    reason = "the observed boundary fact's independent inputs stay explicit, so admission and refined Capture callers share one recording path; the derived host warnings join them as a value this function only carries, never decides"
)]
fn record_observation<P, R>(
    root: &Path,
    config: &ProjectConfig,
    reserved: &ReservedPaths,
    git: Option<GitProvenance>,
    tree: ContentDigest,
    authority: AuthorityContext,
    content: &ContentStore<P>,
    registry: &R,
    selection: Option<SelectionEvidence>,
    host_warnings: Vec<HostWarning>,
) -> Result<CaptureOutcome, CaptureFailure>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let mut record = CaptureRecord::new(
        CaptureObservationId::generate(),
        tree,
        SourceRootEvidence::new(root, config, reserved),
        git,
        authority,
    );
    record.selection = selection;

    // Preserve the body before the identity that names it can be admitted, and
    // let the registry's own token discipline enforce that the tree it names is
    // durable too.
    let preserved_body = content.preserve(CaptureRecord::DOMAIN, &record.to_canonical_bytes()?)?;
    let mut transaction = registry.begin()?;
    transaction.admit(record.id(), preserved_body)?;
    let finalized = transaction.finalize()?;

    Ok(CaptureOutcome {
        record,
        warnings: config.capture.useless_narrowing(),
        host_warnings,
        finalized,
    })
}

#[cfg(test)]
mod anchoring {
    use super::*;
    use tempfile::TempDir;

    /// A name that is not one entry beneath the root is refused before it
    /// reaches a syscall.
    ///
    /// The specimen puts a real, readable file outside the anchor and aims
    /// every rejected spelling at it, so a refusal here is the validation and
    /// not the absence of something to read.
    #[test]
    fn only_one_ordinary_component_is_read_through_an_anchor() {
        let ground = TempDir::new().expect("a temporary ground");
        let outside = ground.path().join("outside");
        std::fs::create_dir_all(&outside).expect("a directory beside the project");
        std::fs::write(outside.join("secret"), b"not this project's\n").expect("a readable file");
        let root = ground.path().join("project");
        std::fs::create_dir_all(root.join("nested")).expect("the project root");
        std::fs::write(root.join("giwri.toml"), b"[capture]\n").expect("the project's own file");
        std::fs::write(root.join("nested/deep"), b"beneath\n").expect("a nested file");
        let anchor = ProjectAnchor::open(&root).expect("the root opens");

        assert_eq!(
            anchor.read("giwri.toml").expect("the project's own file"),
            b"[capture]\n"
        );

        for refused in [
            "../outside/secret",
            "nested/deep",
            "nested/../giwri.toml",
            ".",
            "..",
            "",
            "/etc/hostname",
        ] {
            let error = anchor
                .read(refused)
                .expect_err("a name that is not one entry beneath the root");
            assert_eq!(
                error.kind(),
                io::ErrorKind::InvalidInput,
                "{refused} is refused as a name rather than by the filesystem"
            );
        }

        assert_eq!(
            anchor
                .read(&format!("{}/secret", outside.display()))
                .expect_err("an absolute path ignores the descriptor entirely")
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attribution_fixture::fixture_project;
    use crate::capture_walk::PatternOrigin;
    use giwri_domain::{
        ClockQuality, Interface, InvocationCause, ObservationTimestamp, PrincipalCandidates,
    };
    use giwri_store::AssumedDurable;
    use giwri_store::{
        DurabilityObservation, MemoryObjectStore, MemoryRecordRegistry, RecordingDurability,
        RegistryFailPoint, verify,
    };
    use std::fs;
    use std::sync::Arc;
    use tempfile::TempDir;

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn store() -> Store {
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()))
    }

    fn authority() -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            fixture_project(),
        )
    }

    /// Every top-level entry this module's fixture roots build, as one grant.
    ///
    /// Under the allowlist there is no "everything", so the tests whose
    /// subject is not the boundary say so once here. `project()` builds two
    /// entries and individual tests add three more; `giwri.toml`, in the
    /// swapped-root fixtures, is project-reserved and captured without being
    /// listed. An include naming nothing on a given root is inert.
    const EVERY_FIXTURE_ENTRY: &str = concat!(
        "[capture]\ninclude = [",
        "\"README.md\", \"linked\", \"secret\", \"socket\", \"src\"",
        "]\n"
    );

    fn config(capture: &str) -> ProjectConfig {
        let capture = if capture.is_empty() {
            EVERY_FIXTURE_ENTRY
        } else {
            capture
        };
        ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{capture}", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .expect("the fixture configuration parses")
    }

    /// A small project with no Git anywhere near it.
    fn project() -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("README.md"), b"readme\n").expect("the fixture is written");
        fs::create_dir(root.path().join("src")).expect("the fixture directory");
        fs::write(root.path().join("src/lib.rs"), b"pub fn main() {}\n")
            .expect("the fixture is written");
        root
    }

    /// A project whose manifest is real and which binds two tracked Ritual
    /// documents, one nested beneath a directory that can be excluded except
    /// for the explicitly granted file.
    fn bound_project() -> TempDir {
        let root = TempDir::new().expect("a temporary root");
        fs::write(root.path().join("README.md"), b"readme\n").expect("written");
        fs::create_dir(root.path().join("src")).expect("the fixture directory");
        fs::write(root.path().join("src/lib.rs"), b"pub fn main() {}\n").expect("written");
        fs::create_dir(root.path().join("rituals")).expect("the fixture directory");
        fs::write(root.path().join("rituals/ci.toml"), b"# ci\n").expect("written");
        fs::create_dir(root.path().join("rituals/notes")).expect("the fixture directory");
        fs::write(root.path().join("rituals/notes/scratch"), b"notes\n").expect("written");
        fs::write(root.path().join("giwri.toml"), b"# the manifest\n").expect("written");
        fs::write(root.path().join("ritual.toml"), b"# root\n").expect("written");
        root
    }

    /// The manifest is reserved; each bound document requires grant coverage.
    fn bound_config(capture: &str) -> ProjectConfig {
        ProjectConfig::parse(&format!(
            "giwri_schema = \"{giwri_schema_version}\"\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n{capture}[ritual.ci]\npath = \"rituals/ci.toml\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000000\"\n[ritual.root]\npath = \"ritual.toml\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000001\"\n", giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        ))
        .expect("the fixture configuration parses")
    }

    fn entry_names(store: &Store, digest: &ContentDigest) -> Vec<String> {
        store
            .load_tree(digest)
            .expect("the preserved tree loads")
            .entries()
            .iter()
            .map(|entry| entry.name().to_owned())
            .collect()
    }

    /// The manifest is reserved automatically, while each bound document is
    /// captured only because the explicit grant covers it — including a
    /// document beneath a parent that is traversed, and one whose sibling
    /// subtree is excluded.
    #[test]
    fn bound_documents_are_captured_only_when_the_explicit_grant_names_them() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = bound_project();

        let outcome = capture(
            root.path(),
            &bound_config(
                "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\nexclude = [\"rituals/notes/\"]\n"
            ),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");

        let top = entry_names(&store, &outcome.tree());
        assert_eq!(
            top,
            vec![
                "giwri.toml".to_owned(),
                "ritual.toml".to_owned(),
                "rituals".to_owned(),
                "src".to_owned(),
            ]
        );
        let rituals = *store
            .load_tree(&outcome.tree())
            .expect("loads")
            .lookup("rituals")
            .expect("the traversed parent appears because an included file is beneath it")
            .child();
        assert_eq!(
            entry_names(&store, &rituals),
            vec!["ci.toml".to_owned()],
            "the excluded sibling subtree stays excluded; only the explicitly granted bound document survives"
        );
    }

    /// A directory-valued binding captures its subtree only when the authored
    /// grant explicitly includes that directory scope.
    #[test]
    fn a_directory_valued_binding_does_not_widen_the_explicit_grant() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = bound_project();
        let config = ProjectConfig::parse(
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"src/\", \"rituals/\"]\n[ritual.dir]\npath = \"rituals\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000000\"\n"),
        )
        .expect("the explicit directory grant authorizes this binding");

        let admitted = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        let rituals = *store
            .load_tree(&admitted.tree())
            .expect("loads")
            .lookup("rituals")
            .expect("the explicitly granted subtree participates")
            .child();
        assert_eq!(
            entry_names(&store, &rituals),
            vec!["ci.toml".to_owned(), "notes".to_owned()],
            "the explicit directory grant, not the binding, authorizes this subtree"
        );

        // A Summon reserves nothing, so one selecting `src/` takes none of it.
        let narrow = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the Summon completes");
        assert_eq!(
            entry_names(&store, &narrow.tree()),
            vec!["lib.rs".to_owned()]
        );

        // And one selecting inside the explicitly granted subtree validates and takes it.
        let inside = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("rituals/notes"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("a selection inside the granted subtree validates");
        assert_eq!(
            entry_names(&store, &inside.tree()),
            vec!["scratch".to_owned()]
        );
    }

    /// A Summon reserves nothing of its own: a grant-authorized Ritual path is
    /// observed only when the selection names it.
    #[test]
    fn a_summon_captures_a_granted_ritual_path_only_when_it_names_it() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = bound_project();
        let config =
            bound_config("[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\n");

        let narrow = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the Summon completes");
        assert_eq!(
            entry_names(&store, &narrow.tree()),
            vec!["lib.rs".to_owned()]
        );

        let named = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("rituals/ci.toml"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("a selection naming a grant-authorized Ritual path validates and observes it");
        assert_eq!(
            entry_names(&store, &named.tree()),
            vec!["ci.toml".to_owned()]
        );
    }

    /// Only the manifest is reserved, and both admission and Summon records
    /// carry that same set; Ritual bindings remain ordinary grant-authorized
    /// paths.
    #[test]
    fn the_recorded_reserved_set_is_the_one_the_walk_used_on_both_recording_paths() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = bound_project();
        let config =
            bound_config("[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\n");
        let expected = ReservedPaths::from(&config).to_authored();
        assert_eq!(expected, vec!["giwri.toml".to_owned()]);

        let admission = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert_eq!(admission.record().source().reserved(), Some(&expected[..]));

        let summon = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the Summon completes");
        assert_eq!(
            summon.record().source().reserved(),
            admission.record().source().reserved(),
            "one fixed manifest exception, whichever recording path wrote it"
        );
    }

    /// A `0.5.0` record re-derives its own boundary and reproduces its tree
    /// byte-for-byte from the record alone — no `giwri.toml` is read, which is
    /// what makes the evidence portable rather than a pointer at a file that
    /// may since have changed.
    #[test]
    fn a_recorded_observation_replays_its_boundary_from_its_own_members() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = bound_project();

        for capture_text in [
            "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\n",
            "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\nexclude = [\"rituals/notes/\"]\n",
        ] {
            let config = bound_config(capture_text);
            let outcome = capture(
                root.path(),
                &config,
                UnmappedPolicy::Warn,
                authority(),
                &store,
                &registry,
            )
            .expect("the Capture completes");
            assert_eq!(
                replay(&store, root.path(), outcome.record()),
                outcome.tree()
            );
        }

        // A Summon record replays through its own `selection` member, which is
        // the side `RefinedBoundary` conjoined with the grant.
        for selection in [
            CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            CaptureSummon {
                source: pattern("rituals"),
                include: vec![pattern("rituals/ci.toml")],
                exclude: Vec::new(),
            },
        ] {
            let summoned = capture_within(
                root.path(),
                &bound_config(
                    "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\n",
                ),
                &selection,
                authority(),
                &store,
                &registry,
            )
            .expect("the Summon completes");
            assert_eq!(
                replay(&store, root.path(), summoned.record()),
                summoned.tree()
            );
        }

        // And still after a further binding is added: the record carries the
        // set it was taken under, not whatever the manifest says now.
        let before = capture(
            root.path(),
            &bound_config(
                "[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\"]\n",
            ),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        let added = ProjectConfig::parse(
            concat!(giwri_grammar::schema_line!(), "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n[capture]\ninclude = [\"src/\", \"rituals/ci.toml\", \"ritual.toml\", \"rituals/notes/scratch\"]\n[ritual.ci]\npath = \"rituals/ci.toml\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000000\"\n[ritual.root]\npath = \"ritual.toml\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000001\"\n[ritual.new]\npath = \"rituals/notes/scratch\"\ngrimoire = \"grimoire:01890000-0000-7000-8000-000000000002\"\n"),
        )
        .expect("the widened manifest parses");
        assert_eq!(
            ReservedPaths::from(&added).to_authored(),
            before
                .record()
                .source()
                .reserved()
                .expect("present")
                .to_vec(),
            "adding a Ritual binding does not add an automatic Capture exception"
        );
        assert_eq!(
            replay(&store, root.path(), before.record()),
            before.tree(),
            "the record replays what it recorded, not what the manifest became"
        );
    }

    /// Re-walks `root` under the boundary a record states, reading nothing but
    /// the record.
    fn replay(store: &Store, root: &Path, record: &CaptureRecord) -> ContentDigest {
        let scopes = |entries: &[String]| -> Vec<giwri_grammar::CapturePattern> {
            entries.iter().map(|entry| pattern(entry)).collect()
        };
        let grant = Capture {
            include: scopes(
                record
                    .source()
                    .include()
                    .expect("a 0.5.0 record states its grant"),
            ),
            exclude: scopes(record.source().exclude()),
            unmapped: UnmappedPolicy::default(),
        };
        let reserved = ReservedPaths::of(scopes(
            record
                .source()
                .reserved()
                .expect("a 0.5.0 record states its reserved set"),
        ));
        match record.selection() {
            None => {
                crate::preserve_root(store, root, crate::CaptureBoundary::new(&grant, &reserved))
                    .expect("the replay walks")
                    .digest()
            }
            Some(selection) => {
                let source = pattern(selection.source());
                let selected = Capture {
                    include: if selection.include().is_empty() {
                        vec![source.clone()]
                    } else {
                        scopes(selection.include())
                    },
                    exclude: scopes(selection.exclude()),
                    unmapped: UnmappedPolicy::default(),
                };
                crate::preserve_subtree(
                    store,
                    root,
                    &source,
                    crate::RefinedBoundary::new(&grant, &reserved, &selected),
                    ReservedNamePolicy::FirstSegment,
                )
                .expect("the replay walks")
                .digest()
            }
        }
    }

    /// `unmapped` is a policy key, not a boundary key: it never reaches
    /// recorded Capture evidence, so an author may change it without
    /// re-identifying a single observation.
    #[test]
    fn the_unmapped_policy_changes_no_recorded_byte() {
        let root = Path::new("/tmp/project");
        let evidence = |policy: &str| {
            let config = config(&format!("[capture]\ninclude = [\"src/\"]\n{policy}"));
            let reserved = ReservedPaths::from(&config);
            SourceRootEvidence::new(root, &config, &reserved)
        };
        let warn = evidence("unmapped = \"warn\"\n");
        assert_eq!(evidence(""), warn);
        assert_eq!(evidence("unmapped = \"refuse\"\n"), warn);
    }

    /// A record written before `0.5.0` carries neither member, and decodes
    /// back to exactly the bytes it was. The shape is constructed here, in the
    /// module that owns the private members, because no fixture written by an
    /// earlier build exists in the workspace.
    #[test]
    fn a_record_written_before_the_allowlist_decodes_back_to_its_own_bytes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let mut outcome = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src/\"]\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");

        for (include, reserved) in [
            (None, None),
            (Some(vec!["src/".to_owned()]), None),
            (None, Some(vec!["giwri.toml".to_owned()])),
        ] {
            outcome.record.source.include = include;
            outcome.record.source.reserved = reserved;
            let bytes = outcome.record().to_canonical_bytes().expect("encodes");
            let text = String::from_utf8(bytes.clone()).expect("UTF-8");
            assert_eq!(
                text.contains("\"reserved\""),
                outcome.record.source.reserved.is_some(),
                "{text}"
            );
            assert_eq!(
                CaptureRecord::decode(&bytes).expect("decodes"),
                outcome.record,
                "absence survives the round trip as absence"
            );
        }
    }

    /// A Capture body written before the project attribution existed is
    /// refused by the required member's own absence — the same refusal the
    /// history families report, because both read the envelope through the one
    /// canonical reader rather than through two.
    #[test]
    fn a_capture_written_before_the_attribution_is_refused_by_the_missing_member() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let outcome = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        let good = String::from_utf8(
            outcome
                .record()
                .to_canonical_bytes()
                .expect("the body encodes"),
        )
        .expect("UTF-8");

        let before = good.replace(&format!(r#""project":"{}","#, authority().project()), "");
        assert_ne!(before, good, "the case rewrites something");

        let refused = CaptureRecord::decode(before.as_bytes())
            .expect_err("an unattributed body is not read as an attributed one");
        assert!(
            refused.to_string().contains("project"),
            "the refusal names the missing member: {refused}"
        );
    }

    #[test]
    fn capture_decoder_refuses_malformed_authority_members_at_the_trust_boundary() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let outcome = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .unwrap();
        let bytes = outcome.record().to_canonical_bytes().unwrap();
        let valid: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let cases = [
            ("/authority", serde_json::json!(1)),
            ("/authority/timestamp", serde_json::json!(1)),
            ("/authority/timestamp/utc_ms", serde_json::json!("later")),
            ("/authority/timestamp/clock", serde_json::json!(1)),
            ("/authority/principal", serde_json::json!(1)),
            ("/authority/principal/principal", serde_json::json!(1)),
            ("/authority/principal/principal/kind", serde_json::json!(1)),
            (
                "/authority/principal/principal/stable_id",
                serde_json::json!(1),
            ),
            ("/authority/principal/principal/label", serde_json::json!(1)),
            (
                "/authority/principal/selection_source",
                serde_json::json!(1),
            ),
            ("/authority/principal/assurance", serde_json::json!(1)),
            ("/authority/invocation", serde_json::json!(1)),
            ("/authority/invocation/cause", serde_json::json!(1)),
            (
                "/authority/invocation/interface",
                serde_json::json!("unknown-interface"),
            ),
            ("/authority/executor", serde_json::json!(1)),
            ("/authority/message", serde_json::json!(1)),
        ];
        for (path, value) in cases {
            let mut malformed = valid.clone();
            if let Some(member) = malformed.pointer_mut(path) {
                *member = value;
            } else {
                let (parent, name) = path.rsplit_once('/').unwrap();
                malformed
                    .pointer_mut(parent)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .insert(name.to_owned(), value);
            }
            let bytes = serde_json::to_vec(&malformed).unwrap();
            let canonical = CanonicalJson::parse(&bytes).unwrap().to_canonical_bytes();
            assert!(CaptureRecord::decode(&canonical).is_err(), "{path}");
        }
    }

    /// Invariants 4 and 5, and the standalone requirement: a Capture with no
    /// execution identity anywhere preserves its content, records one
    /// observation, and leaves a store that verifies.
    #[test]
    fn a_standalone_capture_preserves_its_content_and_records_one_observation() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");

        let outcome = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");

        // The tree is really there, and really is what was observed.
        let tree = store.load_tree(&outcome.tree()).expect("the tree loads");
        assert_eq!(
            tree.entries()
                .iter()
                .map(|entry| entry.name().to_owned())
                .collect::<Vec<_>>(),
            vec!["README.md".to_owned(), "src".to_owned()]
        );
        assert_eq!(outcome.tree(), outcome.record().tree());
        assert_eq!(outcome.warnings(), []);
        assert_eq!(outcome.finalized().len(), 1, "one observation, one record");

        // The observation is authoritative, and its body is the one preserved.
        let registered = registry
            .lookup(outcome.record().id())
            .expect("reads")
            .expect("the observation is authoritative");
        assert_eq!(
            store.load(&registered.digest()).expect("the body loads"),
            outcome
                .record()
                .to_canonical_bytes()
                .expect("the body encodes")
        );
        assert!(verify(&store, &registry).is_clean());

        // Standalone: no execution identity was created, because none exists to
        // create. Every execution record family is empty.
        for absent in [
            RecordKind::GraphInstance,
            RecordKind::Activation,
            RecordKind::Waking,
            RecordKind::WakingResult,
        ] {
            assert!(
                registry.enumerate(Some(absent)).expect("reads").is_empty(),
                "a standalone Capture records no {absent}"
            );
        }
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Capture))
                .expect("reads")
                .len(),
            1
        );
    }

    /// Every recorded observation shape survives the round trip through the
    /// decoder that sits beside the encoder: an omitted `include` stays absent,
    /// an empty one stays empty, Git annotation travels when there is any, and
    /// the authority envelope is read by the one canonical reader.
    #[test]
    fn every_recorded_observation_shape_decodes_back_to_the_record_it_was() {
        let (store, registry) = (store(), MemoryRecordRegistry::new());
        let root = project();

        let plain = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert!(
            plain.record().source().include().is_some(),
            "a 0.5.0 record always states its grant"
        );

        let narrowed = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src/\"]\nexclude = [\"src/lib.rs\"]\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert_eq!(
            narrowed.record().source().include(),
            Some(&["src/".to_owned()][..])
        );

        // The one caused by a boundary Activation, with the executor that
        // physically performed it.
        let caused = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            AuthorityContext::new(
                ObservationTimestamp::new(7, ClockQuality::Unsynchronized),
                PrincipalCandidates::none().select(),
                InvocationCause::Boundary {
                    continuation: giwri_domain::ExecutionContinuationId::generate(),
                    activation: giwri_domain::ActivationId::generate(),
                },
                fixture_project(),
            )
            .with_executor(Some(giwri_domain::ExecutorInstanceId::generate())),
            &store,
            &registry,
        )
        .expect("the Capture completes");

        for record in [plain.record(), narrowed.record(), caused.record()] {
            let bytes = record.to_canonical_bytes().expect("encodes");
            assert_eq!(&CaptureRecord::decode(&bytes).expect("decodes"), record);
        }

        // Annotation travels when there is any: a repository with nothing
        // recorded in it yet still answers about its ref, which is the
        // narrowest shape `git` can take.
        std::process::Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["init", "--quiet", "--initial-branch=main"])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .status()
            .expect("the fixture needs a working git program");
        let annotated = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert!(
            annotated.record().git().is_some(),
            "the fixture repository answers"
        );
        let bytes = annotated.record().to_canonical_bytes().expect("encodes");
        assert_eq!(
            &CaptureRecord::decode(&bytes).expect("decodes"),
            annotated.record()
        );

        // Every member is read strictly: an `id` from another family, an
        // authored entry that is not a string, and a vocabulary the envelope
        // does not admit are each refused rather than read generously.
        let text = String::from_utf8(narrowed.record().to_canonical_bytes().expect("encodes"))
            .expect("UTF-8");
        for (from, to) in [
            (
                narrowed.record().id().to_string(),
                format!("publish_attempt:{}", narrowed.record().id().as_uuid()),
            ),
            (r#"["src/"]"#.to_owned(), "[7]".to_owned()),
            (
                r#""clock":"synchronized""#.to_owned(),
                r#""clock":"sundial""#.to_owned(),
            ),
            // A well-formed identity in the wrong domain. What a Capture
            // preserves is a tree, and a file-content identity here parses
            // perfectly and names something this record cannot mean — so it is
            // refused at the decoder rather than at whichever consumer later
            // looks it up as a tree and does not find one.
            (
                r#""tree":"tree:"#.to_owned(),
                r#""tree":"file-content:"#.to_owned(),
            ),
        ] {
            let corrupted = text.replace(&from, &to);
            assert_ne!(corrupted, text, "the case rewrites something: {from}");
            assert!(
                CaptureRecord::decode(corrupted.as_bytes()).is_err(),
                "'{to}' is not read generously"
            );
        }
    }

    /// Invariant 5: identical content converges, distinct observations do not.
    #[test]
    fn two_captures_of_one_content_share_a_tree_and_stay_distinct_observations() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let elsewhere = project();
        let config = config("");

        let first = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the first Capture completes");
        let second = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the second Capture completes");
        let other_root = capture(
            elsewhere.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("a Capture of the same content somewhere else");

        assert_eq!(first.tree(), second.tree(), "identical content converges");
        assert_eq!(
            first.tree(),
            other_root.tree(),
            "and does so across different roots"
        );

        let observations = [&first, &second, &other_root]
            .map(|outcome| outcome.record().observation().to_string())
            .to_vec();
        let mut distinct = observations.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            3,
            "each Capture is its own historical fact: {observations:?}"
        );
        assert_ne!(
            first.record().to_canonical_bytes().expect("encodes"),
            second.record().to_canonical_bytes().expect("encodes"),
            "and each has its own body, so neither can be mistaken for the other"
        );
        assert_eq!(
            registry
                .enumerate(Some(RecordKind::Capture))
                .expect("reads")
                .len(),
            3
        );

        // The two Captures of the same root differ only in identity, and the
        // one from elsewhere additionally differs in where it was observed.
        assert_eq!(first.record().source(), second.record().source());
        assert_ne!(first.record().source(), other_root.record().source());
        assert!(verify(&store, &registry).is_clean());
    }

    fn pattern(value: &str) -> giwri_grammar::CapturePattern {
        giwri_grammar::CapturePattern::new(value).expect("a portable scope")
    }

    /// A Capture refusal names the entry the way the definition spells it, not
    /// the way this host happens to store it.
    ///
    /// `BoundaryFailure.refusal` is a durable, portable record — the same
    /// artifact on every machine that runs the graph — and it is built from
    /// this string. Its sibling `location` already states that rule for
    /// itself: the authored spelling is what an operator can go and look at.
    /// A refusal carrying `/home/someone/project` instead bakes one operator's
    /// home directory and account name into history everyone else reads.
    #[test]
    fn a_capture_refusal_states_the_project_relative_spelling_and_not_the_host_path() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");
        let listener =
            std::os::unix::net::UnixListener::bind(root.path().join("socket")).expect("the socket");
        drop(listener);

        let refused = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect_err("a socket is not a representable entry");
        let stated = refused.to_string();

        assert!(
            stated.contains("socket"),
            "the refusal still names the entry: {stated}"
        );
        assert!(
            !stated.contains(&root.path().display().to_string()),
            "and never the host path it was composed from: {stated}"
        );
    }

    /// The subtree seam records an ordinary Capture observation: the same record
    /// family, the same source evidence, and a tree that is exactly the subtree
    /// a whole-project Capture preserved under that node.
    #[test]
    fn capture_within_records_an_ordinary_observation_of_exactly_that_subtree() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");

        let whole = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the whole-project Capture completes");
        let under_src = *store
            .load_tree(&whole.tree())
            .expect("loads")
            .lookup("src")
            .expect("present")
            .child();

        let within = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the subtree Capture completes");

        assert_eq!(
            within.tree(),
            under_src,
            "an empty selection include means the whole named subtree"
        );
        assert_eq!(
            within.record().source(),
            whole.record().source(),
            "the evidence is the project's own, in the ordinary shape"
        );
        assert_ne!(within.record().observation(), whole.record().observation());
        assert!(
            within.record().selection().is_some(),
            "a subtree observation states its authored selection"
        );
        assert!(
            whole.record().selection().is_none(),
            "a whole-project observation states none, byte-identically to before"
        );
        assert_eq!(
            registry.len(),
            2,
            "two distinct observations, one record family"
        );
        assert!(verify(&store, &registry).is_clean());

        // And a narrower selection observes less, never more.
        let narrowed = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: vec![pattern("src/lib.rs")],
                exclude: vec![pattern("src/lib.rs")],
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the subtree Capture completes");
        assert!(
            store
                .load_tree(&narrowed.tree())
                .expect("loads")
                .entries()
                .is_empty(),
            "an exclude refines the include it sits on"
        );
    }

    /// A repository-backed project round-trips its recorded Git provenance:
    /// the nested head and dirty summaries decode through the same closed-body
    /// readers every other member uses.
    #[test]
    fn a_git_backed_observation_round_trips_its_provenance() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let initialized = std::process::Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(root.path())
            .status()
            .expect("git runs");
        assert!(initialized.success(), "the fixture repository initializes");

        let config = config("");
        let outcome = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the observation completes");
        assert!(
            outcome.record().git().is_some(),
            "the repository was observed"
        );
        let bytes = outcome.record().to_canonical_bytes().expect("encodes");
        assert_eq!(
            &CaptureRecord::decode(&bytes).expect("decodes"),
            outcome.record(),
            "the provenance survives the round trip"
        );
    }

    /// A selection member whose arrays hold anything but strings is refused
    /// naming the member, not silently repaired.
    #[test]
    fn a_selection_with_a_non_string_entry_is_refused() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");
        let within = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the subtree Capture completes");
        let spelled = String::from_utf8(
            within
                .record()
                .to_canonical_bytes()
                .expect("the record encodes"),
        )
        .expect("canonical text");
        let corrupted = spelled.replace("\"include\":[]", "\"include\":[7]");
        assert_ne!(corrupted, spelled, "the surgery found its member");
        let refused = CaptureRecord::decode(corrupted.as_bytes())
            .expect_err("a non-string include entry is refused");
        assert!(
            refused.to_string().contains("include"),
            "the refusal names the member: {refused}"
        );
    }

    /// A selection that would widen past the project's grant is refused before
    /// the filesystem is touched: no observation, no record, no residue.
    #[test]
    fn a_widening_selection_is_refused_before_anything_is_observed() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();

        let refused = capture_within(
            root.path(),
            &config("[capture]\ninclude = [\"src\"]\n"),
            &CaptureSummon {
                source: pattern("README.md"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect_err("the source lies outside the grant");
        assert_eq!(failure(&refused), "refinement");
        assert!(refused.to_string().contains("README.md"));
        assert!(std::error::Error::source(&refused).is_some());
        assert!(format!("{refused:?}").contains("Refinement"));
        assert!(registry.is_empty(), "nothing was recorded");
        assert!(
            !store
                .contains(&giwri_domain::ContentDigest::compute(
                    giwri_domain::DigestDomain::FileContent,
                    b"readme\n",
                ))
                .expect("reads"),
            "and nothing was preserved"
        );
    }

    /// A selection the grant authorizes but the filesystem does not hold is an
    /// observation refusal, not a silently empty tree.
    #[test]
    fn a_subtree_that_is_not_there_is_refused_rather_than_observed_as_empty() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();

        let refused = capture_within(
            root.path(),
            &config("[capture]\ninclude = [\"absent\"]\n"),
            &CaptureSummon {
                source: pattern("absent"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect_err("there is no such subtree");
        assert_eq!(failure(&refused), "observation");
        assert!(refused.to_string().contains("absent"));
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// The preservation-only seam is preservation only: it hands back durable
    /// content and reaches no registry at all, because source evidence shaped
    /// like a project's would be a false statement about where the content came
    /// from.
    #[test]
    fn preserve_subtree_preserves_without_recording_anything() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");
        let selection = giwri_grammar::Capture {
            include: vec![pattern("src")],
            exclude: Vec::new(),
            unmapped: giwri_grammar::UnmappedPolicy::Warn,
        };

        let preserved = crate::preserve_subtree(
            &store,
            root.path(),
            &pattern("src"),
            crate::RefinedBoundary::new(&config.capture, &ReservedPaths::from(&config), &selection),
            ReservedNamePolicy::FirstSegment,
        )
        .expect("the subtree preserves");

        assert!(store.contains(&preserved.digest()).expect("reads"));
        assert!(registry.is_empty(), "no observation was recorded");
    }

    /// A selection source that is a symlink — or crosses one — is refused
    /// against live filesystem state rather than followed: the subtree is
    /// reached by descending from the project root's own descriptor with the
    /// no-follow walk, so an alias cannot turn path spelling into authority
    /// over content outside the project.
    #[test]
    fn a_symlinked_source_is_refused_rather_than_followed_outside() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");
        let outside = TempDir::new().expect("a directory outside the project");
        fs::write(outside.path().join("secret"), b"not project state\n")
            .expect("the outside fixture");
        std::os::unix::fs::symlink(outside.path(), root.path().join("linked"))
            .expect("the fixture link");

        let refused = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("linked"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect_err("a symlinked source is an execution refusal");
        assert!(
            refused
                .to_string()
                .contains("is a symlink and an explicit Capture source names a directory"),
            "a link is refused by its own kind rather than as a bare errno: {refused}"
        );
        assert!(
            refused.to_string().contains("linked"),
            "the refusal names the alias: {refused}"
        );
        assert!(registry.is_empty(), "nothing was recorded");
        assert!(
            !refused.to_string().contains("secret"),
            "and nothing outside the project was observed"
        );
    }

    /// A `source` naming a regular file is the one-entry tree it selects.
    ///
    /// A `CapturePattern` is a path scope and says nothing about what stands
    /// at the path, and refinement is lexical, so the source kind can only be
    /// decided against live filesystem state — at the descriptor the walk goes
    /// on to read through, so there is no window between deciding and acting.
    /// §4 of the boundary semantics has the Summon produce a tree or a file
    /// matching that kind, and a regular file has one, so it is observed
    /// rather than refused.
    #[test]
    fn a_file_source_is_the_single_entry_tree_it_selects() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");

        let preserved = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("README.md"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("a file-valued source is observable");

        assert!(store.contains(&preserved.tree()).expect("reads"));
        assert!(!registry.is_empty(), "an admitted observation is recorded");
    }

    /// Invariant 4 under interruption: the observation is admitted only after
    /// its content is durable, so an interrupted Capture leaves reclaimable
    /// residue and never authority naming absent content. This applies after
    /// admission policy allows the walk to preserve its staged values.
    #[test]
    fn an_interrupted_capture_leaves_residue_rather_than_unsupported_authority() {
        let store = store();
        let root = project();
        let config = config("");

        let observer = Arc::new(RecordingDurability::aborting_at_registry(
            RegistryFailPoint::BeforeFinalizationBarrier,
        ));
        let interrupted =
            MemoryRecordRegistry::observed_by(DurabilityObservation::by(observer.clone()));

        let refused = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &interrupted,
        )
        .expect_err("the observer stops the admission at its barrier");
        assert_eq!(admission_failure(&refused), "storage");
        assert_ne!(refused.to_string(), "");
        assert!(
            observer
                .registry_reached()
                .contains(&RegistryFailPoint::BeforeFinalizationBarrier)
        );

        // Nothing was recorded, and what the store holds is valid reclaimable
        // residue rather than damage: the content it preserved is exactly the
        // content a completed Capture would have preserved.
        assert!(
            interrupted.is_empty(),
            "no observation became authoritative"
        );
        assert!(verify(&store, &interrupted).is_clean());

        let registry = MemoryRecordRegistry::new();
        let retried = capture(
            root.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the retry completes");
        assert!(
            store.contains(&retried.tree()).expect("reads"),
            "the interrupted attempt's content was already there to be reused"
        );
        assert!(verify(&store, &registry).is_clean());
    }

    /// The body is pinned: an observation states its identity, the tree, where
    /// it came from, and whose authority recorded it — and Git rides beside
    /// them rather than among them.
    #[test]
    fn a_capture_body_is_pinned_to_exactly_these_bytes() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let refined = config("[capture]\ninclude = [\"src/\"]\nexclude = [\"src/generated/\"]\n");

        let outcome = capture(
            root.path(),
            &refined,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        let record = outcome.record();
        let encoded =
            String::from_utf8(record.to_canonical_bytes().expect("encodes")).expect("UTF-8");

        assert_eq!(
            encoded,
            format!(
                concat!(
                    r#"{{"authority":{{"invocation":{{"cause":"direct","interface":"cli"}},"#,
                    r#""principal":{{"assurance":"asserted","principal":{{"kind":"unknown"}},"#,
                    r#""selection_source":"unknown"}},"#,
                    r#""project":"01920000-0000-7000-8000-000000000001","#,
                    r#""timestamp":{{"clock":"synchronized","utc_ms":1724700000000}}}},"#,
                    r#""id":"{id}","#,
                    r#""schema":1,"#,
                    r#""source":{{"exclude":["src/generated/"],"include":["src/"],"#,
                    r#""reserved":["giwri.toml"],"root":"{root}"}},"#,
                    r#""tree":"{tree}"}}"#
                ),
                id = record.id(),
                root = root.path().display(),
                tree = record.tree(),
            )
        );
        assert_eq!(record.id().kind(), RecordKind::Capture);
        assert_eq!(record.id().as_uuid(), record.observation().as_uuid());
        assert_eq!(CaptureRecord::DOMAIN, DigestDomain::Capture);
        assert_eq!(record.authority(), &authority());
        assert!(record.git().is_none(), "this fixture has no repository");
        assert_eq!(record.source().root(), root.path());
        assert_eq!(
            record.source().include(),
            Some(["src/".to_owned()].as_slice())
        );
        assert_eq!(record.source().exclude(), ["src/generated/".to_owned()]);
        assert!(format!("{record:?}").contains("CaptureRecord"));
        assert_eq!(record.clone(), record.to_owned());

        let empty = capture(
            root.path(),
            &config("[capture]\ninclude = []\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("the Capture completes");
        assert!(
            String::from_utf8(empty.record().to_canonical_bytes().expect("encodes"))
                .expect("UTF-8")
                .contains(r#""include":[]"#)
        );
        assert_eq!(empty.record().source().include(), Some([].as_slice()));
    }

    /// Invariant 7: a Git-backed root records provenance beside its content
    /// identity, and the identity is unmoved by it.
    #[test]
    fn git_provenance_rides_beside_content_identity_without_becoming_it() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        // Both roots take one grant, which is what keeps the two identities
        // comparable: the Capture is the same question asked of two roots.
        let config =
            config("[capture]\ninclude = [\"README.md\", \"src\"]\nexclude = [\"scratch/\"]\n");

        let plain = project();
        let without = capture(
            plain.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("a Capture with no Git at all completes");
        assert!(without.record().git().is_none());

        // The same content, in a repository. `.git` never participates, so the
        // Captured identity is the identity the plain root produced.
        let backed = project();
        run_git(backed.path(), &["init", "--quiet", "--initial-branch=main"]);
        let with = capture(
            backed.path(),
            &config,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("a Capture of a Git-backed root completes");
        assert_eq!(
            with.tree(),
            without.tree(),
            "provenance explains where content came from; it is not the content"
        );

        let provenance = with.record().git().expect("the repository answers");
        assert_eq!(
            provenance.head(),
            &crate::HeadState::Ref("refs/heads/main".to_owned())
        );
        let encoded =
            String::from_utf8(with.record().to_canonical_bytes().expect("encodes")).expect("UTF-8");
        assert!(encoded.contains(r#""git":{"dirty":"#), "{encoded}");
        assert!(encoded.contains(r#""ref":"refs/heads/main""#), "{encoded}");
        assert!(verify(&store, &registry).is_clean());
    }

    fn run_git(root: &Path, arguments: &[&str]) {
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("the fixture needs a working git program");
        assert!(status.success(), "git {arguments:?} failed in the fixture");
    }

    /// Invariant 3: a useless narrowing is carried as a warning on a Capture
    /// that succeeded, never as a refusal.
    #[test]
    fn a_useless_narrowing_is_a_warning_on_a_capture_that_succeeded() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();

        let outcome = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src/\"]\nexclude = [\"docs/api/\", \"docs/\"]\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("an inert exclude never fails a Capture");

        assert_eq!(outcome.warnings().len(), 1);
        assert_eq!(outcome.warnings()[0].location(), "capture.exclude[0]");
        assert!(
            outcome.warnings()[0]
                .to_string()
                .contains("removes nothing further")
        );
        assert!(
            store.contains(&outcome.tree()).expect("reads"),
            "and the Capture really happened"
        );
        assert!(format!("{outcome:?}").contains("CaptureOutcome"));
    }

    /// Invariant 6, at the Capture boundary: an entry that cannot be observed
    /// truthfully stops the whole operation before anything is recorded.
    #[test]
    fn an_unobservable_entry_stops_the_capture_before_anything_is_recorded() {
        use std::os::unix::fs::PermissionsExt as _;

        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        fs::write(root.path().join("secret"), b"unreadable\n").expect("the fixture is written");
        fs::set_permissions(
            root.path().join("secret"),
            fs::Permissions::from_mode(0o000),
        )
        .expect("the fixture is made unreadable");

        let refused = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect_err("a truncated tree is never handed back");
        assert_eq!(admission_failure(&refused), "observation");
        assert!(refused.to_string().contains("secret could not be read"));
        assert!(std::error::Error::source(&refused).is_some());
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// An observation whose clock reading has no canonical spelling is refused
    /// before it can be recorded under a time it does not mean.
    #[test]
    fn an_unencodable_reading_is_refused_rather_than_recorded_as_something_else() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let impossible = AuthorityContext::new(
            ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
            PrincipalCandidates::none().select(),
            InvocationCause::Direct {
                interface: Interface::Cli,
            },
            fixture_project(),
        );

        let refused = capture(
            root.path(),
            &config(""),
            UnmappedPolicy::Warn,
            impossible,
            &store,
            &registry,
        )
        .expect_err("2^63-1 has no exact JCS number");
        assert_eq!(admission_failure(&refused), "encoding");
        assert!(
            refused
                .to_string()
                .contains(&format!("the reading {} has no exact", i64::MAX))
        );
        assert!(std::error::Error::source(&refused).is_some());
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// Which of the ways a Capture can fail this is, as one comparable value so
    /// a mismatch says what actually happened.
    fn failure(error: &CaptureFailure) -> &'static str {
        match error {
            CaptureFailure::Refinement(_) => "refinement",
            CaptureFailure::Observation(_) => "observation",
            CaptureFailure::Encoding(_) => "encoding",
            CaptureFailure::Storage(_) => "storage",
            CaptureFailure::Displaced { .. } => "displaced",
        }
    }

    /// The same naming for an admission Capture, whose failure type is the one
    /// above plus the policy refusal.
    fn admission_failure(error: &AdmissionCaptureFailure) -> &'static str {
        match error {
            AdmissionCaptureFailure::Capture(error) => failure(error),
            AdmissionCaptureFailure::UnmappedRefused { .. } => "unmapped_refused",
        }
    }

    /// A Capture whose root pathname stops naming the directory it anchored
    /// itself to is refused rather than recorded.
    ///
    /// The stages that can only be given a pathname — the substrate the caller
    /// opens, and the Git question here — are the seam this closes. What is
    /// simulated is their outcome: a root swapped out from under the operation,
    /// so that the anchor and the name no longer agree. A Capture that
    /// proceeded would state one project's boundary and provenance over
    /// another's bytes.
    #[test]
    fn a_root_that_stops_naming_the_anchored_directory_is_refused() {
        let (store, registry) = (store(), MemoryRecordRegistry::new());
        let held = project();
        fs::write(
            held.path().join("giwri.toml"),
            concat!(
                giwri_grammar::schema_line!(),
                "[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"p\"\n"
            ),
        )
        .expect("the fixture envelope");
        let anchored = ProjectAnchor::open(held.path()).expect("the root opens");
        assert!(anchored.confirm().is_ok(), "it names itself to begin with");
        assert_eq!(
            String::from_utf8(anchored.read("giwri.toml").expect("the envelope reads"))
                .expect("UTF-8"),
            fs::read_to_string(held.path().join("giwri.toml")).expect("the same file"),
            "the configuration is read through the held root, not by name"
        );

        // The pathname now names a different directory: the anchor still holds
        // the one it opened, and says so.
        let elsewhere = project();
        fs::remove_dir_all(held.path()).expect("the anchored root is removed");
        std::os::unix::fs::symlink(elsewhere.path(), held.path()).expect("the fixture link");

        // The pathname entry point opens its own anchor, and a root that is
        // not there at all is the ordinary observation refusal rather than a
        // disagreement between two answers.
        for spelled in ["no-such-root", "also-no-such-root"] {
            let missing = held.path().join(spelled);
            let absent = capture(
                &missing,
                &config(""),
                UnmappedPolicy::Warn,
                authority(),
                &store,
                &registry,
            )
            .expect_err("there is no such root");
            assert_eq!(admission_failure(&absent), "observation");

            // The refined entry point opens its own anchor the same way, so a
            // root that is not there is the same ordinary refusal there too.
            let refined = capture_within(
                &missing,
                &config(""),
                &CaptureSummon {
                    source: pattern("README.md"),
                    include: Vec::new(),
                    exclude: Vec::new(),
                },
                authority(),
                &store,
                &registry,
            )
            .expect_err("there is no such root");
            assert_eq!(failure(&refined), "observation");
        }

        let refused = capture_at(
            &anchored,
            &config(""),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect_err("the anchor and the name are two directories");
        assert_eq!(admission_failure(&refused), "displaced");
        assert!(
            refused.to_string().contains(PROJECT_ROOT_TOKEN),
            "the refusal still says which thing was displaced: {refused}"
        );
        assert!(
            !refused
                .to_string()
                .contains(&held.path().display().to_string()),
            "and states it generically, because this reaches a durable, portable \
             record: {refused}"
        );
        let capture_failure = std::error::Error::source(&refused)
            .expect("the admission failure wraps the original Capture refusal");
        assert!(
            capture_failure.source().is_none(),
            "there is no operating-system refusal beneath the Capture refusal: \
             nothing was refused, two answers disagreed"
        );
        assert!(registry.is_empty(), "nothing was recorded");

        fs::remove_file(held.path()).expect("the fixture link is removed");
    }

    #[test]
    fn a_storage_failure_carries_the_stores_own_error() {
        let error = StoreError::new("somewhere", giwri_store::StoreErrorKind::MissingContent);
        let wrapped = CaptureFailure::from(error.clone());
        assert_eq!(wrapped.to_string(), error.to_string());
        assert!(std::error::Error::source(&wrapped).is_some());
        assert!(format!("{wrapped:?}").contains("Storage"));
    }

    #[test]
    fn capture_failures_expose_their_observation_and_encoding_sources() {
        let observed = CaptureFailure::from(CaptureError::from(StoreError::new(
            "somewhere",
            giwri_store::StoreErrorKind::MissingContent,
        )));
        assert!(std::error::Error::source(&observed).is_some());

        let encoded = CaptureFailure::from(AuthorityEnvelopeError::UnencodableTimestamp(i64::MAX));
        assert!(std::error::Error::source(&encoded).is_some());
    }

    /// The subtree seam takes a file-valued source too, and records the
    /// ordinary observation of it: the tree the record names is the one entry
    /// the source selects, so an author who wants one file back needs no
    /// directory spelling for it.
    #[test]
    fn capture_within_records_a_file_valued_source_as_the_tree_it_selects() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let config = config("");

        let within = capture_within(
            root.path(),
            &config,
            &CaptureSummon {
                source: pattern("README.md"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("the file-valued Capture completes");

        let tree = store.load_tree(&within.tree()).expect("loads");
        assert_eq!(
            tree.entries().len(),
            1,
            "exactly the node that was asked for"
        );
        let entry = tree.lookup("README.md").expect("the source is that entry");
        assert_eq!(store.load(entry.child()).expect("loads"), b"readme\n");
        assert_eq!(registry.len(), 1, "one ordinary observation");
        assert!(verify(&store, &registry).is_clean());

        // The recorded selection is readable through the public API rather than
        // only visible in the bytes: a caller can see whether a Capture was
        // refined, and by what, without re-parsing the canonical body or
        // reading a `Debug` rendering.
        let evidence = within
            .record()
            .selection()
            .expect("a refined Capture states its effective selection");
        assert_eq!(evidence.source(), "README.md");
        assert!(
            evidence.include().is_empty(),
            "the authored selection is recorded as it was written"
        );
        assert_eq!(evidence.exclude(), &[] as &[String]);
    }

    /// A refined Capture is anchored to the same held root as everything else
    /// the run did, and refuses when the pathname stops naming it.
    ///
    /// This is the explicit boundary Capture's half of the whole-project rule.
    /// An engine reaches it inside an execution that has already opened the
    /// project root, read `giwri.toml` through it, and pinned the instance's
    /// initial state against it — so if the root the record is about to *name*
    /// has become a different directory, the observation and the authority that
    /// permitted it are two projects and the record would say they were one.
    ///
    /// The content is bound by the descriptor, not by this check: the subtree is
    /// walked through the anchor and Git is asked inside it, so the swap cannot
    /// change what was read. What the confirmation adds is that the recorded
    /// source root still means the directory that was read.
    #[test]
    fn a_refined_capture_whose_root_pathname_was_swapped_is_refused_rather_than_recorded() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let held = project();
        let anchored = ProjectAnchor::open(held.path()).expect("the root opens");
        let selection = CaptureSummon {
            source: pattern("README.md"),
            include: Vec::new(),
            exclude: Vec::new(),
        };

        // Anchored and undisturbed, the refined Capture is ordinary.
        capture_within_at(
            &anchored,
            &config(""),
            &selection,
            authority(),
            &store,
            &registry,
        )
        .expect("the anchored refined Capture completes");
        assert_eq!(registry.len(), 1);

        // The pathname now names a different directory.
        let elsewhere = project();
        fs::remove_dir_all(held.path()).expect("the anchored root is removed");
        std::os::unix::fs::symlink(elsewhere.path(), held.path()).expect("the fixture link");

        let refused = capture_within_at(
            &anchored,
            &config(""),
            &selection,
            authority(),
            &store,
            &registry,
        )
        .expect_err("the anchor and the name are two directories");
        assert_eq!(failure(&refused), "displaced");
        assert_eq!(registry.len(), 1, "the refusal recorded nothing of its own");

        fs::remove_file(held.path()).expect("the fixture link is removed");
    }

    /// The unmapped root the grant left unspoken for reaches the operator
    /// through its own accessor, and the authored family is untouched by it.
    #[test]
    fn an_unmapped_sibling_yields_one_host_warning_at_its_shallowest_node() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        fs::create_dir(root.path().join("vendor")).expect("the fixture directory");
        fs::write(root.path().join("vendor/thing.c"), b"int main(void);\n").expect("written");

        let outcome = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src\"]\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("an unmapped node warns rather than refusing");

        assert_eq!(
            outcome.host_warnings(),
            [
                HostWarning::UnmappedRoot {
                    path: "README.md".to_owned()
                },
                HostWarning::UnmappedRoot {
                    path: "vendor".to_owned()
                },
            ],
            "the shallowest node of each unspoken subtree, and nothing beneath one"
        );
        assert!(
            outcome.warnings().is_empty(),
            "the authored family carries no host-derived entry"
        );
        assert_eq!(
            entry_names(&store, &outcome.tree()),
            vec!["src".to_owned()],
            "only the grant is captured"
        );
    }

    #[test]
    fn classification_host_warnings_are_derived_from_its_two_host_classes() {
        let report = Classification {
            included: Vec::new(),
            excluded: Vec::new(),
            unmapped: vec!["vendor".to_owned()],
            unmatched: vec![UnmatchedPattern {
                origin: PatternOrigin::Include(1),
                entry: "src/typo.rs".to_owned(),
            }],
        };

        assert_eq!(
            report.host_warnings(),
            vec![
                HostWarning::UnmappedRoot {
                    path: "vendor".to_owned(),
                },
                HostWarning::UnmatchedPattern {
                    entry: UnmatchedPattern {
                        origin: PatternOrigin::Include(1),
                        entry: "src/typo.rs".to_owned(),
                    },
                },
            ]
        );
    }

    /// An explicit Capture Summon classifies nothing as unmapped and cannot be
    /// refused by any policy: its error type has no variant for one.
    #[test]
    fn a_capture_summon_classifies_nothing_as_unmapped_and_cannot_be_refused() {
        // The type-level pin. `capture_within`'s failure type is
        // `CaptureFailure`, which cannot express a refusal, so the boundary
        // Summon's catch-all can never be handed one to record.
        #[expect(
            clippy::type_complexity,
            reason = "the full signature is the type-level assertion"
        )]
        let _: fn(
            &Path,
            &ProjectConfig,
            &CaptureSummon,
            AuthorityContext,
            &Store,
            &MemoryRecordRegistry,
        ) -> Result<CaptureOutcome, CaptureFailure> = capture_within;

        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let refusing = config("[capture]\ninclude = [\"src\"]\nunmapped = \"refuse\"\n");

        let within = capture_within(
            root.path(),
            &refusing,
            &CaptureSummon {
                source: pattern("src"),
                include: Vec::new(),
                exclude: Vec::new(),
            },
            authority(),
            &store,
            &registry,
        )
        .expect("a Summon resolves normally under a refusing project scope");
        assert!(
            within.host_warnings().is_empty(),
            "a classification of a selection is not a thing, so the list is empty"
        );
    }

    /// A refusal discards the disk-backed staging area: neither an observation
    /// nor any source bytes are admitted to durable storage.
    #[test]
    fn refusing_an_unmapped_node_writes_no_content_and_admits_nothing() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        fs::write(root.path().join("z-last.txt"), b"late unmapped content\n")
            .expect("the late unmapped fixture is written");

        let refused = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src\"]\n"),
            UnmappedPolicy::Refuse,
            authority(),
            &store,
            &registry,
        )
        .expect_err("the effective policy refuses");

        assert_eq!(admission_failure(&refused), "unmapped_refused");
        assert!(matches!(
            &refused,
            AdmissionCaptureFailure::UnmappedRefused { roots }
                if roots == &["README.md".to_owned(), "z-last.txt".to_owned()]
        ));
        assert!(std::error::Error::source(&refused).is_none());
        assert!(
            refused.to_string().contains("README.md"),
            "the refusal names the node: {refused}"
        );
        assert!(
            refused.to_string().contains("written to the object store"),
            "and says that no source content was persisted: {refused}"
        );
        assert!(
            registry.is_empty(),
            "no record body is preserved and the registry admits nothing"
        );
        assert!(
            store.physical_objects().is_empty(),
            "even included files walked before the later unmapped node must not reach CAS"
        );
    }

    /// A grant that maps the whole root succeeds under `refuse`; one that does
    /// not succeeds under `warn`, carrying the warning.
    #[test]
    fn a_complete_mapping_succeeds_under_refuse_and_an_incomplete_one_warns() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();

        let complete = capture(
            root.path(),
            &config("[capture]\ninclude = [\"README.md\", \"src\"]\n"),
            UnmappedPolicy::Refuse,
            authority(),
            &store,
            &registry,
        )
        .expect("a complete mapping has nothing to refuse");
        assert_eq!(complete.host_warnings(), []);
        let project_tree = store
            .load_tree(&complete.tree())
            .expect("the staged tree is preserved after a clean walk");
        let source_digest = *project_tree
            .lookup("src")
            .expect("the explicitly granted source directory is present")
            .child();
        let source_tree = store
            .load_tree(&source_digest)
            .expect("the staged source subtree loads");
        let source_digest = *source_tree
            .lookup("lib.rs")
            .expect("the staged source file is present")
            .child();
        assert_eq!(
            store.load(&source_digest).expect("the staged bytes load"),
            b"pub fn main() {}\n",
            "a successful Refuse-mode walk preserves the exact spooled payload"
        );

        let warned = capture(
            root.path(),
            &config("[capture]\ninclude = [\"src\"]\n"),
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("`warn` succeeds");
        assert_eq!(warned.host_warnings().len(), 1);
    }

    /// The resolved parameter is the engine's only answer: the key on the
    /// configuration is the project scope's input to a resolution taken above
    /// this layer, and nothing here reads it.
    #[test]
    fn the_resolved_parameter_is_the_only_policy_the_engine_reads() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();

        let refusing = config("[capture]\ninclude = [\"src\"]\nunmapped = \"refuse\"\n");
        assert_eq!(refusing.capture.unmapped, UnmappedPolicy::Refuse);
        let outcome = capture(
            root.path(),
            &refusing,
            UnmappedPolicy::Warn,
            authority(),
            &store,
            &registry,
        )
        .expect("a `refuse` key under a `Warn` parameter still succeeds");
        assert_eq!(outcome.host_warnings().len(), 1);

        let warning = config("[capture]\ninclude = [\"src\"]\nunmapped = \"warn\"\n");
        assert_eq!(warning.capture.unmapped, UnmappedPolicy::Warn);
        assert!(
            capture(
                root.path(),
                &warning,
                UnmappedPolicy::Refuse,
                authority(),
                &store,
                &registry,
            )
            .is_err(),
            "a `warn` key under a `Refuse` parameter refuses"
        );
    }
}
