//! Coordinator-owned traversal of the elaborated execution graph.
//!
//! `docs/control-execution-semantics.md` settles the three rules this
//! traversal is:
//!
//! > For a Summon producer, edge activation is a **producer-side declared
//! > output policy**, not a property of the edge or a consumer-side gating
//! > rule. […] The **default Summon policy** is: activate all outgoing
//! > Summon-produced edges on `resolved`, activate none otherwise.
//!
//! > A consumer with multiple incoming dependencies becomes eligible when
//! > **every** incoming dependency has been decided according to its producer
//! > mechanism. […] Any Summon-produced incoming edge decided as not activated
//! > makes the consumer `skipped` under the default V1 AND-join rule.
//!
//! > A consumer whose Summon-produced incoming edge is not activated receives
//! > the ordinary `skipped` disposition through its own policy, so
//! > non-activation propagates by the same mechanism rather than a separate
//! > rule.
//!
//! There is no fourth rule for skips: a skipped Summon is decided, routes its
//! own policy on `skipped`, and its consumers ask the same AND-join question
//! about it that they would about any other producer. That is what makes the
//! propagation fall out rather than be implemented.
//!
//! Independent ready Activations are decided in batches. The coordinator
//! admits each Activation, delegates only physical Awakening work to the
//! decider, and applies returned dispositions and routes itself. A decider may
//! execute a batch concurrently under its local worker cap; batch member and
//! worker completion order do not define control flow.
//!
//! # Deciding is not running
//!
//! The traversal never runs anything itself. It asks an [`ActivationDecider`]
//! for each Activation's disposition, which is what keeps the graph rules
//! testable without a process and keeps the Waking lifecycle free of graph
//! bookkeeping. The executor-backed decider that runs actual Wakings composes
//! the two; it is not a third place where either rule lives.

use giwri_domain::ActivationId;
use giwri_domain::{RecordId, RecordKind};
use giwri_grammar::{Disposition, Name};
use giwri_ritual::{DerivedEdge, EffectivePolicy, ProducerKind, ValidatedRitual};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

/// Whatever decides what one Activation came to.
///
/// A decider that runs Wakings is one implementation; one that answers from a
/// table is another, and the traversal cannot tell them apart, which is the
/// point.
pub trait ActivationDecider {
    /// What prevented a decision. A decision that fails stops the traversal:
    /// continuing would mean deciding later Activations against a frontier
    /// GIWRI does not actually know.
    type Error;

    /// Whether this decider can persist the complete bounded-cycle protocol,
    /// including route decisions, obligations, exhaustion, and visit facts.
    /// The ordinary routed API refuses recurrence unless this is true.
    fn supports_bounded_cycles(&self) -> bool {
        false
    }

    /// Whether this decider can replay a bounded cycle from its recorded
    /// first visit and visit-scoped Activation identities.
    fn supports_bounded_cycle_resume(&self) -> bool {
        false
    }

    /// Reuses an Activation already admitted in this exact `LoopVisit` scope.
    fn resumed_activation_in_visit(
        &mut self,
        _summon: &Name,
        _visit: &crate::LoopVisitRecord,
    ) -> Option<ResumedActivation> {
        None
    }

    /// Creates and durably admits ordinal one before the bounded cycle entry
    /// Activation is visited. A decider that does not implement recurrence
    /// returns `None`; the visit-aware traversal treats that as an explicit
    /// refusal before admitting the entry Activation.
    ///
    /// # Errors
    ///
    /// Returns the implementation's failure to resolve first carries or
    /// durably admit the visit.
    fn first_loop_visit(
        &mut self,
        _entry: &Name,
    ) -> Result<Option<crate::LoopVisitRecord>, Self::Error> {
        Ok(None)
    }

    /// Records the identity and invocation-time origin of every visited
    /// Activation before the traversal asks whether it runs or is skipped.
    ///
    /// Implementations that do not persist provenance may leave this hook
    /// alone. A provenance writer uses it to durably admit the Activation
    /// before any input resolution, boundary crossing, reuse planning, or
    /// Waking authorization begins.
    ///
    /// # Errors
    ///
    /// Returns the implementation's own failure, which stops the traversal.
    fn visit(&mut self, _context: &ActivationContext) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Decides the Activation `activation` of the Summon `summon`, which every
    /// incoming dependency activated.
    ///
    /// # Errors
    ///
    /// Returns the implementation's own failure, which stops the traversal.
    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error>;

    /// Starts one physical Activation decision without deciding how its
    /// completion routes. The default implementation is synchronous; a local
    /// execution decider may enqueue the Awakening on `scope` and report
    /// `Pending`, allowing the coordinator to route another completed branch
    /// while this one is still running.
    ///
    /// # Errors
    ///
    /// Returns a refusal that prevents dispatch or a synchronous decision.
    fn dispatch<'scope>(
        &mut self,
        _scope: &'scope std::thread::Scope<'scope, '_>,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<DecisionDispatch, Self::Error>
    where
        Self: 'scope,
    {
        self.decide(summon, activation)
            .map(DecisionDispatch::Settled)
    }

    /// Waits for one previously dispatched Awakening to settle. The
    /// coordinator receives the identity and disposition, then alone applies
    /// routing. Synchronous deciders need no completion queue.
    ///
    /// # Errors
    ///
    /// Returns a failure to collect or durably settle a worker result.
    fn receive_completion(
        &mut self,
    ) -> Result<Option<(Name, ActivationId, Disposition)>, Self::Error> {
        Ok(None)
    }

    /// Decides one topologically independent batch. Implementations may run
    /// the physical Awakening work concurrently, but must return outcomes in
    /// the same order and must not create routing decisions from workers.
    /// The coordinator applies those outcomes and routes them only after this
    /// method returns.
    ///
    /// The default preserves the serial behavior of simple test deciders.
    ///
    /// # Errors
    ///
    /// Returns the first decision failure; a caller must not continue routing
    /// against an incomplete batch.
    fn decide_batch(
        &mut self,
        activations: &[(Name, ActivationId)],
    ) -> Result<Vec<Disposition>, Self::Error> {
        activations
            .iter()
            .map(|(summon, activation)| self.decide(summon, *activation))
            .collect()
    }

    /// Maximum number of physical Awakening decisions this decider may run at
    /// once. One means serial execution. Values are clamped by the caller to
    /// the supported local safety ceiling.
    fn max_in_flight(&self) -> usize {
        1
    }

    /// Replays one already-settled Activation without performing its effect
    /// again. A durable execution decider uses this hook to seed immutable
    /// output values for downstream routing; table-only deciders need no
    /// additional work.
    ///
    /// # Errors
    ///
    /// Returns the implementation's own failure, which stops the traversal.
    fn replay(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    /// The disposition whose policy outcomes this traversal may treat as
    /// activated after a decision. Ordinary execution uses the disposition
    /// returned by [`Self::decide`]; a metadata-only recovery probe may return
    /// `None` when that pending decision has no recorded outcome yet, so the
    /// probe never guesses which successors were authorized.
    fn disposition_for_routing(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        disposition: Disposition,
    ) -> Option<Disposition> {
        Some(disposition)
    }

    /// Supplies the finalized target set for an authored `route` on one
    /// settled Activation. Called only by [`traverse_routed`]; ordinary
    /// [`traverse`] continues to refuse value-sensitive routing. A durable
    /// implementation must admit the `RouteDecision` and its complete
    /// `EdgeObligation` set before returning these targets.
    ///
    /// `None` means the implementation cannot route this Activation and is a
    /// refusal, not an empty target set.
    ///
    /// # Errors
    ///
    /// Returns the implementation's own failure, which stops the traversal.
    fn route_targets(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
    ) -> Result<Option<BTreeSet<Name>>, Self::Error> {
        Ok(None)
    }

    /// Finalizes an authored route within one exact visit. If it admits the
    /// inferred back edge, `next_loop_visit` must be the visit admitted in the
    /// same durable transaction as its `RouteDecision` and obligations.
    ///
    /// # Errors
    ///
    /// Returns the decider's failure while it evaluates or records the route.
    fn route_targets_in_visit(
        &mut self,
        summon: &Name,
        activation: ActivationId,
        disposition: Disposition,
        _visit: &crate::LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        self.route_targets(summon, activation, disposition)
            .map(|targets| targets.map(RouteTargetSelection::without_next_visit))
    }

    /// Finalizes the selected successors of a legacy disposition policy. A
    /// durable recurrent scheduler uses this seam to record the policy result
    /// as a typed `PolicyDisposition` `RouteDecision` rather than keeping the
    /// decision implicit in the traversal.
    ///
    /// # Errors
    ///
    /// Returns the decider's failure while it records the policy outcome.
    fn policy_targets_in_visit(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
        targets: BTreeSet<Name>,
        _visit: &crate::LoopVisitRecord,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        Ok(Some(RouteTargetSelection::without_next_visit(targets)))
    }

    /// Finalizes a legacy disposition policy as a typed unordered target set
    /// in an acyclic routed traversal. Durable implementations use this seam
    /// to record policy outcomes and admit their path obligations just like an
    /// authored route, while table deciders retain the default behavior.
    ///
    /// # Errors
    ///
    /// Returns the decider's failure while it records the policy outcome.
    fn policy_targets(
        &mut self,
        _summon: &Name,
        _activation: ActivationId,
        _disposition: Disposition,
        _targets: BTreeSet<Name>,
    ) -> Result<Option<RouteTargetSelection>, Self::Error> {
        Ok(None)
    }

    /// Records that `summon`'s Activation is `skipped` because an incoming
    /// Summon-produced dependency was decided as not activated.
    ///
    /// A skip is an ordinary terminal disposition with no Waking behind it, so
    /// it is reported rather than decided: there is nothing to run and nothing
    /// to classify.
    ///
    /// # Errors
    ///
    /// Returns the implementation's own failure, which stops the traversal.
    fn skip(&mut self, summon: &Name, activation: ActivationId) -> Result<(), Self::Error>;
}

/// Whether an Activation was decided synchronously or is awaiting a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionDispatch {
    /// The decider already has the outcome; the coordinator must route it.
    Settled(Disposition),
    /// Physical Awakening is in flight; the coordinator must later collect it.
    Pending,
}

