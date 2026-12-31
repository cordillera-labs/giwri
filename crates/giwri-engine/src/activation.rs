//! Everything one physical attempt is planned from, and the reuse decision
//! that stands between a resolved input set and a Waking.
//!
//! `docs/state-transition-and-dataflow-semantics.md` §5 freezes the order:
//!
//! ```text
//! construct immutable ResolvedInputSet
//!         |
//! construct effective Activation envelope
//!         |
//! apply substitution/reuse policy
//!         |
//!         +-- exact substitution -> ActivationResolution, no Waking
//!         |
//!         +-- physical execution required -> Waking(s) -> ActivationResolution
//! ```
//!
//! > This ordering is required because exact reuse can only be evaluated
//! > against the actual semantic values and execution contract of the current
//! > Activation. A cache lookup must never decide which inputs an Activation
//! > receives.
//!
//! [`ActivationPlan`] is that effective envelope: the pinned command, the
//! declared view, the declared result contract, the effective `ambiguous_retry`
//! policy, the wall-clock ceiling, and where this attempt sits among the
//! Activation's attempts. It is constructed once and read from then on, which
//! is what makes a retry execute against the same contract as the attempt it
//! retries rather than against whatever the graph has since become.
//!
//! # The reuse seam, and why it is a seam rather than nothing
//!
//! [`plan_reuse`] always answers [`ReuseOutcome::Miss`]. M2 implements no
//! substitution, and pretending otherwise by skipping the step would put the
//! decision *after* the Waking the first time exact reuse is implemented —
//! which is the one place the frozen ordering says it must never be. The step
//! exists, is taken, and is recorded on the Waking, so a later slice replaces
//! an answer rather than inserting a stage.

use crate::resource_ceilings::EffectiveResourceCeilings;
use crate::reuse_decision::{MissReason, ReuseAnswer};
use crate::reuse_key::ReuseKey;
use crate::terminal::AttemptAuthority;
use crate::view_assembly::ViewSpec;
use giwri_domain::{
    ActivationId, CanonicalJson, ContentDigest, ExecutionContinuationId, RecordId, RecordKind,
    WakingId,
};
use giwri_grammar::{
    AmbiguousRetry, AuthoredDuration, ByteLimit, Capability, ConsumerSummon, DiagnosticCapture,
    GateSelector, Name, NameService, ReusePolicy, RuntimeDefinition, SecretRequirement, StreamName,
    SummonSlot,
};
use giwri_sandbox::{CaptureMode, SandboxKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::time::Duration;

/// The effective capture ceiling one stream's mode states, absent when no
/// declared slot claimed the stream.
///
/// A semantic capture is visible to the payload — it decides whether the
/// payload's output became a value and under what ceiling its writes were cut
/// off — and the retention policy governing an unclaimed stream is not, because
/// an unclaimed stream is drained either way. So only the first becomes a
/// resource dimension; the retention disposition is recorded on the Waking's
/// result instead.
const fn capture_ceiling(mode: CaptureMode) -> Option<u64> {
    match mode {
        CaptureMode::Semantic { limit } => Some(limit),
        CaptureMode::Diagnostic | CaptureMode::Discard => None,
    }
}

/// What reuse planning decided for one Activation.
///
/// `Miss` is not the absence of a decision, it is the decision, and a recorded
/// miss is what makes the step auditable. `Hit` is the other answer, and it is
/// deliberately one a `Waking` can never carry: a substituted Activation runs
/// no process, so there is no attempt for the decision to be recorded on. The
/// [`crate::ReuseDecision`] family carries it instead, and the `Waking`
/// decoder refuses the spelling by name rather than reading it as an attempt
/// that both ran and did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReuseOutcome {
    /// No prior result was substituted; a physical attempt is required.
    Miss,
    /// An eligible prior resolved result was substituted; no attempt exists.
    Hit,
}

impl ReuseOutcome {
    /// Every decision reuse planning can reach, in the order the vocabulary is
    /// stated.
    pub const ALL: [Self; 2] = [Self::Miss, Self::Hit];

    /// The stable spelling this decision is recorded as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Miss => "miss",
            Self::Hit => "hit",
        }
    }

    /// The decision a recorded spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.keyword() == value)
    }
}

impl fmt::Display for ReuseOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Applies the Summon's reuse policy to this Activation, consulting `lookup`
/// only when the current side of the decision permits it.
///
/// `None` is the answer for `ReusePolicy::Never`: the author declared this
/// result is not a function of its contract, so nothing is looked up and no
/// [`crate::ReuseDecision`] is minted — the resolved keyword and the absence
/// of a decision are together the whole explanation.
///
/// The two current-side refusals are answered *before* `lookup` is reached,
/// because each of them means there is nothing to look up. A retry never
/// substitutes: the attempt exists because the Activation is being tried
/// again, and answering it from a prior result would be declining to retry.
/// A `Weak` realization identity yields no key at all, and a lookup without a
/// key would be a comparison the provider said it could not support.
///
/// This is where the frozen ordering lives. `docs/state-transition-and-
/// dataflow-semantics.md` §5 puts the substitution decision after the coherent
/// input set and the effective envelope and before any physical execution, and
/// every caller reaches it here, once.
///
/// # Errors
///
/// Returns whatever `lookup` returns. A projection that cannot be read is not
/// a miss: answering "no source" because the store could not be enumerated
/// would be claiming a search that never happened.
pub fn plan_reuse<E>(
    policy: ReusePolicy,
    coordinates: AttemptCoordinates,
    key: Option<ReuseKey>,
    lookup: impl FnOnce(ReuseKey) -> Result<ReuseAnswer, E>,
) -> Result<Option<ReuseAnswer>, E> {
    match policy {
        ReusePolicy::Never => Ok(None),
        ReusePolicy::Exact => {
            if coordinates.ordinal() != 0 {
                return Ok(Some(ReuseAnswer::Miss {
                    reason: MissReason::RetryAttempt,
                }));
            }
            let Some(key) = key else {
                return Ok(Some(ReuseAnswer::Miss {
                    reason: MissReason::WeakRuntimeIdentity,
                }));
            };
            lookup(key).map(Some)
        }
    }
}

