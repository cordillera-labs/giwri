//! Versioned content-derived identities for canonical immutable semantic
//! values.
//!
//! Equal canonical content intentionally converges to one identity so copies
//! and independently rediscovered identical values deduplicate and compare
//! equal. Content identity is a different identity class from `UUIDv7`
//! observation identity and neither substitutes for the other.
//!
//! Digests are BLAKE3 in key-derivation mode, with one derivation context per
//! identity domain so equal bytes in different domains can never collide into
//! one identity.

use serde::{Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// Identity domains for content-derived identity, separated by digest
/// derivation context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DigestDomain {
    /// Raw file payload bytes, digested with no canonicalization.
    FileContent,
    /// Versioned Merkle directory/state tree records.
    Tree,
    /// Exact authored definition text, digested as raw bytes.
    DefinitionText,
    /// Normalized workflow definition revisions as canonical values.
    NormalizedDefinition,
    /// Normalized fault-overlay domains of a Ritual root document.
    NormalizedFaultOverlay,
    /// Normalized descriptive run-metadata domains of a Ritual root document.
    NormalizedRunMetadata,
    /// Canonical elaborated graphs selected for graph instances.
    ElaboratedGraph,
    /// Canonical Runtime-definition records: the exact declared environment
    /// contract one Summon of a pinned graph executes under. The definition is
    /// authored, non-secret, and immutable, so this identity answers *which
    /// environment was requested*, distinct from the historical observation
    /// identities of the provider work that later supplies one.
    RuntimeDefinition,
    /// Effective non-secret configuration snapshots pinned by graph instances.
    EffectiveConfiguration,
    /// Canonical `GraphInstance` record bodies: the durable run root that
    /// pins a loaded definition, admission evidence, and effective invocation
    /// configuration.
    GraphInstance,
    /// Canonical `InvocationValues` record bodies for one continuation.
    InvocationValues,
    /// Canonical `LoopVisit` record bodies for one bounded recurrence visit.
    LoopVisit,
    /// Canonical route-decision record bodies for one control decision.
    RouteDecision,
    /// Canonical edge-obligation record bodies authorizing one successor path.
    EdgeObligation,
    /// Canonical join-decision record bodies for one cohort-scoped AND-join.
    JoinDecision,
    /// Canonical `TerminalOccurrence` record bodies for closed path leaves.
    TerminalOccurrence,
    /// Canonical `ExecutionContinuation` record bodies: one physical run of
    /// a pinned graph instance from a recorded frontier.
    ExecutionContinuation,
    /// Canonical `Activation` record bodies: one visited graph node and its
    /// invocation-time causal origin.
    Activation,
    /// Recorded finite collection values as canonical values.
    CollectionValue,
    /// A generic semantic JSON value in canonical JCS encoding, distinct
    /// from a mapped collection even when its payload is an array.
    JsonValue,
    /// Semantic gather population records as canonical values.
    GatherPopulation,
    /// Canonical `Grimoire` history-authority record bodies.
    HistoryGrimoire,
    /// Canonical `RitualRevision` history-authority record bodies.
    HistoryRitualRevision,
    /// Canonical `TetherResolution` history-authority record bodies.
    HistoryTetherResolution,
    /// Canonical `Bloodline` history-authority record bodies.
    HistoryBloodline,
    /// Canonical `BloodlineAdvance` history-authority record bodies.
    HistoryBloodlineAdvance,
    /// Canonical `GrimoireDerivation` history-authority record bodies.
    HistoryGrimoireDerivation,
    /// Canonical `ResolvedInputSet` record bodies: the exact immutable inputs
    /// one Activation and every retry of it execute against.
    ResolvedInputSet,
    /// Canonical input-resolution conflict record bodies, carrying the
    /// deterministic overlap witness of projections that could not coexist.
    InputConflict,
    /// Canonical `RuntimeResolution` record bodies: one durable authorization
    /// for runtime-provider activity against one exact Runtime definition.
    /// Recording one is the boundary before which no externally observable
    /// provider work may begin, so this domain names the bytes that must be
    /// durable before a provider is asked for anything.
    RuntimeResolution,
    /// Canonical `RuntimeResolutionResult` record bodies: the known result of
    /// one authorized provider operation, resolved or failed. A successful body
    /// states the realization at the strength the provider can honestly supply,
    /// never an executor-local path that would make one machine's physical
    /// layout into semantic state.
    RuntimeResolutionResult,
    /// Canonical `Waking` record bodies: the durable authorization of one
    /// physical execution attempt. Recording one is the launch-authorization
    /// boundary, so this domain names the bytes that must be durable before
    /// user code may run.
    Waking,
    /// Canonical `WakingResult` record bodies: the terminal fact of one
    /// physical attempt, whatever its classification.
    WakingResult,
    /// Canonical `ActivationResolution` record bodies: the semantic values that
    /// resolve one Activation for downstream dataflow.
    ActivationResolution,
    /// Canonical terminal-disposition record bodies: the semantic fate of one
    /// Activation, with or without a Waking behind it.
    TerminalDisposition,
    /// Canonical Capture observation record bodies: one crossing of the
    /// mutable-to-immutable boundary, naming the tree it preserved and the
    /// external root it observed. The preserved tree's own identity is a
    /// [`Self::Tree`] digest; this domain carries the observation *about* that
    /// tree, which is why two Captures of identical content share a tree digest
    /// and never share a body.
    Capture,
    /// Canonical `PublishAttempt` record bodies: one crossing of the
    /// immutable-to-mutable boundary, naming the tree it published, the
    /// external destination it wrote to, and what actually happened there.
    /// Publishing the same tree twice writes two bodies, because an attempt is
    /// an effect observation rather than a property of the tree.
    PublishAttempt,
    /// Canonical `BoundaryFailure` record bodies: the durable detail of one
    /// engine-side boundary crossing that did not resolve — which crossing it
    /// was, where it was aimed, the refusal it met, and whatever it had already
    /// established at the destination. Distinct from
    /// [`Self::TerminalDisposition`], whose body states the Activation's fate
    /// and deliberately nothing about how it was reached.
    BoundaryFailure,
    /// Canonical `StdioFragment` record bodies: whatever a Waking's own streams
    /// had said when the engine lost the ability to observe its outcome.
    StdioFragment,
    /// Canonical exact-reuse key bodies: the process-visible execution
    /// contract of one Activation, and nothing else. Not a record family —
    /// the digest is a claim about a program, carried on the `Waking` that
    /// computed it, so a later Activation can ask whether it is about to run
    /// the same program against the same inputs.
    ReuseKey,
    /// Canonical `ReuseDecision` record bodies: what exact-reuse planning
    /// decided for one Activation, and why. Distinct from [`Self::ReuseKey`],
    /// which is the contract the decision was reached *against* — one is the
    /// question, the other the recorded answer, and a domain shared between
    /// them would let a key's bytes and a decision's bytes be confused for one
    /// another.
    ReuseDecision,
    /// Canonical `AdmissionDecision` record bodies: the selected consumer
    /// alternative and its evaluated settled-fact evidence.
    AdmissionDecision,
    /// Canonical `Exhaustion` record bodies: the loop and final visit whose
    /// `again` decision exhausted its bounded recurrence.
    Exhaustion,
    /// Canonical `GroupStop` bodies: a fail-fast stop for one scoped group
    /// occurrence.
    GroupStop,
    /// Canonical `GroupResult` bodies: one group occurrence's cohort result.
    GroupResult,
    /// Canonical `MemberClaim` bodies: one claim on a fail-fast member's
    /// final record or settlement.
    MemberClaim,
}