/// The admitted edge set returned by one visit-scoped scheduler decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteTargetSelection {
    targets: BTreeSet<Name>,
    next_loop_visit: Option<crate::LoopVisitRecord>,
}

impl RouteTargetSelection {
    /// The finalized admitted targets, after any visit-budget cap.
    #[must_use]
    pub const fn targets(&self) -> &BTreeSet<Name> {
        &self.targets
    }

    /// The next visit atomically admitted with the selected back edge.
    #[must_use]
    pub const fn next_loop_visit(&self) -> Option<&crate::LoopVisitRecord> {
        self.next_loop_visit.as_ref()
    }

    /// Constructs a target set that does not advance a bounded cycle.
    #[must_use]
    pub fn without_next_visit(targets: BTreeSet<Name>) -> Self {
        Self {
            targets,
            next_loop_visit: None,
        }
    }

    /// Constructs an admitted back-edge target set and its next visit.
    #[must_use]
    pub fn with_next_visit(
        targets: BTreeSet<Name>,
        next_loop_visit: crate::LoopVisitRecord,
    ) -> Self {
        Self {
            targets,
            next_loop_visit: Some(next_loop_visit),
        }
    }
}

/// Whether a root Activation's effective selection came from an explicit
/// invocation choice or the automatic one-entry rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntrySelectionSource {
    /// The invocation explicitly named one or more entries.
    Explicit,
    /// A sole declared entry was selected automatically.
    AutomaticSoleEntry,
}

/// One declared incoming edge and the predecessor Activation fact that
/// satisfies or fails it under the traversal's AND-join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationEdgeOrigin {
    producer: Name,
    producer_kind: ProducerKind,
    source_activation: Option<ActivationId>,
    activated: bool,
}

impl ActivationEdgeOrigin {
    /// Reconstructs the typed edge fact from a closed Activation record.
    pub(crate) fn from_recorded(
        producer: Name,
        producer_kind: ProducerKind,
        source_activation: Option<ActivationId>,
        activated: bool,
    ) -> Self {
        Self {
            producer,
            producer_kind,
            source_activation,
            activated,
        }
    }

    /// The producer Summon at the source of this edge.
    #[must_use]
    pub const fn producer(&self) -> &Name {
        &self.producer
    }

    /// Whether the declared producer is a Summon or a Gather.
    #[must_use]
    pub const fn producer_kind(&self) -> ProducerKind {
        self.producer_kind
    }

    /// The predecessor Activation this edge depends on.
    #[must_use]
    pub const fn source_activation(&self) -> Option<ActivationId> {
        self.source_activation
    }

    /// Whether the predecessor's recorded disposition activated this edge.
    #[must_use]
    pub const fn activated(&self) -> bool {
        self.activated
    }
}

/// Why the traversal created one visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationOrigin {
    /// A root Summon records whether this invocation selected it and how that
    /// selection was made. Unselected roots remain durable skipped visits.
    Entry {
        selected: bool,
        selection: EntrySelectionSource,
    },
    /// A non-root Summon records the full incoming edge set used by its
    /// AND-join, including edges that were not activated.
    IncomingEdges(Vec<ActivationEdgeOrigin>),
}

/// The identity and cause of one visit, made available to the decider before
/// it performs work for that Activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivationContext {
    summon: Name,
    activation: ActivationId,
    origin: ActivationOrigin,
    loop_visit: Option<crate::LoopVisitRecord>,
    obligations: Vec<RecordId>,
}

/// The prior durable state for one visited Activation when continuing a
/// selected branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumedActivation {
    activation: ActivationId,
    origin: ActivationOrigin,
    disposition: Option<Disposition>,
}

impl ResumedActivation {
    /// Creates one replay input from its original identity and origin.
    ///
    /// `disposition` is absent when the Activation remains unresolved or was
    /// only observed before its first attempt. A settled Activation is replayed
    /// through [`ActivationDecider::replay`] instead of being decided again.
    #[must_use]
    pub fn new(
        activation: ActivationId,
        origin: ActivationOrigin,
        disposition: Option<Disposition>,
    ) -> Self {
        Self {
            activation,
            origin,
            disposition,
        }
    }

    /// The identity this selected branch already recorded.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The original scheduler origin, which must still match the pinned graph.
    #[must_use]
    pub const fn origin(&self) -> &ActivationOrigin {
        &self.origin
    }

    /// The prior semantic fate, absent while this Activation remains open.
    #[must_use]
    pub const fn disposition(&self) -> Option<Disposition> {
        self.disposition
    }
}

impl ActivationContext {
    /// The Summon this Activation visits.
    #[must_use]
    pub const fn summon(&self) -> &Name {
        &self.summon
    }

    /// This visit's durable Activation identity.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The root-selection or predecessor-edge cause of this visit.
    #[must_use]
    pub const fn origin(&self) -> &ActivationOrigin {
        &self.origin
    }

    /// The admitted edge obligations authorizing this Activation, when the
    /// traversal is driven by durable control paths.
    #[must_use]
    pub fn obligations(&self) -> &[RecordId] {
        &self.obligations
    }

    /// The bounded-cycle visit that scopes this Activation, if any.
    #[must_use]
    pub const fn loop_visit(&self) -> Option<&crate::LoopVisitRecord> {
        self.loop_visit.as_ref()
    }

    /// Attach the exact durable visit that scopes this Activation.
    #[must_use]
    pub fn with_loop_visit(mut self, visit: &crate::LoopVisitRecord) -> Self {
        self.loop_visit = Some(visit.clone());
        self
    }

    /// Attach the exact admitted paths that authorize this Activation.
    ///
    /// # Errors
    ///
    /// Returns an error for wrong-family or non-canonical obligation IDs.
    pub fn with_obligations(
        mut self,
        obligations: Vec<RecordId>,
    ) -> Result<Self, crate::record_encoding::RecordDecodeError> {
        crate::provenance::validate_obligations(&obligations)?;
        self.obligations = obligations;
        Ok(self)
    }
}

/// One Activation the traversal decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    summon: Name,
    activation: ActivationId,
    loop_scope: Option<RecordId>,
    disposition: Disposition,
    attempted: bool,
}

impl Visit {
    /// The declared producer this Activation is a visit to.
    #[must_use]
    pub const fn summon(&self) -> &Name {
        &self.summon
    }

    /// This visit's durable Activation identity.
    #[must_use]
    pub const fn activation(&self) -> ActivationId {
        self.activation
    }

    /// The bounded-cycle visit that scopes this Activation, when any.
    #[must_use]
    pub const fn loop_visit(&self) -> Option<RecordId> {
        self.loop_scope
    }

    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        self.disposition
    }

    /// Whether the decider was asked to decide this Activation, as opposed to
    /// the traversal skipping it on the AND-join rule.
    #[must_use]
    pub const fn attempted(&self) -> bool {
        self.attempted
    }
}

/// Everything one traversal decided, in the order it decided it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traversal {
    visits: Vec<Visit>,
}

impl Traversal {
    /// Every Activation, in decision order.
    #[must_use]
    pub fn visits(&self) -> &[Visit] {
        &self.visits
    }

    /// The disposition `summon`'s Activation reached, when it was visited.
    #[must_use]
    pub fn disposition(&self, summon: &Name) -> Option<Disposition> {
        self.visits
            .iter()
            .find(|visit| &visit.summon == summon)
            .map(Visit::disposition)
    }

    /// The Summons whose Activations were actually attempted, in order.
    #[must_use]
    pub fn attempted(&self) -> Vec<&Name> {
        self.visits
            .iter()
            .filter(|visit| visit.attempted)
            .map(Visit::summon)
            .collect()
    }
}