/// Where one attempt sits among the attempts of its Activation.
///
/// Retry *relationships* are recorded; retry *budget* is not decided here.
/// `previous` is what makes an attempt sequence reconstructable without
/// consulting a wall clock or an insertion order, neither of which is durable
/// identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptCoordinates {
    ordinal: u32,
    previous: Option<WakingId>,
}

impl AttemptCoordinates {
    /// The first attempt at an Activation.
    #[must_use]
    pub const fn first() -> Self {
        Self {
            ordinal: 0,
            previous: None,
        }
    }

    /// The attempt following `previous`.
    ///
    /// # Panics
    ///
    /// Panics when `ordinal` is zero. Ordinal zero is the first attempt and
    /// follows nothing ([`Self::first`]); an attempt that follows a
    /// predecessor is necessarily a later ordinal. A contradictory pair is a
    /// construction bug here; a decoded body carrying the same contradiction
    /// is a decode error rather than a panic.
    #[must_use]
    pub const fn after(ordinal: u32, previous: WakingId) -> Self {
        assert!(
            ordinal != 0,
            "AttemptCoordinates::after names a predecessor, so its ordinal cannot be zero"
        );
        Self {
            ordinal,
            previous: Some(previous),
        }
    }

    /// The attempt after this one, whose Waking is `waking`, or `None` when
    /// this one holds the last ordinal there is.
    #[must_use]
    pub fn next(self, waking: WakingId) -> Option<Self> {
        self.ordinal
            .checked_add(1)
            .map(|ordinal| Self::after(ordinal, waking))
    }

    /// Which attempt at this Activation this is, counting from zero.
    #[must_use]
    pub const fn ordinal(self) -> u32 {
        self.ordinal
    }

    /// The attempt this one follows, absent for the first.
    #[must_use]
    pub const fn previous(self) -> Option<WakingId> {
        self.previous
    }
}

impl Default for AttemptCoordinates {
    fn default() -> Self {
        Self::first()
    }
}

/// The effective envelope one physical attempt executes under.
///
/// Everything an attempt needs and nothing it does not: no host paths, no
/// store, no sandbox. What is here is either pinned in the definition or
/// derived from it once, which is why a retry can be planned from the same
/// value rather than re-derived from a graph that has moved on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationPlan {
    activation: ActivationId,
    continuation: ExecutionContinuationId,
    summon: Name,
    resolved_inputs: RecordId,
    command: Vec<String>,
    view: ViewSpec,
    slots: BTreeMap<Name, SummonSlot>,
    capabilities: Vec<Capability>,
    name_service: NameService,
    environment: BTreeMap<String, String>,
    secrets: Vec<SecretRequirement>,
    ambiguous_retry: AmbiguousRetry,
    diagnostic_capture: DiagnosticCapture,
    stdin_value: Option<ContentDigest>,
    reuse: ReusePolicy,
    ceiling: Option<AuthoredDuration>,
    scratch: Option<ByteLimit>,
    shared_memory: Option<ByteLimit>,
    payload_identity: giwri_grammar::PayloadIdentity,
    coordinates: AttemptCoordinates,
    authority: AttemptAuthority,
    outcome_contract: Option<OutcomeContract>,
}

/// Each label's selector and its outcome-specific slots, sorted; an absent
/// slot list and an empty one alike.
pub type OutcomeSelectors = BTreeMap<Name, (GateSelector, BTreeSet<Name>)>;

/// A consumer-declared Summon's outcome contract (§4.2): the slots every
/// resolution requires, and each label's selector and extra slots. A Waking
/// under a contract is classified into its whole outcome set.
///
/// One contract serves both selector families. Validation has already
/// refused a gate mixing them and a value selector reading a label's own
/// slot, so a contract is total: [`Self::new`] cannot refuse, and
/// [`Self::select`] is the one place a label set is derived — by the live
/// classifier and by exact reuse re-deriving a source's classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeContract {
    common_slots: BTreeSet<Name>,
    selectors: OutcomeSelectors,
}

