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
mod tests {
    use super::*;
    use crate::authored_duration::AuthoredDurationError;
    use crate::document::RitualDocument;
    use crate::error::DefinitionError;
    use crate::name::{NameError, SlotRefError};
    use crate::scope::ViewPathError;
    use crate::secret_requirement::{EnvironmentVariableNameError, SecretFileNameError};

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    /// Wraps an authored `[ritual]` body in a document that declares no
    /// Runtime of its own, for the tests whose subject *is* the Runtime
    /// declaration.
    fn bare_ritual(body: &str) -> std::result::Result<Ritual, DefinitionError> {
        let text = format!("giwri_schema = \"0.3.0\"\n[ritual]\n{body}\n");
        RitualDocument::parse(&text).map(|document| document.ritual)
    }

    /// Wraps an authored `[ritual]` body in the smallest valid document.
    fn ritual(body: &str) -> std::result::Result<Ritual, DefinitionError> {
        let text = format!(
            "giwri_schema = \"0.3.0\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n{body}\n"
        );
        RitualDocument::parse(&text).map(|document| document.ritual)
    }

    /// Wraps an authored Summon body in the smallest valid document.
    /// A Ritual whose one Runtime is `agent`, so a test can state just the
    /// runtime body it is about.
    fn agent_runtime(body: &str) -> std::result::Result<Ritual, DefinitionError> {
        bare_ritual(&format!(
            concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"agent\"\n",
                "[ritual.runtime.agent]\n",
                "{}\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ),
            body
        ))
    }

    fn summon(body: &str) -> std::result::Result<Summon, DefinitionError> {
        let text = format!(
            "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n{body}"
        );
        ritual(&text).map(|parsed| parsed.summons[&name("only")].clone())
    }

    fn kind_of(body: &str) -> DefinitionErrorKind {
        summon(body).err().unwrap().kind().clone()
    }

    /// Wraps an authored Summon body that declares its own kind, so a
    /// boundary Summon is not silently given a `command` it must then reject.
    fn kindless_summon(body: &str) -> std::result::Result<Summon, DefinitionError> {
        let text = format!("name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\n{body}");
        ritual(&text).map(|parsed| parsed.summons[&name("only")].clone())
    }

    fn kindless_kind_of(body: &str) -> DefinitionErrorKind {
        kindless_summon(body).err().unwrap().kind().clone()
    }

    /// A Capture Summon's refinement lists are ordinary path scopes, parsed
    /// into the same `CapturePattern` the project grant is written in, so the
    /// refinement and the grant are comparable rather than two vocabularies.
    #[test]
    fn a_capture_summon_parses_its_source_and_both_refinement_lists() {
        let parsed = kindless_summon(concat!(
            "capture = { source = \"external-results/\", ",
            "include = [\"external-results/reports\", \"external-results/logs\"], ",
            "exclude = [\"external-results/logs/scratch\"] }\n",
            "slots.snapshot = { kind = \"tree\" }\n"
        ))
        .expect("a Capture Summon declaring only Capture keys is admitted");

        let boundary = parsed
            .boundary()
            .expect("the `capture` key declares a boundary transition");
        assert_eq!(
            boundary.publish(),
            None,
            "a Capture is not also the other direction"
        );
        let capture = boundary
            .capture()
            .expect("the `capture` key selects a Capture boundary Summon");
        assert_eq!(capture.source.to_authored(), "external-results/");
        assert_eq!(
            capture
                .include
                .iter()
                .map(CapturePattern::to_authored)
                .collect::<Vec<_>>(),
            vec![
                "external-results/reports".to_owned(),
                "external-results/logs".to_owned()
            ],
            "authored order is retained here; canonicalization is normalization's job"
        );
        assert_eq!(
            capture
                .exclude
                .iter()
                .map(CapturePattern::to_authored)
                .collect::<Vec<_>>(),
            vec!["external-results/logs/scratch".to_owned()]
        );
        assert!(
            parsed.command.is_empty(),
            "a boundary Summon launches no payload"
        );
        assert_eq!(
            parsed.slots[&name("snapshot")].path,
            None,
            "an engine-produced slot has no private-view path to observe it through"
        );
    }

    /// A malformed refinement entry is refused at the entry rather than
    /// silently dropped from the scope algebra.
    #[test]
    fn a_capture_refinement_entry_is_a_located_capture_pattern() {
        assert!(matches!(
            kindless_kind_of(concat!(
                "capture = { source = \"results/\", include = [\"/absolute\"] }\n",
                "slots.snapshot = { kind = \"tree\" }\n"
            )),
            DefinitionErrorKind::InvalidCapturePattern(_)
        ));
        assert!(matches!(
            kindless_kind_of(concat!(
                "capture = { source = \"results/\", exclude = [\"../escape\"] }\n",
                "slots.snapshot = { kind = \"tree\" }\n"
            )),
            DefinitionErrorKind::InvalidCapturePattern(_)
        ));
    }

    /// The three Summon kinds are mutually exclusive, and declaring none is
    /// as much an error as declaring two: a Summon that names no transition
    /// has no execution meaning to fall back on.
    #[test]
    fn the_three_summon_kinds_are_exclusive_and_one_is_required() {
        assert_eq!(kindless_kind_of(""), DefinitionErrorKind::MissingSummonKind);
        assert_eq!(
            kindless_kind_of(concat!(
                "command = [\"true\"]\n",
                "capture = { source = \"results/\" }\n"
            )),
            DefinitionErrorKind::ConflictingSummonKind
        );
        assert_eq!(
            kindless_kind_of(concat!(
                "command = [\"true\"]\n",
                "publish = { from = \"a.b\", destination = \"dist/\" }\n"
            )),
            DefinitionErrorKind::ConflictingSummonKind
        );
        assert_eq!(
            kindless_kind_of(concat!(
                "capture = { source = \"results/\" }\n",
                "publish = { from = \"a.b\", destination = \"dist/\" }\n"
            )),
            DefinitionErrorKind::ConflictingSummonKind
        );
    }

    /// Every command-only key is refused on both boundary kinds. A boundary
    /// Summon has no Runtime, no sandbox, and no Waking, so a `timeout` or an
    /// `ambiguous_retry` on one would be an authored instruction nothing could
    /// ever carry out.
    #[test]
    fn both_boundary_kinds_refuse_every_command_only_field() {
        let capture = "capture = { source = \"results/\" }\nslots.s = { kind = \"tree\" }\n";
        let publish = "publish = { from = \"a.b\", destination = \"dist/\" }\n";
        let command_only = [
            "reuse = \"never\"\n",
            "ambiguous_retry = \"safe\"\n",
            "runtime = \"local\"\n",
            "timeout = \"90s\"\n",
            "input = [{ from = \"a.b\", target = \"/in\", access = \"read\" }]\n",
            "binding = [{ kind = \"create\", path = \"/out\" }]\n",
        ];
        for field in command_only {
            for kind in [capture, publish] {
                assert_eq!(
                    kindless_kind_of(&format!("{kind}{field}")),
                    DefinitionErrorKind::CommandFieldOnBoundarySummon,
                    "a boundary Summon cannot declare {field}"
                );
            }
        }
    }

    /// A Capture Summon resolves exactly one immutable value, and its slot is
    /// engine-produced: no view path, and never a collection.
    #[test]
    fn a_capture_summon_declares_exactly_one_pathless_file_or_tree_slot() {
        let capture = "capture = { source = \"results/\" }\n";
        assert_eq!(
            kindless_kind_of(capture),
            DefinitionErrorKind::CaptureSlotCardinality,
            "a Capture with no slot resolves nothing"
        );
        assert_eq!(
            kindless_kind_of(&format!(
                "{capture}slots.a = {{ kind = \"tree\" }}\nslots.b = {{ kind = \"file\" }}\n"
            )),
            DefinitionErrorKind::CaptureSlotCardinality,
            "one observation resolves one value"
        );
        assert_eq!(
            kindless_kind_of(&format!(
                "{capture}slots.a = {{ path = \"/snapshot\", kind = \"tree\" }}\n"
            )),
            DefinitionErrorKind::CaptureSlotPath
        );
        assert_eq!(
            kindless_kind_of(&format!("{capture}slots.a = {{ kind = \"collection\" }}\n")),
            DefinitionErrorKind::CaptureSlotKind
        );
        for slot_kind in ["file", "tree"] {
            assert!(
                kindless_summon(&format!(
                    "{capture}slots.a = {{ kind = \"{slot_kind}\" }}\n"
                ))
                .is_ok(),
                "a Capture resolves the {slot_kind} kind its source is"
            );
        }
    }