/// Why a traversal could not be performed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraversalError<E> {
    /// A selected entry is not a declared entry of this Ritual.
    UndeclaredEntry(Name),
    /// A Ritual with two or more declared entries was invoked without a
    /// selection. Which entries activate is invocation-time selection, and
    /// guessing one would be inventing the invocation.
    NoEntrySelected(BTreeSet<Name>),
    /// The graph declares a producer this traversal cannot decide. V1 gathers
    /// have no terminal disposition and no output policy, so a sequential
    /// Summon traversal cannot route through one.
    UndecidableProducer(Name),
    /// The selected branch declares execution semantics this sequential
    /// traversal does not implement. This is checked before the first
    /// decider hook so an unsupported definition cannot admit partial state.
    UnsupportedExecution(UnsupportedExecution),
    /// The derived edges do not admit an order. Validation rejects cycles, so
    /// reaching this from a validated graph would itself be the bug it names.
    Unorderable(BTreeSet<Name>),
    /// The decider failed, and the traversal stopped rather than continuing
    /// against a frontier it no longer knows.
    Decision(E),
    /// The selected pinned graph no longer reproduces one recorded Activation
    /// origin, so branch-local routing cannot be resumed faithfully.
    ResumeOriginMismatch(Name),
    /// A prior fate contradicts the pinned graph's current AND-join result.
    ResumeDispositionMismatch(Name),
    /// A prior Activation names no visitable Summon in this graph.
    UnknownPriorActivation(Name),
    /// A routed traversal's decider did not provide the source's finalized
    /// route target set.
    RouteDecisionUnavailable(Name),
    /// A batched decider did not return exactly one disposition per requested
    /// Activation.
    DecisionCountMismatch { expected: usize, actual: usize },
    /// A dispatched Awakening remained pending but the decider had no result
    /// available when the coordinator attempted to collect one.
    DecisionCompletionUnavailable,
    /// A worker completed an Activation the coordinator did not dispatch.
    UnexpectedDecisionCompletion(ActivationId),
    /// A selected cycle path did not supply its first visit or the next visit
    /// atomically admitted with an activated back edge.
    LoopVisitUnavailable(Name),
    /// A routed traversal's decider selected a target that is not an outgoing
    /// derived edge of the source Summon.
    InvalidRouteTargets {
        summon: Name,
        targets: BTreeSet<Name>,
    },
}

/// A validated execution feature the selected traversal cannot honor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnsupportedExecution {
    /// Value-sensitive routing requires evaluating recorded slot values.
    Route(Name),
    /// Bounded recurrence requires per-visit state and cycle-aware scheduling.
    BoundedCycle(Name),
    /// An input uses a typed source or delivery with no legacy executor
    /// projection, such as invocation/visit values or environment delivery.
    TypedInput(Name),
}

/// Checks the selected, already-resolved entry set for semantics the current
/// sequential scheduler cannot execute. CLI callers can use this before
/// creating an admission Capture or `GraphInstance`; [`traverse`] repeats the
/// same check at its own durable-admission boundary.
#[must_use]
pub fn unsupported_execution(
    graph: &ValidatedRitual,
    resolved_entries: &BTreeSet<Name>,
) -> Option<UnsupportedExecution> {
    let reached = routed_reach(graph, resolved_entries.iter().collect());
    unsupported_execution_on_reach(graph, &reached, false, false)
}

/// Checks a routed scheduler's selected branch before durable admission.
///
/// Unlike [`unsupported_execution`], this permits acyclic route sites while
/// continuing to reject bounded cycles and typed execution shapes that the
/// caller does not implement.
#[must_use]
pub fn unsupported_execution_routed(
    graph: &ValidatedRitual,
    resolved_entries: &BTreeSet<Name>,
) -> Option<UnsupportedExecution> {
    let reached = routed_reach(graph, resolved_entries.iter().collect());
    unsupported_execution_on_reach(graph, &reached, true, false)
}

/// Checks a bounded routed scheduler's selected branch before admission.
#[must_use]
pub fn unsupported_execution_bounded_routed(
    graph: &ValidatedRitual,
    resolved_entries: &BTreeSet<Name>,
) -> Option<UnsupportedExecution> {
    let reached = routed_reach(graph, resolved_entries.iter().collect());
    unsupported_execution_on_reach(graph, &reached, true, true)
}

fn unsupported_execution_on_reach(
    graph: &ValidatedRitual,
    reached: &BTreeSet<&Name>,
    routes_supported: bool,
    bounded_cycles_supported: bool,
) -> Option<UnsupportedExecution> {
    if !bounded_cycles_supported
        && let Some(cycle) = graph.cycle()
        && cycle.members.iter().any(|member| reached.contains(member))
    {
        return Some(UnsupportedExecution::BoundedCycle(cycle.entry.clone()));
    }
    for summon_name in graph.summons() {
        if !reached.contains(summon_name) {
            continue;
        }
        let summon = &graph.ritual().summons[summon_name];
        if !routes_supported
            && graph
                .policy(summon_name)
                .is_some_and(|policy| policy.route().is_some())
        {
            return Some(UnsupportedExecution::Route(summon_name.clone()));
        }
        let supported_semantic_typed_inputs = summon
            .typed_inputs
            .iter()
            .filter(|input| match &input.source {
                giwri_grammar::InputValueSource::Semantic(
                    giwri_grammar::ValueSource::Invocation(_),
                ) => true,
                giwri_grammar::InputValueSource::Semantic(giwri_grammar::ValueSource::Visit(_)) => {
                    bounded_cycles_supported
                }
                _ => false,
            })
            .count();
        if summon.typed_inputs.len() != summon.inputs.len() + supported_semantic_typed_inputs {
            return Some(UnsupportedExecution::TypedInput(summon_name.clone()));
        }
        // A typed stdin source that is not mirrored by `summon.stdin` can
        // only be visit-scoped: definition-time validation rejects invocation
        // JSON as stdin, while a resolution source populates `summon.stdin`.
        // Visit-scoped stdin requires a bounded cycle, which the non-bounded
        // scheduler refused before entering this loop. The bounded scheduler
        // supports it, so no TypedStdin refusal remains reachable here.
    }
    None
}

impl fmt::Display for UnsupportedExecution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Route(name) => write!(f, "Summon '{name}' uses value-sensitive routing"),
            Self::BoundedCycle(name) => write!(f, "Ritual contains a bounded cycle at '{name}'"),
            Self::TypedInput(name) => write!(f, "Summon '{name}' uses typed input delivery"),
        }
    }
}

/// A root-entry selection that does not resolve against a Ritual's declared
/// entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntrySelectionError {
    /// An explicit choice is not one of the declared entries.
    UndeclaredEntry(Name),
    /// Several entries exist, but the invocation did not choose any.
    NoEntrySelected(BTreeSet<Name>),
}

/// Resolves the invocation's explicit entries or the automatic sole-entry
/// rule, without visiting the graph or creating Activation identities.
///
/// # Errors
///
/// Returns [`EntrySelectionError`] when an explicit entry is undeclared or
/// multiple entries require an explicit invocation choice.
pub fn resolve_entry_selection(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
) -> Result<BTreeSet<Name>, EntrySelectionError> {
    let declared = graph.entries();
    for name in selected {
        if !declared.contains(name) {
            return Err(EntrySelectionError::UndeclaredEntry(name.clone()));
        }
    }
    if !selected.is_empty() {
        return Ok(declared
            .iter()
            .filter(|name| selected.contains(*name))
            .cloned()
            .collect());
    }
    let mut entries = declared.iter();
    match (entries.next(), entries.next()) {
        (Some(sole), None) => Ok(BTreeSet::from([sole.clone()])),
        _ => Err(EntrySelectionError::NoEntrySelected(declared.clone())),
    }
}

// clone-accepted: owner-decision: giwri-cli's ExecErrorKind restates these two entry-selection messages; whether the CLI delegates to this Display or keeps its own wording is a cross-crate decision (giwri-cli already depends on giwri-engine)
impl<E: fmt::Display> fmt::Display for TraversalError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UndeclaredEntry(name) => {
                write!(f, "'{name}' is not a declared entry of this Ritual")
            }
            Self::NoEntrySelected(declared) => write!(
                f,
                "this Ritual declares {} entries and an invocation must select at least one of: {}",
                declared.len(),
                declared
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::UndecidableProducer(name) => write!(
                f,
                "'{name}' is not a Summon, and only a Summon reaches a terminal disposition this \
                 traversal can route on"
            ),
            Self::UnsupportedExecution(unsupported) => write!(
                f,
                "the selected execution path is not supported: {unsupported}"
            ),
            Self::Unorderable(remaining) => write!(
                f,
                "the derived edges admit no order over {}",
                remaining
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Decision(error) => error.fmt(f),
            Self::ResumeOriginMismatch(name) => write!(
                f,
                "the pinned graph no longer reproduces the recorded origin of Activation '{name}'"
            ),
            Self::ResumeDispositionMismatch(name) => write!(
                f,
                "the recorded fate of Activation '{name}' contradicts the pinned graph's routing"
            ),
            Self::UnknownPriorActivation(name) => write!(
                f,
                "the selected branch contains an Activation for unknown or unvisited Summon '{name}'"
            ),
            Self::RouteDecisionUnavailable(name) => write!(
                f,
                "the routed traversal has no finalized route decision for Summon '{name}'"
            ),
            Self::DecisionCountMismatch { expected, actual } => write!(
                f,
                "the scheduler requested {expected} Activation outcomes but received {actual}"
            ),
            Self::DecisionCompletionUnavailable => write!(
                f,
                "the scheduler has pending Awakening work but the decider returned no completion"
            ),
            Self::UnexpectedDecisionCompletion(activation) => write!(
                f,
                "the scheduler received an outcome for undispatched Activation '{activation}'"
            ),
            Self::LoopVisitUnavailable(name) => write!(
                f,
                "the bounded cycle at '{name}' has no durably admitted LoopVisit"
            ),
            Self::InvalidRouteTargets { summon, targets } => write!(
                f,
                "the route decision for Summon '{summon}' selected non-successor target(s): {}",
                targets
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for TraversalError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decision(error) => Some(error),
            _ => None,
        }
    }
}

