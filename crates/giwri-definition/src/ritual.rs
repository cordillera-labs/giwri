//! The `[ritual]` domain: the functional definition of a Ritual.
//!
//! This is the normalized-definition domain of a Ritual root document and is
//! kept in its own type precisely because the table boundary is the domain
//! boundary — nothing here may leak into the fault-overlay or metadata
//! domains, and neither of those may contribute execution-affecting values
//! here.
//!
//! Everything in this module is parse-and-local-validation only. Edges are
//! derived rather than authored, so no cross-construct relation is resolved
//! here: `entries`, `policy` successors, `after`, `template`, `expansion`, and
//! every [`SlotRef`] are captured as validated names awaiting graph
//! elaboration.

use crate::authored_duration::AuthoredDuration;
use crate::error::DefinitionErrorKind;
use crate::name::{Name, SlotRef};
use crate::reader::{Keyword, Result, TableReader, ValueReader};
use crate::runtime_source::{NixRuntimeSource, OciReference, OciRuntimeSource, RuntimeSource};
use crate::scope::{CapturePattern, ViewPath};
use crate::secret_requirement::{
    EnvironmentVariableName, SecretDelivery, SecretFileName, SecretRequirement,
    secret_path_variable,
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
/// O1, `giwri_schema = "0.3.0"`): a tagged table naming which provider
/// realizes this Runtime's userspace and that provider's own reference. A
/// Runtime with no `source` keeps meaning today's bootstrap/host realization,
/// unchanged. See [`RuntimeSource`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeDefinition {
    pub capabilities: Vec<Capability>,
    pub env: BTreeMap<String, String>,
    pub secrets: Vec<SecretRequirement>,
    pub source: Option<RuntimeSource>,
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
        let capabilities = match reader.optional("capabilities") {
            Some(entry) => entry
                .array()?
                .iter()
                .map(ValueReader::keyword)
                .collect::<Result<Vec<_>>>()?,
            None => Vec::new(),
        };
        let env = match reader.optional("env") {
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
        let secrets = match reader.optional("secrets") {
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
        let source = match reader.optional("source") {
            Some(entry) => Some(parse_runtime_source(&entry)?),
            None => None,
        };
        reader.finish()?;
        Ok(Self {
            capabilities,
            env,
            secrets,
            source,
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
    let reference = reader.required("ref")?.name()?;
    let environment = reader.optional("env");
    let file = reader.optional("file");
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
    let oci = reader.optional("oci");
    let nix = reader.optional("nix");
    reader.finish()?;
    match (oci, nix) {
        (Some(_), Some(_)) => Err(value.error(DefinitionErrorKind::ConflictingRuntimeSources)),
        (Some(oci), None) => {
            let reference = OciReference::parse(oci.string()?)
                .map_err(|error| oci.error(DefinitionErrorKind::InvalidOciReference(error)))?;
            Ok(RuntimeSource::Oci(OciRuntimeSource::new(reference)))
        }
        (None, Some(nix)) => {
            let installable = NixRuntimeSource::parse(nix.string()?)
                .map_err(|error| nix.error(DefinitionErrorKind::InvalidNixInstallable(error)))?;
            Ok(RuntimeSource::Nix(installable))
        }
        (None, None) => Err(value.error(DefinitionErrorKind::MissingKey)),
    }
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

/// The closed four filesystem binding kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingKind {
    Read,
    Edit,
    Create,
    Scratch,
}

impl BindingKind {
    /// Every declarable binding kind, in the order the vocabulary is stated.
    const ALL: [Self; 4] = [Self::Read, Self::Edit, Self::Create, Self::Scratch];

    /// The authored `kind` keyword this binding is written as, and the
    /// spelling every canonical record carries.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Edit => "edit",
            Self::Create => "create",
            Self::Scratch => "scratch",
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
    const EXPECTED: &'static str = "\"read\", \"edit\", \"create\", \"scratch\"";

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub kind: BindingKind,
    pub path: ViewPath,
}

impl Binding {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let kind = reader.required("kind")?.keyword()?;
        let path = reader.required("path")?.view_path()?;
        reader.finish()?;
        Ok(Self { kind, path })
    }
}

/// How a declared slot value is observed and validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SlotKind {
    File,
    Tree,
    /// A single JSON array, recorded as a canonical collection value.
    Collection,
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
        }
    }

    /// The slot kind a recorded keyword names, or `None` when it names none.
    ///
    /// A recorded `WakingResult` states each satisfied slot's kind, and
    /// reading that record back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        <Self as Keyword>::from_keyword(value)
    }
}

