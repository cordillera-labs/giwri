//! Everything one physical attempt is planned from, and the reuse decision
//! that stands between a coherent input set and a Waking.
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

use crate::terminal::AttemptAuthority;
use crate::view_assembly::ViewSpec;
use giwri_core::{ActivationId, ExecutionContinuationId, RecordId, RecordKind, WakingId};
use giwri_definition::{
    AmbiguousRetry, AuthoredDuration, Capability, Name, ReusePolicy, RuntimeDefinition, Summon,
    SummonSlot,
};
use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

/// The wall-clock ceiling a Waking runs under when its Summon authors none.
///
/// A ceiling is not optional: the sandbox refuses a specification without one,
/// and an unbounded Waking is one an interruption can never distinguish from a
/// slow one. The value is stated here rather than left implicit, and the
/// *effective* ceiling — authored or this — is recorded on every Waking, so a
/// history never has to be read against a build's private assumption.
pub const DEFAULT_CEILING: Duration = Duration::from_secs(3_600);

/// What reuse planning decided for one Activation.
///
/// The vocabulary is deliberately wider than M2's one answer: `Miss` is not the
/// absence of a decision, it is the decision, and a recorded miss is what makes
/// the step auditable before substitution exists to be audited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReuseOutcome {
    /// No prior result was substituted; a physical attempt is required.
    Miss,
}

impl ReuseOutcome {
    /// The stable spelling every Waking records this decision as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Miss => "miss",
        }
    }

    /// The decision a recorded spelling names, or `None` when it names none.
    #[must_use]
    pub fn from_keyword(value: &str) -> Option<Self> {
        [Self::Miss]
            .into_iter()
            .find(|outcome| outcome.keyword() == value)
    }
}

impl fmt::Display for ReuseOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// Applies the Summon's reuse policy to this Activation.
///
/// Always a miss. `ReusePolicy::Never` is the settled default and misses by
/// declaration; `ReusePolicy::Exact` misses because exact substitution is not
/// implemented, and answering it any other way would be claiming a prior result
/// this build never looked for. Both are recorded as the same decision, because
/// a miss is a miss whatever produced it — *why* it missed is the policy, which
/// the pinned definition already carries.
#[must_use]
pub const fn plan_reuse(policy: ReusePolicy) -> ReuseOutcome {
    match policy {
        ReusePolicy::Never | ReusePolicy::Exact => ReuseOutcome::Miss,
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
    environment: BTreeMap<String, String>,
    ambiguous_retry: AmbiguousRetry,
    reuse: ReusePolicy,
    ceiling: Option<AuthoredDuration>,
    coordinates: AttemptCoordinates,
    authority: AttemptAuthority,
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
    /// [`Summon::effective_ambiguous_retry`] rather than from a second copy of
    /// that rule, and the reuse policy and ceiling are read rather than
    /// guessed.
    #[must_use]
    pub fn of_summon(
        activation: ActivationId,
        continuation: ExecutionContinuationId,
        summon_name: Name,
        summon: &Summon,
        runtime: &RuntimeDefinition,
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
            environment: runtime.env.clone(),
            ambiguous_retry: summon.effective_ambiguous_retry(runtime),
            reuse: summon.reuse.unwrap_or_default(),
            ceiling: summon.timeout,
            coordinates: AttemptCoordinates::first(),
            authority: AttemptAuthority::Final,
        }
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
    pub const fn authorizing(mut self, authority: AttemptAuthority) -> Self {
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

    /// The selected Runtime's authored non-secret environment (R4).
    ///
    /// This is the authored half of the effective process environment; see
    /// [`crate::process_environment::EffectiveEnvironment::compose`] for how it
    /// combines with a provider-default contribution.
    #[must_use]
    pub const fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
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
        self.ceiling
            .map_or(DEFAULT_CEILING, AuthoredDuration::to_duration)
    }

    #[must_use]
    pub const fn coordinates(&self) -> AttemptCoordinates {
        self.coordinates
    }

    /// Whether the Activation authorizes another attempt after this one.
    #[must_use]
    pub const fn authority(&self) -> AttemptAuthority {
        self.authority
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
    use giwri_definition::{
        BindingKind, RitualDocument, RuntimeDefinition, ValidatedRitual, ViewPath,
    };

    fn fixture(body: &str) -> ValidatedRitual {
        let document = format!(
            "giwri_schema = \"0.3.0\"\n\n[ritual]\nruntime.local.capabilities = []\nruntime.net = {{ capabilities = [\"network\"], env = {{ GIWRI_AGENT = \"one\" }} }}\ndefault-runtime = \"local\"\nname = \"r\"\nentries = [\"build\"]\n\n\
             [ritual.summon.build]\ncommand = [\"make\"]\n{body}"
        );
        let ritual = RitualDocument::parse(&document)
            .expect("the document parses")
            .ritual;
        ValidatedRitual::validate(ritual).expect("the fixture is a valid graph")
    }

    /// The Summon this fixture declares.
    fn summon(body: &str) -> Summon {
        fixture(body).ritual().summons[&Name::new("build").unwrap()].clone()
    }

    /// The Runtime that Summon selects, resolved by the same graph rule
    /// execution uses rather than by a second copy of it.
    fn runtime_of(body: &str) -> RuntimeDefinition {
        fixture(body)
            .runtime(&Name::new("build").unwrap())
            .expect("every declared Summon resolves to one Runtime")
            .clone()
    }

    fn plan(body: &str) -> ActivationPlan {
        ActivationPlan::of_summon(
            ActivationId::generate(),
            ExecutionContinuationId::generate(),
            Name::new("build").unwrap(),
            &summon(body),
            &runtime_of(body),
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
        let declared = plan(concat!(
            "reuse = \"exact\"\n",
            "runtime = \"net\"\n",
            "timeout = \"15m\"\n",
            "slots.report = { path = \"/dist/report.txt\", kind = \"file\" }\n",
        ));

        assert_eq!(declared.command(), ["make"]);
        assert_eq!(declared.summon().as_str(), "build");
        assert_eq!(declared.reuse(), ReusePolicy::Exact);
        assert_eq!(declared.capabilities(), [Capability::Network]);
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
            DEFAULT_CEILING,
            "a Waking always runs under a ceiling, and the effective one is recordable"
        );
        assert!(bare.capabilities().is_empty());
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
        assert_eq!(planned.authority(), AttemptAuthority::AnotherPermitted);
        assert_eq!(
            plan("").authority(),
            AttemptAuthority::Final,
            "an attempt settles its Activation unless another is authorized"
        );
    }

    /// The step is taken and answered, so a later slice replaces the answer
    /// rather than inserting a stage the frozen ordering puts before the Waking.
    #[test]
    fn reuse_planning_is_reached_and_always_misses() {
        for policy in [ReusePolicy::Never, ReusePolicy::Exact] {
            assert_eq!(plan_reuse(policy), ReuseOutcome::Miss, "for {policy:?}");
        }
        assert_eq!(ReuseOutcome::Miss.keyword(), "miss");
        assert_eq!(ReuseOutcome::Miss.to_string(), "miss");
        assert!(format!("{:?}", ReuseOutcome::Miss).contains("Miss"));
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
}