/// Walks `graph` from `selected`, deciding one Activation at a time.
///
/// `selected` is the invocation-time entry selection. A Ritual with exactly one
/// declared entry needs none and selects it automatically; with two or more,
/// selection is mandatory. A declared entry that is not selected is decided as
/// `skipped` and propagates through the ordinary AND-join, which is how an
/// unselected branch's consumers become `skipped` without a second rule.
///
/// # Errors
///
/// Returns [`TraversalError`] when the entry selection is not one this Ritual
/// offers, when the graph declares a producer this traversal cannot route
/// through, or when the decider failed.
///
/// # Panics
///
/// Panics if the supposedly validated Ritual contains an edge whose producer
/// is absent from its graph; validated graph construction guarantees that
/// producer exists.
pub fn traverse<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    traverse_inner(graph, selected, None, false, false, None, decider)
}

/// Walks an acyclic routed graph from `selected`, using the decider's
/// finalized unordered target set at each routed Activation. Multi-predecessor
/// consumers retain the existing all-inputs AND-join behavior. Bounded cycles
/// and visit-scoped execution remain refused until the visit-aware scheduler
/// is used.
///
/// # Errors
///
/// Returns [`TraversalError`] for invalid selection, unsupported recurrence or
/// typed delivery, a missing route decision, a target not declared as an
/// outgoing edge, or a decider failure.
pub fn traverse_routed<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    traverse_inner(graph, selected, None, true, false, None, decider)
}

/// Walks a bounded recurrent graph with per-visit control state. The decider
/// must declare support for the complete durable cycle protocol and provide a
/// first visit plus an atomically admitted next visit whenever it selects the
/// inferred back edge.
///
/// # Errors
///
/// Returns the same selection, graph, route, and decider failures as
/// [`traverse_routed`], plus a refusal when the decider cannot provide the
/// required visit records.
pub fn traverse_bounded_routed<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    std::thread::scope(|scope| {
        traverse_inner(graph, selected, None, true, true, Some(scope), decider)
    })
}

/// Replays a bounded recurrent graph from its prior acyclic Activation set
/// and visit-scoped identities. The decider supplies the original first
/// `LoopVisit`; each recorded route must replay its admitted next visit.
///
/// # Errors
///
/// Returns the same selection, ordering, producer, and decider failures as
/// [`traverse_routed`], plus a refusal for an unknown prior Activation, an
/// origin/fate mismatch, or bounded-cycle resume when the decider does not
/// explicitly support it.
// clone-accepted: Bounded routed resume must perform the same prior-Activation admission check as acyclic replay, but dispatches into the visit-aware coordinator.
pub fn traverse_bounded_routed_resuming<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    prior: &BTreeMap<Name, ResumedActivation>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    let visitable: BTreeSet<&Name> = graph
        .summons()
        .iter()
        .filter(|summon| !graph.templates().contains(*summon))
        .collect();
    if let Some(name) = prior.keys().find(|name| !visitable.contains(name)) {
        return Err(TraversalError::UnknownPriorActivation(name.clone()));
    }
    std::thread::scope(|scope| {
        traverse_inner(
            graph,
            selected,
            Some(prior),
            true,
            true,
            Some(scope),
            decider,
        )
    })
}

/// Replays the pinned graph from recorded Activation identities and fates.
///
/// Existing Activations keep both their identity and original origin. Settled
/// Activations are supplied to [`ActivationDecider::replay`] so their immutable
/// outputs can be restored without repeating execution or boundary effects;
/// unresolved Activations are decided again under their original identity.
/// Summons absent at the selected cut receive fresh identities in this
/// continuation. `selected` must be the pinned entry selection.
///
/// # Errors
///
/// Returns the same selection, ordering, producer, and decider failures as
/// [`traverse`], plus a refusal for unknown prior Activations or an origin or
/// fate inconsistent with the pinned graph.
// clone-accepted: Acyclic legacy resume intentionally repeats the prior-Activation admission guard before invoking the non-routed coordinator.
pub fn traverse_resuming<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    prior: &BTreeMap<Name, ResumedActivation>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    let visitable: BTreeSet<&Name> = graph
        .summons()
        .iter()
        .filter(|summon| !graph.templates().contains(*summon))
        .collect();
    if let Some(name) = prior.keys().find(|name| !visitable.contains(name)) {
        return Err(TraversalError::UnknownPriorActivation(name.clone()));
    }
    traverse_inner(graph, selected, Some(prior), false, false, None, decider)
}

/// Replays or extends an acyclic routed graph from its recorded Activation
/// identities and fates. The decider must reuse each already-finalized route
/// decision rather than reevaluate its predicates; newly settled Activations
/// may create new decisions. Bounded cycles and visit-scoped execution remain
/// refused.
///
/// # Errors
///
/// Returns the same failures as [`traverse_routed`] and [`traverse_resuming`].
// clone-accepted: Acyclic routed resume shares the unknown-prior guard with bounded routing while enabling routed rather than legacy control decisions.
pub fn traverse_routed_resuming<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    prior: &BTreeMap<Name, ResumedActivation>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
    let visitable: BTreeSet<&Name> = graph
        .summons()
        .iter()
        .filter(|summon| !graph.templates().contains(*summon))
        .collect();
    if let Some(name) = prior.keys().find(|name| !visitable.contains(name)) {
        return Err(TraversalError::UnknownPriorActivation(name.clone()));
    }
    traverse_inner(graph, selected, Some(prior), true, false, None, decider)
}

#[expect(
    clippy::too_many_lines,
    reason = "the traversal keeps acyclic and bounded-cycle ordering at one validated admission boundary"
)]
fn traverse_inner<'scope, 'env, D>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    routes_supported: bool,
    bounded_cycles_supported: bool,
    scope: Option<&'scope std::thread::Scope<'scope, 'env>>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>>
where
    D: ActivationDecider + 'scope,
{
    let selection_source = if selected.is_empty() {
        EntrySelectionSource::AutomaticSoleEntry
    } else {
        EntrySelectionSource::Explicit
    };
    let selected = resolve_selection(graph, selected)?;
    // Every producer this traversal will have to route through must be one it
    // can route through. A gather reaches no terminal disposition and declares
    // no output policy, so a consumer downstream of one has an incoming
    // dependency this traversal could only decide by inventing an answer — and
    // deciding it as unactivated would silently skip a branch the workflow
    // declared. The refusal is stated up front rather than at the edge.
    //
    // Asked of the selection's own reach rather than of the whole graph. A
    // Ritual is allowed to declare more than any one invocation runs — that is
    // what an entry selection is *for* — and a branch this invocation never
    // enters is content, not a routing problem. Refusing the invocation because
    // some unselected branch happens to contain an Expansion would make an
    // unrelated part of the document decide whether a valid selection may run,
    // which is exactly the over-approximation [`reachable_from`] exists to
    // avoid. Select that branch and the refusal is back, at the same edge, for
    // the same reason.
    let reached = routed_reach(graph, selected.clone());
    // The legacy sequential scheduler knows only disposition-wide output
    // policies and producer-slot input bindings. New typed control and value
    // declarations must not fall through those approximations: in particular,
    // a route cannot be treated as an empty/default policy and a cycle cannot
    // be linearized by the ordinary topological visit order. Refuse the whole
    // selected invocation before `visit` can admit even its entry Activation.
    let bounded_cycles_supported = bounded_cycles_supported
        && decider.supports_bounded_cycles()
        && (prior.is_none() || decider.supports_bounded_cycle_resume());
    if let Some(unsupported) =
        unsupported_execution_on_reach(graph, &reached, routes_supported, bounded_cycles_supported)
    {
        return Err(TraversalError::UnsupportedExecution(unsupported));
    }
    for edge in graph.edges() {
        if !reached.contains(&edge.producer) && !reached.contains(&edge.consumer) {
            continue;
        }
        if graph.producer_kind(&edge.producer) != Some(ProducerKind::Summon) {
            return Err(TraversalError::UndecidableProducer(edge.producer.clone()));
        }
    }
    // Expansion templates are not visited: a template is instantiated by an
    // expansion site, and V1 has no runtime expansion, so nothing instantiates
    // one and nothing depends on one having been visited.
    let visitable: BTreeSet<&Name> = graph
        .summons()
        .iter()
        .filter(|summon| !graph.templates().contains(*summon))
        .collect();

    if bounded_cycles_supported
        && let Some(cycle) = graph.cycle()
        && cycle.members.iter().any(|member| reached.contains(member))
    {
        let (once_order, recurrent_order) = bounded_visit_orders(graph, &reached, &visitable)?;
        let mut state = TraversalState {
            visits: Vec::with_capacity(once_order.len() + recurrent_order.len()),
            routes_supported,
            bounded_cycles_supported: true,
            route_sites: reached,
            ..TraversalState::default()
        };
        for batch in order_batches_of(&once_order, graph.edges()) {
            let visits = visit_summons_in_scope(
                graph,
                &batch,
                &selected,
                selection_source,
                prior,
                decider,
                &mut state,
                None,
                None,
            )?;
            state.visits.extend(visits);
        }

        let loop_visit = decider
            .first_loop_visit(&cycle.entry)
            .map_err(TraversalError::Decision)?
            .ok_or_else(|| TraversalError::LoopVisitUnavailable(cycle.entry.clone()))?;
        if loop_visit.ordinal() != 1
            || loop_visit.cycle_entry() != &cycle.entry
            || loop_visit.budget() == 0
        {
            return Err(TraversalError::LoopVisitUnavailable(cycle.entry.clone()));
        }
        let body_edges: Vec<_> = graph
            .edges()
            .iter()
            .filter(|edge| {
                !(edge.producer == cycle.back_edge.0 && edge.consumer == cycle.back_edge.1)
            })
            .cloned()
            .collect();
        let recurrent_batches = order_batches_of(&recurrent_order, &body_edges);
        if let Some(scope) = scope {
            traverse_recurrent_evented(
                scope,
                graph,
                &selected,
                selection_source,
                prior,
                &recurrent_batches,
                loop_visit,
                decider,
                &mut state,
            )?;
        } else {
            let mut pending_visits = VecDeque::from([(loop_visit, None, 0)]);
            while let Some((loop_visit, previous_loop_visit, next_batch)) =
                pending_visits.pop_front()
            {
                state.next_loop_visit = None;
                let batch = recurrent_batches
                    .get(next_batch)
                    .expect("pending loop visits are admitted only for an existing batch");
                let visits = visit_summons_in_scope(
                    graph,
                    batch,
                    &selected,
                    selection_source,
                    prior,
                    decider,
                    &mut state,
                    Some(&loop_visit),
                    previous_loop_visit.as_ref(),
                )?;
                state.visits.extend(visits);

                let next_loop_visit = state.next_loop_visit.take();
                if next_batch + 1 < recurrent_batches.len() {
                    pending_visits.push_front((
                        loop_visit.clone(),
                        previous_loop_visit,
                        next_batch + 1,
                    ));
                }
                if let Some(next_loop_visit) = next_loop_visit {
                    pending_visits.push_front((next_loop_visit, Some(loop_visit), 0));
                }
            }
        }
        return Ok(Traversal {
            visits: state.visits,
        });
    }

    let order = order_of(&visitable, graph.edges())?;

    let mut state = TraversalState {
        visits: Vec::with_capacity(order.len()),
        routes_supported,
        bounded_cycles_supported,
        route_sites: reached,
        ..TraversalState::default()
    };
    for batch in order_batches_of(&order, graph.edges()) {
        let visits = visit_summons_in_scope(
            graph,
            &batch,
            &selected,
            selection_source,
            prior,
            decider,
            &mut state,
            None,
            None,
        )?;
        state.visits.extend(visits);
    }
    Ok(Traversal {
        visits: state.visits,
    })
}

