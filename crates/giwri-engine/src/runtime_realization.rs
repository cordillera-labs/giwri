//! The provider-neutral boundary between GIWRI and whatever built the
//! executable userspace a Waking runs in.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §4 draws this boundary
//! and says exactly how narrow it is:
//!
//! > **GIWRI composes mature tools at narrow interfaces. It owns the semantics
//! > that make the composition an empirical execution system; it does not
//! > reimplement the tools that already know how to build, package, store, or
//! > execute software.**
//!
//! So a provider owns resolving, fetching, building, caching, and projecting.
//! What arrives here is the *result* of that work, described in terms every
//! ecosystem can state truthfully:
//!
//! ```text
//! RuntimeRealization
//!     realization class
//!     realization identity, at the provider's honest strength
//!     executable userspace projections
//!     non-secret environment contribution
//!     platform requirements
//!     provider provenance
//! ```
//!
//! # Not one root filesystem
//!
//! §3 is explicit that a realization "does not have to be represented
//! internally as one conventional root filesystem tree", so
//! [`RuntimeRealization::userspace`] is a *list* of projections and nothing in
//! this module privileges the one whose target is the root. An environment
//! derived from a single tree supplies one projection; an environment assembled
//! from an immutable dependency graph supplies many; a provider that needs
//! neither supplies none. No ecosystem's physical model — none of its formats,
//! its distribution protocols, or its store layout — appears in this vocabulary
//! or anywhere else in this crate's generic executor code, and a test in this
//! module enforces that by scanning the crate's own identifiers. The one
//! deliberate exception is a narrow provider adapter module
//! (`crate::hermetic_provider`, Milestone 2.2 O1) whose whole point is to
//! speak one ecosystem's name on the generic executor's behalf; the scan
//! excludes it by an explicit, tested allowlist rather than by missing it.
//!
//! # Honest strength, never upgraded
//!
//! §3.1's eighth ordering law is the one this module enforces structurally:
//!
//! > the strength of the realization identity claim is provider-specific and
//! > must be recorded truthfully rather than upgraded by the engine.
//!
//! [`RealizationIdentity::Weak`] therefore carries *nothing comparable*. A weak
//! realization's coarse observations live in [`RuntimeRealization::provenance`],
//! which is provenance and is never consulted for equivalence, and
//! [`RealizationIdentity::establishes_equivalence`] answers `false` whenever
//! either side is weak — including two weak identities that are structurally
//! equal, because two temporally separated observations of ambient host
//! userspace are not a claim that one environment was obtained twice.
//!
//! # What becomes durable, and what cannot
//!
//! [`RealizationFacts::of`] is the one place a live realization becomes the
//! facts a result records, and it consults the class, the identity, the
//! platform requirements, and the provenance — never
//! [`RuntimeRealization::userspace`] or its live environment contribution. That
//! is §3.1's rule about physical handles made structural rather than remembered:
//!
//! > Executor-local cache paths, temporary unpack directories, mount points,
//! > and similar physical realization handles are not durable Runtime identity.

use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::CanonicalJson;
use giwri_domain::{ContentDigest, RecordId};
use giwri_grammar::Name;
use giwri_ritual::EffectiveRuntime;
use giwri_store::Finalized;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// The longest a provider-stated string may be.
///
/// A durable record states bounded facts. The bound is not a security
/// mechanism — a provider that wanted to write a secret into its own
/// provenance could still write a short one — but it keeps one provider's
/// diagnostic verbosity from becoming GIWRI's permanent history, and it makes
/// every provenance value something an operator can read.
pub const PROVIDER_TEXT_LIMIT: usize = 256;

/// Why a provider-stated value cannot be carried in a durable record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderTextError {
    /// A stated fact that says nothing is not a fact.
    Empty,
    /// Control characters would make the recorded history unreadable, and
    /// their handling ambiguous across every tool that later displays it.
    ControlCharacter,
    /// Longer than [`PROVIDER_TEXT_LIMIT`].
    TooLong,
}

impl fmt::Display for ProviderTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a provider-stated value must not be empty"),
            Self::ControlCharacter => {
                f.write_str("a provider-stated value must not contain control characters")
            }
            Self::TooLong => write!(
                f,
                "a provider-stated value must be at most {PROVIDER_TEXT_LIMIT} characters"
            ),
        }
    }
}

impl std::error::Error for ProviderTextError {}

/// One non-secret string a provider states about what it realized.
///
/// Provider-native identities and provenance values are ordinary text — a
/// content digest, a resolved reference, an architecture name — so unlike a
/// [`Name`] this admits punctuation and separators. What it does not admit is
/// emptiness, control characters, or unbounded length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderText(String);

impl ProviderText {
    /// The value `value`, after checking it is statable in a durable record.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderTextError`] naming what a durable record could not
    /// carry.
    pub fn new(value: &str) -> Result<Self, ProviderTextError> {
        if value.is_empty() {
            return Err(ProviderTextError::Empty);
        }
        if value.chars().count() > PROVIDER_TEXT_LIMIT {
            return Err(ProviderTextError::TooLong);
        }
        if value.chars().any(char::is_control) {
            return Err(ProviderTextError::ControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProviderText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How strongly a provider can identify the userspace it realized.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealizationStrength {
    /// A provider-native, content-derived identity that may be compared.
    Strong,
    /// No comparable identity. Coarse provenance may still be recorded, and it
    /// remains provenance.
    Weak,
}

impl RealizationStrength {
    /// The stable keyword this strength is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Strong => "strong",
            Self::Weak => "weak",
        }
    }

    /// The strength one recorded keyword names.
    #[must_use]
    pub fn of_keyword(keyword: &str) -> Option<Self> {
        match keyword {
            "strong" => Some(Self::Strong),
            "weak" => Some(Self::Weak),
            _ => None,
        }
    }
}

/// What a provider can honestly say about *which* userspace it realized.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealizationIdentity {
    /// A provider-native identity strong enough to compare.
    Strong(ProviderText),
    /// The provider cannot identify what it realized. There is deliberately
    /// nothing here to compare: a value would invite the comparison the
    /// provider said it could not support.
    Weak,
}

impl RealizationIdentity {
    /// How strongly this identifies a realization.
    #[must_use]
    pub const fn strength(&self) -> RealizationStrength {
        match self {
            Self::Strong(_) => RealizationStrength::Strong,
            Self::Weak => RealizationStrength::Weak,
        }
    }

