//! Walking the elaborated graph, one Waking at a time.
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
//! # Sequential, and saying so
//!
//! One Activation is decided at a time, in a deterministic order. That is a
//! correctness choice, not a performance one:
//!
//! > Large graph cardinality is distinct from execution concurrency, which is
//! > controlled separately by compatible Servitors and declared
//! > resources/capabilities.
//!
//! A fan-out of a thousand consumers is a thousand Activations this traversal
//! visits one after another. Nothing about the traversal would have to change
//! to run them concurrently; nothing about it pretends to.
//!
//! # Deciding is not running
//!
//! The traversal never runs anything itself. It asks an [`ActivationDecider`]
//! for each Activation's disposition, which is what keeps the graph rules
//! testable without a process and keeps the Waking lifecycle free of graph
//! bookkeeping. The executor-backed decider that runs actual Wakings composes
//! the two; it is not a third place where either rule lives.

use giwri_domain::ActivationId;
use giwri_grammar::{Disposition, Name};
use giwri_ritual::{DerivedEdge, EffectivePolicy, ProducerKind, ValidatedRitual};
use std::collections::{BTreeMap, BTreeSet};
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
}

/// One Activation the traversal decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visit {
    summon: Name,
    activation: ActivationId,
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
    traverse_inner(graph, selected, None, decider)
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
    traverse_inner(graph, selected, Some(prior), decider)
}

fn traverse_inner<D: ActivationDecider>(
    graph: &ValidatedRitual,
    selected: &BTreeSet<Name>,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    decider: &mut D,
) -> Result<Traversal, TraversalError<D::Error>> {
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

    let order = order_of(&visitable, graph.edges())?;

    let mut state = TraversalState {
        visits: Vec::with_capacity(order.len()),
        ..TraversalState::default()
    };
    for summon in order {
        let visit = visit_summon(
            graph,
            summon,
            &selected,
            selection_source,
            prior,
            decider,
            &mut state,
        )?;
        state.visits.push(visit);
    }
    Ok(Traversal {
        visits: state.visits,
    })
}

#[derive(Default)]
struct TraversalState<'graph> {
    activated: BTreeSet<(&'graph Name, &'graph Name)>,
    activation_by_summon: BTreeMap<Name, ActivationId>,
    visits: Vec<Visit>,
}

fn visit_summon<'graph, D: ActivationDecider>(
    graph: &'graph ValidatedRitual,
    summon: &'graph Name,
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    prior: Option<&BTreeMap<Name, ResumedActivation>>,
    decider: &mut D,
    state: &mut TraversalState<'graph>,
) -> Result<Visit, TraversalError<D::Error>> {
    let incoming: Vec<&DerivedEdge> = graph
        .edges()
        .iter()
        .filter(|edge| &edge.consumer == summon)
        .collect();
    let eligible = if incoming.is_empty() {
        selected.contains(summon)
    } else {
        incoming
            .iter()
            .all(|edge| state.activated.contains(&(&edge.producer, &edge.consumer)))
    };
    let origin = activation_origin(
        graph,
        summon,
        &incoming,
        selected,
        selection_source,
        &state.activated,
        &state.activation_by_summon,
    );
    let resumed = prior.and_then(|prior| prior.get(summon));
    if resumed.is_some_and(|prior| prior.origin() != &origin) {
        return Err(TraversalError::ResumeOriginMismatch(summon.clone()));
    }
    let activation = resumed.map_or_else(ActivationId::generate, ResumedActivation::activation);
    let origin = resumed.map_or(origin, |prior| prior.origin().clone());
    let context = ActivationContext {
        summon: summon.clone(),
        activation,
        origin,
    };
    decider.visit(&context).map_err(TraversalError::Decision)?;
    state
        .activation_by_summon
        .insert(summon.clone(), activation);
    let disposition = decide_disposition(summon, activation, eligible, resumed, decider)?;
    if let Some(policy) = graph.policy(summon)
        && let Some(routing_disposition) =
            decider.disposition_for_routing(summon, activation, disposition)
    {
        record_activations(
            policy,
            routing_disposition,
            summon,
            graph.edges(),
            &mut state.activated,
        );
    }
    Ok(Visit {
        summon: summon.clone(),
        activation,
        disposition,
        attempted: eligible,
    })
}

fn activation_origin<'graph>(
    graph: &'graph ValidatedRitual,
    summon: &Name,
    incoming: &[&'graph DerivedEdge],
    selected: &BTreeSet<&'graph Name>,
    selection_source: EntrySelectionSource,
    activated: &BTreeSet<(&'graph Name, &'graph Name)>,
    activation_by_summon: &BTreeMap<Name, ActivationId>,
) -> ActivationOrigin {
    if incoming.is_empty() {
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
                    source_activation: activation_by_summon.get(&edge.producer).copied(),
                    activated: activated.contains(&(&edge.producer, &edge.consumer)),
                }
            })
            .collect(),
    )
}