#[derive(Default)]
struct TraversalState<'graph> {
    activated: BTreeSet<(&'graph Name, &'graph Name, LoopScopeKey)>,
    activation_by_summon: BTreeMap<(Name, LoopScopeKey), ActivationId>,
    visits: Vec<Visit>,
    routes_supported: bool,
    bounded_cycles_supported: bool,
    next_loop_visit: Option<crate::LoopVisitRecord>,
    route_sites: BTreeSet<&'graph Name>,
}

/// A B-tree-compatible spelling of the visit identity. `RecordId` is
/// deliberately not ordered; its UUID bytes are an opaque equality token here.
type LoopScopeKey = Option<[u8; 16]>;

fn loop_scope_key(visit: Option<&crate::LoopVisitRecord>) -> LoopScopeKey {
    visit.map(|visit| *visit.id().as_uuid().as_bytes())
}

fn order_batches_of<'graph>(
    order: &[&'graph Name],
    edges: &[DerivedEdge],
) -> Vec<Vec<&'graph Name>> {
    let mut depth_by_summon = BTreeMap::new();
    let mut batches: BTreeMap<usize, Vec<&'graph Name>> = BTreeMap::new();
    for summon in order {
        let depth = edges
            .iter()
            .filter(|edge| &edge.consumer == *summon)
            .filter_map(|edge| depth_by_summon.get(&edge.producer).copied())
            .max()
            .map_or(0, |depth| depth + 1);
        depth_by_summon.insert(*summon, depth);
        batches.entry(depth).or_default().push(*summon);
    }
    batches.into_values().collect()
}

struct PreparedVisit<'graph> {
    summon: &'graph Name,
    activation: ActivationId,
    loop_scope: Option<RecordId>,
    scope: LoopScopeKey,
    eligible: bool,
    resumed: Option<ResumedActivation>,
    loop_visit: Option<crate::LoopVisitRecord>,
}

struct RecurrentCursor<'graph> {
    visit: crate::LoopVisitRecord,
    previous: Option<crate::LoopVisitRecord>,
    next_batch: usize,
    jobs: VecDeque<PreparedVisit<'graph>>,
    outstanding: usize,
    queued: bool,
}

struct PendingRecurrentDecision<'graph> {
    cursor: CursorKey,
    visit: PreparedVisit<'graph>,
}

// clone-accepted: The standalone batch finish path and recurrent visit batch path both enforce identical settled/skipped consistency checks at their respective admission boundaries.
fn finish_prepared_visit<'graph, D: ActivationDecider>(
    graph: &'graph ValidatedRitual,
    visit: &PreparedVisit<'graph>,
    decision: Option<Disposition>,
    state: &mut TraversalState<'graph>,
    decider: &mut D,
) -> Result<Visit, TraversalError<D::Error>> {
    let disposition = if visit.eligible {
        match visit
            .resumed
            .as_ref()
            .and_then(ResumedActivation::disposition)
        {
            Some(Disposition::Skipped) => {
                return Err(TraversalError::ResumeDispositionMismatch(
                    visit.summon.clone(),
                ));
            }
            Some(disposition) => {
                decider
                    .replay(visit.summon, visit.activation, disposition)
                    .map_err(TraversalError::Decision)?;
                disposition
            }
            None => decision.ok_or(TraversalError::DecisionCountMismatch {
                expected: 1,
                actual: 0,
            })?,
        }
    } else {
        if visit
            .resumed
            .as_ref()
            .and_then(ResumedActivation::disposition)
            .is_some_and(|disposition| disposition != Disposition::Skipped)
        {
            return Err(TraversalError::ResumeDispositionMismatch(
                visit.summon.clone(),
            ));
        }
        decider
            .skip(visit.summon, visit.activation)
            .map_err(TraversalError::Decision)?;
        Disposition::Skipped
    };

    route_visit(
        graph,
        visit.summon,
        visit.activation,
        visit.scope,
        visit.loop_visit.as_ref(),
        disposition,
        state,
        decider,
    )?;
    Ok(Visit {
        summon: visit.summon.clone(),
        activation: visit.activation,
        loop_scope: visit.loop_scope,
        disposition,
        attempted: visit.eligible,
    })
}

type CursorKey = [u8; 16];

fn cursor_key(visit: &crate::LoopVisitRecord) -> CursorKey {
    *visit.id().as_uuid().as_bytes()
}

fn enqueue_loop_cursor(
    visit: crate::LoopVisitRecord,
    previous: Option<crate::LoopVisitRecord>,
    cursors: &mut BTreeMap<CursorKey, RecurrentCursor<'_>>,
    ready: &mut VecDeque<CursorKey>,
    known: &mut BTreeSet<CursorKey>,
    front: bool,
) {
    let key = cursor_key(&visit);
    if !known.insert(key) {
        return;
    }
    cursors.insert(
        key,
        RecurrentCursor {
            visit,
            previous,
            next_batch: 0,
            jobs: VecDeque::new(),
            outstanding: 0,
            queued: true,
        },
    );
    if front {
        ready.push_front(key);
    } else {
        ready.push_back(key);
    }
}