impl DigestDomain {
    pub const ALL: [Self; 46] = [
        Self::FileContent,
        Self::Tree,
        Self::DefinitionText,
        Self::NormalizedDefinition,
        Self::NormalizedFaultOverlay,
        Self::NormalizedRunMetadata,
        Self::ElaboratedGraph,
        Self::RuntimeDefinition,
        Self::EffectiveConfiguration,
        Self::GraphInstance,
        Self::InvocationValues,
        Self::LoopVisit,
        Self::RouteDecision,
        Self::EdgeObligation,
        Self::JoinDecision,
        Self::TerminalOccurrence,
        Self::ExecutionContinuation,
        Self::Activation,
        Self::CollectionValue,
        Self::JsonValue,
        Self::GatherPopulation,
        Self::HistoryGrimoire,
        Self::HistoryRitualRevision,
        Self::HistoryTetherResolution,
        Self::HistoryBloodline,
        Self::HistoryBloodlineAdvance,
        Self::HistoryGrimoireDerivation,
        Self::ResolvedInputSet,
        Self::InputConflict,
        Self::RuntimeResolution,
        Self::RuntimeResolutionResult,
        Self::Waking,
        Self::WakingResult,
        Self::ActivationResolution,
        Self::TerminalDisposition,
        Self::Capture,
        Self::PublishAttempt,
        Self::BoundaryFailure,
        Self::StdioFragment,
        Self::ReuseKey,
        Self::ReuseDecision,
        Self::AdmissionDecision,
        Self::Exhaustion,
        Self::GroupStop,
        Self::GroupResult,
        Self::MemberClaim,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FileContent => "file-content",
            Self::Tree => "tree",
            Self::DefinitionText => "definition-text",
            Self::NormalizedDefinition => "normalized-definition",
            Self::NormalizedFaultOverlay => "normalized-fault-overlay",
            Self::NormalizedRunMetadata => "normalized-run-metadata",
            Self::ElaboratedGraph => "elaborated-graph",
            Self::RuntimeDefinition => "runtime-definition",
            Self::EffectiveConfiguration => "effective-configuration",
            Self::GraphInstance => "graph-instance",
            Self::InvocationValues => "invocation-values",
            Self::LoopVisit => "loop-visit",
            Self::RouteDecision => "route-decision",
            Self::EdgeObligation => "edge-obligation",
            Self::JoinDecision => "join-decision",
            Self::TerminalOccurrence => "terminal-occurrence",
            Self::ExecutionContinuation => "execution-continuation",
            Self::Activation => "activation",
            Self::CollectionValue => "collection-value",
            Self::JsonValue => "json-value",
            Self::GatherPopulation => "gather-population",
            Self::HistoryGrimoire => "history-grimoire",
            Self::HistoryRitualRevision => "history-ritual-revision",
            Self::HistoryTetherResolution => "history-tether-resolution",
            Self::HistoryBloodline => "history-bloodline",
            Self::HistoryBloodlineAdvance => "history-bloodline-advance",
            Self::HistoryGrimoireDerivation => "history-grimoire-derivation",
            Self::ResolvedInputSet => "resolved-input-set",
            Self::InputConflict => "input-conflict",
            Self::RuntimeResolution => "runtime-resolution",
            Self::RuntimeResolutionResult => "runtime-resolution-result",
            Self::Waking => "waking",
            Self::WakingResult => "waking-result",
            Self::ActivationResolution => "activation-resolution",
            Self::TerminalDisposition => "terminal-disposition",
            Self::Capture => "capture",
            Self::PublishAttempt => "publish-attempt",
            Self::BoundaryFailure => "boundary-failure",
            Self::StdioFragment => "stdio-fragment",
            Self::ReuseKey => "reuse-key",
            Self::ReuseDecision => "reuse-decision",
            Self::AdmissionDecision => "admission-decision",
            Self::Exhaustion => "exhaustion",
            Self::GroupStop => "group-stop",
            Self::GroupResult => "group-result",
            Self::MemberClaim => "member-claim",
        }
    }

    /// BLAKE3 key-derivation context providing this domain's separation.
    ///
    /// The `v1` component versions the canonicalization/schema contract for
    /// the domain; changing a domain's canonical encoding requires a new
    /// context rather than silently reusing this one.
    #[must_use]
    pub const fn derivation_context(self) -> &'static str {
        match self {
            Self::FileContent => "giwri:v1:file-content",
            Self::Tree => "giwri:v1:tree",
            Self::DefinitionText => "giwri:v1:definition-text",
            Self::NormalizedDefinition => "giwri:v1:normalized-definition",
            Self::NormalizedFaultOverlay => "giwri:v1:normalized-fault-overlay",
            Self::NormalizedRunMetadata => "giwri:v1:normalized-run-metadata",
            Self::ElaboratedGraph => "giwri:v1:elaborated-graph",
            Self::RuntimeDefinition => "giwri:v1:runtime-definition",
            Self::EffectiveConfiguration => "giwri:v1:effective-configuration",
            Self::GraphInstance => "giwri:v1:graph-instance",
            Self::InvocationValues => "giwri:v1:invocation-values",
            Self::LoopVisit => "giwri:v1:loop-visit",
            Self::RouteDecision => "giwri:v1:route-decision",
            Self::EdgeObligation => "giwri:v1:edge-obligation",
            Self::JoinDecision => "giwri:v1:join-decision",
            Self::TerminalOccurrence => "giwri:v1:terminal-occurrence",
            Self::ExecutionContinuation => "giwri:v1:execution-continuation",
            Self::Activation => "giwri:v1:activation",
            Self::CollectionValue => "giwri:v1:collection-value",
            Self::JsonValue => "giwri:v1:json-value",
            Self::GatherPopulation => "giwri:v1:gather-population",
            Self::HistoryGrimoire => "giwri:v1:history-grimoire",
            Self::HistoryRitualRevision => "giwri:v1:history-ritual-revision",
            Self::HistoryTetherResolution => "giwri:v1:history-tether-resolution",
            Self::HistoryBloodline => "giwri:v1:history-bloodline",
            Self::HistoryBloodlineAdvance => "giwri:v1:history-bloodline-advance",
            Self::HistoryGrimoireDerivation => "giwri:v1:history-grimoire-derivation",
            Self::ResolvedInputSet => "giwri:v1:resolved-input-set",
            Self::InputConflict => "giwri:v1:input-conflict",
            Self::RuntimeResolution => "giwri:v1:runtime-resolution",
            Self::RuntimeResolutionResult => "giwri:v1:runtime-resolution-result",
            Self::Waking => "giwri:v1:waking",
            Self::WakingResult => "giwri:v1:waking-result",
            Self::ActivationResolution => "giwri:v1:activation-resolution",
            Self::TerminalDisposition => "giwri:v1:terminal-disposition",
            Self::Capture => "giwri:v1:capture",
            Self::PublishAttempt => "giwri:v1:publish-attempt",
            Self::BoundaryFailure => "giwri:v1:boundary-failure",
            Self::StdioFragment => "giwri:v1:stdio-fragment",
            Self::ReuseKey => "giwri:v1:reuse-key",
            Self::ReuseDecision => "giwri:v1:reuse-decision",
            Self::AdmissionDecision => "giwri:v1:admission-decision",
            Self::Exhaustion => "giwri:v1:exhaustion",
            Self::GroupStop => "giwri:v1:group-stop",
            Self::GroupResult => "giwri:v1:group-result",
            Self::MemberClaim => "giwri:v1:member-claim",
        }
    }
}

