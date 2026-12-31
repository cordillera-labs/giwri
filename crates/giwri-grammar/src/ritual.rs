//! The `[ritual]` domain: the functional definition of a Ritual.
//!
//! This is the normalized-definition domain of a Ritual root document and is
//! kept in its own type precisely because the table boundary is the domain
//! boundary — nothing here may leak into the fault-overlay or metadata
//! domains, and neither of those may contribute execution-affecting values
//! here.
//!
//! Everything in this module is parse-and-local-validation only. No
//! cross-construct relation is resolved here: `entries`, `after`, `when`
//! atoms, `template`, `expansion`, and every [`SlotRef`] are captured as
//! validated names awaiting validation of the whole Ritual.

use crate::argument::ArgumentDefinition;
use crate::authored_duration::AuthoredDuration;
use crate::byte_limit::ByteLimit;
use crate::composition::CompositionDeclarations;
use crate::error::DefinitionErrorKind;
use crate::json_shape::JsonShape;
use crate::name::{Name, SlotRef};
use crate::reader::{Keyword, Result, TableReader, ValueReader};
use crate::runtime_source::{
    MAXIMUM_PACKAGES, NixAttributePath, NixPackageSet, NixPackageSetError, NixRuntimeSource,
    NixpkgsRevision, OciReference, OciRuntimeSource, RuntimeSource,
};
use crate::scope::{CapturePattern, ViewPath};
use crate::secret_requirement::{
    EnvironmentVariableName, SecretDelivery, SecretFileName, SecretRequirement,
    secret_path_variable,
};
use crate::vocabulary::ritual_document::{
    binding, capture_summon, consumer_control as consumer_keys, expansion, gather, nix_package_set,
    publish_summon, ritual, runtime, runtime_source as source_tag, secret, summon, summon_slot,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Whether a Summon may reuse a previous equivalent result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReusePolicy {
    /// The settled conservative default when `reuse` is omitted.
    #[default]
    Never,
    Exact,
}

impl ReusePolicy {
    /// The authored `reuse` keyword this policy is written as, and the
    /// spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Exact => "exact",
        }
    }

    /// The policy a recorded keyword names, or `None` when it names none.
    ///
    /// Every Waking records the policy its Summon declared, and source
    /// eligibility reads it back off the record rather than off a definition
    /// that may since have been revised, so the spelling has to be readable as
    /// well as writable.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for ReusePolicy {
    const EXPECTED: &'static str = "\"never\", \"exact\"";

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "never" => Some(Self::Never),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }
}

/// Whether replay is permitted after a recorded Waking never produced an
/// authoritative result.
///
/// The policy governs exactly one state — a Waking exists and its
/// `WakingResult` is absent — and nothing else; a known terminal outcome stays
/// under ordinary retry policy. See
/// `docs/effect-ambiguity-and-retry-semantics.md`, AR-INV-02 and AR-INV-03.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AmbiguousRetry {
    /// The author permits another Waking after an unknown prior outcome. This
    /// is not a claim of exactly-once external effect (AR-INV-07).
    Safe,
    /// GIWRI must not assume the prior process did not execute, so automatic
    /// replay is blocked. This does not assert that an effect occurred
    /// (AR-INV-08).
    Unsafe,
}

impl AmbiguousRetry {
    /// The authored `ambiguous_retry` keyword this policy is written as, and
    /// the spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Unsafe => "unsafe",
        }
    }

    /// The policy a recorded keyword names, or `None` when it names none.
    ///
    /// Recovery reads the effective policy off the Waking that recorded it
    /// rather than recomputing it from the definition, so the spelling has to
    /// be readable as well as writable.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

/// The identity a command Summon's payload receives inside its private user
/// namespace. Root is opt-in and never means host root.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PayloadIdentity {
    /// The portable unprivileged V1 identity.
    #[default]
    User,
    /// Namespace-local uid/gid 0 with capabilities confined to that user
    /// namespace.
    Root,
}

impl PayloadIdentity {
    /// The authored spelling of this identity.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Root => "root",
        }
    }

    /// Numeric uid selected inside the private user namespace.
    #[must_use]
    pub const fn uid(self) -> u32 {
        match self {
            Self::User => 1000,
            Self::Root => 0,
        }
    }

    /// Numeric primary gid selected inside the private user namespace.
    #[must_use]
    pub const fn gid(self) -> u32 {
        self.uid()
    }
}

impl Keyword for PayloadIdentity {
    const EXPECTED: &'static str = "\"root\"";

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "root" => Some(Self::Root),
            _ => None,
        }
    }
}

impl Keyword for AmbiguousRetry {
    const EXPECTED: &'static str = "\"safe\", \"unsafe\"";

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "safe" => Some(Self::Safe),
            "unsafe" => Some(Self::Unsafe),
            _ => None,
        }
    }
}

/// Whether the engine retains a command Waking's unclaimed standard output and
/// standard error as failure evidence.
///
/// This governs *diagnostic* capture only: a stream a slot claims is a semantic
/// output and is never touched by this policy. See
/// `docs/state-transition-and-dataflow-semantics.md` §3.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DiagnosticCapture {
    /// A bounded head-and-tail fragment of each unclaimed stream is drained and
    /// kept when the Waking fails, and dropped when it resolves.
    Retain,
    /// Neither unclaimed stream is drained at all. The payload writes to
    /// `/dev/null`, so there is nothing to keep and nothing to leak.
    Discard,
}

impl DiagnosticCapture {
    /// Both policies, in the order the vocabulary is stated.
    pub const ALL: [Self; 2] = [Self::Retain, Self::Discard];

    /// The authored `diagnostic_capture` keyword this policy is written as, and
    /// the spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Retain => "retain",
            Self::Discard => "discard",
        }
    }

    /// The policy a recorded keyword names, or `None` when it names none.
    ///
    /// A Waking records the effective policy it ran under, and every reader of
    /// that record — `why`, and the terminal boundary deciding what to keep —
    /// reads it back rather than re-deriving it from a definition whose meaning
    /// may since have changed.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for DiagnosticCapture {
    const EXPECTED: &'static str = "\"retain\", \"discard\"";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capture| capture.keyword() == value)
    }
}

impl fmt::Display for DiagnosticCapture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Whether a granted capability can reach external mutable reality.
///
/// This is the whole of V1's effect classification. It says what a Waking was
/// *authorized* to do, never what arbitrary code did with that authorization
/// (AR-INV-01), so it stays a two-valued axis rather than growing toward an
/// external-operation taxonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CapabilityClass {
    /// Grants authority that may change mutable state outside the Waking's
    /// private execution view.
    EffectCapable,
    /// Grants no authority beyond the private execution view, which is
    /// replayable by construction.
    Inert,
}

/// The closed V1 capability vocabulary.
///
/// The set is exactly `network`. Closing it is what makes the default
/// `ambiguous_retry` derivable: an open string list could not be classified
/// without guessing, and guessing is precisely what AR-INV-01 forbids. Widening
/// the set is a schema-version change, not a parser relaxation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    Network,
}

impl Capability {
    /// Every declarable capability, in the order the vocabulary is stated.
    const ALL: [Self; 1] = [Self::Network];