fn enqueue_admitted_next_visit<'graph>(
    state: &mut TraversalState<'graph>,
    current_visit: &crate::LoopVisitRecord,
    cursors: &mut BTreeMap<CursorKey, RecurrentCursor<'graph>>,
    ready: &mut VecDeque<CursorKey>,
    known: &mut BTreeSet<CursorKey>,
) {
    if let Some(next) = state.next_loop_visit.take() {
        enqueue_loop_cursor(
            next,
            Some(current_visit.clone()),
            cursors,
            ready,
            known,
            true,
        );
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "the local event coordinator owns graph topology, current visit lineage, admission state, and outstanding physical work"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one coordinator loop owns ready batches, worker completions, and cycle cursor advancement"
)]
// clone-accepted: Both worker-completion paths advance the same cursor state, but one handles immediate decisions and the other asynchronous completions; each must check for ready and finished batches.
fn traverse_recurrent_evented<'scope, 'env, 'graph, D>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    graph: &'graph ValidatedRitual,
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    recurrent_batches: &[Vec<&'graph Name>],
    first_visit: crate::LoopVisitRecord,
    decider: &mut D,
    state: &mut TraversalState<'graph>,
) -> Result<(), TraversalError<D::Error>>
where
    D: ActivationDecider + 'scope,
{
    let mut cursors = BTreeMap::new();
    let mut ready = VecDeque::new();
    let mut known = BTreeSet::new();
    enqueue_loop_cursor(
        first_visit,
        None,
        &mut cursors,
        &mut ready,
        &mut known,
        false,
    );
    let mut pending: BTreeMap<ActivationId, PendingRecurrentDecision<'graph>> = BTreeMap::new();
    let worker_limit = decider.max_in_flight().clamp(1, 64);

    while !ready.is_empty() || !pending.is_empty() {
        while pending.len() < worker_limit {
            let Some(key) = ready.pop_front() else {
                break;
            };
            let cursor = cursors
                .get_mut(&key)
                .expect("every ready key names a retained recurrent cursor");
            cursor.queued = false;

            if cursor.jobs.is_empty() {
                let visit = cursor.visit.clone();
                let previous = cursor.previous.clone();
                let batch = recurrent_batches
                    .get(cursor.next_batch)
                    .expect("ready recurrent cursors are unfinished");
                for summon in batch {
                    cursor.jobs.push_back(prepare_visit_in_scope(
                        graph,
                        summon,
                        selected,
                        selection_source,
                        prior,
                        decider,
                        state,
                        Some(&visit),
                        previous.as_ref(),
                    )?);
                }
            }

            while pending.len() < worker_limit {
                let Some(visit) = cursors
                    .get_mut(&key)
                    .and_then(|cursor| cursor.jobs.pop_front())
                else {
                    break;
                };
                let cursor_visit = cursors
                    .get(&key)
                    .expect("the current cursor remains live")
                    .visit
                    .clone();
                let settled_prior = visit
                    .resumed
                    .as_ref()
                    .and_then(ResumedActivation::disposition)
                    .is_some();
                if visit.eligible && !settled_prior {
                    match decider
                        .dispatch(scope, visit.summon, visit.activation)
                        .map_err(TraversalError::Decision)?
                    {
                        DecisionDispatch::Pending => {
                            let cursor = cursors
                                .get_mut(&key)
                                .expect("the current cursor remains live");
                            cursor.outstanding += 1;
                            pending.insert(
                                visit.activation,
                                PendingRecurrentDecision { cursor: key, visit },
                            );
                        }
                        DecisionDispatch::Settled(disposition) => {
                            let completed = finish_prepared_visit(
                                graph,
                                &visit,
                                Some(disposition),
                                state,
                                decider,
                            )?;
                            state.visits.push(completed);
                            enqueue_admitted_next_visit(
                                state,
                                &cursor_visit,
                                &mut cursors,
                                &mut ready,
                                &mut known,
                            );
                        }
                    }
                } else {
                    let completed = finish_prepared_visit(graph, &visit, None, state, decider)?;
                    state.visits.push(completed);
                    enqueue_admitted_next_visit(
                        state,
                        &cursor_visit,
                        &mut cursors,
                        &mut ready,
                        &mut known,
                    );
                }
            }

            let cursor = cursors
                .get_mut(&key)
                .expect("the current cursor remains live");
            if cursor.jobs.is_empty() && cursor.outstanding == 0 {
                cursor.next_batch += 1;
            }
            let ready_again = !cursor.jobs.is_empty()
                || (cursor.outstanding == 0 && cursor.next_batch < recurrent_batches.len());
            let finished = cursor.jobs.is_empty()
                && cursor.outstanding == 0
                && cursor.next_batch >= recurrent_batches.len();
            if finished {
                cursors.remove(&key);
            } else if ready_again && !cursor.queued {
                cursor.queued = true;
                ready.push_back(key);
            }
            if pending.len() >= worker_limit {
                break;
            }
        }

        if pending.is_empty() {
            continue;
        }
        let Some((summon, activation, disposition)) = decider
            .receive_completion()
            .map_err(TraversalError::Decision)?
        else {
            return Err(TraversalError::DecisionCompletionUnavailable);
        };
        let Some(pending_visit) = pending.remove(&activation) else {
            return Err(TraversalError::UnexpectedDecisionCompletion(activation));
        };
        if *pending_visit.visit.summon != summon {
            return Err(TraversalError::UnexpectedDecisionCompletion(activation));
        }
        let current_visit = cursors
            .get(&pending_visit.cursor)
            .expect("a cursor remains live while one of its decisions is pending")
            .visit
            .clone();
        let completed = finish_prepared_visit(
            graph,
            &pending_visit.visit,
            Some(disposition),
            state,
            decider,
        )?;
        state.visits.push(completed);
        enqueue_admitted_next_visit(state, &current_visit, &mut cursors, &mut ready, &mut known);

        let cursor = cursors
            .get_mut(&pending_visit.cursor)
            .expect("the current cursor remains live");
        cursor.outstanding -= 1;
        if cursor.jobs.is_empty() && cursor.outstanding == 0 {
            cursor.next_batch += 1;
        }
        let ready_again = !cursor.jobs.is_empty()
            || (cursor.outstanding == 0 && cursor.next_batch < recurrent_batches.len());
        let finished = cursor.jobs.is_empty()
            && cursor.outstanding == 0
            && cursor.next_batch >= recurrent_batches.len();
        if finished {
            cursors.remove(&pending_visit.cursor);
        } else if ready_again && !cursor.queued {
            cursor.queued = true;
            ready.push_back(pending_visit.cursor);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
// clone-accepted: The scoped visit executor and prepared-batch finisher independently enforce skip and replay consistency; their duplicated checks protect two scheduling entry paths.
fn visit_summons_in_scope<'graph, D: ActivationDecider>(
    graph: &'graph ValidatedRitual,
    summons: &[&'graph Name],
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    decider: &mut D,
    state: &mut TraversalState<'graph>,
    loop_visit: Option<&crate::LoopVisitRecord>,
    previous_loop_visit: Option<&crate::LoopVisitRecord>,
) -> Result<Vec<Visit>, TraversalError<D::Error>> {
    let mut prepared = Vec::with_capacity(summons.len());
    for summon in summons {
        prepared.push(prepare_visit_in_scope(
            graph,
            summon,
            selected,
            selection_source,
            prior,
            decider,
            state,
            loop_visit,
            previous_loop_visit,
        )?);
    }

    let batch: Vec<_> = prepared
        .iter()
        .filter(|visit| {
            visit.eligible
                && visit
                    .resumed
                    .as_ref()
                    .and_then(ResumedActivation::disposition)
                    .is_none()
        })
        .map(|visit| (visit.summon.clone(), visit.activation))
        .collect();
    let dispositions = decider
        .decide_batch(&batch)
        .map_err(TraversalError::Decision)?;
    if dispositions.len() != batch.len() {
        return Err(TraversalError::DecisionCountMismatch {
            expected: batch.len(),
            actual: dispositions.len(),
        });
    }
    let mut new_dispositions = batch
        .iter()
        .map(|(_, activation)| *activation)
        .zip(dispositions)
        .collect::<BTreeMap<_, _>>();

    let mut visits = Vec::with_capacity(prepared.len());
    for visit in prepared {
        let disposition = if visit.eligible {
            match visit
                .resumed
                .as_ref()
                .and_then(ResumedActivation::disposition)
            {
                Some(Disposition::Skipped) => {
                    return Err(TraversalError::ResumeDispositionMismatch(
                        visit.summon.clone(),
                    ));
                }
                Some(disposition) => {
                    decider
                        .replay(visit.summon, visit.activation, disposition)
                        .map_err(TraversalError::Decision)?;
                    disposition
                }
                None => new_dispositions
                    .remove(&visit.activation)
                    .expect("the batch contains every eligible unsettled Activation"),
            }
        } else {
            if visit
                .resumed
                .as_ref()
                .and_then(ResumedActivation::disposition)
                .is_some_and(|disposition| disposition != Disposition::Skipped)
            {
                return Err(TraversalError::ResumeDispositionMismatch(
                    visit.summon.clone(),
                ));
            }
            decider
                .skip(visit.summon, visit.activation)
                .map_err(TraversalError::Decision)?;
            Disposition::Skipped
        };
        route_visit(
            graph,
            visit.summon,
            visit.activation,
            visit.scope,
            visit.loop_visit.as_ref(),
            disposition,
            state,
            decider,
        )?;
        visits.push(Visit {
            summon: visit.summon.clone(),
            activation: visit.activation,
            loop_scope: visit.loop_scope,
            disposition,
            attempted: visit.eligible,
        });
    }
    Ok(visits)
}

#[allow(clippy::too_many_arguments)]
fn prepare_visit_in_scope<'graph, D: ActivationDecider>(
    graph: &'graph ValidatedRitual,
    summon: &'graph Name,
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    decider: &mut D,
    state: &mut TraversalState<'graph>,
    loop_visit: Option<&crate::LoopVisitRecord>,
    previous_loop_visit: Option<&crate::LoopVisitRecord>,
) -> Result<PreparedVisit<'graph>, TraversalError<D::Error>> {
    let visit_id = loop_visit.map(crate::LoopVisitRecord::id);
    let scope = loop_scope_key(loop_visit);
    let incoming: Vec<&DerivedEdge> = graph
        .edges()
        .iter()
        .filter(|edge| &edge.consumer == summon)
        .collect();
    let first_cycle_entry = loop_visit.is_some_and(|visit| {
        visit.ordinal() == 1
            && selected.contains(summon)
            && graph.cycle().is_some_and(|cycle| cycle.entry == *summon)
    });
    let eligible = if incoming.is_empty() {
        selected.contains(summon)
    } else {
        incoming.iter().all(|edge| {
            let is_back_edge = graph.cycle().is_some_and(|cycle| {
                edge.producer == cycle.back_edge.0 && edge.consumer == cycle.back_edge.1
            });
            (first_cycle_entry && is_back_edge)
                || state
                    .activated
                    .contains(&(&edge.producer, &edge.consumer, scope))
                || (scope.is_some()
                    && state
                        .activated
                        .contains(&(&edge.producer, &edge.consumer, None)))
                || (is_back_edge
                    && previous_loop_visit.is_some_and(|previous| {
                        state.activated.contains(&(
                            &edge.producer,
                            &edge.consumer,
                            loop_scope_key(Some(previous)),
                        ))
                    }))
        })
    };
    let origin = activation_origin(
        graph,
        summon,
        &incoming,
        selected,
        selection_source,
        state,
        scope,
        previous_loop_visit,
        first_cycle_entry,
    );
    let resumed = loop_visit
        .and_then(|visit| decider.resumed_activation_in_visit(summon, visit))
        .or_else(|| prior.and_then(|prior| prior.get(summon).cloned()));
    if resumed
        .as_ref()
        .is_some_and(|prior| prior.origin() != &origin)
    {
        return Err(TraversalError::ResumeOriginMismatch(summon.clone()));
    }
    let activation = resumed
        .as_ref()
        .map_or_else(ActivationId::generate, ResumedActivation::activation);
    let origin = resumed
        .as_ref()
        .map_or(origin, |prior| prior.origin().clone());
    let mut context = ActivationContext {
        summon: summon.clone(),
        activation,
        origin,
        loop_visit: None,
        obligations: Vec::new(),
    };
    if let Some(loop_visit) = loop_visit {
        context = context.with_loop_visit(loop_visit);
    }
    decider.visit(&context).map_err(TraversalError::Decision)?;
    state
        .activation_by_summon
        .insert((summon.clone(), scope), activation);
    Ok(PreparedVisit {
        summon,
        activation,
        loop_scope: visit_id,
        scope,
        eligible,
        resumed,
        loop_visit: loop_visit.cloned(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "routing needs the settled source, visit scope, accumulated path state, and recorder"
)]
fn route_visit<'graph, D: ActivationDecider>(
    graph: &'graph ValidatedRitual,
    summon: &'graph Name,
    activation: ActivationId,
    scope: LoopScopeKey,
    loop_visit: Option<&crate::LoopVisitRecord>,
    disposition: Disposition,
    state: &mut TraversalState<'graph>,
    decider: &mut D,
) -> Result<(), TraversalError<D::Error>> {
    // A skipped Activation that has neither an authored typed route nor
    // legacy successors on `skipped` is not a live path. Its absence is
    // already explained by its incoming edge decision, so requiring a fresh
    // route decision would invent authority for a branch no decision selected.
    if disposition == Disposition::Skipped
        && graph.policy(summon).is_some_and(|policy| {
            policy.route().is_none() && policy.successors(Disposition::Skipped).is_empty()
        })
    {
        return Ok(());
    }

    let policy = graph
        .policy(summon)
        .expect("every validated Summon has an effective policy");
    if state.routes_supported && state.route_sites.contains(summon) && policy.route().is_some() {
        let selection = if let Some(loop_visit) = loop_visit {
            decider
                .route_targets_in_visit(summon, activation, disposition, loop_visit)
                .map_err(TraversalError::Decision)?
        } else {
            decider
                .route_targets(summon, activation, disposition)
                .map(|targets| targets.map(RouteTargetSelection::without_next_visit))
                .map_err(TraversalError::Decision)?
        }
        .ok_or_else(|| TraversalError::RouteDecisionUnavailable(summon.clone()))?;
        apply_route_targets(graph, summon, scope, loop_visit, selection, state)?;
    } else if let Some(routing_disposition) =
        decider.disposition_for_routing(summon, activation, disposition)
    {
        if state.bounded_cycles_supported
            && let Some(loop_visit) = loop_visit
        {
            let targets = policy
                .successors(routing_disposition)
                .iter()
                .cloned()
                .collect();
            let selection = decider
                .policy_targets_in_visit(
                    summon,
                    activation,
                    routing_disposition,
                    targets,
                    loop_visit,
                )
                .map_err(TraversalError::Decision)?
                .ok_or_else(|| TraversalError::RouteDecisionUnavailable(summon.clone()))?;
            apply_route_targets(graph, summon, scope, Some(loop_visit), selection, state)?;
        } else if state.routes_supported {
            let targets = policy
                .successors(routing_disposition)
                .iter()
                .cloned()
                .collect();
            let selection = decider
                .policy_targets(summon, activation, routing_disposition, targets)
                .map_err(TraversalError::Decision)?;
            if let Some(selection) = selection {
                apply_route_targets(graph, summon, scope, None, selection, state)?;
            } else {
                record_activations(
                    policy,
                    routing_disposition,
                    summon,
                    graph.edges(),
                    &mut state.activated,
                    scope,
                );
            }
        } else {
            record_activations(
                policy,
                routing_disposition,
                summon,
                graph.edges(),
                &mut state.activated,
                scope,
            );
        }
    }
    Ok(())
}

fn apply_route_targets<'graph, E>(
    graph: &'graph ValidatedRitual,
    summon: &'graph Name,
    scope: LoopScopeKey,
    loop_visit: Option<&crate::LoopVisitRecord>,
    selection: RouteTargetSelection,
    state: &mut TraversalState<'graph>,
) -> Result<(), TraversalError<E>> {
    let successors: BTreeSet<_> = graph
        .edges()
        .iter()
        .filter(|edge| &edge.producer == summon)
        .map(|edge| edge.consumer.clone())
        .collect();
    let invalid: BTreeSet<_> = selection.targets.difference(&successors).cloned().collect();
    if !invalid.is_empty() {
        return Err(TraversalError::InvalidRouteTargets {
            summon: summon.clone(),
            targets: invalid,
        });
    }

    if let Some(cycle) = graph.cycle() {
        let is_back_edge_source = summon == &cycle.back_edge.0;
        let admits_back_edge =
            is_back_edge_source && selection.targets.contains(&cycle.back_edge.1);
        match (admits_back_edge, selection.next_loop_visit.as_ref()) {
            (true, Some(next)) => {
                let Some(previous) = loop_visit else {
                    return Err(TraversalError::RouteDecisionUnavailable(summon.clone()));
                };
                let follows = next.previous().is_some_and(|link| {
                    link.visit() == previous.id()
                        && link.back_edge_decision().kind() == RecordKind::RouteDecision
                });
                if next.cycle_entry() != &cycle.entry
                    || next.scope_continuation() != previous.scope_continuation()
                    || next.budget() != previous.budget()
                    || previous.ordinal().checked_add(1) != Some(next.ordinal())
                    || next.ordinal() > next.budget()
                    || !follows
                {
                    return Err(TraversalError::RouteDecisionUnavailable(summon.clone()));
                }
            }
            (true, None) | (false, Some(_)) => {
                return Err(TraversalError::RouteDecisionUnavailable(summon.clone()));
            }
            (false, None) => {}
        }
    } else if selection.next_loop_visit.is_some() {
        return Err(TraversalError::RouteDecisionUnavailable(summon.clone()));
    }

    for edge in graph.edges() {
        if &edge.producer == summon && selection.targets.contains(&edge.consumer) {
            state
                .activated
                .insert((&edge.producer, &edge.consumer, scope));
        }
    }
    if let Some(next) = selection.next_loop_visit
        && state
            .next_loop_visit
            .replace(next.clone())
            .is_some_and(|previous| previous != next)
    {
        return Err(TraversalError::RouteDecisionUnavailable(summon.clone()));
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "activation origin requires graph, scope, selected entry, and prior-visit facts"
)]
fn activation_origin<'graph>(
    graph: &'graph ValidatedRitual,
    summon: &Name,
    incoming: &[&'graph DerivedEdge],
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    state: &TraversalState<'graph>,
    scope: LoopScopeKey,
    previous_loop_visit: Option<&crate::LoopVisitRecord>,
    first_cycle_entry: bool,
) -> ActivationOrigin {
    if incoming.is_empty() || first_cycle_entry {
        return ActivationOrigin::Entry {
            selected: selected.contains(summon),
            selection: selection_source,
        };
    }
    ActivationOrigin::IncomingEdges(
        incoming
            .iter()
            .map(|edge| {
                let producer_kind = graph
                    .producer_kind(&edge.producer)
                    .expect("every validated edge has a declared producer");
                ActivationEdgeOrigin {
                    producer: edge.producer.clone(),
                    producer_kind,
                    source_activation: state
                        .activation_by_summon
                        .get(&(edge.producer.clone(), scope))
                        .or_else(|| {
                            let is_back_edge = graph.cycle().is_some_and(|cycle| {
                                edge.producer == cycle.back_edge.0
                                    && edge.consumer == cycle.back_edge.1
                            });
                            is_back_edge.then(|| {
                                previous_loop_visit.and_then(|previous| {
                                    state.activation_by_summon.get(&(
                                        edge.producer.clone(),
                                        loop_scope_key(Some(previous)),
                                    ))
                                })
                            })?
                        })
                        .or_else(|| {
                            scope.and_then(|_| {
                                state
                                    .activation_by_summon
                                    .get(&(edge.producer.clone(), None))
                            })
                        })
                        .copied(),
                    activated: state
                        .activated
                        .contains(&(&edge.producer, &edge.consumer, scope))
                        || previous_loop_visit.is_some_and(|previous| {
                            graph.cycle().is_some_and(|cycle| {
                                edge.producer == cycle.back_edge.0
                                    && edge.consumer == cycle.back_edge.1
                            }) && state.activated.contains(&(
                                &edge.producer,
                                &edge.consumer,
                                loop_scope_key(Some(previous)),
                            ))
                        })
                        || (scope.is_some()
                            && state
                                .activated
                                .contains(&(&edge.producer, &edge.consumer, None))),
                }
            })
            .collect(),
    )
}

/// Marks every outgoing edge this producer's policy activates for its
/// disposition.
fn record_activations<'graph>(
    policy: &EffectivePolicy,
    disposition: Disposition,
    producer: &'graph Name,
    edges: &'graph [DerivedEdge],
    activated: &mut BTreeSet<(&'graph Name, &'graph Name, LoopScopeKey)>,
    scope: LoopScopeKey,
) {
    let successors = policy.successors(disposition);
    for edge in edges {
        if &edge.producer == producer && successors.contains(&edge.consumer) {
            activated.insert((&edge.producer, &edge.consumer, scope));
        }
    }
}