    /// Whether these two identities establish that one executable userspace
    /// was obtained twice.
    ///
    /// A weak identity establishes nothing, against anything, ever. This is
    /// the whole of the engine's comparison authority: it reads what the
    /// provider claimed and never strengthens it.
    #[must_use]
    pub fn establishes_equivalence(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Strong(one), Self::Strong(another)) => one == another,
            _ => false,
        }
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![member(
            "strength",
            CanonicalJson::string(self.strength().keyword()),
        )];
        if let Self::Strong(identity) = self {
            members.push(member("identity", CanonicalJson::string(identity.as_str())));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        match reader.named("strength", RealizationStrength::of_keyword)? {
            RealizationStrength::Weak => Ok(Self::Weak),
            RealizationStrength::Strong => {
                Ok(Self::Strong(reader.named("identity", |value| {
                    ProviderText::new(value).ok()
                })?))
            }
        }
    }
}

/// A set of non-secret facts a provider states, keyed by fact name.
///
/// One type serves platform requirements and provider provenance because they
/// are the same shape and the same kind of claim: something the provider said,
/// recorded as it said it. Keying and ordering are the engine's, so two
/// providers stating the same facts in different orders encode identically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderFacts(BTreeMap<Name, ProviderText>);

impl ProviderFacts {
    /// A provider that stated nothing.
    #[must_use]
    pub fn none() -> Self {
        Self(BTreeMap::new())
    }

    /// The facts `facts`, keyed by name.
    #[must_use]
    pub fn stating(facts: impl IntoIterator<Item = (Name, ProviderText)>) -> Self {
        Self(facts.into_iter().collect())
    }

    /// What the provider stated for `fact`, when it stated anything.
    #[must_use]
    pub fn get(&self, fact: &Name) -> Option<&ProviderText> {
        self.0.get(fact)
    }

    /// Whether the provider stated nothing at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every stated fact, in canonical name order.
    ///
    /// A read-only enumeration beside [`Self::get`], for a caller that needs to
    /// explain everything a provider said rather than look up one named fact —
    /// `giwri-cli`'s inspection surface is exactly that caller, and it must not
    /// duplicate this type's own iteration.
    pub fn iter(&self) -> impl Iterator<Item = (&Name, &ProviderText)> {
        self.0.iter()
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(
            self.0
                .iter()
                .map(|(fact, value)| member(fact.as_str(), CanonicalJson::string(value.as_str())))
                .collect(),
        )
    }

    fn decode(member_name: &str, reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let mut facts = BTreeMap::new();
        for (fact, value) in reader.entries() {
            let stated = value
                .text()
                .and_then(|text| ProviderText::new(text).ok())
                .ok_or_else(|| RecordDecodeError::UnexpectedShape {
                    member: member_name.to_owned(),
                    expected: "a provider-stated value",
                })?;
            let fact = Name::new(fact).map_err(|_| RecordDecodeError::UnreadableValue {
                member: member_name.to_owned(),
                value: fact.clone(),
            })?;
            facts.insert(fact, stated);
        }
        Ok(Self(facts))
    }
}

/// One region of executable userspace the realization makes visible, and where
/// this executor currently holds it.
///
/// Both paths are executor-local physical mechanism. Neither is durable
/// identity, and neither is reachable from [`RealizationFacts`], which is why
/// two executors holding the same realization in different directories record
/// the same facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserspaceProjection {
    source: PathBuf,
    target: PathBuf,
}

impl UserspaceProjection {
    /// The projection of the executor-local `source` at `target` inside the
    /// realized process, or `None` when `target` does not name a place inside
    /// it.
    ///
    /// Naming a place inside the realized process is absoluteness *and* the
    /// absence of traversal: the sandbox helper reproduces a projection by
    /// joining the target onto the private root with its leading separator
    /// trimmed, and `join` walks a `..` component like any other, so a target
    /// carrying one would land outside the root the join exists to confine it
    /// to. A provider states where userspace appears; it does not get to state
    /// a path that leaves the process it appears in.
    #[must_use]
    pub fn new(source: PathBuf, target: PathBuf) -> Option<Self> {
        let inside = target.is_absolute()
            && target
                .components()
                .all(|component| matches!(component, Component::RootDir | Component::Normal(_)));
        inside.then_some(Self { source, target })
    }

    /// Where this executor currently holds the content.
    #[must_use]
    pub fn source(&self) -> &Path {
        &self.source
    }

    /// Where the realized process sees it.
    #[must_use]
    pub fn target(&self) -> &Path {
        &self.target
    }
}

/// Exact live text contributed to a payload environment by a Runtime provider.
///
/// Unlike [`ProviderText`], this is **not durable provider prose** and therefore
/// has no history-oriented length or control-character normalization. Its job
/// is to preserve the execution value exactly until the process-launch boundary
/// decides whether the host can represent it. [`RealizationFacts::of`] has no
/// access to this type, so arbitrary live values cannot accidentally become
/// permanent provider provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentText(String);