impl Keyword for SlotKind {
    const EXPECTED: &'static str = "\"file\", \"tree\", \"collection\"";

    fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.keyword() == value)
    }
}

impl fmt::Display for SlotKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// A named semantic output of a Summon's result contract.
///
/// `path` and `kind` describe how the shell result is observed; they are not
/// the identity of the slot value. `kind` is where the file-or-directory truth
/// about the named node lives, which is why nothing about it is read out of
/// the spelling of `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummonSlot {
    pub path: Option<ViewPath>,
    pub kind: SlotKind,
}

impl SummonSlot {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let path = match reader.optional("path") {
            Some(path) => Some(path.view_path()?),
            None => None,
        };
        let kind = reader.required("kind")?.keyword()?;
        reader.finish()?;
        Ok(Self { path, kind })
    }
}

/// A named semantic output of a gather. The value is engine-produced from the
/// authoritative population facts, so it has no filesystem adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatherSlot {
    pub kind: SlotKind,
}

impl GatherSlot {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        if reader.optional("path").is_some() {
            return Err(value.error(DefinitionErrorKind::UnexpectedSlotPath));
        }
        let kind = reader.required("kind")?.keyword()?;
        reader.finish()?;
        Ok(Self { kind })
    }
}

/// Which durable source class supplies an input's immutable value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputSource {
    /// `from`: the producer's recorded `ActivationResolution` output.
    Resolution(SlotRef),
    /// `evidence-from`: the retained candidate slot evidence of the
    /// triggering Waking.
    Evidence(SlotRef),
}

impl InputSource {
    /// The referenced slot, whichever source class supplies it.
    #[must_use]
    pub const fn slot_ref(&self) -> &SlotRef {
        match self {
            Self::Resolution(reference) | Self::Evidence(reference) => reference,
        }
    }

    #[must_use]
    pub const fn is_evidence(&self) -> bool {
        matches!(self, Self::Evidence(_))
    }
}

/// One consumer-side value binding. The entry *is* the consumer side of a
/// derived edge: `target` and `access` are stated here and nowhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputEntry {
    pub source: InputSource,
    pub target: ViewPath,
    pub access: AccessMode,
}

impl InputEntry {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let from = reader.optional("from");
        let evidence_from = reader.optional("evidence-from");
        let source = match (from, evidence_from) {
            (Some(_), Some(_)) => {
                return Err(value.error(DefinitionErrorKind::ConflictingInputSource));
            }
            (Some(entry), None) => InputSource::Resolution(entry.slot_ref()?),
            (None, Some(entry)) => InputSource::Evidence(entry.slot_ref()?),
            (None, None) => return Err(value.error(DefinitionErrorKind::MissingInputSource)),
        };
        let target = reader.required("target")?.view_path()?;
        let access = reader.required("access")?.keyword()?;
        reader.finish()?;
        Ok(Self {
            source,
            target,
            access,
        })
    }
}

/// The closed terminal disposition vocabulary policy switches on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Disposition {
    Resolved,
    ExecutionFailed,
    ContractFailed,
    InputConflicted,
    Abandoned,
    Skipped,
    PublishAmbiguous,
}

impl Disposition {
    /// Every terminal disposition an output policy may route, in a fixed
    /// order so that effective-policy iteration never depends on which
    /// classes an author happened to declare.
    pub const ALL: [Self; 7] = [
        Self::Resolved,
        Self::ExecutionFailed,
        Self::ContractFailed,
        Self::InputConflicted,
        Self::Abandoned,
        Self::Skipped,
        Self::PublishAmbiguous,
    ];

    /// The authored `policy` key that routes this disposition.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Resolved => "resolved",
            Self::ExecutionFailed => "execution_failed",
            Self::ContractFailed => "contract_failed",
            Self::InputConflicted => "input_conflicted",
            Self::Abandoned => "abandoned",
            Self::Skipped => "skipped",
            Self::PublishAmbiguous => "publish_ambiguous",
        }
    }

    /// The disposition a recorded key names, or `None` when it names none.
    ///
    /// The inverse of [`Self::key`], and public because a recorded terminal
    /// fact read back from storage has to become this closed vocabulary again
    /// without a second table of spellings existing to disagree with the first.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|class| class.key() == key)
    }
}