impl fmt::Display for DigestDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DigestDomain {
    type Err = DigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|domain| domain.as_str() == value)
            .ok_or(DigestError::UnknownDomain)
    }
}

/// Digest algorithm identifier carried by every content-derived identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DigestAlgorithm {
    Blake3,
}

impl DigestAlgorithm {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Blake3 => "b3",
        }
    }
}

impl fmt::Display for DigestAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DigestAlgorithm {
    type Err = DigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == Self::Blake3.as_str() {
            Ok(Self::Blake3)
        } else {
            Err(DigestError::UnknownAlgorithm)
        }
    }
}

/// Error returned when a rendered content digest cannot be interpreted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DigestError {
    MalformedStructure,
    UnknownDomain,
    UnknownAlgorithm,
    MalformedDigestBytes,
}

impl fmt::Display for DigestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedStructure => {
                f.write_str("content digest must have the form <domain>:<algo>:<hex>")
            }
            Self::UnknownDomain => f.write_str("content digest names an unknown identity domain"),
            Self::UnknownAlgorithm => {
                f.write_str("content digest names an unknown digest algorithm")
            }
            Self::MalformedDigestBytes => {
                f.write_str("content digest bytes must be 64 lowercase hex characters")
            }
        }
    }
}

impl std::error::Error for DigestError {}