impl EnvironmentText {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<ProviderText> for EnvironmentText {
    fn from(value: ProviderText) -> Self {
        Self(value.0)
    }
}

impl From<String> for EnvironmentText {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for EnvironmentText {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl PartialEq<ProviderText> for EnvironmentText {
    fn eq(&self, other: &ProviderText) -> bool {
        self.0 == other.0
    }
}

impl PartialEq<EnvironmentText> for ProviderText {
    fn eq(&self, other: &EnvironmentText) -> bool {
        self.0 == other.0
    }
}

/// One non-secret environment variable the realization contributes.
///
/// The realization states the exact live name/value its own userspace needs;
/// composing that with authored Ritual environment, and deciding what a
/// payload finally receives, belongs to the process-environment layer rather
/// than to durable provider-fact encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentContribution {
    name: EnvironmentText,
    value: EnvironmentText,
}

impl EnvironmentContribution {
    /// The exact contribution of `value` under `name`.
    #[must_use]
    pub fn new(name: impl Into<EnvironmentText>, value: impl Into<EnvironmentText>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }

    #[must_use]
    pub const fn name(&self) -> &EnvironmentText {
        &self.name
    }

    #[must_use]
    pub const fn value(&self) -> &EnvironmentText {
        &self.value
    }
}

/// The concrete executable environment one provider obtained.
///
/// Implemented by whatever a provider hands back. Nothing here is required to
/// be a filesystem tree, an archive, or a package set — those are ecosystem
/// mechanisms, and this trait exists precisely so the executor never learns
/// which one it is talking to.
pub trait RuntimeRealization {
    /// The provider's own name for the kind of realization this is.
    fn class(&self) -> &Name;

    /// What the provider can honestly say about which userspace this is.
    fn identity(&self) -> &RealizationIdentity;

    /// Every region of executable userspace, in the order the provider states
    /// them. A realization that needs no projection supplies none.
    fn userspace(&self) -> &[UserspaceProjection];

    /// The exact, non-secret environment this realization contributes.
    fn environment(&self) -> &[EnvironmentContribution];

    /// What this realization requires of the executor's platform.
    fn platform(&self) -> &ProviderFacts;

    /// Non-secret provider provenance explaining what was obtained.
    fn provenance(&self) -> &ProviderFacts;

    /// The exact input this provider handed its ecosystem's tooling, preserved
    /// in the content store, when the provider wrote one rather than passing
    /// an authored value through.
    ///
    /// Distinct from both other identities a result carries: the Runtime
    /// definition says what was *requested*, the realization identity says
    /// what was *obtained*, and this says what the provider was *given* — the
    /// bytes a later operator can hand the same tooling to reproduce the
    /// answer from history alone. Most providers pass the authored value
    /// through and preserve nothing, which is what the default says.
    fn provider_input(&self) -> Option<ContentDigest> {
        None
    }
}

/// Reads the optional `provider_input` member both outcomes may carry.
///
/// Absent is an answer rather than a failure: every body written before the
/// member existed, and every body from a provider that preserves no input,
/// states nothing here and decodes exactly as it always did. The digest may be
/// in any domain — a rendered file today, a captured tree for another
/// provider — because what it names is the provider's own business; what it
/// must be is a well-formed identity.
fn optional_provider_input(
    reader: &BodyReader<'_>,
) -> Result<Option<ContentDigest>, RecordDecodeError> {
    if reader.optional_member(PROVIDER_INPUT).is_none() {
        return Ok(None);
    }
    reader
        .named(PROVIDER_INPUT, |digest| {
            digest.parse::<ContentDigest>().ok()
        })
        .map(Some)
}

/// The member both outcomes name a preserved provider input under.
const PROVIDER_INPUT: &str = "provider_input";

/// Appends the `provider_input` member when there is one to state.
fn push_provider_input(
    members: &mut Vec<(String, CanonicalJson)>,
    provider_input: Option<ContentDigest>,
) {
    if let Some(digest) = provider_input {
        members.push(member(
            PROVIDER_INPUT,
            CanonicalJson::string(digest.to_string()),
        ));
    }
}

/// The durable, non-secret facts a successful result records about one
/// realization.
///
/// [`Self::of`] is the only way to build one from a live realization, and it
/// is deliberately unable to reach [`RuntimeRealization::userspace`] or
/// [`RuntimeRealization::environment`]. Executor-local paths and arbitrary
/// process-environment values therefore have no route into durable history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealizationFacts {
    class: Name,
    identity: RealizationIdentity,
    platform: ProviderFacts,
    provenance: ProviderFacts,
    provider_input: Option<ContentDigest>,
}

impl RealizationFacts {
    /// What a result records about `realization`.
    pub fn of(realization: &dyn RuntimeRealization) -> Self {
        Self {
            class: realization.class().clone(),
            identity: realization.identity().clone(),
            platform: realization.platform().clone(),
            provenance: realization.provenance().clone(),
            provider_input: realization.provider_input(),
        }
    }

    /// The exact input the provider was handed, when it preserved one.
    #[must_use]
    pub const fn provider_input(&self) -> Option<ContentDigest> {
        self.provider_input
    }

    #[must_use]
    pub const fn class(&self) -> &Name {
        &self.class
    }

    #[must_use]
    pub const fn identity(&self) -> &RealizationIdentity {
        &self.identity
    }

    #[must_use]
    pub const fn platform(&self) -> &ProviderFacts {
        &self.platform
    }

    #[must_use]
    pub const fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("class", CanonicalJson::string(self.class.as_str())),
            member("identity", self.identity.to_canonical_value()),
            member("platform", self.platform.to_canonical_value()),
            member("provenance", self.provenance.to_canonical_value()),
        ];
        push_provider_input(&mut members, self.provider_input);
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let class = reader.named("class", |class| Name::new(class).ok())?;
        let identity = reader.object("identity", RealizationIdentity::decode)?;
        let platform = reader.object("platform", |nested| {
            ProviderFacts::decode("platform", nested)
        })?;
        let provenance = reader.object("provenance", |nested| {
            ProviderFacts::decode("provenance", nested)
        })?;
        Ok(Self {
            class,
            identity,
            platform,
            provenance,
            provider_input: optional_provider_input(reader)?,
        })
    }
}

