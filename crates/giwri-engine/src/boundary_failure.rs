//! The durable detail of one boundary Capture/Publish crossing that did not
//! resolve.
//!
//! A boundary Activation is decided in the engine, with no Waking behind it, so
//! when it fails there is no `WakingResult` to say what happened and — for a
//! Capture that never observed, or a Publish that never reached an outcome — no
//! [`crate::CaptureRecord`] or [`crate::PublishAttempt`] either. What survived a
//! restart was the [`TerminalDisposition`] alone, and that body states which
//! Activation reached which member of the closed disposition vocabulary and
//! deliberately nothing else. An operator asking `why boundary` after a restart
//! was told, truthfully, that the detail was not recorded.
//!
//! [`BoundaryFailure`] is that detail, as its own record family.
//!
//! # Why a new family rather than a wider disposition
//!
//! Widening [`TerminalDisposition`] would re-encode an existing family's bytes:
//! every disposition already recorded would then be a body of a shape the
//! current build does not write, and the closed-body law below would make each
//! of them unreadable or force the decoder to guess. A new family adds bytes and
//! changes none, so a history written before this record existed still decodes
//! exactly as it did — which is why the `why` surface keeps its minimal answer
//! for a terminal that has no [`BoundaryFailure`] beside it.
//!
//! # Annotation, never control
//!
//! The [`TerminalDisposition`] still governs the frontier. Recovery does not
//! read this family, no state transition consults it, and a history missing it
//! resumes identically to one that has it. It exists to be *read by a person*,
//! and — for `established` — by an operator routing the §6 progress facts of an
//! ambiguous Publish.
//!
//! # The closed-body law
//!
//! [`BoundaryFailure::decode`] is this family's full decoder and states every
//! member the family admits, so [`BodyReader::of_record`] refuses a body
//! carrying anything else. A later projection of these bytes, if one is ever
//! wanted, belongs in `of_record_projection` beside its caller; it does not
//! belong here, because a full decoder that tolerates unclaimed members is a
//! decoder that answers confidently about a record it only partly understands.

use giwri_domain::{
    ActivationId, AuthorityContext, DigestDomain, InvocationCause, RecordId, RecordKind,
};
use giwri_domain::{
    AuthorityEnvelopeError, CanonicalJson, authority_envelope, read_authority_envelope,
};
use giwri_grammar::Disposition;
use giwri_store::{ContentStore, Finalized, PhysicalObjectStore, RecordRegistry};
use std::fmt;
use std::path::PathBuf;

use crate::input_resolution::InputResolutionError;
use crate::record_encoding::{
    BodyReader, RecordDecodeError, body, member, parsed, path_array, paths, record_identity,
};
use crate::terminal_disposition::{Evidence, TerminalDisposition, record_disposition};

/// Which of the two boundary crossings failed.
///
/// Stated singularly rather than as "capture/publish": the dispatcher always
/// knows which one it was performing, and an answer that will not say which is
/// an answer an operator has to go and check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryCrossing {
    /// An explicit Capture Summon: the mutable-to-immutable observation.
    Capture,
    /// A Publish Summon: the immutable-to-mutable application.
    Publish,
}

impl BoundaryCrossing {
    /// The stable canonical keyword naming this crossing.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Capture => "capture",
            Self::Publish => "publish",
        }
    }

    /// The crossing one recorded keyword names.
    ///
    /// An exhaustive match rather than a table, so the compiler is what proves
    /// the vocabulary is closed and the reader is the exact inverse of
    /// [`Self::keyword`].
    #[must_use]
    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "capture" => Some(Self::Capture),
            "publish" => Some(Self::Publish),
            _ => None,
        }
    }
}

impl fmt::Display for BoundaryCrossing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// What one boundary crossing was aimed at, what refused it, and what it had
/// already established when it stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundaryFailure {
    id: RecordId,
    activation: ActivationId,
    crossing: BoundaryCrossing,
    location: String,
    refusal: String,
    established: Vec<PathBuf>,
    authority: AuthorityContext,
}

impl BoundaryFailure {
    /// The identity domain this family's canonical bodies are digested in.
    pub const DOMAIN: DigestDomain = DigestDomain::BoundaryFailure;

    /// The detail of one crossing that did not resolve.
    ///
    /// `location` is the source pattern or the destination path *as spelled* in
    /// the definition, not a host path this executor happened to compose:
    /// the authored spelling is what the operator can go and look at, and it is
    /// the same on every machine that runs the graph.
    ///
    /// `established` is empty for every failure that established nothing — which
    /// is every one of them but an ambiguous Publish, whose created paths are
    /// the `docs/boundary-summon-semantics.md` §6 progress facts an operator
    /// routes diagnosis on.
    #[must_use]
    pub fn new(
        id: RecordId,
        activation: ActivationId,
        crossing: BoundaryCrossing,
        location: impl Into<String>,
        refusal: impl Into<String>,
        established: Vec<PathBuf>,
        authority: AuthorityContext,
    ) -> Self {
        Self {
            id,
            activation,
            crossing,
            location: location.into(),
            refusal: refusal.into(),
            established,
            authority,
        }
    }