    /// The authored `capabilities` keyword this capability is written as, and
    /// the spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Network => "network",
        }
    }

    /// Whether granting this capability can reach external mutable reality.
    #[must_use]
    pub const fn class(self) -> CapabilityClass {
        match self {
            Self::Network => CapabilityClass::EffectCapable,
        }
    }
}

impl Keyword for Capability {
    const EXPECTED: &'static str = "\"network\"";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capability| capability.keyword() == value)
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Where a kernel-sandboxed payload's name-service files — `resolv.conf`,
/// `hosts` and `nsswitch.conf` — come from.
///
/// GIWRI never copies the host's: by default it writes its own from a fixed
/// template, in place of whatever the realization ships. An author whose image
/// or flake carries a network configuration of its own — internal DNS, a
/// resolver of its own — chooses `realization`, and the realization's files
/// stand untouched. There is no third value naming the host, and no authored
/// resolver list: a custom setup is a realization's to carry.
/// `docs/execution-sandbox-isolation.md` states the law.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameService {
    /// GIWRI's fixed template, replacing the realization's own files.
    #[default]
    Generated,
    /// The realization's own files, untouched; GIWRI writes none of the three.
    Realization,
}

impl NameService {
    /// The authored keyword, and the spelling every record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Generated => "generated",
            Self::Realization => "realization",
        }
    }

    /// The choice a recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for NameService {
    const EXPECTED: &'static str = "\"generated\", \"realization\"";

    fn from_keyword(value: &str) -> Option<Self> {
        [Self::Generated, Self::Realization]
            .into_iter()
            .find(|choice| choice.keyword() == value)
    }
}

impl fmt::Display for NameService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// One named reusable execution environment and the ambient authority a
/// Waking realized from it receives.
///
/// A Runtime definition is declared once at Ritual scope and selected by name.
/// Capabilities live here and nowhere else: a Summon selects a Runtime and may
/// neither narrow nor extend the authority that Runtime declares, so a reader
/// can answer "what ambient authority does this process have?" by reading one
/// named definition. A Summon needing less authority selects a smaller
/// Runtime. See `docs/runtime-environment-and-secret-semantics.md` §2.1 and §7.
///
/// The V1 vocabulary is deliberately minimal and additive. Provider sources are
/// a later Milestone 2.1 slice and are not part of this surface yet.
///
/// `env` is the Runtime-authored non-secret process environment (R4, `giwri_schema
/// = "0.2.1"`): a table of string keys to string values that names variables the
/// executable machinery itself needs, as distinct from the workflow's semantic
/// inputs. It is execution-relevant and non-secret — see
/// `docs/runtime-environment-and-secret-semantics.md` §1 and §8 — so it lives
/// beside `capabilities` on the same reusable environment envelope rather than
/// on the Summon: a Summon selects a Runtime and never restates what that
/// Runtime declares (§2.1).
///
/// `secrets` is the Runtime's declared secret requirements (R5, `giwri_schema =
/// "0.2.2"`): which engine-private credentials this environment needs, and
/// through which delivery adapter each reaches the payload. It carries names
/// only. A secret *value* has no representation on this surface — see
/// [`SecretRequirement`] — so no authored document, no normalized record, and
/// no Runtime-definition identity can hold one.
///
/// `source` is the Runtime's optional declared provider source (Milestone 2.2
/// O1, `giwri_schema = "0.2.3"`): a tagged table naming which provider
/// realizes this Runtime's userspace and that provider's own reference. A
/// Runtime with no `source` keeps meaning today's bootstrap/host realization,
/// unchanged. See [`RuntimeSource`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeDefinition {
    pub capabilities: Vec<Capability>,
    pub env: BTreeMap<String, String>,
    pub secrets: Vec<SecretRequirement>,
    pub source: Option<RuntimeSource>,
    /// Where a sandboxed payload's name-service files come from; see
    /// [`NameService`].
    pub name_service: NameService,
}

impl RuntimeDefinition {
    /// The requirement this Runtime declares for `reference`, or `None` when it
    /// requires no such secret.
    ///
    /// This is the whole of "only for declared requirements": engine-private
    /// resolution asks this question and has no other way to reach a secret
    /// reference.
    #[must_use]
    pub fn secret(&self, reference: &Name) -> Option<&SecretRequirement> {
        self.secrets
            .iter()
            .find(|requirement| &requirement.reference == reference)
    }

    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let capabilities = match reader.optional(runtime::CAPABILITIES) {
            Some(entry) => entry
                .array()?
                .iter()
                .map(ValueReader::keyword)
                .collect::<Result<Vec<_>>>()?,
            None => Vec::new(),
        };
        let env = match reader.optional(runtime::ENV) {
            Some(entry) => {
                let table = entry.table()?;
                let mut env = BTreeMap::new();
                for (key, value) in table.entries() {
                    // The same name rule a secret's environment delivery answers
                    // to, and for a reason that outlives either: what is composed
                    // here is handed to `Command::env`, which accepts a key
                    // holding `=` and lets the operating system read the part
                    // before it as the variable's name. An authored
                    // `GIWRI_SECRET_FILE_GITHUB=/decoy` would therefore reach the
                    // payload as a second `GIWRI_SECRET_FILE_GITHUB`, while
                    // staying textually distinct from the engine-named companion
                    // the duplicate-destination checks below compare against. A
                    // name that is a name cannot express that collision at all.
                    EnvironmentVariableName::new(key).map_err(|error| {
                        value.error(DefinitionErrorKind::InvalidEnvironmentVariableName(error))
                    })?;
                    env.insert(key.to_owned(), value.string()?.to_owned());
                }
                env
            }
            None => BTreeMap::new(),
        };
        let secrets = match reader.optional(runtime::SECRETS) {
            Some(entry) => {
                let declared = entry
                    .array()?
                    .iter()
                    .map(parse_secret_requirement)
                    .collect::<Result<Vec<_>>>()?;
                // Two requirements naming one reference, or two deliveries
                // landing on one variable or one file, would make which
                // credential arrives where depend on authored order. A
                // credential's destination is not an ordering accident.
                let mut references = BTreeSet::new();
                let mut targets = BTreeSet::new();
                for requirement in &declared {
                    if !references.insert(requirement.reference.clone()) {
                        return Err(entry.error(DefinitionErrorKind::DuplicateSecretReference(
                            requirement.reference.clone(),
                        )));
                    }
                    let target = format!(
                        "{}:{}",
                        requirement.delivery.keyword(),
                        requirement.delivery.target()
                    );
                    if !targets.insert(target) {
                        return Err(entry.error(
                            DefinitionErrorKind::DuplicateSecretDeliveryTarget(
                                requirement.delivery.target().to_owned(),
                            ),
                        ));
                    }
                }
                // A file-delivered secret also claims a process-environment
                // variable: the companion `GIWRI_SECRET_FILE_<REFERENCE>` that
                // tells the payload where the file went (§8.0 makes the
                // placement GIWRI's, so the payload has to be told). That
                // variable is engine-named, and the naming is not injective —
                // `model-prod` and `model_prod` are two references and one
                // variable — so two authored destinations that differ can
                // still be one destination the payload receives. The loop
                // above cannot see that, because it compares what was
                // authored. This one compares what arrives, over the whole
                // declaration rather than in authored order, so the refusal
                // does not depend on which entry was written first.
                let mut claimed: BTreeSet<String> = env.keys().cloned().collect();
                for requirement in &declared {
                    if let SecretDelivery::Environment(variable) = &requirement.delivery {
                        claimed.insert(variable.as_str().to_owned());
                    }
                }
                for requirement in &declared {
                    if matches!(requirement.delivery, SecretDelivery::File(_)) {
                        let variable = secret_path_variable(requirement.reference.as_str());
                        if !claimed.insert(variable.clone()) {
                            return Err(entry.error(
                                DefinitionErrorKind::DuplicateSecretDeliveryTarget(variable),
                            ));
                        }
                    }
                }
                declared
            }
            None => Vec::new(),
        };
        let source = match reader.optional(runtime::SOURCE) {
            Some(entry) => Some(parse_runtime_source(&entry)?),
            None => None,
        };
        let name_service = match reader.optional(runtime::NAME_SERVICE) {
            Some(entry) => entry.keyword()?,
            None => NameService::default(),
        };
        reader.finish()?;
        Ok(Self {
            capabilities,
            env,
            secrets,
            source,
            name_service,
        })
    }

    /// Whether this Runtime requires any secret at all.
    #[must_use]
    pub fn requires_secrets(&self) -> bool {
        !self.secrets.is_empty()
    }

    /// Whether this Runtime grants any authority capable of changing external
    /// mutable reality.
    #[must_use]
    pub fn grants_external_effect(&self) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability.class() == CapabilityClass::EffectCapable)
    }
}