/// A provider's own statement that it could not realize what it was asked for.
///
/// The code is a provider-scoped keyword rather than free text, and the
/// provenance is the same stated-fact set a success carries, so a failure
/// explains itself in exactly the vocabulary a success does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRefusal {
    code: Name,
    provenance: ProviderFacts,
    provider_input: Option<ContentDigest>,
}

impl ProviderRefusal {
    /// The refusal `code`, explained by `provenance`.
    #[must_use]
    pub const fn new(code: Name, provenance: ProviderFacts) -> Self {
        Self {
            code,
            provenance,
            provider_input: None,
        }
    }

    /// The same refusal, naming the exact input the provider had handed its
    /// tooling when it refused — so a failure can be reproduced from history
    /// exactly as a success can.
    #[must_use]
    pub const fn given(mut self, provider_input: ContentDigest) -> Self {
        self.provider_input = Some(provider_input);
        self
    }

    /// The exact input the provider was handed, when it preserved one.
    #[must_use]
    pub const fn provider_input(&self) -> Option<ContentDigest> {
        self.provider_input
    }

    #[must_use]
    pub const fn code(&self) -> &Name {
        &self.code
    }

    #[must_use]
    pub const fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("code", CanonicalJson::string(self.code.as_str())),
            member("provenance", self.provenance.to_canonical_value()),
        ];
        push_provider_input(&mut members, self.provider_input);
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let code = reader.named("code", |code| Name::new(code).ok())?;
        let provenance = reader.object("provenance", |nested| {
            ProviderFacts::decode("provenance", nested)
        })?;
        Ok(Self {
            code,
            provenance,
            provider_input: optional_provider_input(reader)?,
        })
    }
}

/// Durable proof that provider activity is authorized, and what it is
/// authorized for.
///
/// This is the ordering law expressed as a type. A provider cannot be asked
/// for anything without one, and one cannot be built without a [`Finalized`] —
/// which only [`giwri_store::RecordTransaction::finalize`] returns, and only
/// after the admission it made is durable. The constructor additionally checks
/// that the exact `RuntimeResolution` identity it will authorize is among that
/// transaction's durable admissions. So *provider activity that may be
/// externally observable does not begin before the `RuntimeResolution` is
/// durable* is not a rule someone must remember to follow, but a value nobody
/// can otherwise obtain. Outside this crate it cannot be constructed at all.
///
/// It carries the pinned Runtime the resolution was taken over, so a provider
/// reads the exact definition rather than resolving an author-facing name
/// whose meaning may since have moved.
#[derive(Debug, Clone, Copy)]
pub struct ProviderAuthority<'graph> {
    resolution: RecordId,
    runtime: EffectiveRuntime<'graph>,
}

impl<'graph> ProviderAuthority<'graph> {
    /// The authority `admitted` grants for `resolution` over `runtime`.
    ///
    /// The token is not sufficient merely because *something* finalized. The
    /// exact `resolution` must appear among the admissions that token proves
    /// durable. A mismatch is an internal invariant violation and cannot yield
    /// a provider authority value.
    pub(crate) fn granted(
        admitted: &Finalized,
        resolution: RecordId,
        runtime: EffectiveRuntime<'graph>,
    ) -> Self {
        assert!(
            admitted
                .admitted()
                .iter()
                .any(|record| record.id() == resolution),
            "ProviderAuthority requires the exact RuntimeResolution admission"
        );
        Self {
            resolution,
            runtime,
        }
    }

    /// The durable operation this provider work belongs to.
    #[must_use]
    pub const fn resolution(&self) -> RecordId {
        self.resolution
    }

    /// The exact pinned Runtime definition to realize.
    #[must_use]
    pub const fn runtime(&self) -> EffectiveRuntime<'graph> {
        self.runtime
    }
}

/// One runtime provider: the narrow interface GIWRI composes an ecosystem at.
///
/// Everything an ecosystem is good at happens behind [`Self::realize`].
/// Everything GIWRI is responsible for — the durable authority that permits it,
/// the record of what it produced, and the reuse decision — happens around it,
/// in [`crate::runtime_resolution`].
pub trait RuntimeProvider {
    /// What this provider hands back.
    type Realization: RuntimeRealization;

    /// This provider's stable name, recorded on every resolution it performs.
    fn provider(&self) -> &Name;

    /// Obtains a realization of the Runtime definition `authority` names.
    ///
    /// Called only with an authority, and therefore only after the durable
    /// `RuntimeResolution` exists. A provider may resolve, authenticate, fetch,
    /// build, and materialize here.
    ///
    /// # Errors
    ///
    /// Returns [`ProviderRefusal`] when the definition could not be realized.
    /// A provider whose source is immutable must refuse rather than substitute
    /// something else.
    fn realize(
        &self,
        authority: &ProviderAuthority<'_>,
    ) -> Result<Self::Realization, ProviderRefusal>;

    /// Whether a realization obtained earlier is still available on this
    /// executor.
    ///
    /// This is the whole of the reuse question GIWRI asks a provider. A `false`
    /// answer is not a failure: it means the next Waking needs a new
    /// authoritative operation, which the pinned definition — not the previous
    /// realization — constrains.
    fn available(&self, realization: &Self::Realization) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_fixture::{
        ScatteredPathsRuntime, WholeTreeRuntime, name, refusal, text as stated,
    };
    use std::path::{Path, PathBuf};