    /// This record's own identity.
    #[must_use]
    pub const fn id(&self) -> RecordId {
        self.id
    }

    /// The boundary Activation whose crossing this describes.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// Which crossing it was.
    #[must_use]
    pub const fn crossing(&self) -> BoundaryCrossing {
        self.crossing
    }

    /// The authored source pattern or destination path it was aimed at.
    #[must_use]
    pub fn location(&self) -> &str {
        &self.location
    }

    /// The typed refusal, as it was reported.
    #[must_use]
    pub fn refusal(&self) -> &str {
        &self.refusal
    }

    /// Every destination path the crossing established before it stopped.
    #[must_use]
    pub fn established(&self) -> &[PathBuf] {
        &self.established
    }

    /// Whose authority the crossing was performed under, when, and why.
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
        Ok(body(vec![
            member(
                "activation",
                CanonicalJson::string(self.activation.to_string()),
            ),
            member("authority", authority_envelope(&self.authority)?),
            member("established", paths(&self.established)),
            member("id", CanonicalJson::string(self.id.to_string())),
            member("kind", CanonicalJson::string(self.crossing.keyword())),
            member("location", CanonicalJson::string(self.location.clone())),
            member("refusal", CanonicalJson::string(self.refusal.clone())),
        ]))
    }

    /// The failure detail one recorded body states.
    ///
    /// Beside [`Self::to_canonical_bytes`], which it inverts exactly. Every
    /// member the family admits is claimed here, so a body stating anything
    /// else is refused rather than read past.
    ///
    /// # Errors
    ///
    /// Returns [`RecordDecodeError`] naming the first member that is missing, is
    /// the wrong shape, names nothing this build admits — an `id` of another
    /// record family included — or is a member this family never wrote.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let parsed_body = parsed(bytes)?;
        let decoded = BodyReader::of_record(&parsed_body, |reader| {
            Ok(Self {
                id: record_identity(reader, RecordKind::BoundaryFailure)?,
                activation: reader.named("activation", |id| id.parse().ok())?,
                crossing: reader.named("kind", BoundaryCrossing::from_key)?,
                location: reader.text("location")?.to_owned(),
                refusal: reader.text("refusal")?.to_owned(),
                established: path_array(reader, "established")?,
                authority: read_authority_envelope(reader, "authority")?,
            })
        })?;
        // The same refusal the recorder applies, applied to history. A body
        // written before that refusal existed is exactly as untruthful as one
        // written now, and reading it as authority would let the recorder's own
        // invariant be defeated by nothing more than age.
        states_itself_truthfully(&decoded)
            .map_err(|error| RecordDecodeError::Malformed(error.to_string()))?;
        Ok(decoded)
    }
}

/// Why one boundary failure could not be made durable beside its disposition.
///
/// Two taxonomies survive rather than being flattened: "this provenance has no
/// canonical spelling" and "the store could not answer" are established at
/// different moments and call for different responses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundaryFailureError {
    /// The detail and the disposition would not be one truthful outcome.
    Pairing(BoundaryPairError),
    /// The authority envelope has no canonical encoding.
    Encoding(AuthorityEnvelopeError),
    /// The group could not be preserved or admitted.
    Resolution(InputResolutionError),
}

impl fmt::Display for BoundaryFailureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pairing(error) => error.fmt(f),
            Self::Encoding(error) => error.fmt(f),
            Self::Resolution(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for BoundaryFailureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Pairing(error) => Some(error),
            Self::Encoding(error) => Some(error),
            Self::Resolution(error) => Some(error),
        }
    }
}

impl From<BoundaryPairError> for BoundaryFailureError {
    fn from(error: BoundaryPairError) -> Self {
        Self::Pairing(error)
    }
}