/// Parses one entry of a Runtime's `secrets` list.
///
/// The two delivery keys are exclusive by construction rather than by
/// precedence: exactly one of `env` and `file` states how the payload receives
/// the credential, and the whole entry is otherwise a `ref`. There is no key
/// through which a secret value could be authored, and adding one would have to
/// be authored *here* — where the closed surface refuses every key it does not
/// name.
fn parse_secret_requirement(value: &ValueReader<'_>) -> Result<SecretRequirement> {
    let mut reader = value.table()?;
    let reference = reader.required(secret::REFERENCE)?.name()?;
    let environment = reader.optional(secret::ENV);
    let file = reader.optional(secret::FILE);
    let delivery = match (environment, file) {
        (Some(_), Some(_)) => {
            return Err(value.error(DefinitionErrorKind::ConflictingSecretDelivery));
        }
        (Some(entry), None) => {
            SecretDelivery::Environment(EnvironmentVariableName::new(entry.string()?).map_err(
                |error| entry.error(DefinitionErrorKind::InvalidEnvironmentVariableName(error)),
            )?)
        }
        (None, Some(entry)) => SecretDelivery::File(
            SecretFileName::new(entry.string()?)
                .map_err(|error| entry.error(DefinitionErrorKind::InvalidSecretFileName(error)))?,
        ),
        (None, None) => return Err(value.error(DefinitionErrorKind::MissingSecretDelivery)),
    };
    reader.finish()?;
    Ok(SecretRequirement {
        reference,
        delivery,
    })
}

/// Parses one Runtime's `source` tagged table.
///
/// Parses one Runtime's `source` tagged table.
///
/// V1 admits two tags, `oci` and `nix`, and exactly one of them: a Runtime is
/// realized by one provider, so a table naming both is refused rather than
/// arbitrated by authored order. An authored key that is neither is refused as
/// unknown by [`TableReader::finish`], exactly as every other closed surface
/// in this module is — and every recognized tag is claimed *before* the count
/// is examined, so an unrecognized third tag is reported as the unknown key it
/// is rather than masked by "neither known tag was authored either".
///
/// A third provider joins this match arm by arm. Nothing about the two present
/// here has to move for it, which is the property Milestone 2.2 O1 claimed
/// when it wrote the first arm and Milestone 2.3 N1 is the first to test.
fn parse_runtime_source(value: &ValueReader<'_>) -> Result<RuntimeSource> {
    let mut reader = value.table()?;
    let oci = reader.optional(source_tag::OCI);
    let nix = reader.optional(source_tag::NIX);
    reader.finish()?;
    match (oci, nix) {
        (Some(_), Some(_)) => Err(value.error(DefinitionErrorKind::ConflictingRuntimeSources)),
        (Some(oci), None) => {
            let reference = OciReference::parse(oci.string()?)
                .map_err(|error| oci.error(DefinitionErrorKind::InvalidOciReference(error)))?;
            Ok(RuntimeSource::Oci(OciRuntimeSource::new(reference)))
        }
        (None, Some(nix)) if nix.value().is_table() => parse_nix_package_set(&nix)
            .map(|set| RuntimeSource::Nix(NixRuntimeSource::PackageSet(set))),
        (None, Some(nix)) => {
            let installable = NixRuntimeSource::parse(nix.string()?)
                .map_err(|error| nix.error(DefinitionErrorKind::InvalidNixInstallable(error)))?;
            Ok(RuntimeSource::Nix(installable))
        }
        (None, None) => Err(value.error(DefinitionErrorKind::MissingKey)),
    }
}

/// Parses `source.nix` written as a table: a pinned nixpkgs revision and the
/// packages GIWRI renders an expression for.
///
/// The surface is closed — `allow_unfree`, an overlay, a mirror, any key not
/// named here is refused as unknown — and every refusal is located at the
/// authored value it is about: the revision, the list, or the one entry.
fn parse_nix_package_set(value: &ValueReader<'_>) -> Result<NixPackageSet> {
    let invalid = |reader: &ValueReader<'_>, error: NixPackageSetError| {
        reader.error(DefinitionErrorKind::InvalidNixPackageSet(error))
    };
    let mut reader = value.table()?;
    let nixpkgs = reader.required(nix_package_set::NIXPKGS)?;
    let packages = reader.required(nix_package_set::PACKAGES)?;
    reader.finish()?;
    let revision =
        NixpkgsRevision::parse(nixpkgs.string()?).map_err(|error| invalid(&nixpkgs, error))?;
    let entries = packages.non_empty_array()?;
    if entries.len() > MAXIMUM_PACKAGES {
        return Err(invalid(&packages, NixPackageSetError::TooManyPackages));
    }
    let mut named = BTreeSet::new();
    for entry in &entries {
        let path =
            NixAttributePath::parse(entry.string()?).map_err(|error| invalid(entry, error))?;
        if named.contains(&path) {
            return Err(invalid(
                entry,
                NixPackageSetError::DuplicatePackage(path.as_str().to_owned()),
            ));
        }
        named.insert(path);
    }
    // Both bounds were refused above, each located where it was authored.
    Ok(NixPackageSet::new(revision, named).expect("a non-empty set within its bound"))
}

/// How a consumer's view exposes a bound value. V1 declares reads only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessMode {
    Read,
}

impl AccessMode {
    /// The authored `access` keyword this mode is written as, and the
    /// spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Read => "read",
        }
    }

    /// The access mode a recorded keyword names, or `None` when it names none.
    ///
    /// A recorded `ResolvedInputSet` states how each input was exposed, and
    /// reading that record back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for AccessMode {
    const EXPECTED: &'static str = "\"read\"";

    fn from_keyword(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            _ => None,
        }
    }
}