    /// A durable record must be able to state what it carries, and a provider
    /// is not a trusted author of unbounded text.
    #[test]
    fn a_provider_may_state_only_bounded_printable_text() {
        assert_eq!(
            ProviderText::new("example.test/base@sha256:0f")
                .expect("an ordinary provider string")
                .as_str(),
            "example.test/base@sha256:0f"
        );

        assert_eq!(ProviderText::new(""), Err(ProviderTextError::Empty));
        assert_eq!(
            ProviderText::new("two\nlines"),
            Err(ProviderTextError::ControlCharacter)
        );
        assert_eq!(
            ProviderText::new(&"x".repeat(PROVIDER_TEXT_LIMIT + 1)),
            Err(ProviderTextError::TooLong)
        );
        assert!(ProviderText::new(&"x".repeat(PROVIDER_TEXT_LIMIT)).is_ok());

        for error in [
            ProviderTextError::Empty,
            ProviderTextError::ControlCharacter,
            ProviderTextError::TooLong,
        ] {
            assert!(error.to_string().contains("provider-stated value"));
            assert_ne!(format!("{error:?}"), "");
        }
        let statable = stated("linux");
        assert_eq!(statable.to_string(), "linux");
        assert_eq!(statable.clone(), statable);
    }

    /// Live environment text is execution data rather than durable provider
    /// prose: values beyond the provenance limit and values containing control
    /// characters remain exact rather than being truncated or normalized.
    #[test]
    fn live_environment_contributions_preserve_exact_values() {
        let long = "x".repeat(PROVIDER_TEXT_LIMIT + 17);
        let multiline = "first\nsecond";
        let long_value = EnvironmentContribution::new("LONG_VALUE", long.clone());
        let multiline_value = EnvironmentContribution::new("MULTILINE", multiline);
        assert_eq!(long_value.name().as_str(), "LONG_VALUE");
        assert_eq!(long_value.value().as_str(), long);
        assert_eq!(multiline_value.value().as_str(), multiline);
        assert_eq!(
            EnvironmentContribution::new(stated("PATH"), stated("/usr/bin:/bin")).value(),
            &stated("/usr/bin:/bin"),
            "existing provider fixtures retain their exact spelling too"
        );
    }

    /// The engine never upgrades a provider's honest weakness into an
    /// equivalence claim, so a weak identity establishes nothing — not even
    /// against another weak identity that happens to be structurally equal.
    #[test]
    fn a_weak_identity_never_establishes_that_two_realizations_are_one() {
        let strong = RealizationIdentity::Strong(stated("sha256:aaa"));
        let same = RealizationIdentity::Strong(stated("sha256:aaa"));
        let other = RealizationIdentity::Strong(stated("sha256:bbb"));
        let weak = RealizationIdentity::Weak;

        assert!(strong.establishes_equivalence(&same));
        assert!(!strong.establishes_equivalence(&other));
        assert!(!strong.establishes_equivalence(&weak));
        assert!(!weak.establishes_equivalence(&strong));
        assert!(
            !weak.establishes_equivalence(&RealizationIdentity::Weak),
            "two coarse observations of ambient host userspace are not a claim \
             that one environment was obtained twice"
        );
        assert_eq!(weak, RealizationIdentity::Weak);

        assert_eq!(strong.strength(), RealizationStrength::Strong);
        assert_eq!(weak.strength(), RealizationStrength::Weak);
        for strength in [RealizationStrength::Strong, RealizationStrength::Weak] {
            assert_eq!(
                RealizationStrength::of_keyword(strength.keyword()),
                Some(strength)
            );
        }
        assert_eq!(RealizationStrength::of_keyword("probable"), None);
    }

    /// The boundary is satisfied by two realizations with nothing physical in
    /// common: one tree at the root, and many independent paths with no root
    /// tree at all.
    #[test]
    fn one_boundary_is_satisfied_by_two_physically_unlike_realizations() {
        // The one generic reader both are read through. That it compiles for
        // both is the claim; the assertions only keep it honest.
        fn projected(realization: &dyn RuntimeRealization) -> Vec<PathBuf> {
            realization
                .userspace()
                .iter()
                .map(|projection| projection.target().to_path_buf())
                .collect()
        }

        let whole = WholeTreeRuntime::exactly("sha256:aaa", "/executor/local/tree");
        let scattered = ScatteredPathsRuntime::weakly_from(&["/opt/a", "/opt/b", "/opt/c"]);

        assert_eq!(projected(&whole), vec![PathBuf::from("/")]);
        assert_eq!(
            projected(&scattered),
            vec![
                PathBuf::from("/opt/a"),
                PathBuf::from("/opt/b"),
                PathBuf::from("/opt/c")
            ],
            "a realization is never required to be one tree at the root"
        );

        assert_eq!(whole.class(), &name("whole-tree"));
        assert_eq!(scattered.class(), &name("scattered-paths"));
        assert_eq!(
            whole.environment()[0].name().as_str(),
            "PATH",
            "a realization may contribute non-secret environment"
        );
        assert_eq!(scattered.environment(), []);
        assert_eq!(whole.platform().get(&name("os")), Some(&stated("linux")));
        assert!(scattered.platform().is_empty());
        assert_eq!(
            scattered.provenance().get(&name("host")),
            Some(&stated("the executor's own"))
        );
        assert_eq!(
            whole.userspace()[0].source(),
            Path::new("/executor/local/tree")
        );
        assert!(
            UserspaceProjection::new(PathBuf::from("/a"), PathBuf::from("relative")).is_none(),
            "a projection targets a path inside the realized process, not a fragment"
        );
        // Absolute is not the whole of it. The helper reproduces a projection by
        // joining the target onto the sandbox root with its leading separator
        // trimmed, so a `..` component would walk back out of the root the join
        // was supposed to confine it to. A target that names a place inside the
        // realized process cannot carry one.
        // A `.` is not in the list because it cannot escape: `Path::components`
        // normalizes it away inside an absolute path, so the join the helper
        // performs never sees one. `..` is the component that walks.
        for escaping in ["/../etc", "/usr/../../etc", "/a/b/.."] {
            assert!(
                UserspaceProjection::new(PathBuf::from("/a"), PathBuf::from(escaping)).is_none(),
                "{escaping} does not name a place inside the realized process"
            );
        }
        assert!(
            UserspaceProjection::new(PathBuf::from("/a"), PathBuf::from("/usr/bin")).is_some(),
            "an ordinary absolute target is what the rule admits"
        );
        assert!(format!("{:?}", whole.userspace()[0]).contains("UserspaceProjection"));
        assert_eq!(whole.environment()[0].value(), &stated("/usr/bin:/bin"));
        assert!(format!("{:?}", whole.environment()[0]).contains("EnvironmentContribution"));
    }