    /// Every authored boundary path is a `CapturePattern`, which is where the
    /// reserved-path and project-root rules already live: an absolute path,
    /// an upward escape, and the two engine-reserved first segments have no
    /// pattern at all. Consuming that type is the whole mechanism — there is
    /// no second reserved-name list on the Summon surface for the two to
    /// disagree about.
    #[test]
    fn boundary_paths_are_project_relative_and_reserved_paths_have_no_pattern() {
        for body in [
            "capture = { source = \"/absolute\" }\nslots.s = { kind = \"tree\" }\n",
            "capture = { source = \"../outside\" }\nslots.s = { kind = \"tree\" }\n",
            "capture = { source = \".git/\" }\nslots.s = { kind = \"tree\" }\n",
            "capture = { source = \".giwri/\" }\nslots.s = { kind = \"tree\" }\n",
            "capture = { source = \"results/\", include = [\".git/hooks\"] }\nslots.s = { kind = \"tree\" }\n",
            "capture = { source = \"results/\", exclude = [\".giwri/cas\"] }\nslots.s = { kind = \"tree\" }\n",
            "publish = { from = \"a.b\", destination = \"/absolute\" }\n",
            "publish = { from = \"a.b\", destination = \"../outside\" }\n",
            "publish = { from = \"a.b\", destination = \".git/\" }\n",
            "publish = { from = \"a.b\", destination = \".giwri/\" }\n",
        ] {
            let refused = matches!(
                kindless_kind_of(body),
                DefinitionErrorKind::InvalidCapturePattern(_)
            );
            assert_eq!(
                (body, refused),
                (body, true),
                "a boundary path is a permitted project-relative capture pattern"
            );
        }
    }

    /// A Capture Summon observes current mutable state, which is the whole
    /// point of asking for one — so there is no authored way to substitute a
    /// previous observation for it. `reuse` is refused as a command-only
    /// field, so every Activation of a Capture Summon performs a fresh
    /// observation by construction rather than by a runtime rule.
    #[test]
    fn a_capture_summon_has_no_authored_way_to_reuse_an_earlier_observation() {
        assert_eq!(
            kindless_kind_of(concat!(
                "capture = { source = \"results/\" }\n",
                "slots.s = { kind = \"tree\" }\n",
                "reuse = \"exact\"\n"
            )),
            DefinitionErrorKind::CommandFieldOnBoundarySummon
        );
        let parsed = kindless_summon(concat!(
            "capture = { source = \"results/\" }\n",
            "slots.s = { kind = \"tree\" }\n"
        ))
        .expect("a Capture Summon is admitted");
        assert_eq!(
            parsed.reuse, None,
            "no authored reuse, and no settled default that could elide an observation"
        );
    }

    /// The initial Publish surface is safe/create-only, and there is no
    /// authored `mode` while `safe` is the only executable one: a document
    /// that is known in advance to be unexecutable is refused rather than
    /// accepted and disappointed later.
    #[test]
    fn publish_admits_no_authored_mode_key() {
        assert!(matches!(
            kindless_kind_of(
                "publish = { from = \"a.b\", destination = \"dist/\", mode = \"safe\" }\n"
            ),
            DefinitionErrorKind::UnknownKey(_)
        ));
        assert!(matches!(
            kindless_kind_of(
                "publish = { from = \"a.b\", destination = \"dist/\", mode = \"force\" }\n"
            ),
            DefinitionErrorKind::UnknownKey(_)
        ));
    }

    /// Publish is a dataflow sink: it consumes one immutable value and
    /// produces none, so any declared slot is an authored value edge that
    /// could never be satisfied.
    #[test]
    fn a_publish_summon_declares_no_value_slots() {
        let parsed =
            kindless_summon("publish = { from = \"build.artifacts\", destination = \"dist/\" }\n")
                .expect("a Publish Summon declaring only Publish keys is admitted");
        let boundary = parsed
            .boundary()
            .expect("the `publish` key declares a boundary transition");
        assert_eq!(
            boundary.capture(),
            None,
            "a Publish is not also the other direction"
        );
        let publish = boundary
            .publish()
            .expect("the `publish` key selects a Publish boundary Summon");
        assert_eq!(publish.from.to_string(), "build.artifacts");
        assert_eq!(publish.destination.to_authored(), "dist/");
        assert!(parsed.slots.is_empty());

        assert_eq!(
            kindless_kind_of(concat!(
                "publish = { from = \"build.artifacts\", destination = \"dist/\" }\n",
                "slots.published = { kind = \"tree\" }\n"
            )),
            DefinitionErrorKind::PublishHasSlots
        );
    }

    #[test]
    fn a_summon_declaring_only_a_command_takes_every_settled_default() {
        let parsed = summon("").unwrap();
        assert_eq!(parsed.command, vec!["true".to_owned()]);
        assert_eq!(parsed.reuse, None);
        assert_eq!(parsed.ambiguous_retry, None);
        assert_eq!(
            parsed.runtime, None,
            "an unselected Runtime is the Ritual default, resolved during graph validation"
        );
        assert_eq!(parsed.timeout, None);
        assert!(parsed.inputs.is_empty());
        assert!(parsed.bindings.is_empty());
        assert!(parsed.slots.is_empty());
        assert_eq!(parsed.policy, None);
        assert!(parsed.after.is_empty());
    }