/// Versioned content-derived identity of one canonical immutable value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContentDigest {
    domain: DigestDomain,
    algorithm: DigestAlgorithm,
    bytes: [u8; 32],
}

impl ContentDigest {
    /// Computes the identity of canonical `content` within `domain`.
    ///
    /// Equal content in equal domains converges to one identity; equal
    /// content in different domains never does.
    #[must_use]
    pub fn compute(domain: DigestDomain, content: &[u8]) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(domain.derivation_context());
        hasher.update(content);
        Self {
            domain,
            algorithm: DigestAlgorithm::Blake3,
            bytes: *hasher.finalize().as_bytes(),
        }
    }

    #[must_use]
    pub const fn domain(&self) -> DigestDomain {
        self.domain
    }

    #[must_use]
    pub const fn algorithm(&self) -> DigestAlgorithm {
        self.algorithm
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.bytes
    }

    /// Assembles an identity from already-validated parts.
    ///
    /// This is the typed constructor behind lookup-candidate reconstruction:
    /// the domain and algorithm are already values of their own vocabularies
    /// and the bytes are already exactly 32, so there is nothing left for a
    /// rendered-text round trip to validate.
    pub(crate) const fn assembled(
        domain: DigestDomain,
        algorithm: DigestAlgorithm,
        bytes: [u8; 32],
    ) -> Self {
        Self {
            domain,
            algorithm,
            bytes,
        }
    }

    /// Verifies that canonical `content` is the exact value this identity
    /// names. A mismatch on import/merge is an integrity failure, never
    /// ordinary convergence.
    #[must_use]
    pub fn verifies(&self, content: &[u8]) -> bool {
        Self::compute(self.domain, content) == *self
    }
}