    /// Executor-local physical handles explain nothing durable, so the facts a
    /// result records are identical for two realizations that differ only in
    /// where this machine happened to put them.
    #[test]
    fn executor_local_paths_never_reach_the_durable_facts() {
        let here = WholeTreeRuntime::exactly("sha256:aaa", "/executor/local/tree");
        let elsewhere = WholeTreeRuntime::exactly("sha256:aaa", "/var/tmp/another/unpack");

        assert_ne!(here.userspace(), elsewhere.userspace());
        assert_eq!(
            RealizationFacts::of(&here),
            RealizationFacts::of(&elsewhere),
            "one machine's unpack directory is not semantic state"
        );

        let facts = RealizationFacts::of(&here);
        assert_eq!(facts.class(), &name("whole-tree"));
        assert_eq!(
            facts.identity(),
            &RealizationIdentity::Strong(stated("sha256:aaa"))
        );
        assert_eq!(
            facts.platform().get(&name("architecture")),
            Some(&stated("x86_64"))
        );
        assert_eq!(
            facts.provenance().get(&name("source")),
            Some(&stated("example.test/base:3"))
        );
        assert!(format!("{facts:?}").contains("RealizationFacts"));
        assert_eq!(facts.clone(), facts);
    }

    /// Provider facts are a stated set: they carry what the provider said,
    /// keyed and ordered by the engine so two providers stating the same facts
    /// encode identically.
    #[test]
    fn provider_facts_carry_exactly_what_a_provider_stated() {
        let empty = ProviderFacts::none();
        assert!(empty.is_empty());
        assert_eq!(empty.get(&name("os")), None);

        let facts = ProviderFacts::stating([
            (name("os"), stated("linux")),
            (name("architecture"), stated("aarch64")),
        ]);
        assert!(!facts.is_empty());
        assert_eq!(
            facts,
            ProviderFacts::stating([
                (name("architecture"), stated("aarch64")),
                (name("os"), stated("linux")),
            ]),
            "the order a provider happened to state its facts in is not content"
        );
        assert!(format!("{facts:?}").contains("ProviderFacts"));
        assert_eq!(
            facts
                .iter()
                .map(|(fact, value)| (fact.as_str(), value.as_str()))
                .collect::<Vec<_>>(),
            vec![("architecture", "aarch64"), ("os", "linux")],
            "iteration is in the same canonical name order as equality sees"
        );
        assert_eq!(empty.iter().count(), 0);

        let refused = refusal("unreachable");
        assert_eq!(refused.code(), &name("unreachable"));
        assert!(!refused.provenance().is_empty());
        assert_eq!(refused.clone(), refused);
        assert!(format!("{refused:?}").contains("ProviderRefusal"));
    }

    /// The provider ecosystems GIWRI composes must not become GIWRI
    /// vocabulary. This scans the crate that owns the executor, the Waking
    /// lifecycle, and the realization boundary, and asserts that no identifier
    /// in any of it names one ecosystem's physical model — except inside
    /// [`PROVIDER_ADAPTER_FILES`], whose whole point is to speak that
    /// vocabulary on the generic executor's behalf (`crate::hermetic_provider`,
    /// Milestone 2.2 O1).
    ///
    /// Comments and string literals are stripped first, deliberately: the rule
    /// is about the API a caller programs against, and prose that explains why
    /// the rule exists must be free to name what it is excluding.
    #[test]
    fn provider_ecosystem_vocabulary_stays_out_of_the_generic_executor() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let exempt: Vec<&str> = PROVIDER_ADAPTER_FILES
            .iter()
            .map(|(adapter, _)| *adapter)
            .collect();
        let (scanned, occurrences) = excluded_vocabulary(&source, &EXECUTOR_VOCABULARY, &exempt);

        assert!(scanned >= 20, "the crate's sources were actually scanned");
        assert!(
            occurrences.is_empty(),
            "a provider ecosystem's physical model reached the generic executor: {occurrences:?}"
        );

        // The exemption is narrow by construction, not merely by the constant
        // being short today: each exempted module genuinely speaks the one
        // ecosystem it is exempted for, named file by file rather than as a
        // disjunction over both. A single ecosystem's vocabulary draining out
        // of a file — a rename, a moved file, an adapter quietly turning
        // generic — fails here loudly rather than being covered by whatever
        // the other ecosystem happens to say in the same source.
        //
        // The expectation is checked against identifiers, not raw text: "oci"
        // is a substring of "associated", so a text search would be satisfied
        // by ordinary English and would assert nothing at all.
        for (adapter, expected) in PROVIDER_ADAPTER_FILES {
            let adapter_text = std::fs::read_to_string(source.join(adapter))
                .expect("every exempted provider adapter module exists in this crate's sources");
            let spoken: Vec<String> = adapter_text.lines().flat_map(identifier_segments).collect();
            for keyword in expected {
                assert!(
                    spoken.iter().any(|segment| segment == keyword),
                    "the exemption is only interesting if {adapter} names {keyword} in an \
                     identifier"
                );
            }
        }

        // The scanner is the load-bearing half of this test, so it is aimed at
        // a tree that does contain what the rule forbids — nested, mixed with
        // files that are not Rust. A rule that quietly saw nothing would pass
        // forever.
        let elsewhere = tempfile::tempdir().expect("a temporary directory");
        let nested = elsewhere.path().join("nested");
        std::fs::create_dir(&nested).expect("a nested directory");
        std::fs::write(elsewhere.path().join("notes.md"), "an oci image layer")
            .expect("a file that is not Rust");
        std::fs::write(
            nested.join("offender.rs"),
            "struct OciImage;\n// a comment naming nix changes nothing\n",
        )
        .expect("a source file");

