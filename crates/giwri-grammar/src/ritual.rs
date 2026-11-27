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

use crate::argument::ArgumentDefinition;
use crate::authored_duration::AuthoredDuration;
use crate::byte_limit::ByteLimit;
use crate::error::DefinitionErrorKind;
use crate::input_declaration::{InputDelivery, InputValueSource, TypedInput, TypedStdin};
use crate::json_shape::JsonShape;
use crate::name::{Name, SlotRef};
use crate::reader::{Keyword, Result, TableReader, ValueReader};
use crate::recurrence_annotation::{CarryDeclaration, MaxVisitsDeclaration};
use crate::route_rule::RouteRules;
use crate::runtime_source::{NixRuntimeSource, OciReference, OciRuntimeSource, RuntimeSource};
use crate::scope::{CapturePattern, ViewPath};
use crate::secret_requirement::{
    EnvironmentVariableName, SecretDelivery, SecretFileName, SecretRequirement,
    secret_path_variable,
};
use crate::vocabulary::ritual_document::{
    binding, capture_summon, consumer_control as consumer_keys, expansion, gather, gather_slot,
    input, item_binding, publish_summon, ritual, runtime, runtime_source as source_tag, secret,
    stdin, summon, summon_slot,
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
        let kind = reader.required(binding::KIND)?.keyword()?;
        let path = reader.required(binding::PATH)?.view_path()?;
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

/// A named semantic output of a gather. The value is engine-produced from the
/// authoritative population facts, so it has no filesystem adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatherSlot {
    pub kind: SlotKind,
}

impl GatherSlot {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        if reader.optional(gather_slot::PATH).is_some() {
            return Err(value.error(DefinitionErrorKind::UnexpectedSlotPath));
        }
        let kind = reader.required(gather_slot::KIND)?.keyword()?;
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
        let from = reader.optional(input::FROM);
        let evidence_from = reader.optional(input::EVIDENCE_FROM);
        let source = match (from, evidence_from) {
            (Some(_), Some(_)) => {
                return Err(value.error(DefinitionErrorKind::ConflictingInputSource));
            }
            (Some(entry), None) => InputSource::Resolution(entry.slot_ref()?),
            (None, Some(entry)) => InputSource::Evidence(entry.slot_ref()?),
            (None, None) => return Err(value.error(DefinitionErrorKind::MissingInputSource)),
        };
        let target = reader.required(input::TARGET)?.view_path()?;
        let access = reader.required(input::ACCESS)?.keyword()?;
        reader.finish()?;
        Ok(Self {
            source,
            target,
            access,
        })
    }
}

/// Preserve established diagnostics for entries that fit the old edge-only
/// input shape while using typed parsing for the complete 0.5.1 surface.
fn parse_typed_input(value: &ValueReader<'_>) -> Result<TypedInput> {
    match TypedInput::parse(value) {
        Ok(input) => Ok(input),
        Err(typed_error) => {
            let has_environment_destination = value
                .value()
                .as_table()
                .is_some_and(|table| table.contains_key(input::ENV));
            if has_environment_destination {
                return Err(typed_error);
            }
            Err(InputEntry::parse(value).err().unwrap_or(typed_error))
        }
    }
}

fn parse_typed_stdin(value: &ValueReader<'_>) -> Result<TypedStdin> {
    match TypedStdin::parse(value) {
        Ok(stdin) => Ok(stdin),
        Err(typed_error) => Err(parse_legacy_stdin(value).err().unwrap_or(typed_error)),
    }
}

fn parse_legacy_stdin(value: &ValueReader<'_>) -> Result<SlotRef> {
    let mut reader = value.table()?;
    if let Some(entry) = reader.optional(stdin::EVIDENCE_FROM) {
        return Err(entry.error(DefinitionErrorKind::StdinEvidenceSource));
    }
    let from = reader.required(stdin::FROM)?.slot_ref()?;
    reader.finish()?;
    Ok(from)
}

pub use giwri_domain::Disposition;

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
                .filter(|disposition| *disposition != Disposition::Cancelled)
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

/// One safe/create-only publication of an immutable value to project-relative mutable state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishSummon {
    pub from: SlotRef,
    pub destination: CapturePattern,
}