/// The closed filesystem binding kinds.
///
/// `cache` is the one kind that is not a scope of the execution view: it
/// names a reusable cache outside the CAS, mounted over the view at its path
/// and never harvested from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingKind {
    Read,
    Edit,
    Create,
    Scratch,
    Cache,
}

impl BindingKind {
    /// Every declarable binding kind, in the order the vocabulary is stated.
    const ALL: [Self; 5] = [
        Self::Read,
        Self::Edit,
        Self::Create,
        Self::Scratch,
        Self::Cache,
    ];

    /// The authored `kind` keyword this binding is written as, and the
    /// spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Create => "create",
            Self::Scratch => "scratch",
            Self::Cache => "cache",
        }
    }

    /// The binding kind a recorded keyword names, or `None` when it names none.
    ///
    /// A recorded envelope states the scope kinds a Waking ran under, and
    /// reading that envelope back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for BindingKind {
    const EXPECTED: &'static str = "\"read\", \"edit\", \"create\", \"scratch\", \"cache\"";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }
}

impl fmt::Display for BindingKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// One declared filesystem binding of a Summon's execution view.
///
/// `cache` is `Some` exactly for a [`BindingKind::Cache`] binding: the parser
/// requires the name there and refuses it as an unknown key everywhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub kind: BindingKind,
    pub path: ViewPath,
    pub cache: Option<crate::CacheName>,
}

impl Binding {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let kind = reader.required(binding::KIND)?.keyword()?;
        let path = reader.required(binding::PATH)?.view_path()?;
        let cache = if kind == BindingKind::Cache {
            let name = reader.required(binding::NAME)?;
            Some(
                crate::CacheName::new(name.string()?)
                    .map_err(|error| name.error(DefinitionErrorKind::InvalidCacheName(error)))?,
            )
        } else {
            None
        };
        reader.finish()?;
        Ok(Self { kind, path, cache })
    }
}

/// How a declared slot value is observed and validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotKind {
    File,
    Tree,
    /// A single JSON array, recorded as a canonical collection value.
    Collection,
    /// A canonical semantic JSON value, independent of mapped collections.
    Json,
}

impl SlotKind {
    /// Every declarable slot kind, in the order the vocabulary is stated.
    const ALL: [Self; 3] = [Self::File, Self::Tree, Self::Collection];

    /// The authored `kind` keyword this slot is written as, and the spelling
    /// every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Tree => "tree",
            Self::Collection => "collection",
            Self::Json => "json",
        }
    }

    /// The slot kind a recorded keyword names, or `None` when it names none.
    ///
    /// A recorded `WakingResult` states each satisfied slot's kind, and
    /// reading that record back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        if value == "json" {
            Some(Self::Json)
        } else {
            <Self as Keyword>::from_keyword(value)
        }
    }
}

impl Keyword for SlotKind {
    // The hint is part of the accepted-spelling text because `stream` is the
    // mistake this vocabulary actually attracts: a stream slot is declared by
    // its *adapter*, beside `path`, and its `kind` still says what the captured
    // bytes are. An author who wrote `kind = "stream"` needs to be told where
    // the word belongs, not merely that it is not one of three.
    const EXPECTED: &'static str = "\"file\", \"tree\", \"collection\" (a stream is an adapter beside 'path', not a slot kind)";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }
}

impl fmt::Display for SlotKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Which of the payload's one-way byte streams a stream slot adapts.
///
/// One direction only. `docs/state-transition-and-dataflow-semantics.md` §3.1
/// admits no inter-Waking channel, so there is no third member and no
/// duplex form: a stream here is bytes the payload wrote, observed once, after
/// it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StreamName {
    Stdout,
    Stderr,
}

impl StreamName {
    /// Both streams, in the order the vocabulary states them.
    pub const ALL: [Self; 2] = [Self::Stdout, Self::Stderr];

    /// The authored `stream` keyword this names, and the spelling every
    /// canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        }
    }

    /// The stream a recorded keyword names, or `None` when it names none.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for StreamName {
    const EXPECTED: &'static str = "\"stdout\", \"stderr\"";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|stream| stream.keyword() == value)
    }
}

impl fmt::Display for StreamName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// The stream adapter of one declared slot: which stream, and the finite
/// ceiling its capture is enforced under.
///
/// `limit` is a member of the *slot contract* rather than of the execution
/// envelope, which is why it is authored here and not beside `timeout`: it says
/// how much of a payload's output is admissible as this named value, and a
/// capture that exceeded it produced no value at all. It is optional exactly as
/// `timeout` is, and an omitted one selects the executor's stated default
/// rather than "no ceiling" — see `docs/waking-resource-ceiling-semantics.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamSlot {
    pub stream: StreamName,
    pub limit: Option<ByteLimit>,
}

/// How a declared slot's value is obtained from the finished Waking.
///
/// Exactly one adapter per slot. The two are not variations of one spelling:
/// a `path` slot reads a node of the terminal execution view, and a `stream`
/// slot reads bytes that were never in the view at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Adapter {
    /// The node of the terminal execution view the value is read from.
    Path(ViewPath),
    /// The payload's own one-way output stream the value is assembled from.
    Stream(StreamSlot),
}

/// A named semantic output of a Summon's result contract.
///
/// The adapter and `kind` describe how the shell result is observed; they are
/// not the identity of the slot value. `kind` is where the file-or-directory
/// truth about the named node lives, which is why nothing about it is read out
/// of the spelling of a `path` — and why a `stream` slot still declares one, to
/// say whether the captured bytes are a file value or a collection.
///
/// The adapter is absent for exactly one construct: a Capture Summon's single
/// engine-produced slot, which has no authored adapter of either sort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummonSlot {
    pub adapter: Option<Adapter>,
    pub kind: SlotKind,
    /// Only semantic JSON slots may constrain their canonical value shape.
    pub shape: Option<JsonShape>,
}

impl SummonSlot {
    /// The view node this slot reads, or `None` when it adapts a stream or is
    /// the engine-produced Capture slot.
    #[must_use]
    pub const fn path(&self) -> Option<&ViewPath> {
        match &self.adapter {
            Some(Adapter::Path(path)) => Some(path),
            Some(Adapter::Stream(_)) | None => None,
        }
    }