        let (scanned, occurrences) =
            excluded_vocabulary(elsewhere.path(), &EXECUTOR_VOCABULARY, &exempt);
        assert_eq!(scanned, 1, "only Rust sources are the API surface");
        assert_eq!(occurrences.len(), 2, "{occurrences:?}");
        assert!(occurrences[0].ends_with("offender.rs:1: 'oci'"));
        assert!(occurrences[1].ends_with("offender.rs:1: 'image'"));

        // And the segmentation itself, stated case by case.
        assert_eq!(
            identifier_segments("    fn unpack_root_fs(&self) -> OciImage {"),
            ["fn", "unpack", "root", "fs", "self", "oci", "image"]
        );
        assert!(
            identifier_segments("//! a rootfs is one shape a realization may take").is_empty(),
            "prose must stay free to name what the rule excludes"
        );
        assert!(
            identifier_segments("let kind = \"layer\";")
                .iter()
                .all(|segment| segment != "layer"),
            "a string literal is data, not the API a caller programs against"
        );
        assert!(
            identifier_segments("assert!(rendered.contains(r#\"\"class\":\"oci\"\"#));")
                .iter()
                .all(|segment| segment != "oci"),
            "so is a raw string literal"
        );
        assert_eq!(
            identifier_segments("let unterminated = r#\"an oci reference"),
            ["let", "unterminated"],
            "a raw string a line does not close swallows the rest of the line"
        );
        assert!(
            identifier_segments("let realization = obtained; // a whole nix closure")
                .iter()
                .all(|segment| segment != "nix"),
            "a trailing comment is prose too"
        );
        assert!(
            identifier_segments("struct JoinPathClosure;")
                .iter()
                .all(|segment| !EXECUTOR_VOCABULARY.contains(&segment.as_str())),
            "a control-flow path closure is not provider ecosystem vocabulary"
        );
        assert!(
            identifier_segments("struct NixClosure;")
                .iter()
                .any(|segment| segment == "nix"),
            "a Nix-specific closure remains caught through the provider name"
        );
    }

    /// The same rule, aimed at the crate a realization is actually *projected
    /// into* (Milestone 2.3 N5).
    ///
    /// `crate::runtime_realization` keeps a provider ecosystem out of the
    /// executor's vocabulary; this keeps one root filesystem out of the
    /// sandbox's. `giwri-sandbox` is where a realization stops being a
    /// description and becomes mount topology, so it is the one other place
    /// "runtime realization" could quietly have become "container rootfs" —
    /// M2.3 §2's whole thesis. It has no dependency on this crate and knows
    /// nothing about providers, which is exactly the property being pinned:
    /// what it receives is a set of `source -> target` projections, and a
    /// realization stating one tree at `/` and one stating a closure member by
    /// member reach the identical code.
    ///
    /// The list is narrower than [`EXECUTOR_VOCABULARY`] on purpose, and each
    /// omission is a word that genuinely means something else there rather
    /// than a concession:
    ///
    /// - `nix` is the `nix` crate, which is how that crate reaches `mount`,
    ///   `unshare`, `pivot_root`, and `waitpid`. Excluding it would ban the
    ///   syscall wrapper, not a provider ecosystem.
    /// - `image` is the payload's own executable image — `Sandbox::image`,
    ///   the path a launch failure names — which is POSIX vocabulary older
    ///   than any container format.
    /// - `layer`, `closure`, and `manifest` are ordinary English there: a
    ///   fallback layer in the helper's path resolution, a Rust closure, a
    ///   list of what a helper was told.
    ///
    /// What is left — `rootfs`, `oci`, `whiteout` — has no meaning in that
    /// crate other than one packaging ecosystem's physical model, so any
    /// occurrence at all is the creep this test exists to catch. There is no
    /// exemption list, because no file in that crate has any business speaking
    /// it.
    #[test]
    fn one_root_filesystem_is_not_the_sandboxs_vocabulary_either() {
        const SANDBOX_VOCABULARY: [&str; 3] = ["rootfs", "oci", "whiteout"];

        let sandbox = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("giwri-sandbox");
        let mut scanned = 0;
        for tree in ["src", "tests"] {
            let (read, occurrences) =
                excluded_vocabulary(&sandbox.join(tree), &SANDBOX_VOCABULARY, &[]);
            assert!(
                occurrences.is_empty(),
                "one packaging ecosystem's physical model reached the sandbox: {occurrences:?}"
            );
            scanned += read;
        }
        assert!(
            scanned >= 10,
            "the sandbox crate's sources were actually scanned, not silently missed"
        );

        // A rule that quietly saw nothing would pass forever, so the narrowed
        // list is aimed at the shape it exists to catch — and at the shape it
        // deliberately lets through, which is the half worth stating: a
        // sandbox reaching a syscall through the platform crate whose name
        // happens to be a packaging ecosystem's is not a sandbox that learned
        // about that ecosystem. The second line below is spelled the way the
        // sandbox crate spells it, and is expected to produce no occurrence at
        // all.
        let elsewhere = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(
            elsewhere.path().join("crept.rs"),
            "fn unpack_rootfs(descriptor: &OciDigest) {}\nuse nix::mount::mount;\n",
        )
        .expect("a source file");
        let (read, occurrences) =
            excluded_vocabulary(elsewhere.path(), &SANDBOX_VOCABULARY, &["spared.rs"]);
        assert_eq!(read, 1);
        assert_eq!(occurrences.len(), 2, "{occurrences:?}");
        assert!(occurrences[0].ends_with("crept.rs:1: 'rootfs'"));
        assert!(occurrences[1].ends_with("crept.rs:1: 'oci'"));

        // And the exemption parameter really does spare a file, which is what
        // lets the executor's own scan above hold a longer list.
        std::fs::rename(
            elsewhere.path().join("crept.rs"),
            elsewhere.path().join("spared.rs"),
        )
        .expect("a renamed source file");
        assert_eq!(
            excluded_vocabulary(elsewhere.path(), &SANDBOX_VOCABULARY, &["spared.rs"]),
            (0, Vec::new())
        );
    }

    /// Provider adapter modules whose whole point is to speak one ecosystem's
    /// vocabulary. `crate::hermetic_provider` is the one place this crate
    /// selects among providers by name — see that module's own doc comment —
    /// and the modules beside it are the two adapters' own interiors: each
    /// one's resolution path, the cache or tooling seam it owns, the fixture
    /// its tests answer from, those tests, and each ecosystem's least-authority
    /// specimen under real provider realization — M2.2 O6's over a registry,
    /// and M2.3 N6's over a store. All are exempt from this scan by design rather than by
    /// oversight, and this constant is the one place that exemption is
    /// stated.
    ///
    /// Each name carries the ecosystem vocabulary that file is exempted for,
    /// and every one of those expectations is checked below against the file's
    /// own identifiers. The expectation is per file rather than a disjunction
    /// over both ecosystems on purpose: an OCI adapter that stopped naming OCI
    /// must fail here, and a stray mention of the other ecosystem must not
    /// rescue it. `hermetic_provider.rs` is the one module that legitimately
    /// speaks both, because selecting among providers by name is exactly what
    /// it does, so it states both and must keep both.
    /// `runtime_cache_reclamation.rs` is the second such module and for the
    /// same kind of reason: releasing provider residency means reading both
    /// adapters' own on-disk layouts, and the entries it reports are named per
    /// provider because an operator releasing a Nix garbage-collection root
    /// and an operator releasing a materialized image tree are doing
    /// physically different things.
    const PROVIDER_ADAPTER_FILES: [(&str, &[&str]); 15] = [
        ("hermetic_blob_cache.rs", &["oci"]),
        ("hermetic_conformance.rs", &["oci"]),
        ("hermetic_least_authority_conformance.rs", &["oci"]),
        ("hermetic_provider.rs", &["oci", "nix"]),
        ("hermetic_registry_fixture.rs", &["oci"]),
        ("hermetic_resolution.rs", &["oci"]),
        ("hermetic_store_conformance.rs", &["nix"]),
        ("hermetic_store_expression.rs", &["nix"]),
        ("hermetic_store_package_set_conformance.rs", &["nix"]),
        ("hermetic_store_fixture.rs", &["nix"]),
        ("hermetic_store_least_authority_conformance.rs", &["nix"]),
        ("hermetic_store_resolution.rs", &["nix"]),
        ("hermetic_store_tooling.rs", &["nix"]),
        ("provider_neutrality_conformance.rs", &["oci", "nix"]),
        ("runtime_cache_reclamation.rs", &["oci", "nix"]),
    ];

    /// The vocabulary this crate is held to.
    ///
    /// `registry` and `closure` are deliberately not excluded: `RecordRegistry`
    /// and control-flow path closure are this crate's own generic vocabulary.
    /// Neither identifies a provider ecosystem without its provider-specific
    /// context, and the latter remains caught when an identifier names Nix
    /// explicitly (for example, `NixClosure`).
    const EXECUTOR_VOCABULARY: [&str; 7] = [
        "rootfs", "oci", "image", "layer", "nix", "whiteout", "manifest",
    ];

    /// Every identifier under `root` that names one provider ecosystem's
    /// physical model, with the number of Rust sources actually read.
    ///
    /// `excluded` is the vocabulary the scanned tree is held to and `exempt`
    /// the file names allowed to speak it, because the two trees this is aimed
    /// at are held to different lists for reasons stated where each is scanned.
    fn excluded_vocabulary(
        root: &Path,
        excluded: &[&str],
        exempt: &[&str],
    ) -> (usize, Vec<String>) {
        let mut occurrences = Vec::new();
        let mut scanned = 0_usize;
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).expect("a readable directory") {
                let path = entry.expect("a readable directory entry").path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                if path.extension().is_none_or(|extension| extension != "rs") {
                    continue;
                }
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| exempt.contains(&name))
                {
                    continue;
                }
                scanned += 1;
                let text = std::fs::read_to_string(&path).expect("a readable source file");
                for (number, line) in text.lines().enumerate() {
                    for segment in identifier_segments(line) {
                        if excluded.contains(&segment.as_str()) {
                            occurrences.push(format!(
                                "{}:{}: '{segment}'",
                                path.display(),
                                number + 1
                            ));
                        }
                    }
                }
            }
        }
        (scanned, occurrences)
    }

    /// Every word an identifier on `line` is built from, lowercased, with
    /// comments and string literals removed first.
    fn identifier_segments(line: &str) -> Vec<String> {
        // Raw string literals first: their bodies are data like any other
        // literal, and the ordinary quote scanner below cannot see where they
        // begin.
        let mut line = line.to_owned();
        while let Some(start) = line.find("r#\"") {
            let Some(end) = line[start + 3..].find("\"#") else {
                line.truncate(start);
                break;
            };
            line.replace_range(start..start + 3 + end + 2, "\"\"");
        }

        let mut kept = String::new();
        let mut quoted = false;
        let mut escaped = false;
        let mut previous = '\0';
        for character in line.chars() {
            match character {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                _ if quoted => {}
                // Everything after a line comment's opening is prose.
                '/' if previous == '/' => {
                    kept.pop();
                    break;
                }
                _ => kept.push(character),
            }
            previous = character;
        }

        let mut segments = Vec::new();
        let mut current = String::new();
        for character in kept.chars() {
            if character.is_alphanumeric() {
                if character.is_uppercase() && !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
                current.push(character.to_ascii_lowercase());
            } else if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            segments.push(current);
        }
        segments
    }
}