/// Every Summon an invocation from `selected` could visit, as a set of names.
///
/// This is the static reach of a selection: the resolved entries plus the
/// transitive closure of the declared edges beneath them. It is deliberately an
/// over-approximation of what [`traverse`] will actually attempt, because which
/// successors a policy routes is not known until each Activation has reached a
/// disposition — so the only honest answer available *before* the traversal is
/// "every Summon this selection could put in front of the engine".
///
/// It exists for the one question a caller has to answer before traversing:
/// what capabilities must be in place for this invocation. Answering it from
/// every declared Summon instead makes an unrelated branch's requirements the
/// selection's own — a Ritual holding both a boundary entry and an ordinary
/// command entry would demand a payload sandbox to perform a Capture that never
/// launches anything. The selection is resolved here by the traversal's own
/// rule rather than a second copy of it, so "which entries did this invocation
/// choose" has one answer everywhere.
///
/// An unresolvable selection reaches nothing: the traversal that follows is
/// about to refuse it by name, and pre-flighting capabilities for an invocation
/// that will not run would be arranging for a refusal.
#[must_use]
pub fn reachable_from<'graph>(
    graph: &'graph ValidatedRitual,
    selected: &BTreeSet<Name>,
) -> BTreeSet<&'graph Name> {
    let Ok(entries) = resolve_selection::<()>(graph, selected) else {
        return BTreeSet::new();
    };
    reach_of_edges(graph, entries)
}