impl PublishSummon {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let from = reader.required(publish_summon::FROM)?.slot_ref()?;
        let destination = reader
            .required(publish_summon::DESTINATION)?
            .capture_pattern()?;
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
    /// The one declared immutable file value this Waking's payload reads on its
    /// standard input, or `None` for a payload whose standard input is empty.
    ///
    /// This is deliberately *not* an [`InputEntry`]. Every input binding states
    /// a `target` and an `access` and contributes a projection at that target
    /// in the execution view; a stdin declaration has neither and contributes
    /// none — the bytes reach the payload as an ephemeral descriptor and are
    /// never a node of the view. What it shares with an input is the derived
    /// dataflow edge: the producer is scheduled first, `--why` explains the
    /// dependency, and the "an ordinary `from` is routable only on `resolved`"
    /// static rule applies unchanged.
    pub stdin: Option<SlotRef>,
    /// `None` selects the derived default rather than declaring it, exactly as
    /// `ambiguous_retry` does, and for the same reason: the effective value is
    /// derived from the resolved Runtime's declared secret authority, and a
    /// record that collapsed an omission into the derived answer could no
    /// longer say that an author chose it.
    pub diagnostic_capture: Option<DiagnosticCapture>,
    /// Typed 0.5.1 input declarations, including invocation and visit sources
    /// that cannot be represented by the older edge-only projection below.
    pub typed_inputs: Vec<TypedInput>,
    /// Typed 0.5.1 standard-input declaration. `stdin` below is populated only
    /// when this source is an ordinary producer slot.
    pub typed_stdin: Option<TypedStdin>,
    pub inputs: Vec<InputEntry>,
    pub bindings: Vec<Binding>,
    pub slots: BTreeMap<Name, SummonSlot>,
    /// `None` selects the settled default policy rather than an empty one.
    pub policy: Option<OutputPolicy>,
    /// Unordered route rules. Exclusive with `policy` when authored.
    pub route: Option<RouteRules>,
    /// Optional bounded-cycle entry annotation.
    pub max_visits: Option<MaxVisitsDeclaration>,
    /// Named immutable carry declarations for a bounded cycle.
    pub carry: BTreeMap<Name, CarryDeclaration>,
    pub after: Vec<Name>,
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
    pub runtime: Option<Name>,
    pub timeout: Option<AuthoredDuration>,
    pub diagnostic_capture: Option<DiagnosticCapture>,
    pub control: crate::ConsumerControl,
    pub bindings: Vec<Binding>,
    pub slots: BTreeMap<Name, SummonSlot>,
}

// clone-accepted: the staged consumer Summon parser is intentionally separate from the historical producer-routed parser because their allowed keys and boundary semantics differ.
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
                entry
                    .array()?
                    .iter()
                    .map(Binding::parse)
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
            || runtime.is_some()
            || timeout.is_some()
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
            runtime,
            timeout,
            diagnostic_capture,
            control,
            bindings,
            slots,
        })
    }
}

// clone-accepted: the historical Summon parser retains its versioned route and policy contract instead of inheriting the incompatible consumer-admission grammar.
impl Summon {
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

        let reuse = match reader.optional(summon::REUSE) {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };
        let ambiguous_retry = match reader.optional(summon::AMBIGUOUS_RETRY) {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };
        let runtime = match reader.optional(summon::RUNTIME) {
            Some(entry) => Some(entry.name()?),
            None => None,
        };
        let timeout = match reader.optional(summon::TIMEOUT) {
            Some(entry) => Some(
                AuthoredDuration::parse(entry.string()?)
                    .map_err(|source| entry.error(DefinitionErrorKind::InvalidTimeout(source)))?,
            ),
            None => None,
        };
        let typed_stdin = reader
            .optional(summon::STDIN)
            .map(|entry| parse_typed_stdin(&entry))
            .transpose()?;
        let stdin = typed_stdin.as_ref().and_then(|stdin| match &stdin.source {
            crate::ValueSource::Resolution(reference) => Some(reference.clone()),
            crate::ValueSource::Invocation(_) | crate::ValueSource::Visit(_) => None,
        });
        let diagnostic_capture = match reader.optional(summon::DIAGNOSTIC_CAPTURE) {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };
        // Claimed and refused rather than left to the unknown-key rejection,
        // because the interesting authoring mistake is not a typo: it is
        // declaring authority in a second place. Capabilities live exclusively
        // on the named Runtime definition a Summon selects.
        if let Some(entry) = reader.optional(summon::CAPABILITIES) {
            return Err(entry.error(DefinitionErrorKind::CapabilitiesOnSummon));
        }

        let mut inputs = Vec::new();
        let mut typed_inputs = Vec::new();
        if let Some(entry) = reader.optional(summon::INPUT) {
            for input in entry.array()? {
                let typed = parse_typed_input(&input)?;
                if let Some(legacy) = legacy_input_projection(&typed) {
                    inputs.push(legacy);
                }
                typed_inputs.push(typed);
            }
        }

        let mut bindings = Vec::new();
        if let Some(entry) = reader.optional(summon::BINDING) {
            for binding in entry.array()? {
                bindings.push(Binding::parse(&binding)?);
            }
        }

        let mut slots = BTreeMap::new();
        if let Some(entry) = reader.optional(summon::SLOTS) {
            for (name, slot) in entry.table()?.entries() {
                let name = declared_key(name, &slot)?;
                slots.insert(name, SummonSlot::parse(&slot)?);
            }
        }