    /// The stream this slot claims, or `None` when it reads a view node or is
    /// the engine-produced Capture slot.
    #[must_use]
    pub const fn stream(&self) -> Option<&StreamSlot> {
        match &self.adapter {
            Some(Adapter::Stream(stream)) => Some(stream),
            Some(Adapter::Path(_)) | None => None,
        }
    }

    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let path = reader.optional(summon_slot::PATH);
        let stream = reader.optional(summon_slot::STREAM);
        let limit = reader.optional(summon_slot::LIMIT);
        // Both adapters claimed before either is read, so declaring two is one
        // refusal naming the pair rather than whichever happened to parse
        // first.
        let adapter = match (path, stream) {
            (Some(_), Some(_)) => {
                return Err(value.error(DefinitionErrorKind::ConflictingSlotAdapter));
            }
            (Some(path), None) => {
                if let Some(limit) = limit {
                    return Err(limit.error(DefinitionErrorKind::LimitWithoutStreamAdapter));
                }
                Some(Adapter::Path(path.view_path()?))
            }
            (None, Some(stream)) => {
                let limit = match limit {
                    Some(entry) => Some(ByteLimit::parse(entry.string()?).map_err(|source| {
                        entry.error(DefinitionErrorKind::InvalidByteLimit(source))
                    })?),
                    None => None,
                };
                Some(Adapter::Stream(StreamSlot {
                    stream: stream.keyword()?,
                    limit,
                }))
            }
            (None, None) => {
                if let Some(limit) = limit {
                    return Err(limit.error(DefinitionErrorKind::LimitWithoutStreamAdapter));
                }
                None
            }
        };
        let kind_entry = reader.required(summon_slot::KIND)?;
        let kind_text = kind_entry.string()?;
        let kind = SlotKind::of_keyword(kind_text).ok_or_else(|| {
            kind_entry.error(DefinitionErrorKind::UnknownValue {
                value: kind_text.to_owned(),
                expected: SlotKind::EXPECTED,
            })
        })?;
        let shape = match reader.optional(summon_slot::SHAPE) {
            Some(entry) if kind == SlotKind::Json => Some(JsonShape::parse(&entry)?),
            Some(entry) => return Err(entry.error(DefinitionErrorKind::ShapeOnNonJsonSlot)),
            None => None,
        };
        // A stream is a sequence of bytes. `file` says those bytes are the
        // value and `collection` says they are one JSON array; there is no
        // sequence of bytes that is a directory, and a `tree` here would be a
        // slot contract nothing could ever satisfy.
        if matches!(adapter, Some(Adapter::Stream(_))) && kind == SlotKind::Tree {
            return Err(value.error(DefinitionErrorKind::StreamSlotKind));
        }
        reader.finish()?;
        Ok(Self {
            adapter,
            kind,
            shape,
        })
    }
}

pub use giwri_domain::Disposition;

/// One explicit mutable-filesystem observation performed by the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSummon {
    pub source: CapturePattern,
    pub include: Vec<CapturePattern>,
    pub exclude: Vec<CapturePattern>,
}

impl CaptureSummon {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let source = reader.required(capture_summon::SOURCE)?.capture_pattern()?;
        let mut include = Vec::new();
        if let Some(entry) = reader.optional(capture_summon::INCLUDE) {
            for pattern in entry.array()? {
                include.push(pattern.capture_pattern()?);
            }
        }
        let mut exclude = Vec::new();
        if let Some(entry) = reader.optional(capture_summon::EXCLUDE) {
            for pattern in entry.array()? {
                exclude.push(pattern.capture_pattern()?);
            }
        }
        reader.finish()?;
        Ok(Self {
            source,
            include,
            exclude,
        })
    }
}

/// One publication of an immutable value to project-relative mutable state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishSummon {
    pub from: SlotRef,
    pub destination: PublishDestination,
}

/// Where a Publish Summon puts its value, and what it may do there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishDestination {
    /// Safe, create-only publication at a project-relative path.
    Create(CapturePattern),
    /// A three-way merge into the project's own root, whose base is the
    /// admission Capture: the project state this run started from.
    MergeIntoRoot,
}

impl PublishDestination {
    /// The project root, as a merge names it.
    pub const ROOT: &'static str = ".";
    /// The authored `mode` of a merge.
    pub const MERGE: &'static str = "merge";
    /// The authored `base` of a merge.
    pub const BASE: &'static str = "project.capture";

    /// The destination as the author spells it.
    #[must_use]
    pub fn to_authored(&self) -> String {
        match self {
            Self::Create(pattern) => pattern.to_authored(),
            Self::MergeIntoRoot => Self::ROOT.to_owned(),
        }
    }
}

impl PublishSummon {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let from = reader.required(publish_summon::FROM)?.slot_ref()?;
        let destination = reader.required(publish_summon::DESTINATION)?;
        let destination = if let Some(mode) = reader.optional(publish_summon::MODE) {
            // One mode, one destination and one base are supported, and each is
            // written out, so what a merge may change is never inferred.
            let base = reader.required(publish_summon::BASE)?;
            for (value, only, expected) in [
                (mode, PublishDestination::MERGE, "\"merge\""),
                (
                    destination,
                    PublishDestination::ROOT,
                    "\".\", the project root",
                ),
                (base, PublishDestination::BASE, "\"project.capture\""),
            ] {
                let stated = value.string()?;
                if stated != only {
                    return Err(value.error(DefinitionErrorKind::UnknownValue {
                        value: stated.to_owned(),
                        expected,
                    }));
                }
            }
            PublishDestination::MergeIntoRoot
        } else {
            PublishDestination::Create(destination.capture_pattern()?)
        };
        reader.finish()?;
        Ok(Self { from, destination })
    }
}

/// Engine-side mutable/immutable boundary transition. Boundary Summons never create a Waking.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundarySummon {
    Capture(CaptureSummon),
    Publish(PublishSummon),
}

impl BoundarySummon {
    /// The Capture this transition is, or `None` when it publishes instead.
    ///
    /// The two boundary directions have nothing in common but their engine
    /// locality, so a caller almost always wants exactly one of them. Asking
    /// through an accessor keeps that question a value rather than a match a
    /// caller has to write a nonsense arm for.
    #[must_use]
    pub const fn capture(&self) -> Option<&CaptureSummon> {
        match self {
            Self::Capture(capture) => Some(capture),
            Self::Publish(_) => None,
        }
    }

    /// The Publish this transition is, or `None` when it captures instead.
    #[must_use]
    pub const fn publish(&self) -> Option<&PublishSummon> {
        match self {
            Self::Publish(publish) => Some(publish),
            Self::Capture(_) => None,
        }
    }
}

fn validate_summon_slots(
    value: &ValueReader<'_>,
    boundary: Option<&BoundarySummon>,
    slots: &BTreeMap<Name, SummonSlot>,
) -> Result<()> {
    match boundary {
        None => {
            let mut claimed: BTreeSet<StreamName> = BTreeSet::new();
            for (name, slot) in slots {
                match &slot.adapter {
                    None => {
                        return Err(
                            value.error(DefinitionErrorKind::MissingCommandSlotPath(name.clone()))
                        );
                    }
                    Some(Adapter::Path(_)) => {}
                    Some(Adapter::Stream(stream)) => {
                        // One stream, one slot. Two slots over one stream
                        // would be two named values assembled from one
                        // sequence of bytes, and nothing on this surface
                        // says how those bytes divide. An author who wants
                        // both streams in one value writes `2>&1` in the
                        // command, which is the shell's own answer and is
                        // visible in the recorded argv.
                        if !claimed.insert(stream.stream) {
                            return Err(value
                                .error(DefinitionErrorKind::DuplicateStreamSlot(stream.stream)));
                        }
                    }
                }
            }
        }
        Some(BoundarySummon::Capture(_)) => {
            if slots.len() != 1 {
                return Err(value.error(DefinitionErrorKind::CaptureSlotCardinality));
            }
            let slot = slots.values().next().expect("one Capture slot");
            // A Capture's value is engine-produced from project state, so
            // neither adapter can apply. They are refused apart rather than
            // together: "a Capture slot has no view path" and "a Capture
            // has no payload whose streams could be captured" are two
            // different mistakes, and one message for both would explain
            // neither.
            if slot.stream().is_some() {
                return Err(value.error(DefinitionErrorKind::CaptureSlotStream));
            }
            if slot.path().is_some() {
                return Err(value.error(DefinitionErrorKind::CaptureSlotPath));
            }
            if !matches!(slot.kind, SlotKind::File | SlotKind::Tree) {
                return Err(value.error(DefinitionErrorKind::CaptureSlotKind));
            }
        }
        Some(BoundarySummon::Publish(_)) => {
            if !slots.is_empty() {
                return Err(value.error(DefinitionErrorKind::PublishHasSlots));
            }
        }
    }
    Ok(())
}