/// The closure of `entries` under the declared edges.
///
/// Split from [`reachable_from`] so the traversal can ask the same question of
/// the selection it has *already* resolved rather than resolving it a second
/// time — and, more to the point, so there is one definition of what a
/// selection reaches. Two would be two things to keep in step, and the answer
/// decides both which capabilities an invocation must have and which of the
/// graph's declared content its refusals are allowed to be about.
fn reach_of_edges<'graph>(
    graph: &'graph ValidatedRitual,
    entries: BTreeSet<&'graph Name>,
) -> BTreeSet<&'graph Name> {
    reach_over(entries, &declared_edges(graph))
}

/// The same closure, following the expansion wiring as well as the derived
/// edges.
///
/// Derived edges are not the whole of what a selection reaches. A collection
/// slot feeding an expansion site, the site's template, and the gather
/// projecting the site's population are declared connectivity too — carried by
/// [`ValidatedRitual::relations`] precisely because an expansion site is wiring
/// rather than a value producer and so never appears at the producer end of an
/// edge. A selection that reaches the Summon whose collection feeds an
/// expansion therefore reaches that expansion's gather, and any consumer of it.
///
/// The distinction from [`reachable_from`] is which question is being asked.
/// That one asks what *capabilities* an invocation must have in place, and a
/// V1 expansion instantiates nothing at runtime, so a template beneath one
/// demands nothing. This one asks which of the graph's declared content this
/// invocation's refusals are allowed to be about, and a gather this selection
/// routes through is very much about it.
fn routed_reach<'graph>(
    graph: &'graph ValidatedRitual,
    entries: BTreeSet<&'graph Name>,
) -> BTreeSet<&'graph Name> {
    let mut adjacency = declared_edges(graph);
    for relation in graph.relations() {
        adjacency
            .entry(&relation.producer)
            .or_default()
            .push(&relation.consumer);
    }
    reach_over(entries, &adjacency)
}

/// Consumers by producer, over the derived edges alone.
fn declared_edges(graph: &ValidatedRitual) -> BTreeMap<&Name, Vec<&Name>> {
    let mut consumers: BTreeMap<&Name, Vec<&Name>> = BTreeMap::new();
    for edge in graph.edges() {
        consumers
            .entry(&edge.producer)
            .or_default()
            .push(&edge.consumer);
    }
    consumers
}

/// The transitive closure of `entries` under `adjacency`.
///
/// The walk is stated once and the two questions above differ only in which
/// declared connectivity they hand it, so "what does this selection reach" has
/// one implementation whichever connectivity is meant.
///
/// The obvious spelling — rescan every edge, collect whatever is newly
/// reachable, repeat until nothing is — is quadratic in the shape rituals
/// actually have: a dependency chain discovers exactly one Summon per pass, so
/// a graph of V Summons and O(V) edges walks every edge V times and allocates a
/// fresh set on each of them. This runs before the traversal has done any of
/// its own work, so a long honest chain would pay that cost before anything
/// happened at all. An adjacency map and a worklist visit each edge once and
/// each Summon once instead.
fn reach_over<'graph>(
    entries: BTreeSet<&'graph Name>,
    adjacency: &BTreeMap<&'graph Name, Vec<&'graph Name>>,
) -> BTreeSet<&'graph Name> {
    let mut pending: Vec<&Name> = entries.iter().copied().collect();
    let mut reached = entries;
    while let Some(producer) = pending.pop() {
        for consumer in adjacency.get(producer).map_or(&[][..], Vec::as_slice) {
            // `insert` answers whether it was new, so membership is asked once
            // rather than once to filter and again to extend.
            if reached.insert(consumer) {
                pending.push(consumer);
            }
        }
    }
    reached
}

/// The entries this invocation activates.
fn resolve_selection<'graph, E>(
    graph: &'graph ValidatedRitual,
    selected: &BTreeSet<Name>,
) -> Result<BTreeSet<&'graph Name>, TraversalError<E>> {
    let resolved = resolve_entry_selection(graph, selected).map_err(|error| match error {
        EntrySelectionError::UndeclaredEntry(name) => TraversalError::UndeclaredEntry(name),
        EntrySelectionError::NoEntrySelected(entries) => TraversalError::NoEntrySelected(entries),
    })?;
    Ok(graph
        .entries()
        .iter()
        .filter(|entry| resolved.contains(*entry))
        .collect())
}

/// A deterministic order in which every producer follows its predecessors.
///
/// Kahn's algorithm over the derived edges, breaking ties by canonical name so
/// two replicas visit one graph in one order. Validation already rejects cycles,
/// so the unorderable arm is a guard rather than a case a validated graph can
/// reach — and it is a guard rather than a panic because a total function is
/// what lets it be tested against the shape it exists to refuse.
fn order_of<'graph, E>(
    visitable: &BTreeSet<&'graph Name>,
    edges: &[DerivedEdge],
) -> Result<Vec<&'graph Name>, TraversalError<E>> {
    let mut pending: BTreeMap<&Name, BTreeSet<&Name>> = visitable
        .iter()
        .map(|name| (*name, BTreeSet::new()))
        .collect();
    for edge in edges {
        if let Some(predecessors) = pending.get_mut(&edge.consumer)
            && visitable.contains(&edge.producer)
        {
            predecessors.insert(&edge.producer);
        }
    }

    let mut ordered = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        let Some(next) = pending
            .iter()
            .find(|(_, predecessors)| predecessors.is_empty())
            .map(|(name, _)| *name)
        else {
            return Err(TraversalError::Unorderable(
                pending.keys().map(|name| (*name).clone()).collect(),
            ));
        };
        pending.remove(next);
        for predecessors in pending.values_mut() {
            predecessors.remove(next);
        }
        ordered.push(next);
    }
    Ok(ordered)
}

/// Partitions one selected recurrent graph into its once-only prefix and its
/// cycle-scoped body plus exit descendants. The inferred back edge is omitted
/// only from the per-visit artifact order; it remains control connectivity and
/// is consumed by the scheduler after the source Activation is routed.
fn bounded_visit_orders<'graph, E>(
    graph: &'graph ValidatedRitual,
    reached: &BTreeSet<&'graph Name>,
    visitable: &BTreeSet<&'graph Name>,
) -> Result<(Vec<&'graph Name>, Vec<&'graph Name>), TraversalError<E>> {
    let Some(cycle) = graph.cycle() else {
        return Ok((order_of(visitable, graph.edges())?, Vec::new()));
    };
    let mut scoped: BTreeSet<&Name> = cycle
        .members
        .iter()
        .filter(|member| reached.contains(member))
        .collect();
    let mut pending: Vec<&Name> = scoped.iter().copied().collect();
    while let Some(producer) = pending.pop() {
        for edge in graph
            .edges()
            .iter()
            .filter(|edge| &edge.producer == producer)
        {
            if reached.contains(&edge.consumer) && scoped.insert(&edge.consumer) {
                pending.push(&edge.consumer);
            }
        }
    }

    let once: BTreeSet<&Name> = visitable.difference(&scoped).copied().collect();
    let recurrent: BTreeSet<&Name> = visitable.intersection(&scoped).copied().collect();
    let once_order = order_of(&once, graph.edges())?;
    let body_edges: Vec<_> = graph
        .edges()
        .iter()
        .filter(|edge| !(edge.producer == cycle.back_edge.0 && edge.consumer == cycle.back_edge.1))
        .cloned()
        .collect();
    let recurrent_order = order_of(&recurrent, &body_edges)?;
    Ok((once_order, recurrent_order))
}

#[cfg(test)]
#[path = "scheduler/tests.rs"]
mod tests;