/// Why a failure detail and a terminal disposition are not one boundary
/// outcome.
///
/// The two records are separate values a caller composes, and both constructors
/// are public, so nothing about their types stops a caller pairing a Capture
/// detail with a Publish disposition or with another Activation's. Once
/// preserved they are both authoritative, and `why boundary` finds the detail by
/// the Activation the disposition names — so a mismatched pair is not a caller's
/// private mistake but durable history that contradicts itself. The recorder
/// refuses it before anything is preserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryPairError {
    /// The detail's own identity belongs to another record family.
    ///
    /// The registry is content-opaque by contract: it admits whatever identity
    /// a caller hands it beside whatever bytes, and the body is always preserved
    /// under [`BoundaryFailure::DOMAIN`]. So an identity minted for another
    /// family would key a boundary-failure body under a name that family's
    /// decoder cannot read and this family's readers never look for — durable
    /// history that is authoritative and unreachable at once. [`Self::decode`]
    /// already refuses such an `id` on the way *out*; refusing it on the way in
    /// is what keeps it from being written.
    ///
    /// [`Self::decode`]: BoundaryFailure::decode
    ForeignFamily {
        /// The family the identity actually belongs to.
        found: RecordKind,
    },
    /// The detail's provenance does not say it came from a boundary crossing.
    ///
    /// `docs/principal-and-invocation-provenance.md` gives an engine-side
    /// boundary Activation exactly one cause, and it is the cause every reader
    /// locates a boundary detail by. A detail carrying a `direct` or `workflow`
    /// cause is therefore invisible to the diagnosis it exists for, however
    /// truthful the rest of it is.
    NonBoundaryProvenance,
    /// The detail's provenance names a different Activation than the detail
    /// does.
    ///
    /// The two are written independently — the top-level `activation` and the
    /// one inside the authority envelope — and `why boundary` reads the second
    /// while every pairing check reads the first. A detail that disagrees with
    /// itself is durable, silently absent from the terminal it belongs to, and
    /// silently attached to an Activation it has nothing to do with.
    DivergentProvenance {
        /// The Activation the failure detail describes.
        detail: ActivationId,
        /// The Activation its own authority envelope names.
        provenance: ActivationId,
    },
    /// The detail and the disposition terminalize different Activations.
    DivergentActivation {
        /// The Activation the failure detail describes.
        detail: ActivationId,
        /// The Activation the disposition terminalizes.
        disposition: ActivationId,
    },
    /// The crossing cannot reach that disposition.
    ///
    /// §4 has a Capture resolve or fail; §6 additionally gives Publish
    /// `publish_ambiguous`, for uncertain partial external mutation, and
    /// `publish_conflict`, for a merge that changed nothing. A failure
    /// detail exists only where the crossing did not resolve, so those are the
    /// whole of the vocabulary a detail may accompany.
    UnreachableDisposition {
        /// The crossing the detail describes.
        crossing: BoundaryCrossing,
        /// The disposition it was paired with.
        disposition: Disposition,
    },
}

impl fmt::Display for BoundaryPairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ForeignFamily { found } => write!(
                f,
                "a boundary failure detail cannot be identified by a {found} record identity"
            ),
            Self::NonBoundaryProvenance => f.write_str(
                "a boundary failure detail's authority must state the boundary crossing it came from, and this one states another cause entirely",
            ),
            Self::DivergentProvenance {
                detail,
                provenance,
            } => write!(
                f,
                "the failure detail describes {detail} but its own authority names {provenance}"
            ),
            Self::DivergentActivation {
                detail,
                disposition,
            } => write!(
                f,
                "the failure detail describes {detail} but the disposition terminalizes \
                 {disposition}"
            ),
            Self::UnreachableDisposition {
                crossing,
                disposition,
            } => write!(
                f,
                "a {} crossing that did not resolve reaches {}, not '{}'",
                crossing.keyword(),
                match crossing {
                    BoundaryCrossing::Capture => "'execution_failed'",
                    BoundaryCrossing::Publish => {
                        "'execution_failed', 'publish_conflict' or 'publish_ambiguous'"
                    }
                },
                disposition.key()
            ),
        }
    }
}

impl std::error::Error for BoundaryPairError {}

impl From<AuthorityEnvelopeError> for BoundaryFailureError {
    fn from(error: AuthorityEnvelopeError) -> Self {
        Self::Encoding(error)
    }
}

impl From<InputResolutionError> for BoundaryFailureError {
    fn from(error: InputResolutionError) -> Self {
        Self::Resolution(error)
    }
}