impl OutcomeContract {
    /// The contract of a Summon declaring `slots` and `outcomes`: the
    /// common slots are the declared slots no label names.
    #[must_use]
    pub fn new(
        slots: &BTreeMap<Name, SummonSlot>,
        outcomes: BTreeMap<Name, giwri_grammar::GateOutcome>,
    ) -> Self {
        let selectors: OutcomeSelectors = outcomes
            .into_iter()
            .map(|(name, outcome)| {
                let specific = outcome.slots.into_iter().flatten().collect();
                (name, (outcome.selector, specific))
            })
            .collect();
        let conditional: BTreeSet<&Name> = selectors
            .values()
            .flat_map(|(_, specific)| specific)
            .collect();
        Self {
            common_slots: slots
                .keys()
                .filter(|slot| !conditional.contains(slot))
                .cloned()
                .collect(),
            selectors,
        }
    }

    /// Each label's selector and outcome-specific slots.
    #[must_use]
    pub const fn selectors(&self) -> &OutcomeSelectors {
        &self.selectors
    }

    /// The slots value selectors read: the values a caller loads before
    /// [`Self::select`]. Empty for an exit contract.
    #[must_use]
    pub fn selector_sources(&self) -> BTreeSet<Name> {
        self.selectors
            .values()
            .filter_map(|(selector, _)| match selector {
                GateSelector::Value { path, .. } => Some(path.slot.clone()),
                GateSelector::Exit(_) => None,
            })
            .collect()
    }

    /// What this contract classifies a completed process as: its whole
    /// matching label set and the slots that set requires, or `None` when
    /// it resolves nothing — an unclaimed nonzero exit of an exit contract,
    /// and any nonzero exit of a value contract.
    ///
    /// `values` holds the value of each selector source the process
    /// produced. A source absent from it matches nothing; it is still a
    /// common slot, so its absence is a contract failure, never an empty set.
    #[must_use]
    pub fn select(
        &self,
        code: i32,
        values: &BTreeMap<Name, CanonicalJson>,
    ) -> Option<(BTreeSet<Name>, BTreeSet<Name>)> {
        let by_value = !self.selector_sources().is_empty();
        if by_value && code != 0 {
            return None;
        }
        let labels: BTreeSet<Name> = self
            .selectors
            .iter()
            .filter(|(_, (selector, _))| match selector {
                GateSelector::Exit(codes) => codes.contains(&code),
                GateSelector::Value { path, comparison } => values
                    .get(&path.slot)
                    .and_then(|value| crate::observed_condition::project(value, &path.fields))
                    .is_some_and(|value| comparison.accepts(value)),
            })
            .map(|(label, _)| label.clone())
            .collect();
        if code != 0 && labels.is_empty() {
            return None;
        }
        let mut required = self.common_slots.clone();
        for label in &labels {
            required.extend(self.selectors[label].1.iter().cloned());
        }
        Some((labels, required))
    }

    /// The evidence a selection under this contract records: the exit code
    /// for an exit contract, the value kind for a value contract (whose
    /// witness is the source slot's recorded value).
    #[must_use]
    pub fn evidence(&self, code: i32) -> crate::OutcomeSelectionEvidence {
        if self.selector_sources().is_empty() {
            crate::OutcomeSelectionEvidence::Exit { exit_code: code }
        } else {
            crate::OutcomeSelectionEvidence::Value
        }
    }

    /// The slots every resolution requires.
    #[must_use]
    pub const fn common_slots(&self) -> &BTreeSet<Name> {
        &self.common_slots
    }
}