        let policy = match reader.optional(summon::POLICY) {
            Some(entry) => Some(OutputPolicy::parse(&entry)?),
            None => None,
        };

        let route_entry = reader.optional(summon::ROUTE);
        let route = match (policy.is_some(), route_entry) {
            (true, Some(entry)) => {
                return Err(entry.error(DefinitionErrorKind::ConflictingSummonRouting));
            }
            (_, Some(entry)) => Some(RouteRules::parse(&entry)?),
            (_, None) => None,
        };

        let max_visits = reader
            .optional(summon::MAX_VISITS)
            .map(|entry| MaxVisitsDeclaration::parse(&entry))
            .transpose()?;
        let mut carry = BTreeMap::new();
        if let Some(entry) = reader.optional(summon::CARRY) {
            for (name, declaration) in entry.table()?.entries() {
                let name = declared_key(name, &declaration)?;
                carry.insert(name, CarryDeclaration::parse(&declaration)?);
            }
        }

        let mut after = Vec::new();
        if let Some(entry) = reader.optional(summon::AFTER) {
            for producer in entry.array()? {
                after.push(producer.name()?);
            }
        }

        // The fields that describe running a command have no meaning on a
        // boundary Summon: Capture and Publish are engine-performed crossings
        // with no payload to run, so every command-shaped field is refused at
        // once, ahead of the per-boundary slot rules below.
        let has_command_fields = reuse.is_some()
            || ambiguous_retry.is_some()
            || runtime.is_some()
            || timeout.is_some()
            || typed_stdin.is_some()
            || diagnostic_capture.is_some()
            || !typed_inputs.is_empty()
            || max_visits.is_some()
            || !carry.is_empty()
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
            runtime,
            timeout,
            stdin,
            diagnostic_capture,
            typed_inputs,
            typed_stdin,
            inputs,
            bindings,
            slots,
            policy,
            route,
            max_visits,
            carry,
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
        let target = reader.required(item_binding::TARGET)?.view_path()?;
        let access = reader.required(item_binding::ACCESS)?.keyword()?;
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
        let template = reader.required(expansion::TEMPLATE)?.name()?;
        let collection = reader.required(expansion::COLLECTION)?.slot_ref()?;
        let key = reader.required(expansion::KEY)?.name()?;
        let item = ItemBinding::parse(&reader.required(expansion::ITEM)?)?;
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

// clone-accepted: historical Gather authoring remains independent of the 0.6 cohort-aware ConsumerGather while sharing the stable population slot types.
impl Gather {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let expansion = reader.required(gather::EXPANSION)?.name()?;
        let member_slot = reader.required(gather::MEMBER_SLOT)?.name()?;

        // V0.0.1 defines exactly one Gather output: a `population` slot of
        // kind `collection`. The map stays keyed rather than collapsing to a
        // single field because the underlying total population model is
        // richer than this first shorthand and future schema versions may
        // widen it (see docs/gather-projection-and-materialization-semantics.md
        // "V0.0.1 authored Gather surface").
        let mut slots = BTreeMap::new();
        for (name, slot) in reader.required(gather::SLOTS)?.table()?.entries() {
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumerGather {
    pub expansion: Name,
    pub member_slot: Name,
    pub slots: BTreeMap<Name, GatherSlot>,
    pub outcomes: Option<BTreeMap<Name, crate::CohortOutcome>>,
}

// clone-accepted: the 0.6 consumer Gather keeps its additional cohort-outcome contract without mutating the historical Gather parser's accepted schema.
impl ConsumerGather {
    fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let expansion = reader.required(gather::EXPANSION)?.name()?;
        let member_slot = reader.required(gather::MEMBER_SLOT)?.name()?;
        let mut slots = BTreeMap::new();
        for (name, slot) in reader.required(gather::SLOTS)?.table()?.entries() {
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
            slots,
            outcomes,
        })
    }
}

/// Validates a TOML key that names a construct or slot.
fn declared_key(key: &str, value: &ValueReader<'_>) -> Result<Name> {
    Name::new(key).map_err(|error| value.error(DefinitionErrorKind::InvalidName(error)))
}

/// Keep the pre-typed edge projection available to consumers that still use
/// the 0.5.0 graph API. New invocation/visit sources and environment delivery
/// remain represented only by the complete typed declaration.
fn legacy_input_projection(input: &TypedInput) -> Option<InputEntry> {
    let source = match &input.source {
        InputValueSource::Semantic(crate::ValueSource::Resolution(reference)) => {
            InputSource::Resolution(reference.clone())
        }
        InputValueSource::Evidence(reference) => InputSource::Evidence(reference.clone()),
        InputValueSource::Semantic(
            crate::ValueSource::Invocation(_) | crate::ValueSource::Visit(_),
        ) => return None,
    };
    let InputDelivery::Materialized { target, access } = &input.delivery else {
        return None;
    };
    Some(InputEntry {
        source,
        target: target.clone(),
        access: *access,
    })
}

/// The functional definition domain of a Ritual root document.
#[derive(Debug, Clone, PartialEq)]
pub struct Ritual {
    pub name: Name,
    /// Declared activation roots. Entry is never inferred from graph shape.
    pub entries: Vec<Name>,
    /// The Runtime every Summon that selects none resolves to. `None` requires
    /// every Summon to select one by name.
    pub default_runtime: Option<Name>,
    /// The Ritual-wide diagnostic-capture setting every Summon that declares
    /// none and selects a secret-free Runtime resolves to. `None` selects the
    /// settled `retain` default.
    ///
    /// This level exists — and `ambiguous_retry`'s does not — because the
    /// question it answers is a whole-graph one: "how much of this workflow's
    /// output am I willing to keep?" is a storage-budget statement, not a
    /// per-command safety statement.
    pub diagnostic_capture: Option<DiagnosticCapture>,
    /// Named, non-secret JSON values admitted at invocation time.
    pub arguments: BTreeMap<Name, ArgumentDefinition>,
    /// The named reusable execution environments this Ritual declares.
    pub runtimes: BTreeMap<Name, RuntimeDefinition>,
    pub summons: BTreeMap<Name, Summon>,
    pub expansions: BTreeMap<Name, Expansion>,
    pub gathers: BTreeMap<Name, Gather>,
}

impl Ritual {
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let name = reader.required(ritual::NAME)?.name()?;