fn decide_disposition<D: ActivationDecider>(
    summon: &Name,
    activation: ActivationId,
    eligible: bool,
    resumed: Option<&ResumedActivation>,
    decider: &mut D,
) -> Result<Disposition, TraversalError<D::Error>> {
    if eligible {
        match resumed.and_then(ResumedActivation::disposition) {
            Some(Disposition::Skipped) => {
                Err(TraversalError::ResumeDispositionMismatch(summon.clone()))
            }
            Some(disposition) => {
                decider
                    .replay(summon, activation, disposition)
                    .map_err(TraversalError::Decision)?;
                Ok(disposition)
            }
            None => decider
                .decide(summon, activation)
                .map_err(TraversalError::Decision),
        }
    } else {
        if resumed
            .and_then(ResumedActivation::disposition)
            .is_some_and(|disposition| disposition != Disposition::Skipped)
        {
            return Err(TraversalError::ResumeDispositionMismatch(summon.clone()));
        }
        decider
            .skip(summon, activation)
            .map_err(TraversalError::Decision)?;
        Ok(Disposition::Skipped)
    }
}

/// Marks every outgoing edge this producer's policy activates for its
/// disposition.
fn record_activations<'graph>(
    policy: &EffectivePolicy,
    disposition: Disposition,
    producer: &'graph Name,
    edges: &'graph [DerivedEdge],
    activated: &mut BTreeSet<(&'graph Name, &'graph Name)>,
) {
    let successors = policy.successors(disposition);
    for edge in edges {
        if &edge.producer == producer && successors.contains(&edge.consumer) {
            activated.insert((&edge.producer, &edge.consumer));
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
    edges: &'graph [DerivedEdge],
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

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::RitualDocument;
    use giwri_ritual::EdgeBinding;
    use std::io;

    fn name(value: &str) -> Name {
        Name::new(value).expect("a canonical producer name")
    }

    fn incoming_edges(origin: &ActivationOrigin) -> Option<&[ActivationEdgeOrigin]> {
        match origin {
            ActivationOrigin::IncomingEdges(edges) => Some(edges),
            ActivationOrigin::Entry { .. } => None,
        }
    }

    fn graph(body: &str) -> ValidatedRitual {
        let document = format!("giwri_schema = \"0.5.0\"\n\n{body}");
        ValidatedRitual::validate(
            RitualDocument::parse(&document)
                .expect("the document parses")
                .ritual,
        )
        .expect("the graph validates")
    }

    /// Which of a decider's two answers refuses.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Refuses {
        Nothing,
        Deciding,
        Skipping,
    }

    /// A decider that answers from a table and records what it was asked, so a
    /// traversal's rules can be tested without a process.
    ///
    /// It is one type rather than three so that `traverse` is instantiated once
    /// for it: a generic function's coverage is measured per instantiation, and
    /// three near-identical doubles would each leave the others' paths
    /// unmeasured.
    #[derive(Debug)]
    struct Tabulated {
        answers: BTreeMap<String, Disposition>,
        refuses: Refuses,
        decided: Vec<String>,
        skipped: Vec<String>,
        contexts: Vec<ActivationContext>,
        lifecycle: Vec<(String, &'static str)>,
        replayed: Vec<String>,
    }

    impl Default for Tabulated {
        fn default() -> Self {
            Self {
                answers: BTreeMap::new(),
                refuses: Refuses::Nothing,
                decided: Vec::new(),
                skipped: Vec::new(),
                contexts: Vec::new(),
                lifecycle: Vec::new(),
                replayed: Vec::new(),
            }
        }
    }

    impl Tabulated {
        fn answering(pairs: &[(&str, Disposition)]) -> Self {
            Self {
                answers: pairs
                    .iter()
                    .map(|(name, disposition)| ((*name).to_owned(), *disposition))
                    .collect(),
                ..Self::default()
            }
        }

        fn refusing(refuses: Refuses) -> Self {
            Self {
                // Deciding the entry as failed is what makes the traversal
                // reach a skip at all, so a skip-refusing decider has something
                // to refuse.
                answers: BTreeMap::from([("build".to_owned(), Disposition::ExecutionFailed)]),
                refuses,
                ..Self::default()
            }
        }
    }

    const REFUSED: &str = "the decider refused";

    impl ActivationDecider for Tabulated {
        type Error = String;

        fn visit(&mut self, context: &ActivationContext) -> Result<(), Self::Error> {
            self.contexts.push(context.clone());
            self.lifecycle
                .push((context.summon().as_str().to_owned(), "visit"));
            Ok(())
        }

        fn decide(
            &mut self,
            summon: &Name,
            _activation: ActivationId,
        ) -> Result<Disposition, Self::Error> {
            self.lifecycle.push((summon.as_str().to_owned(), "decide"));
            if self.refuses == Refuses::Deciding {
                return Err(REFUSED.to_owned());
            }
            self.decided.push(summon.as_str().to_owned());
            Ok(self
                .answers
                .get(summon.as_str())
                .copied()
                .unwrap_or(Disposition::Resolved))
        }

        fn skip(&mut self, summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
            self.lifecycle.push((summon.as_str().to_owned(), "skip"));
            if self.refuses == Refuses::Skipping {
                return Err(REFUSED.to_owned());
            }
            self.skipped.push(summon.as_str().to_owned());
            Ok(())
        }

        fn replay(
            &mut self,
            summon: &Name,
            _activation: ActivationId,
            _disposition: Disposition,
        ) -> Result<(), Self::Error> {
            self.lifecycle.push((summon.as_str().to_owned(), "replay"));
            self.replayed.push(summon.as_str().to_owned());
            Ok(())
        }
    }

    const CHAIN: &str = concat!(
        "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"chain\"\nentries = [\"build\"]\n\n",
        "[ritual.summon.build]\ncommand = [\"make\"]\n",
        "slots.out = { path = \"/dist\", kind = \"tree\" }\n\n",
        "[ritual.summon.test]\ncommand = [\"test\"]\n",
        "input = [{ from = \"build.out\", target = \"/app\", access = \"read\" }]\n\n",
        "[ritual.summon.report]\ncommand = [\"report\"]\nafter = [\"test\"]\n",
    );

    /// What an invocation must have in place is decided by what it can reach,
    /// and an unselected branch is not reachable.
    ///
    /// The reach is the selection plus the declared edges beneath it, taken
    /// without regard to which successors a policy would route: what a
    /// disposition will be is not known before the traversal, and the caller
    /// asking this is asking *before* it.
    #[test]
    fn the_reach_of_a_selection_stops_at_the_branches_it_did_not_choose() {
        let forked = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"forked\"\nentries = [\"observe\", \"build\"]\n\n",
            "[ritual.summon.observe]\ncommand = [\"look\"]\n",
            "slots.out = { path = \"/o\", kind = \"tree\" }\n\n",
            "[ritual.summon.build]\ncommand = [\"make\"]\n",
            "slots.out = { path = \"/b\", kind = \"tree\" }\n\n",
            "[ritual.summon.package]\ncommand = [\"pack\"]\n",
            "input = [{ from = \"build.out\", target = \"/b\", access = \"read\" }]\n",
        );
        let built = graph(forked);

        assert_eq!(
            reachable_from(&built, &BTreeSet::from([name("observe")])),
            BTreeSet::from([&name("observe")]),
            "a selection reaches its own entry and nothing the other branch declares"
        );
        assert_eq!(
            reachable_from(&built, &BTreeSet::from([name("build")])),
            BTreeSet::from([&name("build"), &name("package")]),
            "and everything the declared edges put beneath it, however it resolves"
        );

        // A single-entry Ritual needs no selection, exactly as the traversal
        // needs none, because the reach is resolved by the traversal's own rule.
        assert_eq!(
            reachable_from(&graph(CHAIN), &BTreeSet::new()),
            BTreeSet::from([&name("build"), &name("test"), &name("report")])
        );

        // A selection this Ritual does not offer, and an absent selection where
        // one is mandatory, both reach nothing: the traversal that follows is
        // about to refuse the invocation by name, and arranging capabilities
        // for it would be arranging for a refusal.
        assert!(reachable_from(&built, &BTreeSet::from([name("absent")])).is_empty());
        assert!(reachable_from(&built, &BTreeSet::new()).is_empty());
    }

    #[test]
    fn a_chain_is_walked_in_dependency_order_one_activation_at_a_time() {
        let mut decider = Tabulated::default();
        let traversal = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider).unwrap();

        assert_eq!(decider.decided, ["build", "test", "report"]);
        assert!(decider.skipped.is_empty());
        assert_eq!(
            traversal.attempted(),
            [&name("build"), &name("test"), &name("report")]
        );
        for visit in traversal.visits() {
            assert_eq!(visit.disposition(), Disposition::Resolved);
            assert!(visit.attempted());
        }

        // Every visit is its own independently created Activation, and no
        // identity is derived from another.
        let identities: BTreeSet<_> = traversal.visits().iter().map(Visit::activation).collect();
        assert_eq!(identities.len(), 3);
        assert_eq!(
            traversal.disposition(&name("test")),
            Some(Disposition::Resolved)
        );
        assert_eq!(traversal.disposition(&name("absent")), None);
        assert!(format!("{traversal:?}").contains("Traversal"));
        assert_eq!(traversal.clone(), traversal);
    }

    #[test]
    fn an_unknown_pending_outcome_does_not_guess_successor_routing() {
        struct UnknownOutcome;

        impl ActivationDecider for UnknownOutcome {
            type Error = std::convert::Infallible;

            fn decide(&mut self, _: &Name, _: ActivationId) -> Result<Disposition, Self::Error> {
                Ok(Disposition::ExecutionFailed)
            }

            fn disposition_for_routing(
                &mut self,
                summon: &Name,
                _: ActivationId,
                disposition: Disposition,
            ) -> Option<Disposition> {
                (summon.as_str() != "build").then_some(disposition)
            }

            fn skip(&mut self, _: &Name, _: ActivationId) -> Result<(), Self::Error> {
                Ok(())
            }
        }

        let ritual = graph(concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
            "name = \"unknown-outcome\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"true\"]\n",
            "policy.execution_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"true\"]\n",
        ));

        let traversal = traverse(&ritual, &BTreeSet::new(), &mut UnknownOutcome).unwrap();

        assert_eq!(traversal.attempted(), [&name("build")]);
        assert_eq!(
            traversal.disposition(&name("diagnose")),
            Some(Disposition::Skipped)
        );
    }

    #[test]
    fn resuming_replays_settled_identity_and_allocates_new_downstream_visits() {
        let ritual = graph(CHAIN);
        let mut first_decider = Tabulated::default();
        let first = traverse(&ritual, &BTreeSet::new(), &mut first_decider).unwrap();
        let build_origin = first_decider
            .contexts
            .iter()
            .find(|context| context.summon().as_str() == "build")
            .unwrap()
            .origin()
            .clone();
        let build_activation = first
            .visits()
            .iter()
            .find(|visit| visit.summon().as_str() == "build")
            .unwrap()
            .activation();
        let prior = BTreeMap::from([(
            name("build"),
            ResumedActivation::new(build_activation, build_origin, Some(Disposition::Resolved)),
        )]);

        let mut resumed_decider = Tabulated::default();
        let resumed =
            traverse_resuming(&ritual, &BTreeSet::new(), &prior, &mut resumed_decider).unwrap();

        let resumed_build = resumed
            .visits()
            .iter()
            .find(|visit| visit.summon().as_str() == "build")
            .unwrap();
        assert_eq!(resumed_build.activation(), build_activation);
        assert_eq!(resumed_build.disposition(), Disposition::Resolved);
        assert_eq!(resumed_decider.replayed, ["build"]);
        assert_eq!(resumed_decider.decided, ["test", "report"]);
        assert_ne!(
            resumed
                .visits()
                .iter()
                .find(|visit| visit.summon().as_str() == "test")
                .unwrap()
                .activation(),
            build_activation
        );
    }

    #[test]
    fn resuming_refuses_when_the_pinned_graph_changes_an_activation_origin() {
        let prior = BTreeMap::from([(
            name("build"),
            ResumedActivation::new(
                ActivationId::generate(),
                ActivationOrigin::Entry {
                    selected: false,
                    selection: EntrySelectionSource::AutomaticSoleEntry,
                },
                None,
            ),
        )]);
        let error = traverse_resuming(
            &graph(CHAIN),
            &BTreeSet::new(),
            &prior,
            &mut Tabulated::default(),
        )
        .unwrap_err();
        assert_eq!(error, TraversalError::ResumeOriginMismatch(name("build")));
    }

    #[test]
    fn resuming_rejects_unknown_prior_names_and_inconsistent_recorded_fates() {
        let ritual = graph(CHAIN);
        let unknown = BTreeMap::from([(
            name("not_a_summon"),
            ResumedActivation::new(
                ActivationId::generate(),
                ActivationOrigin::Entry {
                    selected: true,
                    selection: EntrySelectionSource::AutomaticSoleEntry,
                },
                None,
            ),
        )]);
        assert_eq!(
            traverse_resuming(
                &ritual,
                &BTreeSet::new(),
                &unknown,
                &mut Tabulated::default()
            )
            .unwrap_err(),
            TraversalError::UnknownPriorActivation(name("not_a_summon"))
        );

        let mut completed = Tabulated::default();
        let settled = traverse(&ritual, &BTreeSet::new(), &mut completed).unwrap();
        let build = settled
            .visits()
            .iter()
            .find(|visit| visit.summon().as_str() == "build")
            .unwrap();
        let build_origin = completed
            .contexts
            .iter()
            .find(|context| context.summon().as_str() == "build")
            .unwrap()
            .origin()
            .clone();
        let skipped_eligible = BTreeMap::from([(
            name("build"),
            ResumedActivation::new(build.activation(), build_origin, Some(Disposition::Skipped)),
        )]);
        assert_eq!(
            traverse_resuming(
                &ritual,
                &BTreeSet::new(),
                &skipped_eligible,
                &mut Tabulated::default(),
            )
            .unwrap_err(),
            TraversalError::ResumeDispositionMismatch(name("build"))
        );

        let mut failed = Tabulated::answering(&[("build", Disposition::ExecutionFailed)]);
        let first = traverse(&ritual, &BTreeSet::new(), &mut failed).unwrap();
        let prior: BTreeMap<_, _> = first
            .visits()
            .iter()
            .map(|visit| {
                let origin = failed
                    .contexts
                    .iter()
                    .find(|context| context.summon() == visit.summon())
                    .unwrap()
                    .origin()
                    .clone();
                let disposition = match visit.summon().as_str() {
                    "build" => Disposition::ExecutionFailed,
                    "test" => Disposition::Resolved,
                    _ => Disposition::Skipped,
                };
                (
                    visit.summon().clone(),
                    ResumedActivation::new(visit.activation(), origin, Some(disposition)),
                )
            })
            .collect();
        assert_eq!(
            traverse_resuming(&ritual, &BTreeSet::new(), &prior, &mut Tabulated::default())
                .unwrap_err(),
            TraversalError::ResumeDispositionMismatch(name("test"))
        );
    }

    /// The default policy activates nothing but `resolved`, so a failure stops
    /// the branch and the stop propagates as ordinary skips.
    #[test]
    fn a_failure_under_the_default_policy_skips_everything_downstream() {
        let mut decider = Tabulated::answering(&[("build", Disposition::ExecutionFailed)]);
        let traversal = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider).unwrap();

        assert_eq!(decider.decided, ["build"], "only the entry ever runs");
        assert_eq!(decider.skipped, ["test", "report"]);
        assert_eq!(
            traversal.disposition(&name("build")),
            Some(Disposition::ExecutionFailed)
        );
        for downstream in ["test", "report"] {
            assert_eq!(
                traversal.disposition(&name(downstream)),
                Some(Disposition::Skipped),
                "for {downstream}"
            );
        }
        assert_eq!(traversal.attempted(), [&name("build")]);
        assert!(
            traversal
                .visits()
                .iter()
                .filter(|visit| !visit.attempted())
                .all(|visit| visit.disposition() == Disposition::Skipped),
            "a skip is a decided disposition, not an absence of one"
        );
    }

    /// A declared failure route runs on the disposition that activates it, and
    /// the successors the disposition does *not* name are skipped.
    #[test]
    fn a_declared_policy_routes_each_disposition_to_its_own_successors() {
        let routed = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"routed\"\nentries = [\"build\"]\n\n",
            "[ritual.summon.build]\ncommand = [\"make\"]\n",
            "slots.out = { path = \"/dist\", kind = \"tree\" }\n",
            "policy.resolved = [\"ship\"]\n",
            "policy.contract_failed = [\"diagnose\"]\n\n",
            "[ritual.summon.ship]\ncommand = [\"ship\"]\n",
            "input = [{ from = \"build.out\", target = \"/app\", access = \"read\" }]\n\n",
            "[ritual.summon.diagnose]\ncommand = [\"why\"]\n",
            "input = [{ evidence-from = \"build.out\", target = \"/app\", access = \"read\" }]\n",
        );

        let failed = traverse(
            &graph(routed),
            &BTreeSet::new(),
            &mut Tabulated::answering(&[("build", Disposition::ContractFailed)]),
        )
        .unwrap();
        assert_eq!(
            failed.disposition(&name("diagnose")),
            Some(Disposition::Resolved),
            "the failure route runs on the disposition that activates it"
        );
        assert_eq!(
            failed.disposition(&name("ship")),
            Some(Disposition::Skipped)
        );

        let resolved =
            traverse(&graph(routed), &BTreeSet::new(), &mut Tabulated::default()).unwrap();
        assert_eq!(
            resolved.disposition(&name("ship")),
            Some(Disposition::Resolved)
        );
        assert_eq!(
            resolved.disposition(&name("diagnose")),
            Some(Disposition::Skipped),
            "and the route the disposition does not name is skipped, not left pending"
        );
    }

    /// The AND-join: one non-activated incoming edge is enough, even when
    /// every other predecessor resolved.
    #[test]
    fn a_consumer_is_skipped_when_any_one_incoming_dependency_is_not_activated() {
        let joined = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"join\"\nentries = [\"left\", \"right\"]\n\n",
            "[ritual.summon.left]\ncommand = [\"l\"]\n",
            "slots.out = { path = \"/l\", kind = \"tree\" }\n\n",
            "[ritual.summon.right]\ncommand = [\"r\"]\n",
            "slots.out = { path = \"/r\", kind = \"tree\" }\n\n",
            "[ritual.summon.merge]\ncommand = [\"m\"]\ninput = [\n",
            "  { from = \"left.out\", target = \"/left\", access = \"read\" },\n",
            "  { from = \"right.out\", target = \"/right\", access = \"read\" },\n]\n",
        );
        let both = BTreeSet::from([name("left"), name("right")]);

        let mut decider = Tabulated::answering(&[("right", Disposition::ExecutionFailed)]);
        let traversal = traverse(&graph(joined), &both, &mut decider).unwrap();
        assert_eq!(
            traversal.disposition(&name("merge")),
            Some(Disposition::Skipped),
            "one unactivated dependency skips the join however well the others went"
        );
        assert_eq!(
            traversal.disposition(&name("left")),
            Some(Disposition::Resolved)
        );

        let all = traverse(&graph(joined), &both, &mut Tabulated::default()).unwrap();
        assert_eq!(
            all.disposition(&name("merge")),
            Some(Disposition::Resolved),
            "and the join runs when every dependency activated"
        );
    }

    /// Entry selection is an invocation-time fact, and an unselected branch
    /// propagates through the same AND-join as any other non-activation.
    #[test]
    fn entry_selection_decides_which_roots_activate_and_the_rest_propagate_as_skips() {
        let two = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"two\"\nentries = [\"alpha\", \"beta\"]\n\n",
            "[ritual.summon.alpha]\ncommand = [\"a\"]\n",
            "slots.out = { path = \"/a\", kind = \"tree\" }\n\n",
            "[ritual.summon.beta]\ncommand = [\"b\"]\n",
            "slots.out = { path = \"/b\", kind = \"tree\" }\n\n",
            "[ritual.summon.after-alpha]\ncommand = [\"x\"]\n",
            "input = [{ from = \"alpha.out\", target = \"/in\", access = \"read\" }]\n",
        );
        let built = graph(two);

        let mut decider = Tabulated::default();
        let traversal = traverse(&built, &BTreeSet::from([name("alpha")]), &mut decider).unwrap();
        assert_eq!(
            decider.decided,
            ["alpha", "after-alpha"],
            "the selected branch runs in dependency order"
        );
        assert_eq!(decider.skipped, ["beta"]);
        assert_eq!(
            traversal.disposition(&name("beta")),
            Some(Disposition::Skipped),
            "an unselected entry is decided, not left pending"
        );
        assert_eq!(
            traversal.disposition(&name("after-alpha")),
            Some(Disposition::Resolved)
        );

        // Selection is mandatory with two or more declared entries.
        let missing = traverse(&built, &BTreeSet::new(), &mut Tabulated::default())
            .expect_err("an invocation must say which entries activate");
        assert!(matches!(missing, TraversalError::NoEntrySelected(_)));
        assert!(missing.to_string().contains("alpha, beta"));

        let unknown = traverse(
            &built,
            &BTreeSet::from([name("gamma")]),
            &mut Tabulated::default(),
        )
        .expect_err("'gamma' is not a declared entry");
        assert_eq!(unknown, TraversalError::UndeclaredEntry(name("gamma")));
        assert!(unknown.to_string().contains("not a declared entry"));

        // A sole entry needs no selection.
        let sole = traverse(&graph(CHAIN), &BTreeSet::new(), &mut Tabulated::default()).unwrap();
        assert_eq!(sole.visits().len(), 3);
    }

    /// Provenance receives each invocation-time origin before a decision is
    /// made. Root selection records distinguish explicit selection from the
    /// automatic sole-entry rule, and an AND-join records every predecessor,
    /// including the edge that caused the consumer to be skipped.
    #[test]
    fn each_visit_carries_its_entry_or_full_and_join_origin() {
        let automatic = graph(CHAIN);
        let mut decider = Tabulated::default();
        traverse(&automatic, &BTreeSet::new(), &mut decider).unwrap();
        let root = decider
            .contexts
            .iter()
            .find(|context| context.summon() == &name("build"))
            .unwrap();
        assert!(incoming_edges(root.origin()).is_none());
        assert_eq!(
            root.origin(),
            &ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::AutomaticSoleEntry,
            }
        );
        assert_eq!(
            &decider.lifecycle[..2],
            &[
                ("build".to_owned(), "visit"),
                ("build".to_owned(), "decide")
            ]
        );

        let joined = r#"