impl ActivationPlan {
    /// The plan `summon` describes for `activation`, executing against the
    /// inputs `resolved_inputs` records and the view `view` declares.
    ///
    /// `runtime` is the Runtime definition the graph already resolved this
    /// Summon's reference to — explicit selection or Ritual default. The plan
    /// takes the resolved definition rather than the authored name because the
    /// name is an author-facing reference, and re-resolving it here would be a
    /// second place the selection could be decided.
    ///
    /// Every derived value is derived *here*, once, through the definition
    /// layer's own accessors: the effective `ambiguous_retry` comes from
    /// [`ConsumerSummon::effective_ambiguous_retry`] rather than from a second copy of
    /// that rule, and the reuse policy and ceiling are read rather than
    /// guessed.
    #[must_use]
    #[expect(
        clippy::too_many_arguments,
        reason = "a plan is the resolution of exactly these facts, each from a \
                  different place: the identities from the frontier, the Summon and \
                  its resolved Runtime and the Ritual-wide capture setting from the \
                  document, the input set from resolution, and the view from \
                  assembly. A struct holding them would name the same list twice"
    )]
    pub fn of_summon(
        activation: ActivationId,
        continuation: ExecutionContinuationId,
        summon_name: Name,
        summon: &ConsumerSummon,
        runtime: &RuntimeDefinition,
        ritual_capture: Option<DiagnosticCapture>,
        resolved_inputs: RecordId,
        view: ViewSpec,
    ) -> Self {
        Self {
            activation,
            continuation,
            summon: summon_name,
            resolved_inputs,
            command: summon.command.clone(),
            view,
            slots: summon.slots.clone(),
            capabilities: runtime.capabilities.clone(),
            name_service: runtime.name_service,
            environment: runtime.env.clone(),
            secrets: runtime.secrets.clone(),
            ambiguous_retry: summon.effective_ambiguous_retry(runtime),
            diagnostic_capture: summon.effective_diagnostic_capture(ritual_capture, runtime),
            stdin_value: None,
            reuse: summon.reuse.unwrap_or_default(),
            ceiling: summon.timeout,
            scratch: summon.scratch,
            shared_memory: summon.shared_memory,
            payload_identity: summon.identity.unwrap_or_default(),
            coordinates: AttemptCoordinates::first(),
            authority: AttemptAuthority::Final,
            outcome_contract: None,
        }
    }

    /// The same plan, classified into its outcome set under `contract`.
    #[must_use]
    pub fn classified_by(mut self, contract: OutcomeContract) -> Self {
        self.outcome_contract = Some(contract);
        self
    }

    /// The outcome contract a consumer-declared Summon is classified under.
    #[must_use]
    pub const fn outcome_contract(&self) -> Option<&OutcomeContract> {
        self.outcome_contract.as_ref()
    }

    /// The same plan, at `coordinates`.
    #[must_use]
    pub const fn at(mut self, coordinates: AttemptCoordinates) -> Self {
        self.coordinates = coordinates;
        self
    }

    /// The same plan, with `authority` over whether this attempt settles the
    /// Activation.
    #[must_use]
    pub fn authorizing(mut self, authority: AttemptAuthority) -> Self {
        self.authority = authority;
        self
    }

    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    #[must_use]
    pub const fn continuation(&self) -> ExecutionContinuationId {
        self.continuation
    }

    /// The declared producer this Activation is a visit to.
    #[must_use]
    pub const fn summon(&self) -> &Name {
        &self.summon
    }

    /// The record identity of the exact inputs this and every retry execute
    /// against.
    #[must_use]
    pub const fn resolved_inputs(&self) -> RecordId {
        self.resolved_inputs
    }

    /// The pinned argument vector. A shell is present only when authored.
    #[must_use]
    pub fn command(&self) -> &[String] {
        &self.command
    }

    /// The declared scopes this attempt's private view is assembled from.
    #[must_use]
    pub const fn view(&self) -> &ViewSpec {
        &self.view
    }

    /// The declared result contract.
    #[must_use]
    pub const fn slots(&self) -> &BTreeMap<Name, SummonSlot> {
        &self.slots
    }

    /// The declared capabilities, which decide network authority.
    #[must_use]
    pub fn capabilities(&self) -> &[Capability] {
        &self.capabilities
    }

    /// Where the selected Runtime takes a sandboxed payload's name-service
    /// files from.
    #[must_use]
    pub const fn name_service(&self) -> NameService {
        self.name_service
    }

    /// The payload identity explicitly selected by this Summon, defaulting to
    /// the ordinary unprivileged identity.
    #[must_use]
    pub const fn payload_identity(&self) -> giwri_grammar::PayloadIdentity {
        self.payload_identity
    }

    /// The selected Runtime's authored non-secret environment (R4).
    ///
    /// This is the authored half of the effective process environment; see
    /// [`crate::process_environment::EffectiveEnvironment::compose`] for how it
    /// combines with a provider-default contribution.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    /// Adds already validated semantic input variables to this attempt's
    /// process environment. The typed-input preflight owns collision refusal.
    #[must_use]
    pub fn with_environment_additions(mut self, additions: &BTreeMap<String, String>) -> Self {
        self.environment.extend(additions.clone());
        self
    }

    /// The selected Runtime's declared payload-secret requirements.
    ///
    /// Requirements, never values: which secret the engine must resolve, how it
    /// is delivered, and to what name. Read from the plan by
    /// [`crate::resolve_runtime_secrets`] and keyed by
    /// [`crate::ReuseKeyBody`], so the requirement set has one source rather
    /// than two that could disagree about what this attempt asked for.
    #[must_use]
    pub fn secrets(&self) -> &[SecretRequirement] {
        &self.secrets
    }

    /// The effective replay policy for an attempt that never reports.
    ///
    /// Recorded on the Waking now, and acted on by recovery later: this slice
    /// implements no ambiguous-Waking recovery, and recording the value is
    /// exactly what lets a slice that does avoid re-deriving it from a
    /// definition that may since have been revised.
    #[must_use]
    pub const fn ambiguous_retry(&self) -> AmbiguousRetry {
        self.ambiguous_retry
    }

    /// The declared reuse policy, which reuse planning is applied to.
    #[must_use]
    pub const fn reuse(&self) -> ReusePolicy {
        self.reuse
    }

    /// The authored ceiling, absent when the Summon authored none.
    #[must_use]
    pub const fn authored_ceiling(&self) -> Option<AuthoredDuration> {
        self.ceiling
    }

    /// The ceiling this attempt actually runs under.
    #[must_use]
    pub fn effective_ceiling(&self) -> Duration {
        EffectiveResourceCeilings::wall_clock_of(self.ceiling)
    }

    /// Every resource ceiling one attempt of this plan runs under, on
    /// `sandbox`.
    ///
    /// Resolved here, once, before the Waking is authorized: the record and the
    /// reuse key are both computed from this value, so the contract a history
    /// explains is the contract the key compared.
    #[must_use]
    pub fn effective_ceilings(&self, sandbox: SandboxKind) -> EffectiveResourceCeilings {
        EffectiveResourceCeilings::resolved(
            self.effective_ceiling(),
            capture_ceiling(self.capture_mode(StreamName::Stdout)),
            capture_ceiling(self.capture_mode(StreamName::Stderr)),
            sandbox,
        )
        .with_scratch_bytes(EffectiveResourceCeilings::scratch_bytes_of(self.scratch))
        .with_shared_memory_bytes(EffectiveResourceCeilings::shared_memory_bytes_of(
            self.shared_memory,
        ))
    }

    /// The effective retention policy for this Waking's unclaimed streams,
    /// derived once here through the definition layer's own accessor rather
    /// than through a second copy of the precedence rule.
    #[must_use]
    pub const fn diagnostic_capture(&self) -> DiagnosticCapture {
        self.diagnostic_capture
    }

    /// The same plan, whose payload reads `value` on its standard input.
    ///
    /// A builder step because the *declaration* is a fact of the Summon and the
    /// *value* is a fact of the resolved input set: the plan is built from the
    /// document and told the resolution, rather than resolving one itself.
    /// Nothing here re-derives which value was named — the caller resolved
    /// the Summon's declared `stdin` source.
    #[must_use]
    pub const fn reading(mut self, value: ContentDigest) -> Self {
        self.stdin_value = Some(value);
        self
    }

    /// The content identity the payload reads on its standard input, absent
    /// when nothing was declared.
    #[must_use]
    pub const fn stdin_value(&self) -> Option<ContentDigest> {
        self.stdin_value
    }

    /// What this Waking's `stream` reads for, and under what ceiling.
    ///
    /// One answer per stream, total over both, so a caller never has to decide
    /// what an absent entry meant. A stream a slot claims is a semantic capture
    /// under the slot's own effective ceiling; a stream nothing claims takes
    /// the effective retention policy.
    #[must_use]
    pub fn capture_mode(&self, stream: StreamName) -> CaptureMode {
        for slot in self.slots.values() {
            if let Some(declared) = slot.stream()
                && declared.stream == stream
            {
                return CaptureMode::Semantic {
                    limit: EffectiveResourceCeilings::stream_bytes_of(declared.limit),
                };
            }
        }
        match self.diagnostic_capture {
            DiagnosticCapture::Retain => CaptureMode::Diagnostic,
            DiagnosticCapture::Discard => CaptureMode::Discard,
        }
    }

    /// The declared slot that claims `stream`, when one does.
    #[must_use]
    pub fn stream_slot(&self, stream: StreamName) -> Option<(&Name, &SummonSlot)> {
        self.slots.iter().find(|(_, slot)| {
            slot.stream()
                .is_some_and(|declared| declared.stream == stream)
        })
    }

    #[must_use]
    pub const fn coordinates(&self) -> AttemptCoordinates {
        self.coordinates
    }

    /// Whether the Activation authorizes another attempt after this one.
    #[must_use]
    pub const fn authority(&self) -> &AttemptAuthority {
        &self.authority
    }

    /// A fresh identity for this physical attempt.
    ///
    /// Minted per attempt rather than derived from the Activation: the uniform
    /// durable identity law gives every independently created historical fact
    /// its own `UUIDv7`, and a Waking is one.
    #[must_use]
    pub fn mint_waking(&self) -> WakingId {
        WakingId::generate()
    }

    /// A fresh record identity of `kind`, for a record this attempt creates.
    #[must_use]
    pub fn mint_record(&self, kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_assembly::BoundScope;
    use giwri_grammar::{
        BindingKind, ConsumerRitual, ConsumerRitualDocument, RuntimeDefinition, ViewPath,
    };
    use giwri_ritual::ValidatedConsumerRitual;

    fn fixture(body: &str) -> ConsumerRitual {
        let document = format!(
            "giwri_schema = \"{giwri_schema_version}\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net = {{ capabilities = [\"network\"], env = {{ GIWRI_AGENT = \"one\" }} }}\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n{body}",
            giwri_schema_version = giwri_grammar::SCHEMA_VERSION
        );
        let ritual = ConsumerRitualDocument::parse(&document)
            .expect("the document parses")
            .into_plain()
            .unwrap();
        ValidatedConsumerRitual::validate(ritual.clone()).expect("the fixture is a valid Ritual");
        ritual
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> ConsumerSummon {
        fixture(body).summons[&Name::new("build").unwrap()].clone()
    }

    /// The Runtime that Summon selects, resolved by the same graph rule
    /// execution uses rather than by a second copy of it.
    fn runtime_of(body: &str) -> RuntimeDefinition {
        giwri_ritual::effective_runtime(&fixture(body), &Name::new("build").unwrap())
            .expect("every declared Summon resolves to one Runtime")
            .definition()
            .clone()
    }

    fn plan(body: &str) -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            Name::new("build").unwrap(),
            &summon(body),
            &runtime_of(body),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new([BoundScope::fresh(
                BindingKind::Create,
                ViewPath::new("/dist").unwrap(),
            )]),
        )
    }

    /// Every derived value is read from the definition layer's own rule rather
    /// than re-derived, which is what keeps one answer in the workspace.
    #[test]
    fn a_plan_derives_its_envelope_from_the_pinned_summon() {
        // `net` grants external effect authority, so this fixture declares
        // the default `never`: an `exact` Summon under an effectful Runtime is
        // a located validation error and never reaches a plan at all.
        let declared = plan(concat!(
            "runtime = \"net\"\n",
            "timeout = \"15m\"\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        ));

        assert_eq!(declared.command(), ["make"]);
        assert_eq!(declared.summon().as_str(), "build");
        assert_eq!(declared.reuse(), ReusePolicy::Never);
        assert_eq!(declared.capabilities(), [Capability::Network]);
        assert_eq!(
            plan("reuse = \"exact\"\n").reuse(),
            ReusePolicy::Exact,
            "a Summon under the private Runtime may assert determinism"
        );
        assert_eq!(
            declared.environment(),
            &BTreeMap::from([("GIWRI_AGENT".to_owned(), "one".to_owned())]),
            "the selected Runtime's authored env is the plan's environment"
        );
        assert_eq!(
            declared.authored_ceiling(),
            Some(AuthoredDuration::parse("15m").unwrap())
        );
        assert_eq!(declared.effective_ceiling(), Duration::from_secs(900));
        assert_eq!(declared.slots().len(), 1);
        assert_eq!(declared.view().scopes().len(), 1);
        assert_eq!(
            declared.ambiguous_retry(),
            AmbiguousRetry::Unsafe,
            "a network capability is declared external-effect authority"
        );
        assert_eq!(
            declared.resolved_inputs().kind(),
            RecordKind::ResolvedInputSet
        );
        assert!(format!("{declared:?}").contains("ActivationPlan"));
        assert_eq!(declared.clone(), declared);
    }

    #[test]
    fn an_undeclared_runtime_leaves_a_recorded_effective_ceiling_rather_than_none() {
        let bare = plan("");

        assert_eq!(bare.authored_ceiling(), None);
        assert_eq!(
            bare.effective_ceiling(),
            crate::resource_ceilings::DEFAULT_CEILING,
            "a Waking always runs under a ceiling, and the effective one is recordable"
        );
        assert_eq!(bare.capabilities(), []);
        assert!(
            bare.environment().is_empty(),
            "a Runtime declaring no env leaves the plan's environment empty"
        );
        assert_eq!(bare.reuse(), ReusePolicy::Never);
        assert_eq!(
            bare.ambiguous_retry(),
            AmbiguousRetry::Safe,
            "private execution is replayable by construction"
        );
        assert!(bare.slots().is_empty());
    }

    /// An authored `scratch` replaces the byte half of the footprint for this
    /// Summon's Wakings and nothing else: the entry half stays engine policy,
    /// an omitted key resolves to the build's default exactly as before, and
    /// the effective value reaches the reuse key through the envelope that
    /// records it.
    #[test]
    fn an_authored_scratch_is_the_wakings_effective_scratch_bytes() {
        use crate::exec_records::{EnvelopeScope, EnvelopeSummary};
        use crate::resource_ceilings::{
            DEFAULT_SCRATCH_BYTES, DEFAULT_SCRATCH_ENTRIES, EnforcementStatus, ResourceDimension,
        };

        let authored = plan("scratch = \"4GiB\"\n");
        let bare = plan("");
        for sandbox in [SandboxKind::LinuxNamespaces, SandboxKind::Unsandboxed] {
            let ceilings = authored.effective_ceilings(sandbox);
            assert_eq!(ceilings.scratch().bytes(), 4 << 30);
            assert_eq!(
                ceilings.scratch().entries(),
                DEFAULT_SCRATCH_ENTRIES,
                "the entry bound also caps the watchdog's walk, so it stays engine policy"
            );
            assert_eq!(
                ceilings.value(ResourceDimension::ScratchBytes),
                Some(4 << 30)
            );
            assert_eq!(
                bare.effective_ceilings(sandbox).scratch().bytes(),
                DEFAULT_SCRATCH_BYTES
            );
        }
        assert_eq!(
            authored
                .effective_ceilings(SandboxKind::Unsandboxed)
                .scratch_status(),
            EnforcementStatus::NotEstablished,
            "an authored value is recorded, and the development path still watches nothing"
        );

        let key = |plan: &ActivationPlan| {
            crate::reuse_key::ReuseKeyBody::new(
                plan.command().to_vec(),
                plan.environment().clone(),
                Vec::new(),
                Vec::new(),
                None,
                plan.slots().clone(),
                plan.secrets().to_vec(),
                EnvelopeSummary::new(
                    vec![EnvelopeScope::new(
                        ViewPath::new("/dist").unwrap(),
                        BindingKind::Create,
                    )],
                    giwri_sandbox::NetworkAuthority::Denied,
                    plan.effective_ceilings(SandboxKind::LinuxNamespaces),
                ),
                "sha256:abcdef",
            )
            .key()
        };
        assert_ne!(
            key(&authored),
            key(&bare),
            "two Summons differing only in scratch are two contracts"
        );
        assert_ne!(
            key(&plan("shared_memory = \"1GiB\"\n")),
            key(&bare),
            "and so are two differing only in shared memory"
        );
        assert_eq!(key(&plan("")), key(&bare));
    }

    /// An authored `shared_memory` replaces the byte half of that bound and
    /// nothing else, and the specification a backend is given states it.
    #[test]
    fn an_authored_shared_memory_is_the_wakings_effective_shared_memory_bytes() {
        use crate::resource_ceilings::{
            DEFAULT_SHARED_MEMORY_BYTES, DEFAULT_SHARED_MEMORY_ENTRIES, EnforcementStatus,
        };

        for (authored, bytes) in [
            ("shared_memory = \"1GiB\"\n", 1 << 30),
            ("", DEFAULT_SHARED_MEMORY_BYTES),
        ] {
            for (sandbox, status) in [
                (SandboxKind::LinuxNamespaces, EnforcementStatus::Enforced),
                (SandboxKind::Unsandboxed, EnforcementStatus::NotEstablished),
            ] {
                let held = plan(authored)
                    .effective_ceilings(sandbox)
                    .shared_memory()
                    .expect("every Waking this build authorizes states one");
                assert_eq!(
                    held.bound(),
                    giwri_sandbox::SharedMemoryBound::new(bytes, DEFAULT_SHARED_MEMORY_ENTRIES)
                );
                assert_eq!(held.status(), status);
            }
        }
    }

    #[test]
    fn attempt_coordinates_record_the_relationship_rather_than_a_budget() {
        let first = AttemptCoordinates::first();
        assert_eq!(first.ordinal(), 0);
        assert_eq!(first.previous(), None);
        assert_eq!(first, AttemptCoordinates::default());

        let earlier = WakingId::generate();
        let second = AttemptCoordinates::after(1, earlier);
        assert_eq!(second.ordinal(), 1);
        assert_eq!(second.previous(), Some(earlier));
        assert_ne!(second, first);
        assert!(format!("{second:?}").contains("AttemptCoordinates"));

        let planned = plan("")
            .at(second)
            .authorizing(AttemptAuthority::AnotherPermitted);
        assert_eq!(planned.coordinates(), second);
        assert_eq!(planned.authority(), &AttemptAuthority::AnotherPermitted);
        assert_eq!(
            plan("").authority(),
            &AttemptAuthority::Final,
            "an attempt settles its Activation unless another is authorized"
        );
    }

    /// The step is taken in the frozen order, and the two current-side
    /// refusals are answered before anything is looked up.
    #[test]
    fn reuse_planning_answers_the_current_side_before_it_looks_anything_up() {
        let key = any_key();
        // The answer a lookup *would* have given, so a current-side refusal
        // that leaked through would be visible as this reason rather than as
        // its own. A panicking closure would state the same law and would
        // leave a line no run ever reaches.
        let refuse = |_| -> Result<ReuseAnswer, ()> {
            Ok(ReuseAnswer::Miss {
                reason: MissReason::NoSource,
            })
        };

        assert_eq!(
            plan_reuse(ReusePolicy::Never, AttemptCoordinates::first(), key, refuse),
            Ok(None),
            "a declared `never` decides by declaration and mints no decision"
        );
        assert_eq!(
            plan_reuse(
                ReusePolicy::Exact,
                AttemptCoordinates::after(1, WakingId::generate()),
                key,
                refuse,
            ),
            Ok(Some(ReuseAnswer::Miss {
                reason: MissReason::RetryAttempt
            })),
        );
        assert_eq!(
            plan_reuse(
                ReusePolicy::Exact,
                AttemptCoordinates::first(),
                None,
                refuse,
            ),
            Ok(Some(ReuseAnswer::Miss {
                reason: MissReason::WeakRuntimeIdentity
            })),
        );
        assert_eq!(
            plan_reuse(ReusePolicy::Exact, AttemptCoordinates::first(), key, refuse),
            Ok(Some(ReuseAnswer::Miss {
                reason: MissReason::NoSource
            })),
            "and where the current side permits it, the lookup's own answer is the answer"
        );

        let source = RecordId::generate(RecordKind::ActivationResolution);
        assert_eq!(
            plan_reuse(
                ReusePolicy::Exact,
                AttemptCoordinates::first(),
                key,
                |asked| {
                    assert_eq!(Some(asked), key, "the lookup is asked about this contract");
                    Ok::<_, ()>(ReuseAnswer::Hit {
                        source,
                        witnesses: 1,
                    })
                },
            ),
            Ok(Some(ReuseAnswer::Hit {
                source,
                witnesses: 1
            })),
        );
        assert_eq!(
            plan_reuse(ReusePolicy::Exact, AttemptCoordinates::first(), key, |_| {
                Err("the histories could not be read")
            },),
            Err("the histories could not be read"),
            "a search that could not be performed is not a miss"
        );

        for outcome in ReuseOutcome::ALL {
            assert_eq!(ReuseOutcome::from_keyword(outcome.keyword()), Some(outcome));
            assert_eq!(outcome.to_string(), outcome.keyword());
        }
        assert_eq!(ReuseOutcome::Miss.keyword(), "miss");
        assert_eq!(ReuseOutcome::Hit.keyword(), "hit");
        assert_eq!(ReuseOutcome::from_keyword("substituted"), None);
        assert!(format!("{:?}", ReuseOutcome::Miss).contains("Miss"));
    }

    /// Any key at all: this test is about the ordering, not about what a
    /// contract digests to.
    fn any_key() -> Option<crate::reuse_key::ReuseKey> {
        crate::reuse_key::ReuseKey::of_recorded(
            &giwri_domain::ContentDigest::compute(
                giwri_domain::DigestDomain::ReuseKey,
                b"a contract",
            )
            .to_string(),
        )
    }

    /// Every attempt is an independently created historical fact and receives
    /// its own identity; nothing is derived from the Activation's.
    #[test]
    fn each_attempt_mints_its_own_durable_identity() {
        let planned = plan("");
        let first = planned.mint_waking();
        let second = planned.mint_waking();

        assert_ne!(first, second);
        assert_eq!(first.as_uuid().get_version_num(), 7);
        assert_ne!(first.as_uuid(), planned.activation().as_uuid());
        assert_ne!(
            planned.mint_record(RecordKind::Waking),
            planned.mint_record(RecordKind::Waking)
        );
        assert_eq!(
            planned.mint_record(RecordKind::WakingResult).kind(),
            RecordKind::WakingResult
        );
    }

    /// The two STDIO facts a plan resolves once: the effective retention
    /// policy, and the declaration whose value the payload reads.
    #[test]
    fn a_plan_resolves_its_stdio_declaration_and_its_retention_policy_once() {
        let bare = plan("");
        assert_eq!(bare.diagnostic_capture(), DiagnosticCapture::Retain);
        assert_eq!(bare.stdin_value(), None);

        // The plan is built from the Summon rather than from a graph, so the
        // declaration is read straight off one that names a producer this
        // fixture's single Summon has no reason to declare.
        let summon = ConsumerRitualDocument::parse(concat!(
            giwri_grammar::schema_line!(),
            "[ritual]\nruntime.local.capabilities = []\n\
             default-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n\
             diagnostic_capture = \"discard\"\nstdin = { from = \"produce.value\" }\n"
        ))
        .expect("the document parses")
        .ritual()
        .summons[&Name::new("build").unwrap()]
            .clone();
        let declared = ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            Name::new("build").unwrap(),
            &summon,
            &RuntimeDefinition::default(),
            None,
            RecordId::generate(RecordKind::ResolvedInputSet),
            ViewSpec::new(Vec::new()),
        );
        assert_eq!(declared.diagnostic_capture(), DiagnosticCapture::Discard);

        let value = giwri_domain::ContentDigest::compute(
            giwri_domain::DigestDomain::FileContent,
            b"the declared value",
        );
        assert_eq!(declared.reading(value).stdin_value(), Some(value));
    }

    fn gate_outcome(text: &str) -> giwri_grammar::GateOutcome {
        giwri_grammar::GateOutcome::from_authored(&toml::from_str(text).unwrap(), "outcome")
            .unwrap()
    }

    fn declared(slots: &[&str]) -> BTreeMap<Name, SummonSlot> {
        slots
            .iter()
            .map(|slot| {
                (
                    Name::new(*slot).unwrap(),
                    SummonSlot {
                        adapter: None,
                        kind: giwri_grammar::SlotKind::Json,
                        shape: None,
                    },
                )
            })
            .collect()
    }

    fn names(names: &[&str]) -> BTreeSet<Name> {
        names.iter().map(|name| Name::new(*name).unwrap()).collect()
    }

    /// One contract serves both families: an exit contract selects by code,
    /// a value contract by its sources' values, and each names the slots
    /// its selection requires.
    #[test]
    fn a_contract_selects_by_exit_or_by_value() {
        let exits = OutcomeContract::new(
            &declared(&["flags", "log"]),
            BTreeMap::from([
                (Name::new("pass").unwrap(), gate_outcome("exit=[0,3]")),
                (
                    Name::new("fail").unwrap(),
                    gate_outcome("exit=1\nslots=['log']"),
                ),
            ]),
        );
        assert!(exits.selector_sources().is_empty());
        assert_eq!(exits.common_slots(), &names(&["flags"]));
        let none = BTreeMap::new();
        assert_eq!(
            exits.select(3, &none),
            Some((names(&["pass"]), names(&["flags"])))
        );
        assert_eq!(
            exits.select(1, &none),
            Some((names(&["fail"]), names(&["flags", "log"])))
        );
        assert_eq!(
            exits.select(0, &none).map(|(labels, _)| labels),
            Some(names(&["pass"]))
        );
        assert_eq!(exits.select(9, &none), None, "an unclaimed nonzero exit");

        let values = OutcomeContract::new(
            &declared(&["verdict", "notes"]),
            BTreeMap::from([
                (
                    Name::new("go").unwrap(),
                    gate_outcome("value='verdict.level'\nge=2\nslots=['notes']"),
                ),
                (
                    Name::new("stop").unwrap(),
                    gate_outcome("value='verdict.level'\nlt=2"),
                ),
            ]),
        );
        assert_eq!(values.selector_sources(), names(&["verdict"]));
        assert_eq!(values.common_slots(), &names(&["verdict"]));
        let level = |level: i64| {
            BTreeMap::from([(
                Name::new("verdict").unwrap(),
                giwri_domain::CanonicalJson::parse(format!("{{\"level\":{level}}}").as_bytes())
                    .unwrap(),
            )])
        };
        assert_eq!(
            values.select(0, &level(3)),
            Some((names(&["go"]), names(&["notes", "verdict"])))
        );
        assert_eq!(
            values.select(0, &level(1)),
            Some((names(&["stop"]), names(&["verdict"])))
        );
        assert_eq!(
            values.select(1, &level(3)),
            None,
            "a value gate requires exit 0"
        );
        assert_eq!(
            values.select(0, &BTreeMap::new()),
            Some((BTreeSet::new(), names(&["verdict"]))),
            "an absent source selects nothing and is still required"
        );
        assert_eq!(values.selectors().len(), 2);
    }
}