    #[test]
    fn ordering_only_predecessors_are_declared_by_the_consumer() {
        let parsed = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"first\"]\n",
            "[ritual.summon.first]\n",
            "command = [\"true\"]\n",
            "[ritual.summon.second]\n",
            "command = [\"true\"]\n",
            "after = [\"first\"]\n"
        ))
        .unwrap();
        assert_eq!(parsed.summons[&name("second")].after, vec![name("first")]);
        assert!(
            parsed.summons[&name("first")].after.is_empty(),
            "the producer states nothing about ordering"
        );
    }

    #[test]
    fn the_command_is_a_required_non_empty_argv_of_strings() {
        let missing = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "reuse = \"never\"\n"
        ))
        .err()
        .unwrap();
        assert_eq!(missing.location(), "ritual.summon.only");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingSummonKind);

        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = []\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::EmptyList
        );

        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [1]\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
    }

    #[test]
    fn closed_vocabularies_reject_unknown_spellings() {
        assert_eq!(
            kind_of("reuse = \"always\"\n"),
            DefinitionErrorKind::UnknownValue {
                value: "always".to_owned(),
                expected: "\"never\", \"exact\"",
            }
        );
        assert_eq!(
            kind_of("binding = [{ kind = \"delete\", path = \"/x\" }]\n"),
            DefinitionErrorKind::UnknownValue {
                value: "delete".to_owned(),
                expected: "\"read\", \"edit\", \"create\", \"scratch\"",
            }
        );
        assert_eq!(
            kind_of("slots.a = { path = \"/x\", kind = \"stream\" }\n"),
            DefinitionErrorKind::UnknownValue {
                value: "stream".to_owned(),
                expected: "\"file\", \"tree\", \"collection\"",
            }
        );
        assert_eq!(
            kind_of("input = [{ from = \"p.s\", target = \"/x\", access = \"write\" }]\n"),
            DefinitionErrorKind::UnknownValue {
                value: "write".to_owned(),
                expected: "\"read\"",
            }
        );
    }

    #[test]
    fn every_binding_kind_and_scope_is_accepted() {
        let parsed = summon(concat!(
            "binding = [\n",
            "  { kind = \"read\",    path = \"/config/sources.lock\" },\n",
            "  { kind = \"edit\",    path = \"/workspace/generated/\" },\n",
            "  { kind = \"create\",  path = \"/dist/\" },\n",
            "  { kind = \"scratch\", path = \"/scratch/\" },\n",
            "]\n"
        ))
        .unwrap();
        assert_eq!(
            parsed
                .bindings
                .iter()
                .map(|binding| binding.kind)
                .collect::<Vec<_>>(),
            vec![
                BindingKind::Read,
                BindingKind::Edit,
                BindingKind::Create,
                BindingKind::Scratch,
            ]
        );

        assert_eq!(
            kind_of("binding = [{ kind = \"read\" }]\n"),
            DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            kind_of("binding = [{ kind = \"read\", path = \"/x\", mode = 1 }]\n"),
            DefinitionErrorKind::UnknownKey("mode".to_owned())
        );
        assert_eq!(
            kind_of("binding = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "integer",
            }
        );
        assert_eq!(
            kind_of("binding = [{ kind = \"read\", path = \"relative\" }]\n"),
            DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative)
        );
    }

    /// A Runtime is declared once at Ritual scope, named, and selected by
    /// name. The selection is a reference and nothing more: it never restates,
    /// narrows, or extends what the definition declares.
    #[test]
    fn a_ritual_declares_named_runtimes_that_summons_select_by_name() {
        let parsed = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"offline\"\n",
            "[ritual.runtime.offline]\n",
            "[ritual.runtime.agent]\n",
            "capabilities = [\"network\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "runtime = \"agent\"\n"
        ))
        .unwrap();
        assert_eq!(parsed.default_runtime, Some(name("offline")));
        assert_eq!(
            parsed.runtimes[&name("offline")],
            RuntimeDefinition::default(),
            "a Runtime declaring nothing grants nothing"
        );
        assert_eq!(
            parsed.runtimes[&name("agent")].capabilities,
            vec![Capability::Network]
        );
        assert_eq!(parsed.summons[&name("only")].runtime, Some(name("agent")));

        // The definition surface is closed, and the reference is a name.
        let unknown_key = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "cpu = 4\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n"
        ))
        .err()
        .unwrap();
        assert_eq!(unknown_key.location(), "ritual.runtime.local.cpu");
        assert_eq!(
            unknown_key.kind(),
            &DefinitionErrorKind::UnknownKey("cpu".to_owned())
        );
        assert_eq!(
            kind_of("runtime = { capabilities = [] }\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "table",
            },
            "the retired inline per-Summon runtime table is no longer a value the surface accepts"
        );
        assert_eq!(
            kind_of("runtime = \"a b\"\n"),
            DefinitionErrorKind::InvalidName(NameError::Whitespace)
        );
    }

    /// §2.1: the two members of the retired per-Summon `runtime` table
    /// separate by nature. `timeout` is one attempt's ceiling and stays on the
    /// Summon; `capabilities` describe the reusable environment and may be
    /// declared only on the Runtime.
    #[test]
    fn timeout_stays_on_the_summon_and_capabilities_may_not_be_declared_there() {
        assert_eq!(
            summon("timeout = \"15m\"\n").unwrap().timeout,
            Some(AuthoredDuration::parse("15m").unwrap()),
            "the authored ceiling is interpreted at parse time, never at execution time"
        );

        // The grammar is enforced here rather than left to an executor, and the
        // rejection is located at the authored key that failed.
        assert_eq!(
            kind_of("timeout = \"15\"\n"),
            DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::MissingUnit)
        );
        assert_eq!(
            kind_of("timeout = \"15d\"\n"),
            DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::UnknownUnit("d".to_owned()))
        );
        assert_eq!(
            kind_of("timeout = \"0s\"\n"),
            DefinitionErrorKind::InvalidTimeout(AuthoredDurationError::ZeroCount)
        );
        assert_eq!(
            kind_of("timeout = 15\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );

        // Authority has exactly one home, and declaring it in a second place is
        // refused as that rather than as an anonymous unknown key.
        let misplaced = summon("capabilities = [\"network\"]\n").err().unwrap();
        assert_eq!(misplaced.location(), "ritual.summon.only.capabilities");
        assert_eq!(misplaced.kind(), &DefinitionErrorKind::CapabilitiesOnSummon);
    }

    /// The V1 capability set is exactly `{ network }`. A closed vocabulary is
    /// what makes the `ambiguous_retry` default derivable at all, so an
    /// unrecognized spelling is a located rejection naming the accepted set
    /// rather than an inert declaration nothing can classify.
    #[test]
    fn the_capability_vocabulary_is_closed_at_exactly_network() {
        fn runtime(capabilities: &str) -> std::result::Result<Ritual, DefinitionError> {
            bare_ritual(&format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "default-runtime = \"env\"\n",
                    "[ritual.runtime.env]\n",
                    "capabilities = {}\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                capabilities
            ))
        }

        assert_eq!(
            runtime("[\"network\"]").unwrap().runtimes[&name("env")].capabilities,
            vec![Capability::Network]
        );
        assert!(
            runtime("[]").unwrap().runtimes[&name("env")]
                .capabilities
                .is_empty(),
            "an explicitly empty capability list grants nothing"
        );

        for spelling in ["clock", "gpu", "Network", "network "] {
            let rejected = runtime(&format!("[\"{spelling}\"]")).err().unwrap();
            assert_eq!(
                (spelling, rejected.location()),
                (spelling, "ritual.runtime.env.capabilities[0]"),
                "the rejection names the entry that failed, not the whole table"
            );
            assert_eq!(
                (spelling, rejected.kind()),
                (
                    spelling,
                    &DefinitionErrorKind::UnknownValue {
                        value: spelling.to_owned(),
                        expected: "\"network\"",
                    }
                ),
                "the diagnostic enumerates the accepted set"
            );
        }

        assert_eq!(
            runtime("[\"network\", 1]").err().unwrap().kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
        assert_eq!(Capability::Network.to_string(), "network");
    }

    /// A Runtime's `secrets` list names requirements and delivery adapters and
    /// nothing else. There is exactly one V1 grammar for each of the two
    /// adapters `docs/runtime-environment-and-secret-semantics.md` §8 names, and
    /// no key at all through which a secret value could be authored — the
    /// closed surface refuses every key it does not name, so a `value` key is a
    /// located rejection rather than a leak.
    #[test]
    fn a_runtime_declares_secret_requirements_by_reference_and_delivery_adapter() {
        fn runtime(secrets: &str) -> std::result::Result<Ritual, DefinitionError> {
            bare_ritual(&format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "default-runtime = \"agent\"\n",
                    "[ritual.runtime.agent]\n",
                    "{}",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                secrets
            ))
        }

        let declared = runtime(concat!(
            "secrets = [\n",
            "  { ref = \"agent-api\", env = \"OPENAI_API_KEY\" },\n",
            "  { ref = \"github\", file = \"github-token\" },\n",
            "]\n"
        ))
        .expect("both V1 adapters are authorable");
        let definition = &declared.runtimes[&name("agent")];
        assert_eq!(
            definition.secrets,
            vec![
                SecretRequirement {
                    reference: name("agent-api"),
                    delivery: SecretDelivery::Environment(
                        EnvironmentVariableName::new("OPENAI_API_KEY").unwrap()
                    ),
                },
                SecretRequirement {
                    reference: name("github"),
                    delivery: SecretDelivery::File(SecretFileName::new("github-token").unwrap()),
                },
            ]
        );
        assert!(definition.requires_secrets());
        assert_eq!(
            definition.secret(&name("github")).map(|r| &r.delivery),
            Some(&SecretDelivery::File(
                SecretFileName::new("github-token").unwrap()
            ))
        );
        assert_eq!(
            definition.secret(&name("never-declared")),
            None,
            "an undeclared reference has no requirement to resolve"
        );

        let bare = runtime("capabilities = []\n").unwrap();
        assert!(bare.runtimes[&name("agent")].secrets.is_empty());
        assert!(!bare.runtimes[&name("agent")].requires_secrets());
        assert!(
            runtime("secrets = []\n").unwrap().runtimes[&name("agent")]
                .secrets
                .is_empty(),
            "an explicitly empty requirement list requires nothing"
        );
    }

    /// A Runtime with no `source` keeps meaning today's bootstrap/host
    /// realization: the field is absent, not a distinguished "bootstrap"
    /// variant.
    #[test]
    fn a_runtime_with_no_source_declares_none() {
        let declared = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"local\"\n",
            "[ritual.runtime.local]\n",
            "capabilities = []\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .unwrap();
        assert_eq!(declared.runtimes[&name("local")].source, None);
    }

    /// The one V1 tag, `oci`, parses into the reference the Runtime declares.
    #[test]
    fn a_runtime_declares_an_oci_source() {
        fn runtime(source: &str) -> std::result::Result<Ritual, DefinitionError> {
            bare_ritual(&format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "default-runtime = \"agent\"\n",
                    "[ritual.runtime.agent]\n",
                    "{}",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                source
            ))
        }

        let declared =
            runtime("source = { oci = \"example.test/base:v1\" }\n").expect("a valid reference");
        let source = declared.runtimes[&name("agent")]
            .source
            .as_ref()
            .expect("the source was declared");
        // Stated as an equality against the reference the author wrote,
        // rather than by destructuring: the claim is that the parse produced
        // exactly this value under exactly this tag, and a comparison says so
        // without an arm for the tag the fixture did not author.
        let reference = OciReference::parse("example.test/base:v1").expect("the fixture parses");
        assert_eq!(
            source,
            &RuntimeSource::Oci(OciRuntimeSource::new(reference.clone()))
        );
        assert_eq!(reference.repository(), "example.test/base");
        assert_eq!(
            reference.tag().map(crate::runtime_source::OciTag::as_str),
            Some("v1")
        );
        assert_eq!(
            reference.immutability(),
            crate::runtime_source::OciImmutability::Mutable
        );
    }

    /// A malformed OCI reference is a located rejection naming the exact key,
    /// never a silently accepted string.
    #[test]
    fn a_malformed_oci_reference_is_a_located_rejection() {
        let rejected = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { oci = \"\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .err()
        .unwrap();
        assert_eq!(rejected.location(), "ritual.runtime.agent.source.oci");
        assert_eq!(
            rejected.kind(),
            &DefinitionErrorKind::InvalidOciReference(
                crate::runtime_source::OciReferenceError::Empty
            )
        );
    }

    /// The `source` table is a closed tagged union: `oci` and `nix` are both
    /// admitted, exactly one at a time, and a tag that is neither — or none at
    /// all — is a located rejection rather than a silently ignored key.
    #[test]
    fn the_source_table_admits_exactly_one_known_provider_tag() {
        let missing = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = {}\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .err()
        .unwrap();
        assert_eq!(missing.location(), "ritual.runtime.agent.source");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        let nix = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { nix = \"./runtime#offline\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect("Nix is the second source tag");
        assert_eq!(
            nix.runtimes[&name("agent")].source.as_ref(),
            Some(&RuntimeSource::Nix(
                NixRuntimeSource::parse("./runtime#offline").expect("the fixture parses")
            )),
            "the authored tag decides the variant, and the installable is preserved exactly"
        );

        let conflicting = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { oci = \"example.test/base:v1\", nix = \"./runtime#offline\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("one Runtime has one provider source");
        assert_eq!(conflicting.location(), "ritual.runtime.agent.source");
        assert_eq!(
            conflicting.kind(),
            &DefinitionErrorKind::ConflictingRuntimeSources,
            "which provider realizes a Runtime is not decided by authored order"
        );

        let malformed = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { nix = \"--impure\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("an option is not an installable");
        assert_eq!(malformed.location(), "ritual.runtime.agent.source.nix");
        assert_eq!(
            malformed.kind(),
            &DefinitionErrorKind::InvalidNixInstallable(
                crate::runtime_source::NixInstallableError::OptionLike
            )
        );

        let unknown = bare_ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "default-runtime = \"agent\"\n",
            "[ritual.runtime.agent]\n",
            "source = { rpm = \"package\" }\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
        ))
        .expect_err("unknown provider tags stay closed");
        assert_eq!(unknown.location(), "ritual.runtime.agent.source.rpm");
        assert_eq!(
            unknown.kind(),
            &DefinitionErrorKind::UnknownKey("rpm".to_owned()),
            "a third tag is the unknown key it is, not a missing 'oci'"
        );
    }

    /// Every way a secret requirement can fail to name one credential and one
    /// destination, each rejected at the authored entry that failed.
    #[test]
    fn a_secret_requirement_names_one_credential_and_exactly_one_destination() {
        fn rejection(entry: &str) -> DefinitionError {
            bare_ritual(&format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "default-runtime = \"agent\"\n",
                    "[ritual.runtime.agent]\n",
                    "secrets = [{}]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n"
                ),
                entry
            ))
            .expect_err("this entry is not a secret requirement")
        }

        assert_eq!(
            rejection("{ ref = \"a\", env = \"K\", file = \"k\" }").kind(),
            &DefinitionErrorKind::ConflictingSecretDelivery
        );
        assert_eq!(
            rejection("{ ref = \"a\" }").kind(),
            &DefinitionErrorKind::MissingSecretDelivery
        );
        assert_eq!(
            rejection("{ env = \"K\" }").kind(),
            &DefinitionErrorKind::MissingKey,
            "a delivery with no credential names nothing to resolve"
        );

        let malformed_variable = rejection("{ ref = \"a\", env = \"2KEY\" }");
        assert_eq!(
            malformed_variable.location(),
            "ritual.runtime.agent.secrets[0].env"
        );
        assert_eq!(
            malformed_variable.kind(),
            &DefinitionErrorKind::InvalidEnvironmentVariableName(
                EnvironmentVariableNameError::LeadingDigit
            )
        );

        // The file adapter names a file, not a placement: §8.0 makes placement
        // a law, and an authored path would let a document defeat it.
        let escaping = rejection("{ ref = \"a\", file = \"../../etc/shadow\" }");
        assert_eq!(escaping.location(), "ritual.runtime.agent.secrets[0].file");
        assert_eq!(
            escaping.kind(),
            &DefinitionErrorKind::InvalidSecretFileName(SecretFileNameError::Separator)
        );

        // A value has no authored home at all. This is the structural claim
        // that a secret never reaches a document, a normalized record, or an
        // identity: it is refused as an unknown key on a closed surface.
        assert_eq!(
            rejection("{ ref = \"a\", env = \"K\", value = \"hunter2\" }").kind(),
            &DefinitionErrorKind::UnknownKey("value".to_owned())
        );

        // Two requirements sharing a reference, or two deliveries landing on
        // one destination, would make which credential arrives where depend on
        // authored order.
        assert_eq!(
            rejection("{ ref = \"a\", env = \"K\" }, { ref = \"a\", env = \"J\" }").kind(),
            &DefinitionErrorKind::DuplicateSecretReference(name("a"))
        );
        assert_eq!(
            rejection("{ ref = \"a\", env = \"K\" }, { ref = \"b\", env = \"K\" }").kind(),
            &DefinitionErrorKind::DuplicateSecretDeliveryTarget("K".to_owned())
        );
        assert_eq!(
            rejection("{ ref = \"a\", file = \"k\" }, { ref = \"b\", file = \"k\" }").kind(),
            &DefinitionErrorKind::DuplicateSecretDeliveryTarget("k".to_owned())
        );
        // One name is two destinations when the adapters differ, so this pair
        // is admissible rather than a collision.
        assert!(
            bare_ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "default-runtime = \"agent\"\n",
                "[ritual.runtime.agent]\n",
                "secrets = [{ ref = \"a\", env = \"K\" }, { ref = \"b\", file = \"K\" }]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n"
            ))
            .is_ok(),
            "an environment variable and a file of one name are two destinations"
        );
    }

    /// A file-delivered secret's companion path variable is a destination like
    /// any other, and the canonicalization that names it is deliberately
    /// lossy: `model-prod` and `model_prod` are two references and one
    /// variable. So the destination a payload actually receives is checked,
    /// not merely the destination the author wrote — otherwise one variable
    /// would carry two credentials' paths, and which one landed there would
    /// depend on authored order.
    #[test]
    fn a_file_delivered_secret_claims_its_companion_path_variable() {
        let colliding = agent_runtime(concat!(
            "secrets = [{ ref = \"model-prod\", file = \"a\" }, ",
            "{ ref = \"model_prod\", file = \"b\" }]"
        ))
        .expect_err("two references canonicalize to one companion variable");
        assert_eq!(colliding.location(), "ritual.runtime.agent.secrets");
        assert_eq!(
            colliding.kind(),
            &DefinitionErrorKind::DuplicateSecretDeliveryTarget(
                "GIWRI_SECRET_FILE_MODEL_PROD".to_owned()
            ),
            "two authored file names are still one environment destination"
        );

        // The companion is engine-named rather than authored, so an authored
        // `env` key of that name is the same collision seen from the other
        // side: the payload would receive a path where the author declared a
        // value.
        let authored = agent_runtime(concat!(
            "env = { GIWRI_SECRET_FILE_GITHUB = \"/tmp/decoy\" }\n",
            "secrets = [{ ref = \"github\", file = \"token\" }]"
        ))
        .expect_err("the companion variable is already an authored destination");
        assert_eq!(
            authored.kind(),
            &DefinitionErrorKind::DuplicateSecretDeliveryTarget(
                "GIWRI_SECRET_FILE_GITHUB".to_owned()
            )
        );

        // An env-delivered secret claims a variable the same way, and the
        // adapters differing does not make the one variable two destinations.
        let delivered = agent_runtime(concat!(
            "secrets = [{ ref = \"a\", env = \"GIWRI_SECRET_FILE_GITHUB\" }, ",
            "{ ref = \"github\", file = \"token\" }]"
        ))
        .expect_err("an env delivery already claims that variable");
        assert_eq!(
            delivered.kind(),
            &DefinitionErrorKind::DuplicateSecretDeliveryTarget(
                "GIWRI_SECRET_FILE_GITHUB".to_owned()
            )
        );

        // References that canonicalize apart, beside an unrelated authored
        // environment, remain admissible: the rule refuses collisions, not
        // file delivery.
        let accepted = agent_runtime(concat!(
            "env = { RUST_LOG = \"info\" }\n",
            "secrets = [{ ref = \"model-prod\", file = \"a\" }, ",
            "{ ref = \"model-stage\", file = \"b\" }]"
        ))
        .expect("distinct companion variables are distinct destinations");
        assert_eq!(accepted.runtimes[&name("agent")].secrets.len(), 2);
    }

    /// `Capability` says what authority was granted, never what the process
    /// did with it. Classification is therefore the whole of the M2 effect
    /// surface: two values, and every declarable capability mapped onto one.
    #[test]
    fn every_capability_is_classified_by_whether_it_can_reach_external_reality() {
        assert_eq!(Capability::Network.class(), CapabilityClass::EffectCapable);
        for capability in Capability::ALL {
            assert_eq!(
                (capability, capability.class()),
                (capability, CapabilityClass::EffectCapable),
                "every V1 capability is classified, with no unclassified fallthrough"
            );
        }
        assert_ne!(CapabilityClass::EffectCapable, CapabilityClass::Inert);
        assert!(format!("{:?}", CapabilityClass::Inert).contains("Inert"));
    }

    /// The closed `ambiguous_retry` pair, and the distinction that survives
    /// parsing: an omitted field is not an explicitly authored one, because
    /// AR-03/AR-04 provenance must be able to say a declaration was explicit.
    #[test]
    fn ambiguous_retry_is_a_closed_pair_and_omission_is_not_declaration() {
        assert_eq!(
            summon("ambiguous_retry = \"safe\"\n")
                .unwrap()
                .ambiguous_retry,
            Some(AmbiguousRetry::Safe)
        );
        assert_eq!(
            summon("ambiguous_retry = \"unsafe\"\n")
                .unwrap()
                .ambiguous_retry,
            Some(AmbiguousRetry::Unsafe)
        );
        assert_eq!(summon("").unwrap().ambiguous_retry, None);

        assert_eq!(
            kind_of("ambiguous_retry = \"maybe\"\n"),
            DefinitionErrorKind::UnknownValue {
                value: "maybe".to_owned(),
                expected: "\"safe\", \"unsafe\"",
            }
        );
        assert_eq!(
            kind_of("ambiguous_retry = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
        assert_eq!(AmbiguousRetry::Safe.keyword(), "safe");
        assert_eq!(AmbiguousRetry::Unsafe.keyword(), "unsafe");
    }

    /// AR-INV-05 and AR-INV-06, over the one function that derives the
    /// effective policy: authority decides the default, and an explicit
    /// declaration wins in both directions.
    ///
    /// Moving capabilities onto the Runtime moved where the derivation looks,
    /// not what it is, so the union it takes is stated here over an already
    /// resolved definition. That the resolution itself picks the right
    /// definition — explicit selection or Ritual default — is
    /// `graph_structural`'s and `elaborated_graph`'s to prove.
    #[test]
    fn the_effective_ambiguous_retry_follows_declared_authority_unless_overridden() {
        let inert = "binding = [{ kind = \"create\", path = \"/dist/\" }]\n";
        let offline = RuntimeDefinition::default();
        let networked = RuntimeDefinition {
            capabilities: vec![Capability::Network],
            env: BTreeMap::new(),
            secrets: Vec::new(),
            source: None,
        };

        for (body, runtime, authority, expected) in [
            ("", &offline, false, AmbiguousRetry::Safe),
            (inert, &offline, false, AmbiguousRetry::Safe),
            ("timeout = \"5m\"\n", &offline, false, AmbiguousRetry::Safe),
            ("", &networked, true, AmbiguousRetry::Unsafe),
            (inert, &networked, true, AmbiguousRetry::Unsafe),
        ] {
            let parsed = summon(body).unwrap();
            assert_eq!(
                (body, parsed.has_external_effect_authority(runtime)),
                (body, authority)
            );
            assert_eq!(
                (body, parsed.effective_ambiguous_retry(runtime)),
                (body, expected)
            );
        }

        assert_eq!(
            summon("ambiguous_retry = \"safe\"\n")
                .unwrap()
                .effective_ambiguous_retry(&networked),
            AmbiguousRetry::Safe,
            "an explicit safe override wins over Runtime-granted authority"
        );
        let overridden_unsafe = summon("ambiguous_retry = \"unsafe\"\n").unwrap();
        assert!(!overridden_unsafe.has_external_effect_authority(&offline));
        assert_eq!(
            overridden_unsafe.effective_ambiguous_retry(&offline),
            AmbiguousRetry::Unsafe
        );
        assert_eq!(
            overridden_unsafe.effective_ambiguous_retry(&networked),
            AmbiguousRetry::Unsafe
        );
        assert!(!offline.grants_external_effect());
        assert!(networked.grants_external_effect());
    }

    /// An authored environment name is a name, not arbitrary text. The
    /// process-environment layer hands what it composes to `Command::env`,
    /// which does not reject a key holding `=`: `env("A=B", "c")` produces the
    /// envp entry `A=B=c`, an OS-level variable named `A`. A key of the form
    /// `<REAL_NAME>=<anything>` therefore collides at the layer the payload
    /// actually reads with a variable GIWRI itself named, while remaining
    /// textually distinct from it — so the duplicate-destination checks, which
    /// compare authored names, never see the collision. Refusing the name here
    /// is what keeps composition's stated determinism true at the OS-observable
    /// layer, and `EnvironmentVariableName` is the one place that decides what a
    /// portable name is.
    #[test]
    fn an_authored_environment_name_is_a_portable_name() {
        let ordinary = agent_runtime("env = { PATH = \"/bin\", RUST_LOG = \"debug\" }")
            .expect("ordinary names are what the accepted set is for");
        assert_eq!(
            ordinary.runtimes[&name("agent")].env["PATH"].as_str(),
            "/bin"
        );

        for authored in [
            "env = { \"GIWRI_SECRET_FILE_GITHUB=/tmp/decoy\" = \"value\" }",
            "env = { \"\" = \"value\" }",
            "env = { \"HAS SPACE\" = \"value\" }",
            "env = { \"1LEADING\" = \"value\" }",
        ] {
            let refused = agent_runtime(authored)
                .expect_err("a name outside the portable set is not an environment name");
            // Bound rather than called inside the assertion's message: an
            // expression there runs only when the assertion fails, which the
            // function-coverage gate reads as code no test executes.
            let kind = refused.kind().clone();
            assert!(
                matches!(kind, DefinitionErrorKind::InvalidEnvironmentVariableName(_)),
                "{authored}: {kind:?}"
            );
        }
    }

    /// The collision the refusal above forecloses, stated from the secret side:
    /// a crafted key is not textually equal to the companion variable, so the
    /// claimed-destination check cannot see it, and only the name rule can.
    #[test]
    fn a_crafted_environment_name_cannot_shadow_the_companion_variable() {
        let refused = agent_runtime(concat!(
            "env = { \"GIWRI_SECRET_FILE_GITHUB=/tmp/decoy\" = \"value\" }\n",
            "secrets = [{ ref = \"github\", file = \"token\" }]"
        ))
        .expect_err("the crafted key is refused as a name before it can shadow anything");
        assert!(matches!(
            refused.kind(),
            DefinitionErrorKind::InvalidEnvironmentVariableName(_)
        ));
    }

    #[test]
    fn an_input_entry_declares_exactly_one_source_class() {
        let parsed = summon(concat!(
            "input = [\n",
            "  { from = \"build.artifacts\", target = \"/dist/\", access = \"read\" },\n",
            "  { evidence-from = \"build.workspace\", target = \"/evidence/\", access = \"read\" },\n",
            "]\n"
        ))
        .unwrap();
        assert_eq!(
            parsed.inputs[0].source,
            InputSource::Resolution(SlotRef::parse("build.artifacts").unwrap())
        );
        assert_eq!(parsed.inputs[0].source.slot_ref().slot, name("artifacts"));
        assert!(parsed.inputs[1].source.is_evidence());
        assert_eq!(parsed.inputs[1].source.slot_ref().producer, name("build"));

        assert_eq!(
            kind_of(concat!(
                "input = [{ from = \"a.b\", evidence-from = \"a.b\",",
                " target = \"/x\", access = \"read\" }]\n"
            )),
            DefinitionErrorKind::ConflictingInputSource
        );
        assert_eq!(
            kind_of("input = [{ target = \"/x\", access = \"read\" }]\n"),
            DefinitionErrorKind::MissingInputSource
        );
        assert_eq!(
            kind_of("input = [{ from = \"artifacts\", target = \"/x\", access = \"read\" }]\n"),
            DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator)
        );
        assert_eq!(
            kind_of("input = [{ from = \"a.b\", access = \"read\" }]\n"),
            DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            kind_of("input = [{ from = \"a.b\", target = \"/x\", access = \"read\", n = 1 }]\n"),
            DefinitionErrorKind::UnknownKey("n".to_owned())
        );
        assert_eq!(
            kind_of("input = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "integer",
            }
        );
    }

    #[test]
    fn a_summon_slot_requires_its_observation_adapter() {
        let parsed =
            summon("slots.report = { path = \"/report.json\", kind = \"file\" }\n").unwrap();
        assert_eq!(
            parsed.slots[&name("report")],
            SummonSlot {
                path: Some(ViewPath::new("/report.json").unwrap()),
                kind: SlotKind::File,
            }
        );

        assert_eq!(
            kind_of("slots.report = { kind = \"file\" }\n"),
            DefinitionErrorKind::MissingCommandSlotPath(name("report"))
        );
        assert_eq!(
            kind_of("slots.report = { path = \"/report.json\" }\n"),
            DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            kind_of("slots.report = { path = \"/r\", kind = \"file\", adapter = 1 }\n"),
            DefinitionErrorKind::UnknownKey("adapter".to_owned())
        );
        assert_eq!(
            kind_of("slots.\"a.b\" = { path = \"/r\", kind = \"file\" }\n"),
            DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
        );
        assert_eq!(
            kind_of("slots = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
    }

    #[test]
    fn output_policy_maps_the_closed_disposition_vocabulary() {
        let parsed = summon(concat!(
            "policy.resolved         = [\"report\"]\n",
            "policy.execution_failed = []\n",
            "policy.contract_failed  = [\"diagnose\"]\n",
            "policy.input_conflicted = [\"reconcile\"]\n",
            "policy.abandoned        = [\"audit\"]\n",
            "policy.skipped          = [\"audit\"]\n",
            "policy.publish_ambiguous = [\"audit\"]\n"
        ))
        .unwrap()
        .policy
        .unwrap();
        assert_eq!(
            parsed.successors[&Disposition::Resolved],
            vec![name("report")]
        );
        assert_eq!(
            parsed.successors[&Disposition::InputConflicted],
            vec![name("reconcile")]
        );
        assert!(
            parsed.successors[&Disposition::ExecutionFailed].is_empty(),
            "an explicitly empty class activates nothing"
        );
        assert_eq!(parsed.successors.len(), 7);

        assert_eq!(
            kind_of("policy.retried = [\"x\"]\n"),
            DefinitionErrorKind::UnknownKey("retried".to_owned())
        );
        assert_eq!(
            kind_of("policy.resolved = \"report\"\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "an array",
                found: "string",
            }
        );
        assert_eq!(
            kind_of("policy.resolved = [\"a b\"]\n"),
            DefinitionErrorKind::InvalidName(NameError::Whitespace)
        );
        assert_eq!(
            kind_of("policy = 1\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
    }

    #[test]
    fn unknown_summon_keys_are_rejected() {
        assert_eq!(
            kind_of("outputs = []\n"),
            DefinitionErrorKind::UnknownKey("outputs".to_owned())
        );
        assert_eq!(
            kind_of("after = [1]\n"),
            DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
    }

    #[test]
    fn an_expansion_site_declares_its_template_collection_key_and_item() {
        let parsed = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "[ritual.expansion.runs]\n",
            "template = \"only\"\n",
            "collection = \"only.scenarios\"\n",
            "key = \"scenario_id\"\n",
            "item = { target = \"/scenario.json\", access = \"read\" }\n"
        ))
        .unwrap();
        assert_eq!(
            parsed.expansions[&name("runs")],
            Expansion {
                template: name("only"),
                collection: SlotRef::parse("only.scenarios").unwrap(),
                key: name("scenario_id"),
                item: ItemBinding {
                    target: ViewPath::new("/scenario.json").unwrap(),
                    access: AccessMode::Read,
                },
            }
        );
    }

    #[test]
    fn expansion_sites_reject_missing_and_unknown_keys() {
        fn expansion(body: &str) -> DefinitionErrorKind {
            let text = format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "[ritual.expansion.runs]\n",
                    "{}"
                ),
                body
            );
            ritual(&text).err().unwrap().kind().clone()
        }

        assert_eq!(expansion(""), DefinitionErrorKind::MissingKey);
        assert_eq!(
            expansion(concat!(
                "template = \"only\"\n",
                "collection = \"only.s\"\n",
                "key = \"k\"\n",
                "item = { target = \"/i\", access = \"read\" }\n",
                "mode = \"eager\"\n"
            )),
            DefinitionErrorKind::UnknownKey("mode".to_owned())
        );
        assert_eq!(
            expansion(concat!(
                "template = \"only\"\n",
                "collection = \"only.s\"\n",
                "key = \"k\"\n",
                "item = { target = \"/i\", access = \"read\", copy = true }\n"
            )),
            DefinitionErrorKind::UnknownKey("copy".to_owned())
        );
        assert_eq!(
            expansion(concat!(
                "template = \"only\"\n",
                "collection = \"only.s\"\n",
                "key = \"k\"\n",
                "item = { access = \"read\" }\n"
            )),
            DefinitionErrorKind::MissingKey
        );
    }

    #[test]
    fn a_gather_names_engine_produced_population_slots() {
        fn gather(body: &str) -> std::result::Result<Ritual, DefinitionError> {
            let text = format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "[ritual.gather.results]\n",
                    "{}"
                ),
                body
            );
            ritual(&text)
        }

        let parsed = gather(concat!(
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\" }\n"
        ))
        .unwrap();
        let declared = &parsed.gathers[&name("results")];
        assert_eq!(declared.expansion, name("runs"));
        assert_eq!(declared.member_slot, name("result"));
        assert_eq!(
            declared.slots[&name("population")],
            GatherSlot {
                kind: SlotKind::Collection
            }
        );

        assert_eq!(
            gather(concat!(
                "expansion = \"runs\"\n",
                "member-slot = \"result\"\n",
                "slots.population = { kind = \"collection\", path = \"/p.json\" }\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::UnexpectedSlotPath
        );
        assert_eq!(
            gather("expansion = \"runs\"\n").err().unwrap().kind(),
            &DefinitionErrorKind::MissingKey
        );
        assert_eq!(
            gather(concat!(
                "expansion = \"runs\"\n",
                "member-slot = \"result\"\n",
                "slots.population = { kind = \"collection\" }\n",
                "complete = true\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::UnknownKey("complete".to_owned())
        );
        assert_eq!(
            gather(concat!(
                "expansion = \"runs\"\n",
                "member-slot = \"result\"\n",
                "slots.\"a b\" = { kind = \"collection\" }\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::InvalidName(NameError::Whitespace)
        );
    }

    /// The V0.0.1 authored Gather surface accepts exactly one slot, named
    /// `population`, of kind `collection`; see
    /// `docs/gather-projection-and-materialization-semantics.md` "V0.0.1
    /// authored Gather surface".
    #[test]
    fn gather_slots_are_constrained_to_the_v0_0_1_population_shape() {
        fn gather(body: &str) -> std::result::Result<Ritual, DefinitionError> {
            let text = format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "[ritual.gather.results]\n",
                    "{}"
                ),
                body
            );
            ritual(&text)
        }

        let undefined_slot = gather(concat!(
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.extra = { kind = \"collection\" }\n"
        ))
        .err()
        .unwrap();
        assert_eq!(
            undefined_slot.location(),
            "ritual.gather.results.slots.extra"
        );
        assert_eq!(
            undefined_slot.kind(),
            &DefinitionErrorKind::UndefinedGatherSlot(name("extra"))
        );

        for kind in ["file", "tree"] {
            let undefined_kind = gather(&format!(
                "expansion = \"runs\"\nmember-slot = \"result\"\nslots.population = {{ kind = \"{kind}\" }}\n"
            ))
            .err()
            .unwrap();
            assert_eq!(
                undefined_kind.location(),
                "ritual.gather.results.slots.population"
            );
            let expected_kind = if kind == "file" {
                SlotKind::File
            } else {
                SlotKind::Tree
            };
            assert_eq!(
                undefined_kind.kind(),
                &DefinitionErrorKind::UndefinedGatherSlotKind(expected_kind)
            );
        }

        let missing_population =
            gather("expansion = \"runs\"\nmember-slot = \"result\"\nslots = {}\n")
                .err()
                .unwrap();
        assert_eq!(missing_population.location(), "ritual.gather.results");
        assert_eq!(
            missing_population.kind(),
            &DefinitionErrorKind::MissingGatherPopulationSlot
        );
    }

    #[test]
    fn the_three_construct_kinds_share_one_producer_namespace() {
        let error = ritual(concat!(
            "name = \"r\"\n",
            "entries = [\"only\"]\n",
            "[ritual.summon.only]\n",
            "command = [\"true\"]\n",
            "[ritual.gather.only]\n",
            "expansion = \"runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\" }\n"
        ))
        .err()
        .unwrap();
        assert_eq!(error.location(), "ritual.gather.only");
        assert_eq!(error.kind(), &DefinitionErrorKind::DuplicateProducerName);
    }

    #[test]
    fn no_construct_may_claim_the_reserved_project_producer() {
        for keyed in [
            "[ritual.summon.project]\ncommand = [\"true\"]\n",
            concat!(
                "[ritual.expansion.project]\ntemplate = \"only\"\n",
                "collection = \"only.s\"\nkey = \"k\"\n",
                "item = { target = \"/i\", access = \"read\" }\n"
            ),
            concat!(
                "[ritual.gather.project]\nexpansion = \"runs\"\n",
                "member-slot = \"result\"\nslots.population = { kind = \"collection\" }\n"
            ),
        ] {
            let text = format!(
                "name = \"r\"\nentries = [\"only\"]\n[ritual.summon.only]\ncommand = [\"true\"]\n{keyed}"
            );
            let kind = ritual(&text).err().unwrap().kind().clone();
            assert_eq!(
                (keyed, kind),
                (keyed, DefinitionErrorKind::ReservedProducerName)
            );
        }
    }

    #[test]
    fn entries_are_required_named_and_non_empty() {
        let missing = ritual("name = \"r\"\n").err().unwrap();
        assert_eq!(missing.location(), "ritual.entries");
        assert_eq!(missing.kind(), &DefinitionErrorKind::MissingKey);

        assert_eq!(
            ritual("name = \"r\"\nentries = []\n").err().unwrap().kind(),
            &DefinitionErrorKind::EmptyList
        );
        assert_eq!(
            ritual("name = \"r\"\nentries = [\"a.b\"]\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
        );
    }

    #[test]
    fn the_ritual_domain_rejects_unknown_and_mistyped_keys() {
        let missing_name = ritual("entries = [\"a\"]\n").err().unwrap();
        assert_eq!(missing_name.location(), "ritual.name");
        assert_eq!(missing_name.kind(), &DefinitionErrorKind::MissingKey);

        assert_eq!(
            ritual("name = \"r\"\nentries = [\"a\"]\nversion = 2\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnknownKey("version".to_owned())
        );
        assert_eq!(
            ritual("name = \"r\"\nentries = [\"a\"]\nsummon = 1\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
        assert_eq!(
            RitualDocument::parse("giwri_schema = \"0.3.0\"\nritual = 1\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );
        assert_eq!(
            ritual("name = 1\nentries = [\"a\"]\n")
                .err()
                .unwrap()
                .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a string",
                found: "integer",
            }
        );
    }

    /// Every authored key is typed: a value of the wrong TOML type is located
    /// at its own key rather than collapsed into a document-level failure.
    #[test]
    fn summon_keys_are_typed_and_located() {
        let table_expected = DefinitionErrorKind::UnexpectedType {
            expected: "a table",
            found: "integer",
        };
        let array_expected = DefinitionErrorKind::UnexpectedType {
            expected: "an array",
            found: "integer",
        };
        let string_expected = DefinitionErrorKind::UnexpectedType {
            expected: "a string",
            found: "integer",
        };

        for (body, expected) in [
            ("runtime = 1\n", &string_expected),
            ("timeout = 1\n", &string_expected),
            ("binding = [1]\n", &table_expected),
            ("input = [1]\n", &table_expected),
            ("slots.a = 1\n", &table_expected),
            ("after = 1\n", &array_expected),
            (
                "input = [{ from = 1, target = \"/x\", access = \"read\" }]\n",
                &string_expected,
            ),
            (
                "input = [{ from = \"a.b\", target = 1, access = \"read\" }]\n",
                &string_expected,
            ),
            (
                "input = [{ from = \"a.b\", target = \"/x\", access = 1 }]\n",
                &string_expected,
            ),
        ] {
            assert_eq!((body, &kind_of(body)), (body, expected));
        }

        assert_eq!(
            ritual("name = \"r\"\nentries = [\"only\"]\nsummon.only = 1\n")
                .err()
                .unwrap()
                .kind(),
            &table_expected
        );
        assert_eq!(
            ritual("name = \"r\"\nentries = 1\n").err().unwrap().kind(),
            &array_expected
        );
        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.\"a.b\"]\n",
                "command = [\"true\"]\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::InvalidName(NameError::DottedSeparator)
        );
        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = 1\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &array_expected
        );
    }

    #[test]
    fn each_keyed_construct_table_must_be_a_table() {
        for key in ["summon", "expansion", "gather"] {
            let text = format!("name = \"r\"\nentries = [\"only\"]\n{key} = 1\n");
            let kind = ritual(&text).err().unwrap().kind().clone();
            assert_eq!(
                (key, kind),
                (
                    key,
                    DefinitionErrorKind::UnexpectedType {
                        expected: "a table",
                        found: "integer",
                    }
                )
            );
        }
    }

    #[test]
    fn closed_vocabularies_render_their_authored_spelling() {
        for (kind, spelling) in [
            (BindingKind::Read, "read"),
            (BindingKind::Edit, "edit"),
            (BindingKind::Create, "create"),
            (BindingKind::Scratch, "scratch"),
        ] {
            assert_eq!(kind.to_string(), spelling);
        }
        for (kind, spelling) in [
            (SlotKind::File, "file"),
            (SlotKind::Tree, "tree"),
            (SlotKind::Collection, "collection"),
        ] {
            assert_eq!(kind.to_string(), spelling);
        }
    }

    #[test]
    fn the_disposition_vocabulary_is_closed_and_fully_enumerated() {
        let parsed = summon(concat!(
            "policy.resolved         = []\n",
            "policy.execution_failed = []\n",
            "policy.contract_failed  = []\n",
            "policy.input_conflicted = []\n",
            "policy.abandoned        = []\n",
            "policy.skipped          = []\n",
            "policy.publish_ambiguous = []\n"
        ))
        .unwrap()
        .policy
        .unwrap();
        for disposition in Disposition::ALL {
            let key = disposition.key();
            assert_eq!(
                (key, parsed.successors.contains_key(&disposition)),
                (key, true),
                "every disposition must be authorable"
            );
        }
        assert_eq!(parsed.successors.len(), Disposition::ALL.len());
    }

    /// An explicit default is not the same authored fact as an omitted field.
    /// The two resolve to the same behaviour, but that resolution happens at
    /// elaboration, not at parsing, so the distinction survives to
    /// normalization.
    #[test]
    fn an_explicit_never_reuse_is_preserved_rather_than_collapsed() {
        assert_eq!(
            summon("reuse = \"never\"\n").unwrap().reuse,
            Some(ReusePolicy::Never)
        );
        assert_eq!(summon("").unwrap().reuse, None);
        assert_eq!(ReusePolicy::default(), ReusePolicy::Never);
    }

    #[test]
    fn input_and_slot_entries_are_validated_key_by_key() {
        for (body, expected) in [
            (
                "input = [{ evidence-from = \"workspace\", target = \"/x\", access = \"read\" }]\n",
                DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator),
            ),
            (
                "input = [{ from = \"a.b\", target = \"relative\", access = \"read\" }]\n",
                DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
            ),
            (
                "input = [{ from = \"a.b\", target = \"/x\" }]\n",
                DefinitionErrorKind::MissingKey,
            ),
            (
                "slots.a = { path = \"relative\", kind = \"file\" }\n",
                DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
            ),
            (
                "binding = [{ path = \"/x\" }]\n",
                DefinitionErrorKind::MissingKey,
            ),
        ] {
            assert_eq!((body, kind_of(body)), (body, expected));
        }
    }

    #[test]
    fn expansion_sites_validate_every_declared_key() {
        fn expansion(body: &str) -> DefinitionErrorKind {
            let text = format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "[ritual.expansion.runs]\n",
                    "{}"
                ),
                body
            );
            ritual(&text).err().unwrap().kind().clone()
        }

        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.expansion]\n",
                "runs = 1\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let complete = concat!(
            "template = \"only\"\n",
            "collection = \"only.s\"\n",
            "key = \"k\"\n"
        );
        for (body, expected) in [
            (
                "template = \"a.b\"\n".to_owned(),
                DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
            ),
            (
                "template = \"only\"\n".to_owned(),
                DefinitionErrorKind::MissingKey,
            ),
            (
                "template = \"only\"\ncollection = \"s\"\n".to_owned(),
                DefinitionErrorKind::InvalidSlotReference(SlotRefError::MissingSeparator),
            ),
            (
                "template = \"only\"\ncollection = \"only.s\"\nkey = \"a.b\"\n".to_owned(),
                DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
            ),
            (
                "template = \"only\"\ncollection = \"only.s\"\n".to_owned(),
                DefinitionErrorKind::MissingKey,
            ),
            (complete.to_owned(), DefinitionErrorKind::MissingKey),
            (
                format!("{complete}item = 1\n"),
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                },
            ),
            (
                format!("{complete}item = {{ target = \"rel\", access = \"read\" }}\n"),
                DefinitionErrorKind::InvalidViewPath(ViewPathError::Relative),
            ),
            (
                format!("{complete}item = {{ target = \"/i\" }}\n"),
                DefinitionErrorKind::MissingKey,
            ),
            (
                format!("{complete}item = {{ target = \"/i\", access = \"write\" }}\n"),
                DefinitionErrorKind::UnknownValue {
                    value: "write".to_owned(),
                    expected: "\"read\"",
                },
            ),
        ] {
            assert_eq!((&body, expansion(&body)), (&body, expected));
        }
    }

    #[test]
    fn gathers_validate_every_declared_key() {
        fn gather(body: &str) -> DefinitionErrorKind {
            let text = format!(
                concat!(
                    "name = \"r\"\n",
                    "entries = [\"only\"]\n",
                    "[ritual.summon.only]\n",
                    "command = [\"true\"]\n",
                    "[ritual.gather.results]\n",
                    "{}"
                ),
                body
            );
            ritual(&text).err().unwrap().kind().clone()
        }

        assert_eq!(
            ritual(concat!(
                "name = \"r\"\n",
                "entries = [\"only\"]\n",
                "[ritual.summon.only]\n",
                "command = [\"true\"]\n",
                "[ritual.gather]\n",
                "results = 1\n"
            ))
            .err()
            .unwrap()
            .kind(),
            &DefinitionErrorKind::UnexpectedType {
                expected: "a table",
                found: "integer",
            }
        );

        let named = "expansion = \"runs\"\nmember-slot = \"result\"\n";
        for (body, expected) in [
            (String::new(), DefinitionErrorKind::MissingKey),
            (
                "expansion = \"a.b\"\n".to_owned(),
                DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
            ),
            (
                "expansion = \"runs\"\nmember-slot = \"a.b\"\n".to_owned(),
                DefinitionErrorKind::InvalidName(NameError::DottedSeparator),
            ),
            (named.to_owned(), DefinitionErrorKind::MissingKey),
            (
                format!("{named}slots = 1\n"),
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                },
            ),
            (
                format!("{named}slots.population = 1\n"),
                DefinitionErrorKind::UnexpectedType {
                    expected: "a table",
                    found: "integer",
                },
            ),
            (
                format!("{named}slots.population = {{}}\n"),
                DefinitionErrorKind::MissingKey,
            ),
            (
                format!("{named}slots.population = {{ kind = \"stream\" }}\n"),
                DefinitionErrorKind::UnknownValue {
                    value: "stream".to_owned(),
                    expected: "\"file\", \"tree\", \"collection\"",
                },
            ),
            (
                format!("{named}slots.population = {{ kind = \"collection\", size = 1 }}\n"),
                DefinitionErrorKind::UnknownKey("size".to_owned()),
            ),
        ] {
            assert_eq!((&body, gather(&body)), (&body, expected));
        }
    }
}