/// Producer-side activation routing.
///
/// Only explicitly declared classes appear. An absent class is not an empty
/// class: a wholly omitted `policy` takes the settled default (activate every
/// derived successor on `resolved`), while a declared but empty class
/// activates nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputPolicy {
    pub successors: BTreeMap<Disposition, Vec<Name>>,
}

impl OutputPolicy {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let reader = value.table()?;
        let mut successors = BTreeMap::new();
        for (key, entry) in reader.entries() {
            let disposition = Disposition::from_key(key)
                .ok_or_else(|| entry.error(DefinitionErrorKind::UnknownKey(key.to_owned())))?;
            let mut names = Vec::new();
            for successor in entry.array()? {
                names.push(successor.name()?);
            }
            successors.insert(disposition, names);
        }
        Ok(Self { successors })
    }
}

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
        let source = reader.required("source")?.capture_pattern()?;
        let mut include = Vec::new();
        if let Some(entry) = reader.optional("include") {
            for pattern in entry.array()? {
                include.push(pattern.capture_pattern()?);
            }
        }
        let mut exclude = Vec::new();
        if let Some(entry) = reader.optional("exclude") {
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

/// One safe/create-only publication of an immutable value to project-relative mutable state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishSummon {
    pub from: SlotRef,
    pub destination: CapturePattern,
}

impl PublishSummon {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let from = reader.required("from")?.slot_ref()?;
        let destination = reader.required("destination")?.capture_pattern()?;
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

/// One authored action: a command, its view, its result contract, and its
/// activation routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summon {
    pub command: Vec<String>,
    pub boundary: Option<BoundarySummon>,
    /// `None` selects the settled [`ReusePolicy::Never`] default rather than
    /// declaring it: normalization must be able to tell an omitted field from
    /// an explicitly authored one.
    pub reuse: Option<ReusePolicy>,
    /// `None` selects the derived default rather than declaring it. The
    /// distinction is load-bearing beyond normalization: AR-03 and AR-04
    /// require provenance to record that an *explicit* declaration authorized
    /// or blocked replay, which is unrecoverable once a default is collapsed
    /// into the authored fact.
    pub ambiguous_retry: Option<AmbiguousRetry>,
    /// The Runtime this Summon selects by name. `None` selects the Ritual's
    /// `default-runtime`, which graph validation resolves; it is a reference,
    /// never a restatement of the selected Runtime's authority.
    pub runtime: Option<Name>,
    /// The authored wall-clock ceiling one Waking runs under.
    ///
    /// One attempt's ceiling is an Activation concern rather than part of the
    /// reusable environment envelope, so it stays authored on the Summon. The
    /// duration grammar is settled in [`AuthoredDuration`] and enforced here,
    /// at parse time: an executor must never be the layer that decides what
    /// `"15m"` means.
    pub timeout: Option<AuthoredDuration>,
    pub inputs: Vec<InputEntry>,
    pub bindings: Vec<Binding>,
    pub slots: BTreeMap<Name, SummonSlot>,
    /// `None` selects the settled default policy rather than an empty one.
    pub policy: Option<OutputPolicy>,
    pub after: Vec<Name>,
}

impl Summon {
    #[allow(clippy::too_many_lines)]
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;

        let command_entry = reader.optional("command");
        let capture_entry = reader.optional("capture");
        let publish_entry = reader.optional("publish");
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
            let command = entry
                .non_empty_array()?
                .iter()
                .map(|argument| argument.string().map(str::to_owned))
                .collect::<Result<Vec<_>>>()?;
            (command, None)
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

        let reuse = match reader.optional("reuse") {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };
        let ambiguous_retry = match reader.optional("ambiguous_retry") {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };
        let runtime = match reader.optional("runtime") {
            Some(entry) => Some(entry.name()?),
            None => None,
        };
        let timeout = match reader.optional("timeout") {
            Some(entry) => Some(
                AuthoredDuration::parse(entry.string()?)
                    .map_err(|source| entry.error(DefinitionErrorKind::InvalidTimeout(source)))?,
            ),
            None => None,
        };
        // Claimed and refused rather than left to the unknown-key rejection,
        // because the interesting authoring mistake is not a typo: it is
        // declaring authority in a second place. Capabilities live exclusively
        // on the named Runtime definition a Summon selects.
        if let Some(entry) = reader.optional("capabilities") {
            return Err(entry.error(DefinitionErrorKind::CapabilitiesOnSummon));
        }