        let mut entries = Vec::new();
        for entry in reader.required(ritual::ENTRIES)?.non_empty_array()? {
            entries.push(entry.name()?);
        }

        let default_runtime = match reader.optional(ritual::DEFAULT_RUNTIME) {
            Some(entry) => Some(entry.name()?),
            None => None,
        };

        let diagnostic_capture = match reader.optional(ritual::DIAGNOSTIC_CAPTURE) {
            Some(entry) => Some(entry.keyword()?),
            None => None,
        };

        let mut arguments = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual::ARGUMENT) {
            for (name, definition) in entry.table()?.entries() {
                let name = declared_key(name, &definition)?;
                arguments.insert(name, ArgumentDefinition::parse(&definition)?);
            }
        }

        // Runtime names are their own namespace rather than producer names:
        // a Runtime is an environment a Summon selects, not a node the graph
        // activates, so it never stands at either end of a derived edge.
        let mut runtimes = BTreeMap::new();
        if let Some(entry) = reader.optional(ritual::RUNTIME) {
            for (key, definition) in entry.table()?.entries() {
                let name = declared_key(key, &definition)?;
                runtimes.insert(name, RuntimeDefinition::parse(&definition)?);
            }
        }

        let mut claimed = BTreeSet::new();
        let summons = read_constructs(&mut reader, ritual::SUMMON, &mut claimed, Summon::parse)?;
        let expansions = read_constructs(
            &mut reader,
            ritual::EXPANSION,
            &mut claimed,
            Expansion::parse,
        )?;
        let gathers = read_constructs(&mut reader, ritual::GATHER, &mut claimed, Gather::parse)?;

        reader.finish()?;
        Ok(Self {
            name,
            entries,
            default_runtime,
            diagnostic_capture,
            arguments,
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
            "group",
            &mut claimed,
            crate::ConsumerGroup::parse,
        )?;
        let acknowledge = reader
            .optional(crate::vocabulary::ritual_document::acknowledge::TABLE)
            .map(|entry| crate::report_acknowledgement::parse_acknowledgements(&entry))
            .transpose()?
            .unwrap_or_default();
        reader.finish()?;
        Ok(Self {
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
        })
    }
}

// clone-accepted: the consumer construct reader preserves 0.6 parsing and error boundaries independently from historical Ritual construct parsing.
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
        if matches!(name.as_str(), "project" | "invocation" | "expansion") {
            return Err(construct.error(DefinitionErrorKind::ReservedConsumerName(name)));
        }
        if !claimed.insert(name.clone()) {
            return Err(construct.error(DefinitionErrorKind::DuplicateProducerName));
        }
        constructs.insert(name, parse(&construct)?);
    }
    Ok(constructs)
}

/// Reads one keyed construct table, enforcing the shared producer namespace.
// clone-accepted: the historical construct reader retains its independent normalization and located errors while the planned consumer path evolves.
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
    if name.is_reserved_producer() || matches!(name.as_str(), "invocation" | "visit") {
        return Err(value.error(DefinitionErrorKind::ReservedProducerName));
    }
    if !claimed.insert(name.clone()) {
        return Err(value.error(DefinitionErrorKind::DuplicateProducerName));
    }
    Ok(name)
}

#[cfg(test)]
mod tests;