/// A Summon using consumer-declared admission. This remains separate from the
/// active document parser until graph validation and execution support it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerSummon {
    pub command: Vec<String>,
    pub boundary: Option<BoundarySummon>,
    pub reuse: Option<ReusePolicy>,
    pub ambiguous_retry: Option<AmbiguousRetry>,
    /// Which known failures are followed by another Waking, absent when every
    /// failure settles the Activation.
    pub retry: Option<crate::RetryPolicy>,
    pub runtime: Option<Name>,
    pub timeout: Option<AuthoredDuration>,
    /// The authored byte half of the scratch footprint, absent when the
    /// engine's default applies. The entry half is never authored: it also
    /// bounds what one watchdog poll costs.
    pub scratch: Option<crate::byte_limit::ByteLimit>,
    /// The authored byte half of the shared memory bound, absent when the
    /// engine's default applies. Its entry half is never authored either.
    pub shared_memory: Option<crate::byte_limit::ByteLimit>,
    /// Explicit payload identity capability; `None` retains the unprivileged
    /// identity, while `Some(Root)` opts into uid/gid 0 in the private user
    /// namespace.
    pub identity: Option<PayloadIdentity>,
    pub diagnostic_capture: Option<DiagnosticCapture>,
    pub control: crate::ConsumerControl,
    pub bindings: Vec<Binding>,
    pub slots: BTreeMap<Name, SummonSlot>,
}

impl ConsumerSummon {
    /// Parse a complete consumer-declared Summon with located errors.
    ///
    /// # Errors
    ///
    /// Refuses invalid fields, retired routing, and unknown keys.
    pub fn from_authored(value: &toml::Value, location: &str) -> Result<Self> {
        let value = ValueReader::new(location, value);
        Self::parse(&value)
    }