        let mut inputs = Vec::new();
        if let Some(entry) = reader.optional("input") {
            for input in entry.array()? {
                inputs.push(InputEntry::parse(&input)?);
            }
        }

        let mut bindings = Vec::new();
        if let Some(entry) = reader.optional("binding") {
            for binding in entry.array()? {
                bindings.push(Binding::parse(&binding)?);
            }
        }

        let mut slots = BTreeMap::new();
        if let Some(entry) = reader.optional("slots") {
            for (name, slot) in entry.table()?.entries() {
                let name = declared_key(name, &slot)?;
                slots.insert(name, SummonSlot::parse(&slot)?);
            }
        }

        let policy = match reader.optional("policy") {
            Some(entry) => Some(OutputPolicy::parse(&entry)?),
            None => None,
        };

        let mut after = Vec::new();
        if let Some(entry) = reader.optional("after") {
            for producer in entry.array()? {
                after.push(producer.name()?);
            }
        }

        match &boundary {
            None => {
                for (name, slot) in &slots {
                    if slot.path.is_none() {
                        return Err(
                            value.error(DefinitionErrorKind::MissingCommandSlotPath(name.clone()))
                        );
                    }
                }
            }
            Some(BoundarySummon::Capture(_)) => {
                if reuse.is_some()
                    || ambiguous_retry.is_some()
                    || runtime.is_some()
                    || timeout.is_some()
                    || !inputs.is_empty()
                    || !bindings.is_empty()
                {
                    return Err(value.error(DefinitionErrorKind::CommandFieldOnBoundarySummon));
                }
                if slots.len() != 1 {
                    return Err(value.error(DefinitionErrorKind::CaptureSlotCardinality));
                }
                let slot = slots.values().next().expect("one Capture slot");
                if slot.path.is_some() {
                    return Err(value.error(DefinitionErrorKind::CaptureSlotPath));
                }
                if slot.kind == SlotKind::Collection {
                    return Err(value.error(DefinitionErrorKind::CaptureSlotKind));
                }
            }
            Some(BoundarySummon::Publish(_)) => {
                if reuse.is_some()
                    || ambiguous_retry.is_some()
                    || runtime.is_some()
                    || timeout.is_some()
                    || !inputs.is_empty()
                    || !bindings.is_empty()
                {
                    return Err(value.error(DefinitionErrorKind::CommandFieldOnBoundarySummon));
                }
                if !slots.is_empty() {
                    return Err(value.error(DefinitionErrorKind::PublishHasSlots));
                }
            }
        }

        reader.finish()?;
        Ok(Self {
            command,
            boundary,
            reuse,
            ambiguous_retry,
            runtime,
            timeout,
            inputs,
            bindings,
            slots,
            policy,
            after,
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
}

/// The mapped-item binding declared on an expansion site, wiring each
/// recorded occurrence's value into the template's view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemBinding {
    pub target: ViewPath,
    pub access: AccessMode,
}

impl ItemBinding {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let target = reader.required("target")?.view_path()?;
        let access = reader.required("access")?.keyword()?;
        reader.finish()?;
        Ok(Self { target, access })
    }
}

/// A mapped-expansion site over a preserved finite collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub template: Name,
    pub collection: SlotRef,
    pub key: Name,
    pub item: ItemBinding,
}

impl Expansion {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let template = reader.required("template")?.name()?;
        let collection = reader.required("collection")?.slot_ref()?;
        let key = reader.required("key")?.name()?;
        let item = ItemBinding::parse(&reader.required("item")?)?;
        reader.finish()?;
        Ok(Self {
            template,
            collection,
            key,
            item,
        })
    }
}

/// The one Gather output slot name the V0.0.1 authored surface defines.
const POPULATION_SLOT: &str = "population";

/// A gather over one expansion site's membership, exposing engine-produced
/// population slots consumed like any other producer's slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gather {
    pub expansion: Name,
    pub member_slot: Name,
    pub slots: BTreeMap<Name, GatherSlot>,
}

impl Gather {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let expansion = reader.required("expansion")?.name()?;
        let member_slot = reader.required("member-slot")?.name()?;