[ritual]
runtime.local.capabilities = []
default-runtime = "local"
name = "join"
entries = ["left", "right"]

[ritual.summon.left]
command = ["l"]
slots.out = { path = "/l", kind = "tree" }

[ritual.summon.right]
command = ["r"]
slots.out = { path = "/r", kind = "tree" }

[ritual.summon.merge]
command = ["m"]
input = [{ from = "left.out", target = "/left", access = "read" }, { from = "right.out", target = "/right", access = "read" }]
"#;
        let mut decider = Tabulated::answering(&[("right", Disposition::ExecutionFailed)]);
        traverse(
            &graph(joined),
            &BTreeSet::from([name("left"), name("right")]),
            &mut decider,
        )
        .unwrap();

        let left = decider
            .contexts
            .iter()
            .find(|context| context.summon() == &name("left"))
            .unwrap();
        assert_eq!(
            left.origin(),
            &ActivationOrigin::Entry {
                selected: true,
                selection: EntrySelectionSource::Explicit,
            }
        );
        let merge = decider
            .contexts
            .iter()
            .find(|context| context.summon() == &name("merge"))
            .unwrap();
        let edges = incoming_edges(merge.origin()).expect("the consumer records predecessor edges");
        assert_eq!(edges.len(), 2);
        let left_edge = edges
            .iter()
            .find(|edge| edge.producer() == &name("left"))
            .unwrap();
        let right_edge = edges
            .iter()
            .find(|edge| edge.producer() == &name("right"))
            .unwrap();
        assert_eq!(left_edge.source_activation(), Some(left.activation()));
        assert!(left_edge.activated());
        let right = decider
            .contexts
            .iter()
            .find(|context| context.summon() == &name("right"))
            .unwrap();
        assert_eq!(right_edge.source_activation(), Some(right.activation()));
        assert!(!right_edge.activated());
        assert_eq!(
            &decider.lifecycle[decider.lifecycle.len() - 2..],
            &[("merge".to_owned(), "visit"), ("merge".to_owned(), "skip"),],
            "even a join skip is recorded before the traversal reports it"
        );
    }

    /// Neither half of a decider's contract may be lost: a decision that fails
    /// stops the traversal, and so does a skip that cannot be recorded, because
    /// a skip is a durable terminal fact rather than bookkeeping.
    #[test]
    fn a_failed_decision_or_skip_stops_the_traversal_rather_than_becoming_a_disposition() {
        for refuses in [Refuses::Deciding, Refuses::Skipping] {
            let mut decider = Tabulated::refusing(refuses);
            let refused = traverse(&graph(CHAIN), &BTreeSet::new(), &mut decider)
                .expect_err("the decider refused");
            assert_eq!(
                refused,
                TraversalError::Decision(REFUSED.to_owned()),
                "for {refuses:?}"
            );
            assert_eq!(refused.to_string(), REFUSED);
        }

        // The same decider refusing nothing completes, so the assertions above
        // are about the refusal rather than about a graph that never runs.
        let mut willing = Tabulated::refusing(Refuses::Nothing);
        assert_eq!(
            traverse(&graph(CHAIN), &BTreeSet::new(), &mut willing)
                .unwrap()
                .visits()
                .len(),
            3
        );
    }

    /// An expansion template is declared, validated, and not visited: V1 has
    /// no runtime expansion, so nothing instantiates one.
    #[test]
    fn an_expansion_template_is_not_visited() {
        let expanded = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"mapped\"\nentries = [\"list\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"ls\"]\n",
            "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
            "[ritual.expansion.each]\ntemplate = \"work\"\n",
            "collection = \"list.items\"\nkey = \"item_id\"\n",
            "item = { target = \"/item\", access = \"read\" }\n\n",
            "[ritual.summon.work]\ncommand = [\"do\"]\n",
        );
        let built = graph(expanded);
        assert!(built.templates().contains(&name("work")));

        let mut decider = Tabulated::default();
        let traversal = traverse(&built, &BTreeSet::new(), &mut decider).unwrap();
        assert_eq!(decider.decided, ["list"]);
        assert_eq!(traversal.disposition(&name("work")), None);
    }

    /// Fan-out cardinality is not concurrency: many consumers are many
    /// sequential visits, and nothing about the traversal changes.
    #[test]
    fn a_wide_fan_out_is_many_sequential_visits_rather_than_a_special_case() {
        let mut body = String::from(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"wide\"\nentries = [\"root\"]\n\n\
             [ritual.summon.root]\ncommand = [\"r\"]\n\
             slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
        );
        for index in 0..24 {
            use std::fmt::Write as _;
            let _ = write!(
                body,
                "[ritual.summon.leaf-{index:02}]\ncommand = [\"l\"]\n\
                 input = [{{ from = \"root.out\", target = \"/in\", access = \"read\" }}]\n\n"
            );
        }

        let mut decider = Tabulated::default();
        let traversal = traverse(&graph(&body), &BTreeSet::new(), &mut decider).unwrap();
        assert_eq!(traversal.visits().len(), 25);
        assert_eq!(decider.decided.len(), 25);
        assert_eq!(
            decider.decided.first().map(String::as_str),
            Some("root"),
            "the producer is decided before any of its consumers"
        );
    }

    /// The ordering guard, exercised directly against the shape it refuses,
    /// because validation makes that shape unreachable through `traverse`.
    #[test]
    fn edges_that_admit_no_order_are_refused_rather_than_looped_over() {
        let alpha = name("alpha");
        let beta = name("beta");
        let visitable = BTreeSet::from([&alpha, &beta]);
        let cyclic = [
            DerivedEdge {
                producer: alpha.clone(),
                consumer: beta.clone(),
                bindings: Vec::<EdgeBinding>::new(),
            },
            DerivedEdge {
                producer: beta.clone(),
                consumer: alpha.clone(),
                bindings: Vec::new(),
            },
        ];

        let refused = order_of::<String>(&visitable, &cyclic).expect_err("a cycle admits no order");
        assert_eq!(
            refused,
            TraversalError::Unorderable(BTreeSet::from([alpha.clone(), beta.clone()]))
        );
        assert!(refused.to_string().contains("alpha, beta"));

        // The same two producers, acyclic, do admit one — so the assertion
        // above is about the cycle rather than about the function never
        // succeeding.
        let ordered = order_of::<String>(&visitable, &cyclic[..1]).unwrap();
        assert_eq!(ordered, [&alpha, &beta]);

        // An edge naming a producer outside the visitable set — an expansion
        // template's own edges — constrains nothing.
        let outside = [DerivedEdge {
            producer: name("template"),
            consumer: alpha.clone(),
            bindings: Vec::new(),
        }];
        assert_eq!(order_of::<String>(&visitable, &outside).unwrap().len(), 2);
    }

    /// The refusal is about the selection's own reach, not about the document.
    ///
    /// A Ritual may declare more than any one invocation runs; that is what an
    /// entry selection is for. A gather sitting in a branch this invocation
    /// never enters is content it will not route through, and refusing the
    /// whole invocation over it would let an unrelated part of the document
    /// decide whether a valid selection may run. Select that branch and the
    /// same refusal is back.
    #[test]
    fn an_unselected_gather_branch_does_not_refuse_a_selection_that_never_routes_through_it() {
        let both = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"both\"\n",
            "entries = [\"plain\", \"list\"]\n\n",
            "[ritual.summon.plain]\ncommand = [\"true\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"ls\"]\n",
            "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
            "[ritual.expansion.each]\ntemplate = \"work\"\n",
            "collection = \"list.items\"\nkey = \"item_id\"\n",
            "item = { target = \"/item\", access = \"read\" }\n\n",
            "[ritual.summon.work]\ncommand = [\"do\"]\n",
            "slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
            "[ritual.gather.results]\nexpansion = \"each\"\nmember-slot = \"out\"\n",
            "slots.population = { kind = \"collection\" }\n\n",
            "[ritual.summon.report]\ncommand = [\"r\"]\n",
            "input = [{ from = \"results.population\", target = \"/pop\", access = \"read\" }]\n",
        );
        let graph = graph(both);

        let mut decider = Tabulated::default();
        let traversal = traverse(&graph, &BTreeSet::from([name("plain")]), &mut decider)
            .expect("a selection that never routes through the gather is not the gather's problem");
        assert!(
            traversal
                .visits
                .iter()
                .any(|visit| visit.summon == name("plain")
                    && visit.disposition == Disposition::Resolved),
            "the selected ordinary branch actually ran: {traversal:?}"
        );
        let report = decider
            .contexts
            .iter()
            .find(|context| context.summon() == &name("report"))
            .unwrap();
        let edges =
            incoming_edges(report.origin()).expect("the report records its Gather dependency");
        let population = edges
            .iter()
            .find(|edge| edge.producer() == &name("results"))
            .unwrap();
        assert_eq!(population.producer_kind(), ProducerKind::Gather);
        assert_eq!(population.source_activation(), None);
        assert!(!population.activated());

        let mut decider = Tabulated::default();
        let refused = traverse(&graph, &BTreeSet::from([name("list")]), &mut decider)
            .expect_err("selecting the branch that routes through the gather still refuses");
        assert_eq!(
            refused,
            TraversalError::UndecidableProducer(name("results")),
            "the expansion wiring is declared connectivity, so the gather is inside this reach"
        );
    }

    /// A gather reaches no terminal disposition and declares no output policy,
    /// so a consumer downstream of one has a dependency this traversal could
    /// only decide by inventing an answer. It refuses instead.
    #[test]
    fn a_gather_is_a_producer_this_traversal_cannot_route_through() {
        let gathered = concat!(
            "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"gathered\"\nentries = [\"list\"]\n\n",
            "[ritual.summon.list]\ncommand = [\"ls\"]\n",
            "slots.items = { path = \"/items.json\", kind = \"collection\" }\n\n",
            "[ritual.expansion.each]\ntemplate = \"work\"\n",
            "collection = \"list.items\"\nkey = \"item_id\"\n",
            "item = { target = \"/item\", access = \"read\" }\n\n",
            "[ritual.summon.work]\ncommand = [\"do\"]\n",
            "slots.out = { path = \"/out\", kind = \"tree\" }\n\n",
            "[ritual.gather.results]\nexpansion = \"each\"\nmember-slot = \"out\"\n",
            "slots.population = { kind = \"collection\" }\n\n",
            "[ritual.summon.report]\ncommand = [\"r\"]\n",
            "input = [{ from = \"results.population\", target = \"/pop\", access = \"read\" }]\n",
        );

        let mut decider = Tabulated::default();
        let refused = traverse(&graph(gathered), &BTreeSet::new(), &mut decider)
            .expect_err("a gather-produced dependency cannot be routed on a disposition");
        assert_eq!(
            refused,
            TraversalError::UndecidableProducer(name("results"))
        );
        assert!(
            refused.to_string().contains("is not a Summon"),
            "the refusal names the producer it cannot route through"
        );
        assert!(
            decider.decided.is_empty(),
            "and refuses before deciding anything, rather than part-way through"
        );
    }

    /// A rejection carries the decider's own failure and nothing else claims
    /// to have one.
    #[test]
    fn only_a_failed_decision_carries_an_underlying_cause() {
        let decision = TraversalError::Decision(io::Error::other("the decider refused"));
        assert!(std::error::Error::source(&decision).is_some());
        assert_eq!(decision.to_string(), "the decider refused");

        for structural in [
            TraversalError::<io::Error>::UndeclaredEntry(name("gamma")),
            TraversalError::NoEntrySelected(BTreeSet::from([name("alpha")])),
            TraversalError::UndecidableProducer(name("results")),
            TraversalError::Unorderable(BTreeSet::from([name("alpha")])),
        ] {
            assert!(
                std::error::Error::source(&structural).is_none(),
                "a graph GIWRI refuses has no underlying cause to report: {structural}"
            );
            assert!(!structural.to_string().is_empty());
        }
    }
}