/// Records one boundary Activation's terminal disposition with no Waking, and
/// the failure detail beside it when the crossing did not resolve.
///
/// A boundary Capture or Publish is decided in the engine, before and without
/// any Waking. So it uses the one Waking-free recording sequence rather than
/// restating it: both bodies are preserved before either
/// identity is admitted, and the admissions finalize together. An interruption
/// therefore leaves either both records or neither, and a disposition never
/// becomes authoritative while the detail beside it is content the store cannot
/// produce.
///
/// One function rather than two, because "with detail" and "without detail" are
/// one operation with a present-or-absent second body — exactly the shape the
/// shared sequence already takes — and two entry points would be two orders to
/// get right for one durability boundary.
///
/// The disposition remains the fact that governs the frontier; nothing about
/// recovery changes because a second body exists.
///
/// A detail is admitted only when it and the disposition describe one outcome:
/// the same Activation, and a disposition the crossing can actually reach.
/// Both records become authoritative together, so a pair that disagrees would
/// be history contradicting itself rather than a caller's recoverable mistake
/// — and the detail is found later *by* the Activation the disposition names,
/// so a divergent pair would silently hide the detail from `why boundary`.
/// The check runs before anything is preserved, leaving no residue behind.
///
/// # Errors
///
/// Returns [`BoundaryFailureError::Pairing`] when the detail and the
/// disposition would not be one truthful outcome — decided before anything is
/// preserved — [`BoundaryFailureError::Encoding`] when the detail's envelope
/// has no canonical spelling, and [`BoundaryFailureError::Resolution`] when the
/// group could not become durable.
pub fn record_boundary_terminal<P, R>(
    content: &ContentStore<P>,
    registry: &R,
    failure: Option<&BoundaryFailure>,
    disposition: &TerminalDisposition,
) -> Result<Finalized, BoundaryFailureError>
where
    P: PhysicalObjectStore,
    R: RecordRegistry,
{
    let evidence = match failure {
        None => None,
        Some(failure) => {
            states_itself_truthfully(failure)?;
            pairs_truthfully(failure, disposition)?;
            Some(Evidence {
                id: failure.id(),
                domain: BoundaryFailure::DOMAIN,
                bytes: failure.to_canonical_bytes()?,
            })
        }
    };
    Ok(record_disposition(
        content,
        registry,
        evidence.as_ref(),
        disposition,
    )?)
}

/// Whether `failure` states one boundary crossing truthfully about itself.
///
/// This is [`pairs_truthfully`]'s question asked of the detail alone, and it is
/// asked first because a detail that contradicts *itself* cannot pair truthfully
/// with anything. Both constructors are public and neither type constrains the
/// other, so a caller can mint an identity of another family, or an authority
/// whose cause is not a boundary crossing at all, or one whose boundary cause
/// names a different Activation than the detail's own field. Every one of those
/// is durable history that reads as authoritative and is either unreachable
/// under the family it belongs to or attached to an Activation it never
/// described, so the recorder refuses them before anything is preserved.
///
/// The same three checks are enforced by [`BoundaryFailure::decode`], because a
/// historical body written before this refusal existed is exactly as untruthful
/// as a fresh one and must not be read as authority either.
fn states_itself_truthfully(failure: &BoundaryFailure) -> Result<(), BoundaryPairError> {
    if failure.id().kind() != RecordKind::BoundaryFailure {
        return Err(BoundaryPairError::ForeignFamily {
            found: failure.id().kind(),
        });
    }
    match failure.authority().invocation() {
        InvocationCause::Direct { .. }
        | InvocationCause::InstanceAdmission { .. }
        | InvocationCause::Workflow { .. } => Err(BoundaryPairError::NonBoundaryProvenance),
        InvocationCause::Boundary { activation, .. } if *activation != failure.activation() => {
            Err(BoundaryPairError::DivergentProvenance {
                detail: failure.activation(),
                provenance: *activation,
            })
        }
        InvocationCause::Boundary { .. } => Ok(()),
    }
}