/// The one canonical rendering of 32 digest bytes as 64 lowercase
/// hexadecimal characters.
///
/// Every spelling of a content identity's bytes — a bare
/// [`ContentRef`](crate::ContentRef), the hex tail of a canonical
/// [`ContentDigest`], a storage lookup key — routes through here, so the
/// workspace has exactly one opinion about what those 64 characters look
/// like. It lives beside [`ContentDigest`] because rendering its own bytes
/// is the identity module's behavior; the weaker reference types import it
/// from here.
#[must_use]
pub fn render_bare_hex(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut rendered = String::with_capacity(64);
    for byte in bytes {
        rendered.push(HEX[usize::from(byte >> 4)] as char);
        rendered.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    rendered
}

impl fmt::Display for ContentDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}",
            self.domain,
            self.algorithm,
            render_bare_hex(&self.bytes)
        )
    }
}

fn decode_hex_byte(high: u8, low: u8) -> Result<u8, DigestError> {
    let nibble = |ch: u8| match ch {
        b'0'..=b'9' => Ok(ch - b'0'),
        b'a'..=b'f' => Ok(ch - b'a' + 10),
        _ => Err(DigestError::MalformedDigestBytes),
    };
    Ok((nibble(high)? << 4) | nibble(low)?)
}

impl FromStr for ContentDigest {
    type Err = DigestError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (domain, rest) = value
            .split_once(':')
            .ok_or(DigestError::MalformedStructure)?;
        let (algorithm, hex) = rest
            .split_once(':')
            .ok_or(DigestError::MalformedStructure)?;

        let domain: DigestDomain = domain.parse()?;
        let algorithm: DigestAlgorithm = algorithm.parse()?;

        let hex = hex.as_bytes();
        if hex.len() != 64 {
            return Err(DigestError::MalformedDigestBytes);
        }
        let mut bytes = [0_u8; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = decode_hex_byte(hex[2 * index], hex[2 * index + 1])?;
        }

        Ok(Self {
            domain,
            algorithm,
            bytes,
        })
    }
}

impl Serialize for ContentDigest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