    #[allow(clippy::too_many_lines)]
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let command_entry = reader.optional(summon::COMMAND);
        let capture_entry = reader.optional(summon::CAPTURE);
        let publish_entry = reader.optional(summon::PUBLISH);
        let kinds = usize::from(command_entry.is_some())
            + usize::from(capture_entry.is_some())
            + usize::from(publish_entry.is_some());
        if kinds == 0 {
            return Err(value.error(DefinitionErrorKind::MissingSummonKind));
        }
        if kinds != 1 {
            return Err(value.error(DefinitionErrorKind::ConflictingSummonKind));
        }
        let (command, boundary) = if let Some(entry) = command_entry {
            (
                entry
                    .non_empty_array()?
                    .iter()
                    .map(|arg| arg.string().map(str::to_owned))
                    .collect::<Result<Vec<_>>>()?,
                None,
            )
        } else if let Some(entry) = capture_entry {
            (
                Vec::new(),
                Some(BoundarySummon::Capture(CaptureSummon::parse(&entry)?)),
            )
        } else {
            let entry = publish_entry.expect("exactly one Summon kind is present");
            (
                Vec::new(),
                Some(BoundarySummon::Publish(PublishSummon::parse(&entry)?)),
            )
        };
        let reuse = reader
            .optional(summon::REUSE)
            .map(|entry| entry.keyword())
            .transpose()?;
        let ambiguous_retry = reader
            .optional(summon::AMBIGUOUS_RETRY)
            .map(|entry| entry.keyword())
            .transpose()?;
        let retry = reader
            .optional(summon::RETRY)
            .map(|entry| crate::RetryPolicy::parse(&entry))
            .transpose()?;
        let runtime = reader
            .optional(summon::RUNTIME)
            .map(|entry| entry.name())
            .transpose()?;
        let timeout = reader
            .optional(summon::TIMEOUT)
            .map(|entry| {
                AuthoredDuration::parse(entry.string()?)
                    .map_err(|source| entry.error(DefinitionErrorKind::InvalidTimeout(source)))
            })
            .transpose()?;
        // The slot `limit`'s own grammar: one attempt's bounds, settled here
        // for the reason `timeout` is, rather than by an executor.
        let mut byte_ceiling = |key| {
            reader
                .optional(key)
                .map(|entry| {
                    crate::byte_limit::ByteLimit::parse(entry.string()?).map_err(|source| {
                        entry.error(DefinitionErrorKind::InvalidByteLimit(source))
                    })
                })
                .transpose()
        };
        let scratch = byte_ceiling(summon::SCRATCH)?;
        let shared_memory = byte_ceiling(summon::SHARED_MEMORY)?;
        let identity = reader
            .optional(summon::IDENTITY)
            .map(|entry| entry.keyword())
            .transpose()?;
        let diagnostic_capture = reader
            .optional(summon::DIAGNOSTIC_CAPTURE)
            .map(|entry| entry.keyword())
            .transpose()?;
        if let Some(entry) = reader.optional(summon::CAPABILITIES) {
            return Err(entry.error(DefinitionErrorKind::CapabilitiesOnSummon));
        }
        let control = crate::ConsumerControl::parse_from(&mut reader)?;
        let bindings = reader
            .optional(summon::BINDING)
            .map(|entry| {
                let mut caches = BTreeSet::new();
                entry
                    .array()?
                    .iter()
                    .map(|value| {
                        let binding = Binding::parse(value)?;
                        if let Some(cache) = &binding.cache
                            && !caches.insert(cache.clone())
                        {
                            return Err(value.error(DefinitionErrorKind::DuplicateCacheName(
                                cache.to_string(),
                            )));
                        }
                        Ok(binding)
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        let mut slots = BTreeMap::new();
        if let Some(entry) = reader.optional(summon::SLOTS) {
            for (name, slot) in entry.table()?.entries() {
                let name = declared_key(name, &slot)?;
                if matches!(name.as_str(), "state" | "iteration" | "disposition") {
                    return Err(slot.error(DefinitionErrorKind::ReservedConsumerSlot(name)));
                }
                slots.insert(name, SummonSlot::parse(&slot)?);
            }
        }
        let has_command_fields = reuse.is_some()
            || ambiguous_retry.is_some()
            || retry.is_some()
            || runtime.is_some()
            || timeout.is_some()
            || scratch.is_some()
            || shared_memory.is_some()
            || identity.is_some()
            || diagnostic_capture.is_some()
            || control.stdin.is_some()
            || !control.inputs.is_empty()
            || control.max_visits.is_some()
            || !control.state.is_empty()
            || !bindings.is_empty();
        if boundary.is_some() && has_command_fields {
            return Err(value.error(DefinitionErrorKind::CommandFieldOnBoundarySummon));
        }
        validate_summon_slots(value, boundary.as_ref(), &slots)?;
        reader.finish()?;
        Ok(Self {
            command,
            boundary,
            reuse,
            ambiguous_retry,
            retry,
            runtime,
            timeout,
            scratch,
            shared_memory,
            identity,
            diagnostic_capture,
            control,
            bindings,
            slots,
        })
    }

    /// Whether this Summon, executing under `runtime`, declares any authority
    /// capable of changing external mutable reality.
    ///
    /// This is the one place effective external-effect authority is derived.
    /// Two declarations grant it: an `effect` binding on the Summon, and any
    /// capability on the **resolved** Runtime definition whose
    /// [`Capability::class`] is [`CapabilityClass::EffectCapable`]. Every other
    /// declared authority stays inside the Waking's private execution view.
    ///
    /// Moving capabilities onto the named Runtime moved *where the derivation
    /// looks*, not *what the derivation is*: the caller resolves the Summon's
    /// Runtime reference — explicit or Ritual default — before asking, so this
    /// grew no second branch for the two ways a Runtime can be selected.
    #[must_use]
    pub fn has_external_effect_authority(&self, runtime: &RuntimeDefinition) -> bool {
        runtime.grants_external_effect()
    }

    /// The engine-side boundary transition, if this is not a command Summon.
    #[must_use]
    pub const fn boundary(&self) -> Option<&BoundarySummon> {
        self.boundary.as_ref()
    }

    /// The [`AmbiguousRetry`] policy this Summon actually has under `runtime`.
    ///
    /// This is the one place the effective policy is derived: an explicit
    /// declaration wins (AR-INV-06), and otherwise the default follows declared
    /// external authority (AR-INV-05). Private execution is replayable by
    /// construction; external mutation is replayable only by declaration.
    #[must_use]
    pub fn effective_ambiguous_retry(&self, runtime: &RuntimeDefinition) -> AmbiguousRetry {
        match self.ambiguous_retry {
            Some(declared) => declared,
            None if self.has_external_effect_authority(runtime) => AmbiguousRetry::Unsafe,
            None => AmbiguousRetry::Safe,
        }
    }

    /// The [`DiagnosticCapture`] policy this Summon actually has under
    /// `runtime`, with `ritual` supplying the Ritual-wide setting.
    ///
    /// This is the one place the effective policy is derived, and the order of
    /// the arms *is* the precedence law:
    ///
    /// 1. an explicit Summon declaration, in either direction;
    /// 2. otherwise `discard`, whenever the resolved Runtime declares any
    ///    secret requirement;
    /// 3. otherwise the Ritual-wide `diagnostic_capture`;
    /// 4. otherwise `retain`.
    ///
    /// The secret-derived refusal sits *above* the Ritual value on purpose. A
    /// Ritual-wide `retain` is a storage-budget statement made once for a whole
    /// graph, and letting it silently re-enable durable capture of a
    /// credential-bearing Runtime's stderr would make a broad convenience into
    /// a narrow leak. Re-enabling it stays possible and stays a *per-command*
    /// decision, which is exactly what an explicit Summon `retain` is.
    ///
    /// It sits *below* an explicit Summon declaration for the reason every
    /// derived default does: the author who wrote the key knows something the
    /// derivation does not.
    #[must_use]
    pub fn effective_diagnostic_capture(
        &self,
        ritual: Option<DiagnosticCapture>,
        runtime: &RuntimeDefinition,
    ) -> DiagnosticCapture {
        match self.diagnostic_capture {
            Some(declared) => declared,
            None if !runtime.secrets.is_empty() => DiagnosticCapture::Discard,
            None => ritual.unwrap_or(DiagnosticCapture::Retain),
        }
    }
}

/// An Expansion site whose item delivery is declared by its template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerExpansion {
    pub template: Name,
    pub collection: SlotRef,
    pub key: Name,
}

impl ConsumerExpansion {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let template = reader.required(expansion::TEMPLATE)?.name()?;
        let collection = reader.required(expansion::COLLECTION)?.slot_ref()?;
        let key = reader.required(expansion::KEY)?.name()?;
        reader.finish()?;
        Ok(Self {
            template,
            collection,
            key,
        })
    }
}

/// A Gather with optional consumer-declared cohort outcomes.
///
/// Its one output is its population, which the engine produces and names, so
/// a Gather declares no slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGather {
    pub expansion: Name,
    pub member_slot: Name,
    /// Whether the text spells the output out, as every Gather had to before
    /// 2026-12-30. It says nothing about the Gather; a loader of authored
    /// text refuses it.
    pub declares_slots: bool,
    pub outcomes: Option<BTreeMap<Name, crate::CohortOutcome>>,
}

impl ConsumerGather {
    /// The slot under which a consumer reads any Gather's population.
    #[must_use]
    pub fn output() -> Name {
        Name::population()
    }

    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let expansion = reader.required(gather::EXPANSION)?.name()?;
        let member_slot = reader.required(gather::MEMBER_SLOT)?.name()?;
        let slots = reader.optional(gather::SLOTS);
        if let Some(slots) = &slots
            && slots.raw_table()? != Self::spelled_out()
        {
            return Err(slots.error(DefinitionErrorKind::UndefinedGatherSlots));
        }
        let outcomes = reader
            .optional(consumer_keys::OUTCOMES)
            .map(|entry| {
                crate::consumer_control::outcome_table(&entry, crate::CohortOutcome::parse)
            })
            .transpose()?;
        reader.finish()?;
        Ok(Self {
            expansion,
            member_slot,
            declares_slots: slots.is_some(),
            outcomes,
        })
    }

    /// The only `slots` table a Gather could ever declare.
    fn spelled_out() -> toml::Table {
        let kind = toml::Value::from(SlotKind::Collection.keyword());
        let population = toml::Table::from_iter([("kind".to_owned(), kind)]);
        toml::Table::from_iter([(Self::output().to_string(), population.into())])
    }
}

/// Validates a TOML key that names a construct or slot.
fn declared_key(key: &str, value: &ValueReader<'_>) -> Result<Name> {
    Name::new(key).map_err(|error| value.error(DefinitionErrorKind::InvalidName(error)))
}

/// The functional Ritual domain using consumer-declared admission.
///
/// This authored representation is separate from the active execution path
/// until its graph validation and runtime semantics are implemented.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsumerRitual {
    pub name: Name,
    pub entries: Vec<Name>,
    pub default_runtime: Option<Name>,
    pub diagnostic_capture: Option<DiagnosticCapture>,
    pub arguments: BTreeMap<Name, ArgumentDefinition>,
    pub runtimes: BTreeMap<Name, RuntimeDefinition>,
    pub summons: BTreeMap<Name, ConsumerSummon>,
    pub expansions: BTreeMap<Name, ConsumerExpansion>,
    pub gathers: BTreeMap<Name, ConsumerGather>,
    pub groups: BTreeMap<Name, crate::ConsumerGroup>,
    /// The §7.3 reports the author accepts, by node (`[ritual.acknowledge]`).
    pub acknowledge: crate::Acknowledgements,
}