/// Whether `failure` and `disposition` describe one boundary outcome.
fn pairs_truthfully(
    failure: &BoundaryFailure,
    disposition: &TerminalDisposition,
) -> Result<(), BoundaryPairError> {
    if failure.activation() != disposition.activation() {
        return Err(BoundaryPairError::DivergentActivation {
            detail: failure.activation(),
            disposition: disposition.activation(),
        });
    }
    let reachable = match failure.crossing() {
        BoundaryCrossing::Capture => disposition.disposition() == Disposition::ExecutionFailed,
        BoundaryCrossing::Publish => matches!(
            disposition.disposition(),
            Disposition::ExecutionFailed
                | Disposition::PublishConflict
                | Disposition::PublishAmbiguous
        ),
    };
    if reachable {
        Ok(())
    } else {
        Err(BoundaryPairError::UnreachableDisposition {
            crossing: failure.crossing(),
            disposition: disposition.disposition(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attribution_fixture::fixture_project;
    use giwri_domain::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, Interface, InvocationCause,
        ObservationTimestamp, PrincipalCandidates,
    };
    use giwri_store::{LocalObjectStore, MemoryRecordRegistry};
    use tempfile::TempDir;

    fn activation() -> ActivationId {
        ActivationId::generate()
    }

    fn authority(activation: ActivationId) -> AuthorityContext {
        AuthorityContext::new(
            ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
            PrincipalCandidates::none().select(),
            InvocationCause::Boundary {
                continuation: ExecutionContinuationId::generate(),
                activation,
            },
            fixture_project(),
        )
        .with_executor(Some(ExecutorInstanceId::generate()))
    }

    fn failure(activation: ActivationId, established: Vec<PathBuf>) -> BoundaryFailure {
        BoundaryFailure::new(
            RecordId::generate(RecordKind::BoundaryFailure),
            activation,
            BoundaryCrossing::Publish,
            "out/report",
            "the destination is already occupied",
            established,
            authority(activation),
        )
    }

    /// A detail and a disposition that are not one outcome never become
    /// durable history.
    ///
    /// Both constructors are public, so the pair a caller composes is the only
    /// place this can be got wrong — and getting it wrong is not recoverable
    /// once both records are authoritative: `why boundary` finds the detail by
    /// the Activation the disposition names, so a divergent pair would hide the
    /// detail rather than announce itself.
    #[test]
    fn a_detail_and_a_disposition_that_disagree_are_refused_before_anything_is_preserved() {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();

        let crossing = activation();
        let detail = failure(crossing, vec![PathBuf::from("out/report")]);

        // A disposition terminalizing another Activation.
        let elsewhere = activation();
        let divergent = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            elsewhere,
            Disposition::ExecutionFailed,
        );
        let refused = record_boundary_terminal(&store, &registry, Some(&detail), &divergent)
            .expect_err("two Activations are not one outcome");
        assert_eq!(
            refused,
            BoundaryFailureError::Pairing(BoundaryPairError::DivergentActivation {
                detail: crossing,
                disposition: elsewhere,
            })
        );
        assert!(refused.to_string().contains(&crossing.to_string()));
        assert!(std::error::Error::source(&refused).is_some());
        assert!(registry.is_empty(), "nothing was recorded");

        // A disposition the crossing cannot reach. Publish reaches the two the
        // semantics give it and nothing else; Capture reaches only one.
        for (crossing_kind, disposition, admitted) in [
            (
                BoundaryCrossing::Publish,
                Disposition::ExecutionFailed,
                true,
            ),
            (
                BoundaryCrossing::Publish,
                Disposition::PublishAmbiguous,
                true,
            ),
            (BoundaryCrossing::Publish, Disposition::Resolved, false),
            (
                BoundaryCrossing::Capture,
                Disposition::ExecutionFailed,
                true,
            ),
            (
                BoundaryCrossing::Capture,
                Disposition::PublishAmbiguous,
                false,
            ),
        ] {
            let activation = activation();
            let detail = BoundaryFailure::new(
                RecordId::generate(RecordKind::BoundaryFailure),
                activation,
                crossing_kind,
                "out/report",
                "the destination is already occupied",
                Vec::new(),
                authority(activation),
            );
            let terminal = TerminalDisposition::new(
                RecordId::generate(RecordKind::TerminalDisposition),
                activation,
                disposition,
            );
            let outcome = record_boundary_terminal(&store, &registry, Some(&detail), &terminal);
            if admitted {
                assert!(outcome.is_ok(), "{crossing_kind:?}/{disposition:?}");
            } else {
                let refused = outcome.expect_err("the crossing cannot reach that disposition");
                assert_eq!(
                    refused,
                    BoundaryFailureError::Pairing(BoundaryPairError::UnreachableDisposition {
                        crossing: crossing_kind,
                        disposition,
                    })
                );
                assert!(refused.to_string().contains(disposition.key()), "{refused}");
            }
        }
    }

    /// The vocabulary is closed and the reader is the exact inverse of the
    /// writer, in both directions and for nothing else.
    #[test]
    fn the_crossing_vocabulary_reads_back_exactly_what_it_wrote() {
        for crossing in [BoundaryCrossing::Capture, BoundaryCrossing::Publish] {
            assert_eq!(
                BoundaryCrossing::from_key(crossing.keyword()),
                Some(crossing)
            );
            assert_eq!(crossing.to_string(), crossing.keyword());
        }
        assert_eq!(BoundaryCrossing::Capture.keyword(), "capture");
        assert_eq!(BoundaryCrossing::Publish.keyword(), "publish");
        assert_eq!(BoundaryCrossing::from_key("boundary"), None);
    }

    /// Every stated fact survives the round trip: an operator reading this
    /// record back after a restart is reading what the dispatcher established,
    /// not a summary of it.
    #[test]
    fn every_boundary_failure_reads_back_as_the_crossing_it_recorded() {
        let id = activation();
        let established = vec![
            PathBuf::from("out/report"),
            PathBuf::from("out/report/a.txt"),
        ];
        let recorded = failure(id, established.clone());
        let bytes = recorded.to_canonical_bytes().expect("the envelope encodes");
        let read = BoundaryFailure::decode(&bytes).expect("it reads back");

        assert_eq!(read, recorded);
        assert_eq!(read.id(), recorded.id());
        assert_eq!(read.activation(), id);
        assert_eq!(read.crossing(), BoundaryCrossing::Publish);
        assert_eq!(read.location(), "out/report");
        assert_eq!(read.refusal(), "the destination is already occupied");
        assert_eq!(read.established(), established.as_slice());
        assert_eq!(read.authority(), recorded.authority());
        assert_eq!(BoundaryFailure::DOMAIN, DigestDomain::BoundaryFailure);
    }

    /// A Capture failure establishes nothing, and says so with an empty list
    /// rather than by leaving the member out: absent and empty would then be
    /// two spellings of one fact.
    #[test]
    fn a_capture_failure_states_an_empty_established_list() {
        let id = activation();
        let recorded = BoundaryFailure::new(
            RecordId::generate(RecordKind::BoundaryFailure),
            id,
            BoundaryCrossing::Capture,
            "src",
            "the Capture observes a subtree and produces a tree",
            Vec::new(),
            authority(id),
        );
        let bytes = recorded.to_canonical_bytes().expect("the envelope encodes");
        let read = BoundaryFailure::decode(&bytes).expect("it reads back");
        assert_eq!(read.established(), &[] as &[std::path::PathBuf]);
        assert_eq!(read.crossing(), BoundaryCrossing::Capture);
    }

    /// The body is pinned: which Activation, which crossing, where it was
    /// aimed, what refused it, what it established, and under whose authority.
    #[test]
    fn a_boundary_failure_body_is_pinned_to_exactly_these_bytes() {
        let id = ActivationId::from_uuid(
            "01919a4a-0000-7000-8000-0000000000aa"
                .parse()
                .expect("a version 7 UUID"),
        )
        .expect("a version 7 UUID");
        let continuation = ExecutionContinuationId::from_uuid(
            "01919a4a-0000-7000-8000-0000000000bb"
                .parse()
                .expect("a version 7 UUID"),
        )
        .expect("a version 7 UUID");
        let record = RecordId::new(
            RecordKind::BoundaryFailure,
            "01919a4a-0000-7000-8000-0000000000cc"
                .parse()
                .expect("a version 7 UUID"),
        )
        .expect("a version 7 UUID");
        let recorded = BoundaryFailure::new(
            record,
            id,
            BoundaryCrossing::Publish,
            "out",
            "partial after 1 path(s)",
            vec![PathBuf::from("/w/out")],
            AuthorityContext::new(
                ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
                PrincipalCandidates::none().select(),
                InvocationCause::Boundary {
                    continuation,
                    activation: id,
                },
                fixture_project(),
            ),
        );

        assert_eq!(
            String::from_utf8(recorded.to_canonical_bytes().expect("encodes"))
                .expect("canonical JSON is UTF-8"),
            format!(
                concat!(
                    r#"{{"activation":"{activation}","#,
                    r#""authority":{{"invocation":{{"activation":"{activation}","cause":"boundary","#,
                    r#""continuation":"{continuation}"}},"#,
                    r#""principal":{{"assurance":"asserted","principal":{{"kind":"unknown"}},"#,
                    r#""selection_source":"unknown"}},"#,
                    r#""project":"01920000-0000-7000-8000-000000000001","#,
                    r#""timestamp":{{"clock":"synchronized","utc_ms":1724700000000}}}},"#,
                    r#""established":["/w/out"],"id":"{record}","kind":"publish","#,
                    r#""location":"out","refusal":"partial after 1 path(s)","schema":1}}"#
                ),
                activation = id,
                continuation = continuation,
                record = record,
            )
        );
    }

    /// The closed-body law: a member this family never wrote is refused, not
    /// discarded. A build that read past it would answer about a record it only
    /// partly understands.
    #[test]
    fn a_body_stating_an_unclaimed_member_is_refused() {
        let id = activation();
        let bytes = failure(id, Vec::new())
            .to_canonical_bytes()
            .expect("encodes");
        let text = String::from_utf8(bytes).expect("canonical JSON is UTF-8");
        let widened = text.replace(r#""schema":1"#, r#""revision":2,"schema":1"#);

        assert_eq!(
            BoundaryFailure::decode(widened.as_bytes()),
            Err(RecordDecodeError::UnclaimedMember("revision".to_owned()))
        );
    }

    /// An `id` of another family names a different record, so the body it sits
    /// in is not this family's to read.
    #[test]
    fn a_body_carrying_another_familys_identity_is_refused() {
        let id = activation();
        let bytes = failure(id, Vec::new())
            .to_canonical_bytes()
            .expect("encodes");
        let text = String::from_utf8(bytes).expect("canonical JSON is UTF-8");
        let foreign = RecordId::generate(RecordKind::Capture);
        let swapped = text.replace(
            &format!(r#""id":"{}""#, failure_id(&text)),
            &format!(r#""id":"{foreign}""#),
        );

        assert!(matches!(
            BoundaryFailure::decode(swapped.as_bytes()),
            Err(RecordDecodeError::UnreadableValue { ref member, .. }) if member == "id"
        ));
    }

    /// The `id` this pinned text states, so the swap above rewrites exactly it.
    fn failure_id(text: &str) -> String {
        let start = text.find(r#""id":""#).expect("the body states an id") + 6;
        let rest = &text[start..];
        let end = rest.find('"').expect("the identity is a string");
        rest[..end].to_owned()
    }

    /// A misshapen `established` entry is refused by the shared path reader
    /// rather than silently dropped.
    #[test]
    fn a_misshapen_established_entry_is_refused() {
        let id = activation();
        let bytes = failure(id, vec![PathBuf::from("out")])
            .to_canonical_bytes()
            .expect("encodes");
        let text = String::from_utf8(bytes).expect("canonical JSON is UTF-8");
        let broken = text.replace(r#""established":["out"]"#, r#""established":[7]"#);

        assert_eq!(
            BoundaryFailure::decode(broken.as_bytes()),
            Err(RecordDecodeError::UnexpectedShape {
                member: "established".to_owned(),
                expected: "an array of strings",
            })
        );
    }

    /// The failure detail and the disposition become authoritative together,
    /// through the one sequence every Waking-free terminal is recorded by.
    #[test]
    fn the_detail_and_its_disposition_are_admitted_together() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let content =
            ContentStore::new(LocalObjectStore::create(workspace.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();
        let id = activation();
        let detail = failure(id, vec![PathBuf::from("out")]);
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            id,
            Disposition::PublishAmbiguous,
        );

        record_boundary_terminal(&content, &registry, Some(&detail), &terminal)
            .expect("both are durable");

        let admitted = registry
            .lookup(detail.id())
            .expect("the registry answers")
            .expect("the detail is authoritative");
        let bytes = content
            .load(&admitted.digest())
            .expect("the body is durable");
        assert_eq!(
            BoundaryFailure::decode(&bytes).expect("it reads back"),
            detail
        );
        assert!(
            registry
                .lookup(terminal.id())
                .expect("the registry answers")
                .is_some(),
            "the disposition is authoritative beside it"
        );
    }

    /// A reading with no canonical spelling is refused before anything is
    /// preserved, so a failed crossing is never annotated with a time it does
    /// not mean.
    #[test]
    fn an_unencodable_reading_is_refused_before_anything_is_recorded() {
        let workspace = TempDir::new().expect("a temporary workspace");
        let content =
            ContentStore::new(LocalObjectStore::create(workspace.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();
        let id = activation();
        let detail = BoundaryFailure::new(
            RecordId::generate(RecordKind::BoundaryFailure),
            id,
            BoundaryCrossing::Capture,
            "src",
            "refused",
            Vec::new(),
            // A truthful boundary provenance carrying an untruthful reading:
            // the encoding refusal is the one this test is about, and it must
            // not be reached through a detail the recorder would have refused
            // for a different reason first.
            AuthorityContext::new(
                ObservationTimestamp::new(i64::MAX, ClockQuality::Unknown),
                PrincipalCandidates::none().select(),
                InvocationCause::Boundary {
                    continuation: ExecutionContinuationId::generate(),
                    activation: id,
                },
                fixture_project(),
            ),
        );
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            id,
            Disposition::ExecutionFailed,
        );

        let refused = record_boundary_terminal(&content, &registry, Some(&detail), &terminal)
            .expect_err("2^63-1 has no exact JCS number");
        assert!(matches!(refused, BoundaryFailureError::Encoding(_)));
        assert!(
            refused
                .to_string()
                .contains(&format!("the reading {} has no exact", i64::MAX))
        );
        assert!(std::error::Error::source(&refused).is_some());
        assert!(registry.is_empty(), "nothing was recorded");
    }

    /// A store that cannot answer is reported as the resolution fault it is,
    /// distinct from an unencodable provenance.
    #[test]
    fn a_store_that_cannot_answer_is_reported_as_a_resolution_fault() {
        let resolution = BoundaryFailureError::from(InputResolutionError::Storage(
            giwri_store::StoreError::new(
                "objects/aa",
                giwri_store::StoreErrorKind::ObjectIdentityConflict,
            ),
        ));
        assert!(matches!(resolution, BoundaryFailureError::Resolution(_)));
        assert!(resolution.to_string().contains("objects/aa"));
        assert!(std::error::Error::source(&resolution).is_some());
    }

    /// A detail that contradicts itself never becomes durable history, and is
    /// never read back as authority if one already did.
    ///
    /// Three ways to write one, and all three are ways a *caller* — not a
    /// corrupted store — composes an untruthful record out of two public
    /// constructors: an identity minted for another family, an authority whose
    /// cause is not a boundary crossing at all, and a boundary cause naming a
    /// different Activation than the detail's own field. Each is durable and
    /// authoritative once admitted, and each is either unreachable under the
    /// family it belongs to or attached to an Activation it never described.
    ///
    /// The decoder is held to exactly the same three, because a body written
    /// before this refusal existed is no more truthful for being older.
    #[test]
    fn a_detail_that_contradicts_itself_is_refused_by_the_recorder_and_the_decoder() {
        let root = TempDir::new().expect("a temporary root");
        let store =
            ContentStore::new(LocalObjectStore::create(root.path()).expect("an object store"));
        let registry = MemoryRecordRegistry::new();
        let (crossing, elsewhere) = (activation(), activation());
        let terminal = TerminalDisposition::new(
            RecordId::generate(RecordKind::TerminalDisposition),
            crossing,
            Disposition::ExecutionFailed,
        );

        let untruthful = |id: RecordId, authority: AuthorityContext| {
            BoundaryFailure::new(
                id,
                crossing,
                BoundaryCrossing::Publish,
                "out/report",
                "the destination is already occupied",
                Vec::new(),
                authority,
            )
        };
        let cause = |invocation: InvocationCause| {
            AuthorityContext::new(
                ObservationTimestamp::new(1_724_700_000_000, ClockQuality::Synchronized),
                PrincipalCandidates::none().select(),
                invocation,
                fixture_project(),
            )
            .with_executor(Some(ExecutorInstanceId::generate()))
        };

        let foreign = untruthful(
            RecordId::generate(RecordKind::TerminalDisposition),
            authority(crossing),
        );
        let direct = untruthful(
            RecordId::generate(RecordKind::BoundaryFailure),
            cause(InvocationCause::Direct {
                interface: Interface::Cli,
            }),
        );
        let workflow = untruthful(
            RecordId::generate(RecordKind::BoundaryFailure),
            cause(InvocationCause::Workflow {
                graph_instance: giwri_domain::GraphInstanceId::generate(),
                activation: crossing,
                waking: giwri_domain::WakingId::generate(),
            }),
        );
        let divergent = untruthful(
            RecordId::generate(RecordKind::BoundaryFailure),
            authority(elsewhere),
        );

        for (detail, expected) in [
            (
                &foreign,
                BoundaryPairError::ForeignFamily {
                    found: RecordKind::TerminalDisposition,
                },
            ),
            (&direct, BoundaryPairError::NonBoundaryProvenance),
            (&workflow, BoundaryPairError::NonBoundaryProvenance),
            (
                &divergent,
                BoundaryPairError::DivergentProvenance {
                    detail: crossing,
                    provenance: elsewhere,
                },
            ),
        ] {
            let refused = record_boundary_terminal(&store, &registry, Some(detail), &terminal)
                .expect_err("a detail that contradicts itself is not recorded");
            assert!(
                matches!(refused, BoundaryFailureError::Pairing(actual) if actual == expected),
                "{refused} was not the refusal {expected} names"
            );
            assert_ne!(refused.to_string(), "");
            assert!(
                registry
                    .enumerate(None)
                    .expect("an enumerable registry")
                    .is_empty(),
                "a refused detail left residue behind"
            );

            // The same invariant, asked of history. The bytes encode — nothing
            // about them is unspellable — so only the decoder's own check stands
            // between an untruthful body and being read as authority.
            //
            // The foreign identity is caught by the shared family check as it is
            // read, and so reports the member it could not read; the two
            // provenance contradictions are only visible once the whole body is
            // in hand, and report the invariant they broke.
            let bytes = detail
                .to_canonical_bytes()
                .expect("an ordinary reading encodes");
            assert!(matches!(
                BoundaryFailure::decode(&bytes)
                    .expect_err("history is held to the recorder's own invariant"),
                RecordDecodeError::Malformed(_) | RecordDecodeError::UnreadableValue { .. }
            ));
        }

        // And the truthful one, through both, so the refusals are not a decoder
        // that refuses everything.
        let truthful = failure(crossing, Vec::new());
        record_boundary_terminal(&store, &registry, Some(&truthful), &terminal)
            .expect("a truthful detail records");
        let bytes = truthful.to_canonical_bytes().expect("encodes");
        assert_eq!(
            BoundaryFailure::decode(&bytes).expect("a truthful body decodes"),
            truthful
        );
    }
}