deserialize_from_string!(ContentDigest);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_hex_rendering_matches_the_canonical_digest_spelling() {
        let digest = ContentDigest::compute(DigestDomain::Tree, b"one spelling");
        let rendered = render_bare_hex(digest.bytes());
        assert_eq!(rendered.len(), 64);
        assert!(digest.to_string().ends_with(&rendered));
        assert_eq!(
            rendered.parse::<crate::ContentRef>(),
            Ok(crate::ContentRef::Bare(*digest.bytes()))
        );
    }

    #[test]
    fn equal_canonical_content_converges_in_one_domain() {
        let first = ContentDigest::compute(DigestDomain::FileContent, b"the bones remember");
        let second = ContentDigest::compute(DigestDomain::FileContent, b"the bones remember");
        assert_eq!(first, second);
        assert_eq!(first.domain(), DigestDomain::FileContent);
        assert_eq!(first.algorithm(), DigestAlgorithm::Blake3);

        let different = ContentDigest::compute(DigestDomain::FileContent, b"the bones forget");
        assert_ne!(first, different);
    }

    #[test]
    fn equal_bytes_in_different_domains_never_collide() {
        let content = b"identical bytes";
        let mut digests: Vec<ContentDigest> = DigestDomain::ALL
            .into_iter()
            .map(|domain| ContentDigest::compute(domain, content))
            .collect();

        let raw_bytes: Vec<[u8; 32]> = digests.iter().map(|digest| *digest.bytes()).collect();
        let mut deduped_raw = raw_bytes.clone();
        deduped_raw.sort_unstable();
        deduped_raw.dedup();
        assert_eq!(deduped_raw.len(), raw_bytes.len());

        digests.sort();
        let before = digests.len();
        digests.dedup();
        assert_eq!(digests.len(), before);
    }

    #[test]
    fn verification_distinguishes_convergence_from_integrity_failure() {
        let digest = ContentDigest::compute(DigestDomain::CollectionValue, b"[1,2,3]");
        assert!(digest.verifies(b"[1,2,3]"));
        assert!(!digest.verifies(b"[1,2,4]"));
    }

    #[test]
    fn rendering_and_parsing_round_trip() {
        let digest = ContentDigest::compute(DigestDomain::Tree, b"entries");
        let rendered = digest.to_string();
        assert!(rendered.starts_with("tree:b3:"));
        assert_eq!(rendered.len(), "tree:b3:".len() + 64);
        assert_eq!(rendered.parse::<ContentDigest>().unwrap(), digest);
    }

    #[test]
    fn every_domain_renders_its_stable_name_and_context() {
        let cases = [
            (DigestDomain::FileContent, "file-content"),
            (DigestDomain::Tree, "tree"),
            (DigestDomain::DefinitionText, "definition-text"),
            (DigestDomain::NormalizedDefinition, "normalized-definition"),
            (
                DigestDomain::NormalizedFaultOverlay,
                "normalized-fault-overlay",
            ),
            (
                DigestDomain::NormalizedRunMetadata,
                "normalized-run-metadata",
            ),
            (DigestDomain::ElaboratedGraph, "elaborated-graph"),
            (DigestDomain::RuntimeDefinition, "runtime-definition"),
            (
                DigestDomain::EffectiveConfiguration,
                "effective-configuration",
            ),
            (DigestDomain::CollectionValue, "collection-value"),
            (DigestDomain::JsonValue, "json-value"),
            (DigestDomain::GatherPopulation, "gather-population"),
            (DigestDomain::HistoryGrimoire, "history-grimoire"),
            (
                DigestDomain::HistoryRitualRevision,
                "history-ritual-revision",
            ),
            (
                DigestDomain::HistoryTetherResolution,
                "history-tether-resolution",
            ),
            (DigestDomain::HistoryBloodline, "history-bloodline"),
            (
                DigestDomain::HistoryBloodlineAdvance,
                "history-bloodline-advance",
            ),
            (
                DigestDomain::HistoryGrimoireDerivation,
                "history-grimoire-derivation",
            ),
            (DigestDomain::GraphInstance, "graph-instance"),
            (DigestDomain::InvocationValues, "invocation-values"),
            (DigestDomain::LoopVisit, "loop-visit"),
            (DigestDomain::RouteDecision, "route-decision"),
            (DigestDomain::EdgeObligation, "edge-obligation"),
            (DigestDomain::JoinDecision, "join-decision"),
            (DigestDomain::TerminalOccurrence, "terminal-occurrence"),
            (
                DigestDomain::ExecutionContinuation,
                "execution-continuation",
            ),
            (DigestDomain::Activation, "activation"),
            (DigestDomain::ResolvedInputSet, "resolved-input-set"),
            (DigestDomain::InputConflict, "input-conflict"),
            (DigestDomain::RuntimeResolution, "runtime-resolution"),
            (
                DigestDomain::RuntimeResolutionResult,
                "runtime-resolution-result",
            ),
            (DigestDomain::Waking, "waking"),
            (DigestDomain::WakingResult, "waking-result"),
            (DigestDomain::ActivationResolution, "activation-resolution"),
            (DigestDomain::TerminalDisposition, "terminal-disposition"),
            (DigestDomain::Capture, "capture"),
            (DigestDomain::PublishAttempt, "publish-attempt"),
            (DigestDomain::BoundaryFailure, "boundary-failure"),
            (DigestDomain::StdioFragment, "stdio-fragment"),
            (DigestDomain::ReuseKey, "reuse-key"),
            (DigestDomain::ReuseDecision, "reuse-decision"),
            (DigestDomain::AdmissionDecision, "admission-decision"),
            (DigestDomain::Exhaustion, "exhaustion"),
            (DigestDomain::GroupStop, "group-stop"),
            (DigestDomain::GroupResult, "group-result"),
            (DigestDomain::MemberClaim, "member-claim"),
        ];
        assert_eq!(cases.len(), DigestDomain::ALL.len());
        for (domain, name) in cases {
            assert_eq!(domain.as_str(), name);
            assert_eq!(domain.to_string(), name);
            assert_eq!(name.parse::<DigestDomain>().unwrap(), domain);
            assert_eq!(domain.derivation_context(), format!("giwri:v1:{name}"));
        }
        assert_eq!(DigestAlgorithm::Blake3.to_string(), "b3");
        assert_eq!(
            "b3".parse::<DigestAlgorithm>().unwrap(),
            DigestAlgorithm::Blake3
        );
    }

    #[test]
    fn parsing_rejects_each_malformation_precisely() {
        assert_eq!(
            "tree".parse::<ContentDigest>(),
            Err(DigestError::MalformedStructure)
        );
        assert_eq!(
            "tree:b3".parse::<ContentDigest>(),
            Err(DigestError::MalformedStructure)
        );
        assert_eq!(
            "crypt:b3:00".parse::<ContentDigest>(),
            Err(DigestError::UnknownDomain)
        );
        assert_eq!(
            "tree:sha1:00".parse::<ContentDigest>(),
            Err(DigestError::UnknownAlgorithm)
        );
        assert_eq!(
            "tree:b3:00".parse::<ContentDigest>(),
            Err(DigestError::MalformedDigestBytes)
        );
        let uppercase = format!("tree:b3:{}", "AB".repeat(32));
        assert_eq!(
            uppercase.parse::<ContentDigest>(),
            Err(DigestError::MalformedDigestBytes)
        );
        let bad_low_nibble = format!("tree:b3:aG{}", "00".repeat(31));
        assert_eq!(
            bad_low_nibble.parse::<ContentDigest>(),
            Err(DigestError::MalformedDigestBytes)
        );
        assert_eq!(
            "nope".parse::<DigestAlgorithm>(),
            Err(DigestError::UnknownAlgorithm)
        );
        assert_eq!(
            "nope".parse::<DigestDomain>(),
            Err(DigestError::UnknownDomain)
        );
    }

    #[test]
    fn digest_errors_are_precise() {
        assert_eq!(
            DigestError::MalformedStructure.to_string(),
            "content digest must have the form <domain>:<algo>:<hex>"
        );
        assert_eq!(
            DigestError::UnknownDomain.to_string(),
            "content digest names an unknown identity domain"
        );
        assert_eq!(
            DigestError::UnknownAlgorithm.to_string(),
            "content digest names an unknown digest algorithm"
        );
        assert_eq!(
            DigestError::MalformedDigestBytes.to_string(),
            "content digest bytes must be 64 lowercase hex characters"
        );
    }

    #[test]
    fn digests_serialize_as_rendered_strings() {
        let digest = ContentDigest::compute(DigestDomain::DefinitionText, b"ritual text");
        let encoded = serde_json::to_string(&digest).unwrap();
        assert_eq!(encoded, format!("\"{digest}\""));
        assert_eq!(
            serde_json::from_str::<ContentDigest>(&encoded).unwrap(),
            digest
        );

        let rejected = serde_json::from_str::<ContentDigest>("\"tree:b3:00\"").unwrap_err();
        assert!(
            rejected
                .to_string()
                .contains("content digest bytes must be 64 lowercase hex characters")
        );
        let not_a_string = serde_json::from_str::<ContentDigest>("42").unwrap_err();
        assert!(not_a_string.to_string().contains("invalid type"));
    }
}