        // V0.0.1 defines exactly one Gather output: a `population` slot of
        // kind `collection`. The map stays keyed rather than collapsing to a
        // single field because the underlying total population model is
        // richer than this first shorthand and future schema versions may
        // widen it (see docs/gather-projection-and-materialization-semantics.md
        // "V0.0.1 authored Gather surface").
        let mut slots = BTreeMap::new();
        for (name, slot) in reader.required("slots")?.table()?.entries() {
            let name = declared_key(name, &slot)?;
            if name.as_str() != POPULATION_SLOT {
                return Err(slot.error(DefinitionErrorKind::UndefinedGatherSlot(name)));
            }
            let parsed = GatherSlot::parse(&slot)?;
            if parsed.kind != SlotKind::Collection {
                return Err(slot.error(DefinitionErrorKind::UndefinedGatherSlotKind(parsed.kind)));
            }
            slots.insert(name, parsed);
        }
        if slots.is_empty() {
            return Err(value.error(DefinitionErrorKind::MissingGatherPopulationSlot));
        }
        reader.finish()?;
        Ok(Self {
            expansion,
            member_slot,
            slots,
        })
    }
}

/// Validates a TOML key that names a construct or slot.
fn declared_key(key: &str, value: &ValueReader<'_>) -> Result<Name> {
    Name::new(key).map_err(|error| value.error(DefinitionErrorKind::InvalidName(error)))
}

/// The functional definition domain of a Ritual root document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ritual {
    pub name: Name,
    /// Declared activation roots. Entry is never inferred from graph shape.
    pub entries: Vec<Name>,
    /// The Runtime every Summon that selects none resolves to. `None` requires
    /// every Summon to select one by name.
    pub default_runtime: Option<Name>,
    /// The named reusable execution environments this Ritual declares.
    pub runtimes: BTreeMap<Name, RuntimeDefinition>,
    pub summons: BTreeMap<Name, Summon>,
    pub expansions: BTreeMap<Name, Expansion>,
    pub gathers: BTreeMap<Name, Gather>,
}

impl Ritual {
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let name = reader.required("name")?.name()?;

        let mut entries = Vec::new();
        for entry in reader.required("entries")?.non_empty_array()? {
            entries.push(entry.name()?);
        }

        let default_runtime = match reader.optional("default-runtime") {
            Some(entry) => Some(entry.name()?),
            None => None,
        };

        // Runtime names are their own namespace rather than producer names:
        // a Runtime is an environment a Summon selects, not a node the graph
        // activates, so it never stands at either end of a derived edge.
        let mut runtimes = BTreeMap::new();
        if let Some(entry) = reader.optional("runtime") {
            for (key, definition) in entry.table()?.entries() {
                let name = declared_key(key, &definition)?;
                runtimes.insert(name, RuntimeDefinition::parse(&definition)?);
            }
        }

        let mut claimed = BTreeSet::new();
        let summons = read_constructs(&mut reader, "summon", &mut claimed, Summon::parse)?;
        let expansions = read_constructs(&mut reader, "expansion", &mut claimed, Expansion::parse)?;
        let gathers = read_constructs(&mut reader, "gather", &mut claimed, Gather::parse)?;

        reader.finish()?;
        Ok(Self {
            name,
            entries,
            default_runtime,
            runtimes,
            summons,
            expansions,
            gathers,
        })
    }

    /// Whether any construct declares this producer name.
    #[must_use]
    pub fn declares_producer(&self, name: &Name) -> bool {
        self.summons.contains_key(name)
            || self.expansions.contains_key(name)
            || self.gathers.contains_key(name)
    }
}

/// Reads one keyed construct table, enforcing the shared producer namespace.
fn read_constructs<T>(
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
        let name = claim_producer_name(name, &construct, claimed)?;
        constructs.insert(name, parse(&construct)?);
    }
    Ok(constructs)
}

/// Claims one name in the producer namespace shared by Summons, expansion
/// sites, and gathers.
fn claim_producer_name(
    key: &str,
    value: &ValueReader<'_>,
    claimed: &mut BTreeSet<Name>,
) -> Result<Name> {
    let name = declared_key(key, value)?;
    if name.is_reserved_producer() {
        return Err(value.error(DefinitionErrorKind::ReservedProducerName));
    }
    if !claimed.insert(name.clone()) {
        return Err(value.error(DefinitionErrorKind::DuplicateProducerName));
    }
    Ok(name)
}

#[cfg(test)]
mod tests;