impl ConsumerRitual {
    /// Parse a whole authored Ritual without performing graph validation.
    ///
    /// # Errors
    ///
    /// Returns a located error for malformed or unknown declarations.
    pub fn from_authored(value: &toml::Value, location: &str) -> Result<Self> {
        let (ritual, composition) = Self::from_authored_composing(value, location)?;
        match composition {
            None => Ok(ritual),
            Some(composition) => Err(crate::DefinitionError::new(
                composition.location(),
                DefinitionErrorKind::CompositionRequiresFills,
            )),
        }
    }

    /// Parse a whole authored Ritual and, beside it, the composition
    /// declarations it carries: Alcoves, or a restated contract.
    ///
    /// # Errors
    ///
    /// As [`Self::from_authored`], and for a malformed composition
    /// declaration, a document declaring both roles, or a composing document
    /// whose names collide with what composition writes.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn from_authored_composing(
        value: &toml::Value,
        location: &str,
    ) -> Result<(Self, Option<CompositionDeclarations>)> {
        let value = ValueReader::new(location, value);
        let mut reader = value.table()?;
        let name = reader.required(ritual::NAME)?.name()?;
        let entries = reader
            .required(ritual::ENTRIES)?
            .non_empty_array()?
            .iter()
            .map(ValueReader::name)
            .collect::<Result<Vec<_>>>()?;
        let default_runtime = reader
            .optional(ritual::DEFAULT_RUNTIME)
            .map(|entry| entry.name())
            .transpose()?;
        let diagnostic_capture = reader
            .optional(ritual::DIAGNOSTIC_CAPTURE)
            .map(|entry| entry.keyword())
            .transpose()?;
        let mut arguments = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual::ARGUMENT) {
            for (name, definition) in entry.table()?.entries() {
                arguments.insert(
                    declared_key(name, &definition)?,
                    ArgumentDefinition::parse(&definition)?,
                );
            }
        }
        let mut runtimes = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual::RUNTIME) {
            for (name, definition) in entry.table()?.entries() {
                runtimes.insert(
                    declared_key(name, &definition)?,
                    RuntimeDefinition::parse(&definition)?,
                );
            }
        }
        let mut claimed = BTreeSet::new();
        let summons = read_consumer_constructs(
            &mut reader,
            ritual::SUMMON,
            &mut claimed,
            ConsumerSummon::parse,
        )?;
        let expansions = read_consumer_constructs(
            &mut reader,
            ritual::EXPANSION,
            &mut claimed,
            ConsumerExpansion::parse,
        )?;
        let gathers = read_consumer_constructs(
            &mut reader,
            ritual::GATHER,
            &mut claimed,
            ConsumerGather::parse,
        )?;
        let groups = read_consumer_constructs(
            &mut reader,
            ritual::GROUP,
            &mut claimed,
            crate::ConsumerGroup::parse,
        )?;
        let acknowledge = reader
            .optional(ritual::ACKNOWLEDGE)
            .map(|entry| crate::report_acknowledgement::parse_acknowledgements(&entry))
            .transpose()?
            .unwrap_or_default();
        let mut alcoves = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual::ALCOVE) {
            for (name, declared) in entry.table()?.entries() {
                let name = declared_key(name, &declared)?;
                claim_producer_name(&declared, &name, &mut claimed)?;
                alcoves.insert(name, crate::composition::Alcove::parse(&declared)?);
            }
        }
        let contract = reader
            .optional(ritual::CONTRACT)
            .map(|entry| {
                if !alcoves.is_empty() {
                    return Err(entry.error(DefinitionErrorKind::ConflictingComposition));
                }
                crate::composition::ImportedContract::parse(&entry)
            })
            .transpose()?;
        reader.finish()?;
        let composition = match contract {
            Some(contract) => Some(CompositionDeclarations::Contract(contract)),
            None if alcoves.is_empty() => None,
            None => Some(CompositionDeclarations::Alcoves(alcoves)),
        };
        let ritual = Self {
            name,
            entries,
            default_runtime,
            diagnostic_capture,
            arguments,
            runtimes,
            summons,
            expansions,
            gathers,
            groups,
            acknowledge,
        };
        if let Some(composition) = &composition {
            ritual.check_composing_names(value.location(), composition)?;
        }
        Ok((ritual, composition))
    }

    /// Composition writes `<alcove>/<name>`, so in a composing document every
    /// construct, Runtime and Alcove name is free of `/`: namespaced names
    /// are then unique by construction. A fill also claims `contract`, the
    /// producer its contract inputs are read through.
    fn check_composing_names(
        &self,
        location: &str,
        composition: &CompositionDeclarations,
    ) -> Result<()> {
        let alcoves: Vec<&Name> = match composition {
            CompositionDeclarations::Alcoves(alcoves) => alcoves.keys().collect(),
            CompositionDeclarations::Contract(_) => Vec::new(),
        };
        let declared = [
            (ritual::RUNTIME, self.runtimes.keys().collect::<Vec<_>>()),
            (ritual::SUMMON, self.summons.keys().collect()),
            (ritual::EXPANSION, self.expansions.keys().collect()),
            (ritual::GATHER, self.gathers.keys().collect()),
            (ritual::GROUP, self.groups.keys().collect()),
            (ritual::ALCOVE, alcoves),
        ];
        for (key, names) in declared {
            for name in names {
                let at = || format!("{location}.{key}.{name}");
                if name.as_str().contains('/') {
                    return Err(crate::DefinitionError::new(
                        at(),
                        DefinitionErrorKind::SlashInComposingName(name.clone()),
                    ));
                }
                if key != ritual::RUNTIME
                    && name.as_str() == ritual::CONTRACT
                    && matches!(composition, CompositionDeclarations::Contract(_))
                {
                    return Err(crate::DefinitionError::new(
                        at(),
                        DefinitionErrorKind::ReservedConsumerName(name.clone()),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Claims `name` as a producer: refused when reserved or already claimed.
fn claim_producer_name(
    construct: &ValueReader<'_>,
    name: &Name,
    claimed: &mut BTreeSet<Name>,
) -> Result<()> {
    if matches!(name.as_str(), "project" | "invocation" | "expansion") {
        return Err(construct.error(DefinitionErrorKind::ReservedConsumerName(name.clone())));
    }
    if !claimed.insert(name.clone()) {
        return Err(construct.error(DefinitionErrorKind::DuplicateProducerName));
    }
    Ok(())
}

fn read_consumer_constructs<T>(
    reader: &mut TableReader<'_>,
    key: &'static str,
    claimed: &mut BTreeSet<Name>,
    parse: impl Fn(&ValueReader<'_>) -> Result<T>,
) -> Result<BTreeMap<Name, T>> {
    let mut constructs = BTreeMap::new();
    let Some(entry) = reader.optional(key) else {
        return Ok(constructs);
    };
    for (name, construct) in entry.table()?.entries() {
        let name = declared_key(name, &construct)?;
        claim_producer_name(&construct, &name, claimed)?;
        constructs.insert(name, parse(&construct)?);
    }
    Ok(constructs)
}

#[cfg(test)]
mod tests;
