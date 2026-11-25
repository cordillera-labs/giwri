//! Cross-construct validation of the graph an authored Ritual describes.
//!
//! Parsing settles what each construct says locally; this module settles what
//! the constructs say about each other. Every reference must resolve, the edge
//! set is *derived* rather than authored, activation roots are declared rather
//! than inferred from in-degree, dependency cycles are invalid chant circles,
//! and one Summon's declared path scopes must compose into a coherent view.
//!
//! The result is a [`ValidatedRitual`]: the same definition plus the derived
//! facts later normalization and elaboration need, with every ordering
//! lexicographic by name so no hash iteration order can reach an output.

use crate::graph_error::{GraphError, GraphErrorKind};
use crate::recurrence::InferredCycle;
use giwri_grammar::ViewPath;
use giwri_grammar::{
    AccessMode, Binding, BindingKind, BoundarySummon, Disposition, InputDelivery, InputEntry,
    InputSource, InputValueSource, ReusePolicy, Ritual, RouteWhen, RuntimeDefinition, SlotKind,
    Summon, ValueSource as SemanticValueSource,
};
use giwri_grammar::{Containment, containment, equal_scope_join, refines};
use giwri_grammar::{Name, RESERVED_PROJECT_SLOT, SlotRef};
use std::collections::{BTreeMap, BTreeSet};

#[path = "typed_control.rs"]
mod typed_control;

/// Which declared construct stands at the producer end of a derived edge.
///
/// There is no `Expansion` variant because an expansion site is wiring rather
/// than a value producer: it declares no slots, `resolve_input` rejects any
/// reference to one, and its connectivity is carried by
/// [`StructuralRelation`] instead — so no expansion site ever appears at the
/// producer end of a [`DerivedEdge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProducerKind {
    /// A Summon: it reaches a terminal disposition and routes activation.
    Summon,
    /// A gather: its projection is recorded, with no terminal disposition to
    /// route on.
    Gather,
}

/// Which durable source class supplies one edge binding's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueSource {
    /// The producer's recorded `ActivationResolution` output.
    Resolution,
    /// An immutable value produced by project-admission or explicit Capture.
    Capture,
    /// The retained candidate slot evidence of the triggering Waking.
    Evidence,
}

impl ValueSource {
    /// Both source classes, in the order the closed vocabulary states them.
    pub const ALL: [Self; 3] = [Self::Resolution, Self::Capture, Self::Evidence];

    /// The keyword this source class is recorded and reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Resolution => "resolution",
            Self::Capture => "capture",
            Self::Evidence => "evidence",
        }
    }

    /// The source class a recorded keyword names, or `None` when it names
    /// none.
    ///
    /// A recorded `ResolvedInputSet` states each input's source class, and
    /// reading that record back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.keyword() == value)
    }
}

/// One producer slot bound into a consumer's view by a derived edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeBinding {
    pub slot: Name,
    pub source: ValueSource,
    pub target: ViewPath,
    pub access: AccessMode,
}

/// One derived producer→consumer relation, carrying every slot binding
/// authored between that pair.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedEdge {
    pub producer: Name,
    pub consumer: Name,
    pub bindings: Vec<EdgeBinding>,
}

impl DerivedEdge {
    /// Whether this edge carries only ordering.
    ///
    /// The binding list is the single statement of that: an edge with no
    /// binding orders its endpoints and moves no value. There is no second
    /// edge class — an order-only edge participates identically in activation
    /// and cycle detection — so the durable elaborated record hashes no
    /// discriminator either.
    #[must_use]
    pub fn is_order_only(&self) -> bool {
        self.bindings.is_empty()
    }
}

/// Why one construct structurally precedes another.
///
/// Structural relations represent declared expansion connectivity: they carry
/// activation through the expansion site rather than through a
/// disposition-routed derived edge. (How mapped activations are actually
/// created and propagated at runtime is declared-multiplicity fan-out,
/// settled at Milestone 4, not here.) They are still a real dependency for
/// cycle detection and reachability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationKind {
    /// The Summon whose collection slot the expansion site consumes.
    Collection,
    /// The expansion site to the Summon it maps.
    Template,
    /// The expansion site to the gather projecting its population.
    Gathered,
}

impl RelationKind {
    /// The keyword this relation kind is recorded and reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Template => "template",
            Self::Gathered => "gathered",
        }
    }
}

/// One structural relation of the expansion wiring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralRelation {
    pub producer: Name,
    pub consumer: Name,
    pub kind: RelationKind,
}

/// The activation routing a Summon actually has, whether or not it authored a
/// `policy` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectivePolicy {
    successors: BTreeMap<Disposition, Vec<Name>>,
    explicit: bool,
    /// Present when this Summon uses value-sensitive 0.5.1 routing. The
    /// legacy disposition map is intentionally not used to approximate it.
    route: Option<giwri_grammar::RouteRules>,
}

impl EffectivePolicy {
    /// The Summons this disposition activates, lexicographic and deduplicated.
    #[must_use]
    pub fn successors(&self, disposition: Disposition) -> &[Name] {
        &self.successors[&disposition]
    }

    /// Whether the author declared the policy or the settled default applies.
    #[must_use]
    pub const fn is_explicit(&self) -> bool {
        self.explicit
    }

    /// The exact typed route rules, when this Summon routes by predicates.
    #[must_use]
    pub const fn route(&self) -> Option<&giwri_grammar::RouteRules> {
        self.route.as_ref()
    }
}

/// A Ritual whose cross-construct graph has been validated, together with the
/// facts derived from it.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedRitual {
    ritual: Ritual,
    summons: Vec<Name>,
    entries: BTreeSet<Name>,
    templates: BTreeSet<Name>,
    edges: Vec<DerivedEdge>,
    relations: Vec<StructuralRelation>,
    policies: BTreeMap<Name, EffectivePolicy>,
    runtimes: BTreeMap<Name, Name>,
    cycle: Option<InferredCycle>,
}

impl ValidatedRitual {
    /// Validates every cross-construct rule and derives the graph.
    ///
    /// # Errors
    ///
    /// Returns [`GraphError`] locating the authored key that carries the first
    /// unresolvable reference, repeated input entry, illegal activation root,
    /// chant circle, unreachable Summon, or incoherent declared scope.
    pub fn validate(ritual: Ritual) -> Result<Self, GraphError> {
        let runtimes = resolve_runtimes(
            ritual.default_runtime.as_ref(),
            &ritual.runtimes,
            ritual
                .summons
                .iter()
                .filter(|(_, summon)| summon.boundary().is_none())
                .map(|(summon, declared)| RuntimeRequest {
                    summon,
                    runtime: declared.runtime.as_ref(),
                    reuse: declared.reuse,
                }),
        )?;
        resolve_input_references(&ritual)?;
        check_duplicate_inputs(&ritual)?;
        resolve_expansions(&ritual)?;
        let templates: BTreeSet<Name> = ritual
            .expansions
            .values()
            .map(|expansion| expansion.template.clone())
            .collect();
        resolve_gathers(&ritual)?;
        resolve_routing(&ritual, &templates)?;

        let edges = derive_edges(&ritual);
        let relations = structural_relations(&ritual);
        let entries: BTreeSet<Name> = ritual.entries.iter().cloned().collect();
        let cycle = typed_control::infer_recurrence(&ritual, &edges)?;
        typed_control::check_typed_control_references(&ritual, cycle.as_ref(), &edges)?;
        typed_control::check_typed_input_deliveries(&ritual, &runtimes)?;
        typed_control::check_route_edges(&ritual, &edges)?;
        check_activation_roots(&ritual, &entries, &templates, &edges, cycle.as_ref())?;

        // Unreachable components are diagnosed before the ordinary DAG check:
        // an inaccessible cycle is not an active chant circle.
        let all_adjacency = adjacency(&edges, &relations, None);
        check_reachability(&ritual, &entries, &templates, &all_adjacency)?;

        let adjacency = adjacency(&edges, &relations, cycle.as_ref());
        check_chant_circles(&ritual, &adjacency)?;
        check_declared_scopes(&ritual)?;

        Ok(Self {
            summons: ritual.summons.keys().cloned().collect(),
            policies: effective_policies(&ritual, &edges),
            ritual,
            entries,
            templates,
            edges,
            relations,
            runtimes,
            cycle,
        })
    }

    /// The definition this graph was derived from.
    #[must_use]
    pub const fn ritual(&self) -> &Ritual {
        &self.ritual
    }

    /// Which declared construct `producer` is, for the two that can stand at
    /// the producer end of a derived edge.
    ///
    /// `None` for an expansion site — wiring rather than a value producer —
    /// and for a name this Ritual never declares.
    #[must_use]
    pub fn producer_kind(&self, producer: &Name) -> Option<ProducerKind> {
        if self.ritual.summons.contains_key(producer) {
            return Some(ProducerKind::Summon);
        }
        if self.ritual.gathers.contains_key(producer) {
            return Some(ProducerKind::Gather);
        }
        None
    }

    /// Every declared Summon, lexicographic by name.
    #[must_use]
    pub fn summons(&self) -> &[Name] {
        &self.summons
    }

    /// Which Runtime definition each declared Summon resolved to.
    ///
    /// The map is total over the declared Summons: validation refuses a Ritual
    /// in which any Summon selects neither an explicit Runtime nor a declared
    /// `default-runtime`, so a caller may index it by a Summon of this graph.
    #[must_use]
    pub const fn runtime_selection(&self) -> &BTreeMap<Name, Name> {
        &self.runtimes
    }

    /// The exact Runtime definition `summon` executes under, or `None` when
    /// this Ritual declares no such Summon.
    ///
    /// This is the accessor every caller that needs effective authority reads,
    /// so that the Runtime reference is resolved once, here, rather than
    /// re-resolved from an author-facing name at each call site.
    #[must_use]
    pub fn runtime(&self, summon: &Name) -> Option<&RuntimeDefinition> {
        self.ritual.runtimes.get(self.runtimes.get(summon)?)
    }

    /// The declared activation roots.
    #[must_use]
    pub const fn entries(&self) -> &BTreeSet<Name> {
        &self.entries
    }

    /// The Summons whose activation flows through their declared expansion
    /// site rather than through a derived edge.
    #[must_use]
    pub const fn templates(&self) -> &BTreeSet<Name> {
        &self.templates
    }

    /// The derived edge set, ordered by producer then consumer.
    #[must_use]
    pub fn edges(&self) -> &[DerivedEdge] {
        &self.edges
    }

    /// The expansion wiring relations, ordered by producer then consumer.
    #[must_use]
    pub fn relations(&self) -> &[StructuralRelation] {
        &self.relations
    }

    /// The effective output policy of every declared Summon.
    #[must_use]
    pub const fn policies(&self) -> &BTreeMap<Name, EffectivePolicy> {
        &self.policies
    }

    /// The effective output policy of one Summon.
    #[must_use]
    pub fn policy(&self, summon: &Name) -> Option<&EffectivePolicy> {
        self.policies.get(summon)
    }

    /// The statically inferred bounded cycle, if this Ritual has one.
    #[must_use]
    pub const fn cycle(&self) -> Option<&InferredCycle> {
        self.cycle.as_ref()
    }

    /// The forward successor adjacency every traversal of this graph walks:
    /// the union of the derived edge set and the expansion-wiring structural
    /// relations, producer to consumer.
    ///
    /// This is the one adjacency validation itself walks for reachability and
    /// chant circles, so a planner or an explanation derives nothing new by
    /// asking for it.
    #[must_use]
    pub fn successors(&self) -> BTreeMap<Name, BTreeSet<Name>> {
        adjacency(&self.edges, &self.relations, self.cycle.as_ref())
    }
}

/// Resolves every Summon's Runtime reference — explicit or Ritual default —
/// into the exact declared Runtime definition it names.
///
/// This runs first among the cross-construct rules, because the effective
/// external-effect authority every later derivation reads is composed from the
/// Summon's own bindings *and* the resolved Runtime's capabilities: nothing may
/// ask what a Summon is authorized to do before that resolution has succeeded.
///
/// There are exactly two sources of a selection and no implicit third one. A
/// Ritual that declares no `default-runtime` requires every Summon to select
/// one by name, exactly as entry roots are declared rather than inferred.
pub(crate) fn resolve_runtimes<'a>(
    default_runtime: Option<&Name>,
    runtimes: &BTreeMap<Name, RuntimeDefinition>,
    requests: impl IntoIterator<Item = RuntimeRequest<'a>>,
) -> Result<BTreeMap<Name, Name>, GraphError> {
    // A dangling default is refused whether or not any Summon falls back to
    // it: an unusable default is an authoring error at the line that wrote it,
    // not a latent one that surfaces when a Summon later omits its selection.
    if let Some(default) = default_runtime
        && !runtimes.contains_key(default)
    {
        return Err(GraphError::new(
            "ritual.default-runtime",
            GraphErrorKind::UndeclaredRuntime(default.clone()),
        ));
    }

    let mut selection = BTreeMap::new();
    for RuntimeRequest {
        summon: name,
        runtime,
        reuse,
    } in requests
    {
        let selected = match runtime {
            Some(reference) => {
                if !runtimes.contains_key(reference) {
                    return Err(GraphError::new(
                        format!("ritual.summon.{name}.runtime"),
                        GraphErrorKind::UndeclaredRuntime(reference.clone()),
                    ));
                }
                reference.clone()
            }
            None => default_runtime.cloned().ok_or_else(|| {
                GraphError::new(
                    format!("ritual.summon.{name}"),
                    GraphErrorKind::UnselectedRuntime(name.clone()),
                )
            })?,
        };
        // Asked here, inside the loop that just resolved the reference,
        // because this is the first moment both halves of the contradiction
        // are in hand: the Summon that declared `exact` and the exact Runtime
        // definition whose capabilities decide effect authority. Asking later
        // would mean resolving the selection a second time.
        if reuse == Some(ReusePolicy::Exact) && runtimes[&selected].grants_external_effect() {
            return Err(GraphError::new(
                format!("ritual.summon.{name}.reuse"),
                GraphErrorKind::EffectfulExactReuse {
                    summon: name.clone(),
                    runtime: selected,
                },
            ));
        }
        selection.insert(name.clone(), selected);
    }
    Ok(selection)
}

/// One command Summon's Runtime selection. Boundary Summons select none.
pub(crate) struct RuntimeRequest<'a> {
    pub(crate) summon: &'a Name,
    /// The explicit selection, or `None` for the Ritual's default.
    pub(crate) runtime: Option<&'a Name>,
    pub(crate) reuse: Option<ReusePolicy>,
}

/// Resolves every `from` and `evidence-from` reference of every Summon.
fn resolve_input_references(ritual: &Ritual) -> Result<(), GraphError> {
    for (consumer, summon) in &ritual.summons {
        for (index, input) in summon.inputs.iter().enumerate() {
            let key = if input.source.is_evidence() {
                "evidence-from"
            } else {
                "from"
            };
            resolve_input(ritual, &input.source).map_err(|kind| {
                GraphError::new(
                    format!("ritual.summon.{consumer}.input[{index}].{key}"),
                    kind,
                )
            })?;
        }
        if let Some(stdin) = &summon.stdin {
            let location = format!("ritual.summon.{consumer}.stdin.from");
            // The same resolution every `input.from` takes. A stdin
            // declaration is not an input binding — it states no target and no
            // access — but its *source* is an ordinary resolved value, and
            // giving it a reference vocabulary of its own would be a second
            // way to name the same thing.
            let source = InputSource::Resolution(stdin.clone());
            resolve_input(ritual, &source)
                .map_err(|kind| GraphError::new(location.clone(), kind))?;
            if let Some(kind) = declared_slot_kind(ritual, stdin)
                && kind != SlotKind::File
            {
                return Err(GraphError::new(
                    location,
                    GraphErrorKind::StdinSourceKind {
                        reference: stdin.clone(),
                        kind,
                    },
                ));
            }
        }
        if let Some(BoundarySummon::Publish(publish)) = summon.boundary() {
            let location = format!("ritual.summon.{consumer}.publish.from");
            // The same resolution every `input.from` takes, including the
            // reserved producer's single slot: Publish reads an ordinary
            // resolved value and has no reference vocabulary of its own.
            let source = InputSource::Resolution(publish.from.clone());
            resolve_input(ritual, &source)
                .map_err(|kind| GraphError::new(location.clone(), kind))?;
            if declared_slot_kind(ritual, &publish.from) == Some(SlotKind::Collection) {
                return Err(GraphError::new(
                    location,
                    GraphErrorKind::CollectionCannotBePublished(publish.from.clone()),
                ));
            }
        }
    }
    Ok(())
}

/// Rejects an input entry one Summon declares twice over.
///
/// A repeated entry derives a repeated edge binding, which the reported edge
/// set would carry twice while the digested elaborated graph carries it once.
/// Rejecting the authored repetition keeps the derived structure and the
/// hashed structure the same structure. Distinct entries binding one value
/// from different producers are ordinary fan-in and stay legal.
///
/// Repetition is judged on the canonical node each target names rather than on
/// its authored spelling, because the node is what the entry means: `/in` and
/// `/in/` are one target written twice, and the elaborated record carries the
/// binding once whichever way each was spelled.
fn check_duplicate_inputs(ritual: &Ritual) -> Result<(), GraphError> {
    for (name, summon) in &ritual.summons {
        for (index, input) in summon.inputs.iter().enumerate() {
            let Some(first) = summon.inputs[..index]
                .iter()
                .position(|earlier| binds_the_same(earlier, input))
            else {
                continue;
            };
            return Err(GraphError::new(
                format!("ritual.summon.{name}.input[{index}]"),
                GraphErrorKind::DuplicateInputEntry {
                    declared_at: format!("ritual.summon.{name}.input[{first}]"),
                },
            ));
        }
    }
    Ok(())
}

/// Whether two authored input entries state one binding: the same value, at
/// the same node, under the same access.
fn binds_the_same(left: &InputEntry, right: &InputEntry) -> bool {
    left.source == right.source
        && left.target.as_node() == right.target.as_node()
        && left.access == right.access
}

/// Resolves one input source against the declared producers.
fn resolve_input(ritual: &Ritual, source: &InputSource) -> Result<(), GraphErrorKind> {
    let reference = source.slot_ref();
    let producer = &reference.producer;

    if producer.is_reserved_producer() {
        if source.is_evidence() {
            return Err(GraphErrorKind::EvidenceProducerIsNotASummon(
                producer.clone(),
            ));
        }
        if reference.slot.as_str() != RESERVED_PROJECT_SLOT {
            return Err(GraphErrorKind::UndeclaredProjectSlot(
                reference.slot.clone(),
            ));
        }
        return Ok(());
    }

    if let Some(summon) = ritual.summons.get(producer) {
        if source.is_evidence() && summon.boundary().is_some() {
            return Err(GraphErrorKind::EvidenceProducerIsNotAWaking(
                producer.clone(),
            ));
        }
        return declares_slot(summon.slots.contains_key(&reference.slot), reference);
    }
    if !ritual.declares_producer(producer) {
        return Err(GraphErrorKind::UndeclaredProducer(producer.clone()));
    }
    if source.is_evidence() {
        return Err(GraphErrorKind::EvidenceProducerIsNotASummon(
            producer.clone(),
        ));
    }
    if let Some(gather) = ritual.gathers.get(producer) {
        return declares_slot(gather.slots.contains_key(&reference.slot), reference);
    }
    Err(GraphErrorKind::ExpansionIsNotAValueProducer(
        reference.clone(),
    ))
}

/// The declared kind of one already-resolved slot reference, wherever the
/// producer that declares it lives.
///
/// Summons and gathers both declare slots, and a caller that consulted only
/// `ritual.summons` would silently answer `None` for every gather population —
/// which is exactly the collection a value-shaped rule most needs to see. The
/// reserved project producer declares no slot table at all; its one slot is a
/// captured file-or-tree value and is deliberately not a collection.
fn declared_slot_kind(ritual: &Ritual, reference: &SlotRef) -> Option<SlotKind> {
    if reference.producer.is_reserved_producer() {
        return None;
    }
    if let Some(summon) = ritual.summons.get(&reference.producer) {
        return summon.slots.get(&reference.slot).map(|slot| slot.kind);
    }
    ritual
        .gathers
        .get(&reference.producer)
        .and_then(|gather| gather.slots.get(&reference.slot))
        .map(|slot| slot.kind)
}

fn declares_slot(declared: bool, reference: &SlotRef) -> Result<(), GraphErrorKind> {
    if declared {
        Ok(())
    } else {
        Err(GraphErrorKind::UndeclaredSlot(reference.clone()))
    }
}

/// Resolves every expansion site's template and collection reference.
fn resolve_expansions(ritual: &Ritual) -> Result<(), GraphError> {
    for (name, expansion) in &ritual.expansions {
        let template_location = format!("ritual.expansion.{name}.template");
        let Some(template) = ritual.summons.get(&expansion.template) else {
            return Err(GraphError::new(
                template_location,
                GraphErrorKind::TemplateIsNotASummon(expansion.template.clone()),
            ));
        };
        // A boundary Summon is refused as a template here rather than being
        // expanded into member Activations the frozen population encoding
        // cannot describe. Nothing motivates population-shaped boundary work,
        // and admitting it would move bytes in a record family that is frozen.
        if template.boundary().is_some() {
            return Err(GraphError::new(
                template_location,
                GraphErrorKind::TemplateIsABoundarySummon(expansion.template.clone()),
            ));
        }

        let location = format!("ritual.expansion.{name}.collection");
        let reference = &expansion.collection;
        let Some(summon) = ritual.summons.get(&reference.producer) else {
            return Err(GraphError::new(
                location,
                GraphErrorKind::CollectionProducerIsNotASummon(reference.producer.clone()),
            ));
        };
        let Some(slot) = summon.slots.get(&reference.slot) else {
            return Err(GraphError::new(
                location,
                GraphErrorKind::UndeclaredSlot(reference.clone()),
            ));
        };
        if slot.kind != SlotKind::Collection {
            return Err(GraphError::new(
                location,
                GraphErrorKind::CollectionSlotIsNotACollection {
                    reference: reference.clone(),
                    kind: slot.kind,
                },
            ));
        }
    }
    Ok(())
}

/// Resolves every gather against its expansion site and that site's template.
fn resolve_gathers(ritual: &Ritual) -> Result<(), GraphError> {
    for (name, gather) in &ritual.gathers {
        let Some(expansion) = ritual.expansions.get(&gather.expansion) else {
            return Err(GraphError::new(
                format!("ritual.gather.{name}.expansion"),
                GraphErrorKind::UndeclaredExpansion(gather.expansion.clone()),
            ));
        };
        let template = &ritual.summons[&expansion.template];
        if !template.slots.contains_key(&gather.member_slot) {
            return Err(GraphError::new(
                format!("ritual.gather.{name}.member-slot"),
                GraphErrorKind::UndeclaredMemberSlot {
                    template: expansion.template.clone(),
                    slot: gather.member_slot.clone(),
                },
            ));
        }
    }
    Ok(())
}

/// Resolves the names that route activation: entries, `after`, policy, and
/// typed-route targets.
fn resolve_routing(ritual: &Ritual, templates: &BTreeSet<Name>) -> Result<(), GraphError> {
    for entry in &ritual.entries {
        if !ritual.summons.contains_key(entry) {
            return Err(GraphError::new(
                "ritual.entries",
                GraphErrorKind::UndeclaredEntry(entry.clone()),
            ));
        }
        if templates.contains(entry) {
            return Err(GraphError::new(
                "ritual.entries",
                GraphErrorKind::EntryIsAnExpansionTemplate(entry.clone()),
            ));
        }
    }

    for (name, summon) in &ritual.summons {
        for producer in &summon.after {
            if !ritual.summons.contains_key(producer) {
                return Err(GraphError::new(
                    format!("ritual.summon.{name}.after"),
                    GraphErrorKind::UndeclaredPredecessor(producer.clone()),
                ));
            }
        }

        if let Some(policy) = &summon.policy {
            for (disposition, successors) in &policy.successors {
                let location = format!("ritual.summon.{name}.policy.{}", disposition.key());
                // `publish_ambiguous` is scoped to Publish boundary Activations.
                // Routed anywhere else it is wiring that nothing can ever
                // traverse, so it is refused where it was written rather than
                // resolved into an effective policy no Activation can reach.
                if *disposition == Disposition::PublishAmbiguous && !is_publish(summon) {
                    return Err(GraphError::new(
                        location,
                        GraphErrorKind::PublishAmbiguousOnNonPublishSummon,
                    ));
                }
                for successor in successors {
                    if !ritual.summons.contains_key(successor) {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::UndeclaredSuccessor(successor.clone()),
                        ));
                    }
                    if templates.contains(successor) {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::SuccessorIsAnExpansionTemplate(successor.clone()),
                        ));
                    }
                    // An ambiguous Publish leaves the destination in a state GIWRI
                    // could not establish. Handing that straight to another
                    // Publish is the automatic retry the boundary architecture
                    // forbids: diagnosis, notification, and human review are
                    // ordinary successors; a second mutation attempt is not.
                    if *disposition == Disposition::PublishAmbiguous
                        && ritual.summons.get(successor).is_some_and(is_publish)
                    {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::AutomaticPublishRecovery(successor.clone()),
                        ));
                    }
                }
            }
        }

        if let Some(route) = &summon.route {
            for (index, rule) in route.0.iter().enumerate() {
                for target in &rule.targets {
                    let location = format!("ritual.summon.{name}.route[{index}].to");
                    if !ritual.summons.contains_key(target) {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::UndeclaredSuccessor(target.clone()),
                        ));
                    }
                    if templates.contains(target) {
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::SuccessorIsAnExpansionTemplate(target.clone()),
                        ));
                    }
                    let may_be_ambiguous_publish = match &rule.when {
                        RouteWhen::Otherwise => true,
                        RouteWhen::Classified { disposition, .. } => {
                            *disposition == Disposition::PublishAmbiguous
                        }
                        RouteWhen::Output { .. } => false,
                    };
                    if may_be_ambiguous_publish
                        && is_publish(summon)
                        && ritual.summons.get(target).is_some_and(is_publish)
                    {
                        // Without a typed predicate, an otherwise rule can
                        // select the Publish target on an ambiguous Publish
                        // outcome. Preserve the existing no-automatic-retry
                        // invariant conservatively.
                        return Err(GraphError::new(
                            location,
                            GraphErrorKind::AutomaticPublishRecovery(target.clone()),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether this Summon is the Publish boundary transition.
fn is_publish(summon: &Summon) -> bool {
    matches!(summon.boundary(), Some(BoundarySummon::Publish(_)))
}

/// Derives the edge set from consumer inputs, consumer `after` lists, and
/// producer policy successors that carry no value binding.
fn derive_edges(ritual: &Ritual) -> Vec<DerivedEdge> {
    let mut valued: BTreeMap<(Name, Name), Vec<EdgeBinding>> = BTreeMap::new();
    for (consumer, summon) in &ritual.summons {
        for input in &summon.inputs {
            let reference = input.source.slot_ref();
            if reference.producer.is_reserved_producer() {
                continue;
            }
            valued
                .entry((reference.producer.clone(), consumer.clone()))
                .or_default()
                .push(EdgeBinding {
                    slot: reference.slot.clone(),
                    source: if input.source.is_evidence() {
                        ValueSource::Evidence
                    } else if ritual
                        .summons
                        .get(&reference.producer)
                        .is_some_and(|producer| {
                            matches!(producer.boundary(), Some(BoundarySummon::Capture(_)))
                        })
                    {
                        ValueSource::Capture
                    } else {
                        ValueSource::Resolution
                    },
                    target: input.target.clone(),
                    access: input.access,
                });
        }
    }

    let mut ordered: BTreeSet<(Name, Name)> = BTreeSet::new();
    for (consumer, summon) in &ritual.summons {
        for producer in &summon.after {
            ordered.insert((producer.clone(), consumer.clone()));
        }
        // A stdin declaration derives an edge and contributes no binding: the
        // bytes reach the payload as a descriptor rather than as a projection
        // at a target, so there is nothing for a conflict or overlap walk to
        // see. What the edge carries is the ordering and the explanation.
        if let Some(stdin) = &summon.stdin
            && !stdin.producer.is_reserved_producer()
        {
            ordered.insert((stdin.producer.clone(), consumer.clone()));
        }
        for input in &summon.typed_inputs {
            let source = match &input.source {
                InputValueSource::Semantic(SemanticValueSource::Resolution(reference)) => {
                    Some(&reference.producer)
                }
                InputValueSource::Evidence(reference) => Some(&reference.producer),
                InputValueSource::Semantic(
                    SemanticValueSource::Invocation(_) | SemanticValueSource::Visit(_),
                ) => None,
            };
            if let Some(producer) = source
                && !producer.is_reserved_producer()
            {
                // A filesystem-delivered slot is already represented by its
                // full EdgeBinding from the compatibility projection. An env
                // delivery has no view target, but remains a real control and
                // value dependency and must not disappear from the graph.
                if matches!(input.delivery, InputDelivery::Environment(_)) {
                    ordered.insert((producer.clone(), consumer.clone()));
                }
            }
        }
        if let Some(BoundarySummon::Publish(publish)) = summon.boundary()
            && !publish.from.producer.is_reserved_producer()
        {
            ordered.insert((publish.from.producer.clone(), consumer.clone()));
        }
        for carry in summon.carry.values() {
            if !carry.next.producer.is_reserved_producer() {
                // `carry.next` names a prior-visit value crossing the
                // recurrence back edge. It contributes control connectivity,
                // not an ordinary same-visit filesystem binding.
                ordered.insert((carry.next.producer.clone(), consumer.clone()));
            }
        }
    }
    for (producer, summon) in &ritual.summons {
        let Some(policy) = &summon.policy else {
            continue;
        };
        for consumer in policy.successors.values().flatten() {
            ordered.insert((producer.clone(), consumer.clone()));
        }
    }

    let mut edges: Vec<DerivedEdge> = valued
        .into_iter()
        .map(|((producer, consumer), bindings)| {
            ordered.remove(&(producer.clone(), consumer.clone()));
            DerivedEdge {
                producer,
                consumer,
                bindings,
            }
        })
        .collect();
    edges.extend(ordered.into_iter().map(|(producer, consumer)| DerivedEdge {
        producer,
        consumer,
        bindings: Vec::new(),
    }));
    edges.sort_by(|left, right| {
        (&left.producer, &left.consumer).cmp(&(&right.producer, &right.consumer))
    });
    edges
}

/// Derives the expansion wiring: collection producer → site, site → template,
/// site → gather.
///
/// A gather attaches to the expansion site whose population it projects, not
/// to the reusable template that site maps: one Summon template may be mapped
/// by several expansion sites, and only the site identity says which
/// authoritative membership a gather observes. That the template's mapped
/// Activations populate that site is a runtime population fact of the
/// expansion instance, not a static edge.
fn structural_relations(ritual: &Ritual) -> Vec<StructuralRelation> {
    let mut relations = Vec::new();
    for (name, expansion) in &ritual.expansions {
        relations.push(StructuralRelation {
            producer: expansion.collection.producer.clone(),
            consumer: name.clone(),
            kind: RelationKind::Collection,
        });
        relations.push(StructuralRelation {
            producer: name.clone(),
            consumer: expansion.template.clone(),
            kind: RelationKind::Template,
        });
    }
    for (name, gather) in &ritual.gathers {
        relations.push(StructuralRelation {
            producer: gather.expansion.clone(),
            consumer: name.clone(),
            kind: RelationKind::Gathered,
        });
    }
    relations.sort_by(|left, right| {
        (&left.producer, &left.consumer).cmp(&(&right.producer, &right.consumer))
    });
    relations
}

/// Enforces the declared-root rules: an entry waits on nothing, a template
/// waits on nothing but its expansion, and nothing else may become a silent
/// second root.
///
/// The template rule is stated over the derived edge set rather than over each
/// authored source, so `after`, `input`, and `policy` are governed by one rule
/// that no later edge source can slip past. The `policy` case is additionally
/// refused while its reference is resolved, which locates that rejection at
/// the authored successor list itself.
fn check_activation_roots(
    ritual: &Ritual,
    entries: &BTreeSet<Name>,
    templates: &BTreeSet<Name>,
    edges: &[DerivedEdge],
    cycle: Option<&InferredCycle>,
) -> Result<(), GraphError> {
    for entry in entries {
        let feedback = cycle
            .filter(|cycle| &cycle.entry == entry)
            .map(|cycle| &cycle.back_edge);
        if let Some(edge) = edges.iter().find(|edge| {
            &edge.consumer == entry
                && feedback.is_none_or(|feedback| {
                    edge.producer != feedback.0 || edge.consumer != feedback.1
                })
        }) {
            return Err(GraphError::new(
                "ritual.entries",
                GraphErrorKind::EntryHasIncomingEdge {
                    entry: entry.clone(),
                    producer: edge.producer.clone(),
                },
            ));
        }
    }

    for template in templates {
        if let Some(edge) = edges.iter().find(|edge| &edge.consumer == template) {
            return Err(GraphError::new(
                format!("ritual.summon.{template}"),
                GraphErrorKind::TemplateHasIncomingEdge {
                    template: template.clone(),
                    producer: edge.producer.clone(),
                },
            ));
        }
    }

    for name in ritual.summons.keys() {
        if edges.iter().any(|edge| &edge.consumer == name)
            || entries.contains(name)
            || templates.contains(name)
        {
            continue;
        }
        return Err(GraphError::new(
            format!("ritual.summon.{name}"),
            GraphErrorKind::SilentRoot(name.clone()),
        ));
    }
    Ok(())
}

/// The successor sets every dependency traversal walks: derived edges plus
/// expansion wiring.
fn adjacency(
    edges: &[DerivedEdge],
    relations: &[StructuralRelation],
    cycle: Option<&InferredCycle>,
) -> BTreeMap<Name, BTreeSet<Name>> {
    let mut adjacency: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
    for edge in edges {
        if cycle.is_some_and(|cycle| {
            edge.producer == cycle.back_edge.0 && edge.consumer == cycle.back_edge.1
        }) {
            // The feedback edge joins visits; it is not an ordinary
            // same-visit dependency and would make every topological planner
            // treat the bounded loop as an invalid chant circle.
            continue;
        }
        adjacency
            .entry(edge.producer.clone())
            .or_default()
            .insert(edge.consumer.clone());
    }
    for relation in relations {
        adjacency
            .entry(relation.producer.clone())
            .or_default()
            .insert(relation.consumer.clone());
    }
    adjacency
}

/// Every declared producer name, lexicographic.
fn producer_names(ritual: &Ritual) -> Vec<Name> {
    let mut names: Vec<Name> = ritual.summons.keys().cloned().collect();
    names.extend(ritual.expansions.keys().cloned());
    names.extend(ritual.gathers.keys().cloned());
    names.sort();
    names
}

/// Where the depth-first search has reached one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visit {
    Active,
    Done,
}

/// Rejects dependency cycles, reporting one deterministically chosen witness.
fn check_chant_circles(
    ritual: &Ritual,
    adjacency: &BTreeMap<Name, BTreeSet<Name>>,
) -> Result<(), GraphError> {
    let mut visited: BTreeMap<Name, Visit> = BTreeMap::new();
    let mut path: Vec<Name> = Vec::new();
    for node in producer_names(ritual) {
        if let Some(circle) = walk(&node, adjacency, &mut visited, &mut path) {
            return Err(GraphError::new(
                "ritual",
                GraphErrorKind::ChantCircle(circle),
            ));
        }
    }
    Ok(())
}

/// The successors one open frame of the walk still has to descend into.
type Successors<'a> = std::iter::Flatten<std::option::IntoIter<&'a BTreeSet<Name>>>;

/// Depth-first walk returning the first cycle witness found beneath `node`.
///
/// The walk carries its own frame stack rather than recursing, so a chain of
/// authored dependencies is bounded by the heap rather than by the stack of
/// whichever thread happens to validate.
fn walk(
    node: &Name,
    adjacency: &BTreeMap<Name, BTreeSet<Name>>,
    visited: &mut BTreeMap<Name, Visit>,
    path: &mut Vec<Name>,
) -> Option<Vec<Name>> {
    let mut stack: Vec<Successors<'_>> = Vec::new();
    let mut pending = Some(node);
    loop {
        if let Some(node) = pending.take() {
            match visited.get(node) {
                Some(Visit::Done) => {}
                Some(Visit::Active) => {
                    let start = path
                        .iter()
                        .position(|seen| seen == node)
                        .unwrap_or_default();
                    let mut circle = path[start..].to_vec();
                    circle.push(node.clone());
                    return Some(circle);
                }
                None => {
                    visited.insert(node.clone(), Visit::Active);
                    path.push(node.clone());
                    stack.push(adjacency.get(node).into_iter().flatten());
                }
            }
        } else if stack.pop().is_some() {
            // The frame's successors are exhausted, so the node it opened is
            // settled and leaves the active path.
            let done = path
                .pop()
                .expect("the active path holds one entry per open frame");
            visited.insert(done, Visit::Done);
        } else {
            return None;
        }
        pending = stack.last_mut().and_then(Iterator::next);
    }
}

/// Rejects Summons no declared entry can reach.
fn check_reachability(
    ritual: &Ritual,
    entries: &BTreeSet<Name>,
    templates: &BTreeSet<Name>,
    adjacency: &BTreeMap<Name, BTreeSet<Name>>,
) -> Result<(), GraphError> {
    let mut reached: BTreeSet<Name> = BTreeSet::new();
    let mut pending: Vec<Name> = entries.iter().cloned().collect();
    while let Some(node) = pending.pop() {
        if !reached.insert(node.clone()) {
            continue;
        }
        for next in adjacency.get(&node).into_iter().flatten() {
            pending.push(next.clone());
        }
    }

    for name in ritual.summons.keys() {
        if reached.contains(name) || templates.contains(name) {
            continue;
        }
        return Err(GraphError::new(
            format!("ritual.summon.{name}"),
            GraphErrorKind::UnreachableSummon(name.clone()),
        ));
    }
    Ok(())
}

/// One path scope a Summon's execution view is composed from.
pub(crate) struct DeclaredScope {
    path: ViewPath,
    kind: BindingKind,
    location: String,
    /// Whether this scope is an immutable input projection rather than a
    /// declaration of local binding authority. Input/input overlap is a
    /// runtime coherence question because the exact immutable values are not
    /// known during static graph validation.
    is_input: bool,
}

/// Every scope one Summon composes: its input targets, whose `read` binding is
/// implied, and its declared bindings.
///
fn summon_scopes(name: &Name, summon: &Summon) -> Vec<DeclaredScope> {
    delivery_scopes(
        name,
        summon.typed_inputs.iter().map(|input| &input.delivery),
        &summon.bindings,
    )
}

/// The scopes of one Summon's deliveries and declared bindings.
pub(crate) fn delivery_scopes<'a>(
    name: &Name,
    deliveries: impl Iterator<Item = &'a InputDelivery>,
    bindings: &[Binding],
) -> Vec<DeclaredScope> {
    let mut scopes = Vec::new();
    for (index, delivery) in deliveries.enumerate() {
        if let InputDelivery::Materialized { target, .. } = delivery {
            scopes.push(DeclaredScope {
                path: target.clone(),
                kind: BindingKind::Read,
                location: format!("ritual.summon.{name}.input[{index}].target"),
                is_input: true,
            });
        }
    }
    for (index, binding) in bindings.iter().enumerate() {
        scopes.push(DeclaredScope {
            path: binding.path.clone(),
            kind: binding.kind,
            location: format!("ritual.summon.{name}.binding[{index}].path"),
            is_input: false,
        });
    }
    scopes
}

/// Enforces the scope algebra on every composed view, including the mapped
/// item each expansion site wires into its template.
fn check_declared_scopes(ritual: &Ritual) -> Result<(), GraphError> {
    for (name, summon) in &ritual.summons {
        check_scope_composition(&summon_scopes(name, summon))?;
    }
    for (name, expansion) in &ritual.expansions {
        let template = &expansion.template;
        let mut scopes = summon_scopes(template, &ritual.summons[template]);
        scopes.push(DeclaredScope {
            path: expansion.item.target.clone(),
            kind: BindingKind::Read,
            location: format!("ritual.expansion.{name}.item.target"),
            is_input: false,
        });
        check_scope_composition(&scopes)?;
    }
    Ok(())
}

pub(crate) fn check_scope_composition(scopes: &[DeclaredScope]) -> Result<(), GraphError> {
    for (index, later) in scopes.iter().enumerate() {
        for earlier in &scopes[..index] {
            check_scope_pair(earlier, later)?;
        }
    }
    Ok(())
}

/// Enforces the settled rules for two overlapping declared scopes.
fn check_scope_pair(earlier: &DeclaredScope, later: &DeclaredScope) -> Result<(), GraphError> {
    let Some(overlap) = containment(&earlier.path, &later.path) else {
        return Ok(());
    };

    if earlier.is_input && later.is_input {
        // Distinct immutable inputs are allowed to overlap. Their declared
        // read authority is statically compatible; whether their exact values
        // describe one coherent execution view is decided during Activation
        // input resolution. Exact duplicate authored bindings were rejected
        // earlier by `check_duplicate_inputs`.
        return Ok(());
    }

    let (broad, narrow) = match overlap {
        Containment::Equal if equal_scope_join(earlier.kind, later.kind).is_some() => return Ok(()),
        Containment::Equal => {
            return Err(GraphError::new(
                later.location.clone(),
                GraphErrorKind::ContradictoryScopes {
                    path: later.path.clone(),
                    declared_at: earlier.location.clone(),
                },
            ));
        }
        Containment::Contains => (earlier, later),
        Containment::ContainedBy => (later, earlier),
    };
    if refines(broad.kind, narrow.kind) {
        return Ok(());
    }
    Err(GraphError::new(
        later.location.clone(),
        GraphErrorKind::IncoherentRefinement {
            broad: broad.kind,
            broad_path: broad.path.clone(),
            narrow: narrow.kind,
            narrow_path: narrow.path.clone(),
        },
    ))
}

/// Resolves every Summon's effective policy against the derived successors.
fn effective_policies(ritual: &Ritual, edges: &[DerivedEdge]) -> BTreeMap<Name, EffectivePolicy> {
    let mut derived: BTreeMap<&Name, BTreeSet<Name>> = BTreeMap::new();
    for edge in edges {
        derived
            .entry(&edge.producer)
            .or_default()
            .insert(edge.consumer.clone());
    }

    ritual
        .summons
        .iter()
        .map(|(name, summon)| {
            let successors = derived.get(name).cloned().unwrap_or_default();
            (name.clone(), effective_policy(summon, &successors))
        })
        .collect()
}

/// The settled default — every derived successor on `resolved`, none
/// otherwise — or the declared classes, with absent classes activating
/// nothing.
fn effective_policy(summon: &Summon, derived: &BTreeSet<Name>) -> EffectivePolicy {
    let mut successors = BTreeMap::new();
    for disposition in Disposition::ALL {
        let routed: BTreeSet<Name> = match &summon.policy {
            Some(policy) => policy
                .successors
                .get(&disposition)
                .into_iter()
                .flatten()
                .cloned()
                .collect(),
            // Typed routes have fact predicates the legacy policy table
            // cannot represent. Keep their rules on `EffectivePolicy::route`
            // and never approximate them by activating every derived edge.
            None if summon.route.is_some() => BTreeSet::new(),
            None if disposition == Disposition::Resolved => derived.clone(),
            None => BTreeSet::new(),
        };
        successors.insert(disposition, routed.into_iter().collect());
    }
    EffectivePolicy {
        successors,
        explicit: summon.policy.is_some(),
        route: summon.route.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_grammar::RitualDocument;
    use giwri_grammar::WORKED_EXAMPLE;

    /// A producer whose slot a consumer wires from. Both Summons declare a
    /// slot so that fixtures may wire from either side.
    const PAIR: &str = concat!(
        "entries = [\"a\"]\n",
        "[ritual.summon.a]\n",
        "command = [\"true\"]\n",
        "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
        "[ritual.summon.b]\n",
        "command = [\"true\"]\n",
        "slots.out = { path = \"/b-out\", kind = \"file\" }\n",
        "input = [{ from = \"a.out\", target = \"/in\", access = \"read\" }]\n"
    );

    /// The Summons a mapped expansion needs: a collection producer and a
    /// template exposing one gathered slot.
    const EXPANSION_BASE: &str = concat!(
        "entries = [\"list\"]\n",
        "[ritual.summon.list]\n",
        "command = [\"true\"]\n",
        "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
        "[ritual.summon.run]\n",
        "command = [\"true\"]\n",
        "binding = [{ kind = \"create\", path = \"/result.json\" }]\n",
        "slots.result = { path = \"/result.json\", kind = \"file\" }\n"
    );

    /// A complete mapped expansion: collection producer, template, gather, and
    /// a consumer of the gathered population.
    const EXPANSION: &str = concat!(
        "entries = [\"list\"]\n",
        "[ritual.summon.list]\n",
        "command = [\"true\"]\n",
        "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
        "[ritual.summon.run]\n",
        "command = [\"true\"]\n",
        "binding = [{ kind = \"create\", path = \"/result.json\" }]\n",
        "slots.result = { path = \"/result.json\", kind = \"file\" }\n",
        "[ritual.summon.report]\n",
        "command = [\"true\"]\n",
        "input = [{ from = \"results.population\", target = \"/pop/\", access = \"read\" }]\n",
        "[ritual.expansion.runs]\n",
        "template = \"run\"\n",
        "collection = \"list.items\"\n",
        "key = \"id\"\n",
        "item = { target = \"/item.json\", access = \"read\" }\n",
        "[ritual.gather.results]\n",
        "expansion = \"runs\"\n",
        "member-slot = \"result\"\n",
        "slots.population = { kind = \"collection\" }\n"
    );

    fn name(value: &str) -> Name {
        Name::new(value).unwrap()
    }

    fn document(text: &str) -> Ritual {
        RitualDocument::parse(text)
            .expect("fixture must parse before it can be graph-validated")
            .ritual
    }

    fn validate(body: &str) -> Result<ValidatedRitual, GraphError> {
        let text = format!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\nname = \"r\"\n{body}"
        );
        ValidatedRitual::validate(document(&text))
    }

    fn error(body: &str) -> GraphError {
        validate(body).expect_err("fixture must be rejected")
    }

    fn kind(body: &str) -> GraphErrorKind {
        error(body).kind().clone()
    }

    /// A Ritual whose `net` Runtime grants effect authority, so a Summon may
    /// select it explicitly or receive it as the Ritual default.
    fn effectful(body: &str) -> Result<ValidatedRitual, GraphError> {
        let text = format!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.local.capabilities = []\n\
             runtime.net.capabilities = [\"network\"]\ndefault-runtime = \"local\"\n\
             name = \"r\"\n{body}"
        );
        ValidatedRitual::validate(document(&text))
    }

    /// `exact` is the author's assertion that a result is a function of the
    /// execution contract; effect authority says running the command changes
    /// the world. The pair is refused where the reference was just resolved,
    /// so the location names the Summon rather than the whole Ritual — and it
    /// is refused the same way whether the Runtime was selected by name or
    /// inherited as the Ritual default.
    #[test]
    fn an_asserted_deterministic_summon_may_not_also_be_an_effectful_one() {
        let selected = effectful(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "runtime = \"net\"\n",
            "reuse = \"exact\"\n",
        ))
        .expect_err("an effectful Summon cannot assert determinism");
        assert_eq!(selected.location(), "ritual.summon.a.reuse");
        assert_eq!(
            selected.kind(),
            &GraphErrorKind::EffectfulExactReuse {
                summon: name("a"),
                runtime: name("net"),
            }
        );

        let text = concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nruntime.net.capabilities = [\"network\"]\n",
            "default-runtime = \"net\"\nname = \"r\"\nentries = [\"a\"]\n",
            "[ritual.summon.a]\ncommand = [\"true\"]\nreuse = \"exact\"\n",
        );
        assert_eq!(
            ValidatedRitual::validate(document(text))
                .expect_err("the Ritual default grants the same authority")
                .kind(),
            &GraphErrorKind::EffectfulExactReuse {
                summon: name("a"),
                runtime: name("net"),
            },
            "the derivation reads the resolved Runtime, however it was selected"
        );

        assert!(
            effectful(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "runtime = \"net\"\n",
                "reuse = \"never\"\n",
            ))
            .is_ok(),
            "an effectful Summon that declares no determinism is ordinary"
        );
        assert!(
            effectful(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "reuse = \"exact\"\n",
            ))
            .is_ok(),
            "a private Runtime grants nothing, so the assertion stands"
        );
        assert!(
            effectful(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "runtime = \"net\"\n",
            ))
            .is_ok(),
            "an omitted `reuse` is the conservative default and never contradicts anything"
        );
    }

    /// A stdin declaration derives the producer→consumer edge and contributes
    /// no binding at all: the bytes reach the payload as a descriptor rather
    /// than as a projection at a target, so there is nothing for a conflict or
    /// overlap walk to see. Its source resolves through exactly the path an
    /// ordinary `from` does.
    #[test]
    fn a_stdin_declaration_derives_an_edge_and_no_projection() {
        let graph = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/a-out\", kind = \"file\" }\n",
            "[ritual.summon.b]\n",
            "command = [\"true\"]\n",
            "stdin = { from = \"a.out\" }\n",
            "binding = [{ kind = \"read\", path = \"/in\" }]\n"
        ))
        .expect("a stdin source is ordinary resolved dataflow");

        assert_eq!(
            graph.edges(),
            [DerivedEdge {
                producer: name("a"),
                consumer: name("b"),
                bindings: Vec::new(),
            }],
            "one edge, carrying ordering and no value binding"
        );
        assert!(graph.edges()[0].is_order_only());

        // The consumer declares no input entry at all, so the duplicate-entry
        // and scope-composition walks have nothing of the stdin value to see —
        // which is the point: a value with no target cannot overlap one.
        assert_eq!(
            graph.ritual().summons[&name("b")].inputs,
            [] as [giwri_grammar::InputEntry; 0]
        );
    }

    /// A stdin source resolves against the declared producers exactly as an
    /// `input.from` does, and is located at the key the author wrote.
    #[test]
    fn a_stdin_source_must_name_one_declared_file_slot() {
        let with_stdin = |reference: &str, producer: &str| {
            format!(
                concat!(
                    "entries = [\"a\"]\n",
                    "[ritual.summon.a]\n",
                    "command = [\"true\"]\n",
                    "{}",
                    "[ritual.summon.b]\n",
                    "command = [\"true\"]\n",
                    "stdin = {{ from = \"{}\" }}\n"
                ),
                producer, reference
            )
        };
        let file = "slots.out = { path = \"/a-out\", kind = \"file\" }\n";

        assert!(validate(&with_stdin("a.out", file)).is_ok());

        let undeclared = error(&with_stdin("a.missing", file));
        assert_eq!(undeclared.location(), "ritual.summon.b.stdin.from");
        assert_eq!(
            undeclared.kind(),
            &GraphErrorKind::UndeclaredSlot(SlotRef::parse("a.missing").unwrap())
        );
        assert_eq!(
            kind(&with_stdin("nowhere.out", file)),
            GraphErrorKind::UndeclaredProducer(name("nowhere"))
        );

        for (declared, refused) in [
            (
                "slots.out = { path = \"/a-out/\", kind = \"tree\" }\n",
                SlotKind::Tree,
            ),
            (
                "slots.out = { path = \"/a-out\", kind = \"collection\" }\n",
                SlotKind::Collection,
            ),
        ] {
            let rejected = error(&with_stdin("a.out", declared));
            assert_eq!(rejected.location(), "ritual.summon.b.stdin.from");
            assert_eq!(
                rejected.kind(),
                &GraphErrorKind::StdinSourceKind {
                    reference: SlotRef::parse("a.out").unwrap(),
                    kind: refused,
                },
                "standard input materializes one immutable file value and nothing else"
            );
        }
    }

    /// Appends a construct to the valid two-Summon fixture, so scope and
    /// routing fixtures always sit in a graph that is otherwise valid.
    fn beside_pair(body: &str) -> String {
        format!("{PAIR}{body}")
    }

    /// Asserts one rejection per fixture, keeping the fixture in the failure
    /// message so a wrong diagnosis names the input that produced it.
    fn assert_rejections(cases: &[(String, GraphErrorKind)]) {
        for (body, expected) in cases {
            assert_eq!((body, &kind(body)), (body, expected));
        }
    }

    #[test]
    fn a_wired_pair_derives_one_value_edge_and_the_default_policy() {
        let graph = validate(PAIR).unwrap();

        assert_eq!(graph.summons(), [name("a"), name("b")]);
        assert_eq!(graph.entries(), &BTreeSet::from([name("a")]));
        assert!(graph.templates().is_empty());
        assert_eq!(graph.ritual().name, name("r"));
        assert_eq!(graph.relations(), []);

        assert_eq!(
            graph.edges(),
            [DerivedEdge {
                producer: name("a"),
                consumer: name("b"),
                bindings: vec![EdgeBinding {
                    slot: name("out"),
                    source: ValueSource::Resolution,
                    target: ViewPath::new("/in").unwrap(),
                    access: AccessMode::Read,
                }],
            }]
        );

        let policy = graph.policy(&name("a")).unwrap();
        assert!(!policy.is_explicit());
        assert_eq!(policy.successors(Disposition::Resolved), [name("b")]);
        assert!(
            policy.successors(Disposition::ContractFailed).is_empty(),
            "the settled default activates nothing but resolved"
        );
        assert_eq!(graph.policies().len(), 2);
        assert!(
            graph
                .policy(&name("b"))
                .unwrap()
                .successors(Disposition::Resolved)
                .is_empty(),
            "a leaf activates nothing"
        );
        assert_eq!(graph.policy(&name("absent")), None);
    }

    #[test]
    fn the_worked_example_of_the_surface_document_validates() {
        let graph = ValidatedRitual::validate(document(WORKED_EXAMPLE)).unwrap();

        assert_eq!(
            graph.summons(),
            [
                name("audit-log"),
                name("build"),
                name("diagnose"),
                name("fetch-sources"),
                name("lint"),
                name("list-scenarios"),
                name("observe-external"),
                name("publish-report"),
                name("report"),
                name("run-scenario"),
                name("unit-tests"),
                name("vigil"),
            ]
        );
        assert_eq!(graph.entries(), &BTreeSet::from([name("fetch-sources")]));
        assert_eq!(graph.templates(), &BTreeSet::from([name("run-scenario")]));

        assert_eq!(
            graph.relations(),
            [
                StructuralRelation {
                    producer: name("list-scenarios"),
                    consumer: name("scenario-runs"),
                    kind: RelationKind::Collection,
                },
                StructuralRelation {
                    producer: name("scenario-runs"),
                    consumer: name("run-scenario"),
                    kind: RelationKind::Template,
                },
                StructuralRelation {
                    producer: name("scenario-runs"),
                    consumer: name("scenario-results"),
                    kind: RelationKind::Gathered,
                },
            ]
        );

        let routed: Vec<(&str, &str, bool)> = graph
            .edges()
            .iter()
            .map(|edge| {
                (
                    edge.producer.as_str(),
                    edge.consumer.as_str(),
                    edge.is_order_only(),
                )
            })
            .collect();
        assert_eq!(
            routed,
            [
                ("build", "lint", false),
                ("build", "unit-tests", false),
                ("fetch-sources", "build", false),
                ("fetch-sources", "list-scenarios", false),
                ("lint", "report", false),
                ("observe-external", "vigil", false),
                ("report", "observe-external", true),
                ("report", "publish-report", true),
                // `vigil` reads `report.report` on its standard input, which
                // derives the edge and contributes no binding: the bytes are a
                // descriptor rather than a projection at a target.
                ("report", "vigil", true),
                ("scenario-results", "report", false),
                ("unit-tests", "audit-log", true),
                ("unit-tests", "diagnose", false),
                ("unit-tests", "report", false),
                ("vigil", "publish-report", true),
            ],
            "a policy successor that binds no value derives the order-only edge"
        );

        let unit_tests = graph.policy(&name("unit-tests")).unwrap();
        assert!(unit_tests.is_explicit());
        assert_eq!(
            unit_tests.successors(Disposition::Resolved),
            [name("audit-log"), name("report")]
        );
        assert_eq!(
            unit_tests.successors(Disposition::ContractFailed),
            [name("audit-log"), name("diagnose")]
        );
        assert_eq!(
            unit_tests.successors(Disposition::Skipped),
            [name("audit-log")]
        );
    }

    #[test]
    fn a_failure_successor_binds_the_triggering_wakings_evidence() {
        let graph = ValidatedRitual::validate(document(WORKED_EXAMPLE)).unwrap();
        let evidence = graph
            .edges()
            .iter()
            .find(|edge| edge.consumer == name("diagnose"))
            .unwrap();

        assert_eq!(
            evidence.bindings,
            vec![EdgeBinding {
                slot: name("workspace"),
                source: ValueSource::Evidence,
                target: ViewPath::new("/evidence/workspace/").unwrap(),
                access: AccessMode::Read,
            }],
            "an evidence input derives an ordinary value-carrying edge"
        );
    }

    #[test]
    fn every_input_reference_must_resolve_to_a_declared_slot() {
        let dangling = error(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"b.out\", target = \"/in\", access = \"read\" }]\n"
        ));
        assert_eq!(dangling.location(), "ritual.summon.a.input[0].from");
        assert_eq!(
            dangling.kind(),
            &GraphErrorKind::UndeclaredProducer(name("b"))
        );

        assert_eq!(
            kind(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"a.missing\", target = \"/x\", access = \"read\" }]\n"
            ))),
            GraphErrorKind::UndeclaredSlot(SlotRef::parse("a.missing").unwrap())
        );
    }

    /// The trailing slash is inert: a target spelled either way names one
    /// node, and the graph derived from it is the same graph.
    #[test]
    fn an_input_target_names_one_node_however_it_is_spelled() {
        let bound = |target: &str| {
            beside_pair(&format!(
                "[ritual.summon.c]\ncommand = [\"true\"]\n\
                 input = [{{ from = \"a.out\", target = \"{target}\", access = \"read\" }}]\n"
            ))
        };
        let binding_of = |body: &str| {
            validate(body)
                .unwrap()
                .edges()
                .iter()
                .find(|edge| edge.consumer == name("c"))
                .unwrap()
                .bindings[0]
                .clone()
        };

        let slashed = binding_of(&bound("/in/"));
        let unslashed = binding_of(&bound("/in"));
        assert_eq!(slashed.target.as_node(), unslashed.target.as_node());
        assert_eq!(
            slashed.target.to_authored(),
            "/in/",
            "the authored spelling survives for the normalized record"
        );
    }

    /// Only two constructs can stand at the producer end of a derived edge,
    /// and an expansion site is neither of them.
    #[test]
    fn a_derived_edges_producer_is_a_summon_or_a_gather() {
        let graph = validate(EXPANSION).unwrap();
        assert_eq!(
            graph.producer_kind(&name("list")),
            Some(ProducerKind::Summon)
        );
        assert_eq!(
            graph.producer_kind(&name("results")),
            Some(ProducerKind::Gather)
        );
        assert_eq!(
            graph.producer_kind(&name("runs")),
            None,
            "an expansion site is wiring rather than a value producer"
        );
        assert_eq!(graph.producer_kind(&name("absent")), None);
    }

    #[test]
    fn the_reserved_project_producer_exposes_only_its_captured_state() {
        let graph = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"project.capture\", target = \"/src/\", access = \"read\" }]\n"
        ))
        .unwrap();
        assert!(
            graph.edges().is_empty(),
            "pinned project state is instance-initial rather than a node"
        );

        assert_eq!(
            kind(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"project.workspace\", target = \"/s/\", access = \"read\" }]\n"
            )),
            GraphErrorKind::UndeclaredProjectSlot(name("workspace"))
        );
        assert_eq!(
            kind(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "input = [{ evidence-from = \"project.capture\", target = \"/s/\", access = \"read\" }]\n"
            )),
            GraphErrorKind::EvidenceProducerIsNotASummon(name("project")),
            "pinned project state is not the evidence of any Waking"
        );
    }

    /// A Capture Summon may be an entry, and it may equally be a later causal
    /// observation: the point of an explicit Capture is to ask what the
    /// mutable project holds *at that graph position*, which is a question
    /// both positions can ask.
    #[test]
    fn an_explicit_capture_summon_may_be_an_entry_or_a_later_node() {
        assert!(
            validate(concat!(
                "entries = [\"snapshot\"]\n",
                "[ritual.summon.snapshot]\n",
                "capture = { source = \"incoming/\" }\n",
                "slots.tree = { kind = \"tree\" }\n",
                "[ritual.summon.audit]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"snapshot.tree\", target = \"/in/\", access = \"read\" }]\n"
            ))
            .is_ok(),
            "a Capture Summon needs no predecessor to establish its own observation"
        );

        assert!(
            validate(concat!(
                "entries = [\"build\"]\n",
                "[ritual.summon.build]\n",
                "command = [\"true\"]\n",
                "[ritual.summon.snapshot]\n",
                "capture = { source = \"incoming/\" }\n",
                "slots.tree = { kind = \"tree\" }\n",
                "after = [\"build\"]\n"
            ))
            .is_ok(),
            "and it may equally observe after ordinary work has run"
        );
    }

    /// Publish produces no value and is therefore a dataflow sink, but it is
    /// not a graph-theoretic leaf: its terminal disposition routes ordinary
    /// control successors like any other Summon's.
    #[test]
    fn a_publish_sink_still_routes_control_successors() {
        let graph = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"a.out\", destination = \"dist/\" }\n",
            "after = [\"a\"]\n",
            "policy.resolved = [\"announce\"]\n",
            "policy.publish_ambiguous = [\"diagnose\"]\n",
            "[ritual.summon.announce]\n",
            "command = [\"true\"]\n",
            "[ritual.summon.diagnose]\n",
            "command = [\"true\"]\n"
        ))
        .expect("a Publish sink routes ordinary control successors");

        let policy = graph
            .policy(&name("release"))
            .expect("the sink has a policy");
        assert_eq!(policy.successors(Disposition::Resolved), [name("announce")]);
        assert_eq!(
            policy.successors(Disposition::PublishAmbiguous),
            [name("diagnose")],
            "uncertain publication routes diagnosis"
        );
    }

    /// `publish_ambiguous` is scoped to Publish boundary Activations. On any
    /// other Summon it is wiring that nothing can traverse, and dead routing
    /// is refused where it was written rather than resolved into an effective
    /// policy no Activation can reach.
    #[test]
    fn only_a_publish_summon_may_route_publish_ambiguous() {
        for body in [
            concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\ncommand = [\"true\"]\n",
                "policy.publish_ambiguous = [\"b\"]\n",
                "[ritual.summon.b]\ncommand = [\"true\"]\n"
            ),
            concat!(
                "entries = [\"snapshot\"]\n",
                "[ritual.summon.snapshot]\n",
                "capture = { source = \"incoming/\" }\n",
                "slots.tree = { kind = \"tree\" }\n",
                "policy.publish_ambiguous = [\"b\"]\n",
                "[ritual.summon.b]\ncommand = [\"true\"]\n"
            ),
        ] {
            let error = validate(body).expect_err("only Publish reaches that class");
            assert_eq!(
                error.kind(),
                &GraphErrorKind::PublishAmbiguousOnNonPublishSummon
            );
            assert!(error.location().ends_with(".policy.publish_ambiguous"));
        }
    }

    /// An ambiguous Publish leaves the destination in a state GIWRI could not
    /// establish. Routing that straight into another Publish would make an
    /// automatic second attempt at exactly the mutation whose outcome is
    /// unknown, so it is refused at authoring; every other successor class is
    /// ordinary diagnosis work and stays allowed.
    #[test]
    fn publish_ambiguous_may_not_route_into_another_publish() {
        let ritual = |successor: &str| {
            format!(
                "entries = [\"a\"]\n\
                 [ritual.summon.a]\ncommand = [\"true\"]\n\
                 slots.out = {{ path = \"/out\", kind = \"file\" }}\n\
                 [ritual.summon.release]\n\
                 publish = {{ from = \"a.out\", destination = \"dist/\" }}\n\
                 after = [\"a\"]\n\
                 policy.publish_ambiguous = [\"{successor}\"]\n\
                 [ritual.summon.diagnose]\ncommand = [\"true\"]\n\
                 [ritual.summon.retry]\n\
                 publish = {{ from = \"a.out\", destination = \"backup/\" }}\n\
                 after = [\"a\"]\n"
            )
        };

        let error = validate(&ritual("retry")).expect_err("no automatic republication");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::AutomaticPublishRecovery(name("retry"))
        );
        assert_eq!(
            error.location(),
            "ritual.summon.release.policy.publish_ambiguous"
        );

        assert!(
            validate(&ritual("diagnose")).is_ok(),
            "diagnosis, notification and human review remain ordinary successors"
        );
    }

    #[test]
    fn typed_route_successors_are_checked_for_declaration_template_and_publish_safety() {
        let routed_to_missing = document(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nname = \"r\"\nentries = [\"source\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\n",
            "[ritual.summon.source]\ncommand = [\"true\"]\n",
            "route = [{ when = \"otherwise\", to = [\"missing\"] }]\n",
        ));
        assert!(matches!(
            resolve_routing(&routed_to_missing, &BTreeSet::new()).unwrap_err().kind(),
            GraphErrorKind::UndeclaredSuccessor(target) if target == &name("missing")
        ));

        let routed_to_template = document(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nname = \"r\"\nentries = [\"source\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\n",
            "[ritual.summon.source]\ncommand = [\"true\"]\n",
            "route = [{ when = \"otherwise\", to = [\"template\"] }]\n",
            "[ritual.summon.template]\ncommand = [\"true\"]\n",
        ));
        assert!(matches!(
            resolve_routing(&routed_to_template, &BTreeSet::from([name("template")]))
                .unwrap_err()
                .kind(),
            GraphErrorKind::SuccessorIsAnExpansionTemplate(target)
                if target == &name("template")
        ));

        let auto_publish_retry = document(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nname = \"r\"\nentries = [\"release\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"project.capture\", destination = \"dist/\" }\n",
            "route = [{ when = \"otherwise\", to = [\"retry\"] }]\n",
            "[ritual.summon.retry]\n",
            "publish = { from = \"project.capture\", destination = \"backup/\" }\n",
        ));
        assert!(matches!(
            resolve_routing(&auto_publish_retry, &BTreeSet::new()).unwrap_err().kind(),
            GraphErrorKind::AutomaticPublishRecovery(target) if target == &name("retry")
        ));

        let predicate_publish_target = document(concat!(
            "giwri_schema = \"0.5.1\"\n[ritual]\nname = \"r\"\nentries = [\"release\"]\n",
            "default-runtime = \"local\"\n[ritual.runtime.local]\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"project.capture\", destination = \"dist/\" }\n",
            "route = [{ when = { output = \"result\", eq = \"ok\" }, to = [\"retry\"] }]\n",
            "[ritual.summon.retry]\n",
            "publish = { from = \"project.capture\", destination = \"backup/\" }\n",
        ));
        assert!(resolve_routing(&predicate_publish_target, &BTreeSet::new()).is_ok());
    }

    #[test]
    fn typed_environment_delivery_retains_its_control_edge_and_source_vocabulary() {
        for source in ValueSource::ALL {
            assert_eq!(ValueSource::of_keyword(source.keyword()), Some(source));
        }
        assert_eq!(ValueSource::of_keyword("not-a-source"), None);

        let graph = validate(concat!(
            "entries = [\"producer\"]\n",
            "[ritual.summon.producer]\ncommand = [\"true\"]\n",
            "slots.value = { path = \"/out/value.json\", kind = \"json\", shape = { type = \"integer\", min = 0, max = 10 } }\n",
            "[ritual.summon.consumer]\ncommand = [\"true\"]\n",
            "input = [{ from = \"producer.value\", env = \"VALUE\" }]\n",
        ))
        .expect("a statically constrained producer value may be bound to an environment");
        assert!(graph.edges().iter().any(|edge| {
            edge.producer == name("producer") && edge.consumer == name("consumer")
        }));
    }

    /// A Publish Summon's `from` is an ordinary resolved-value reference and
    /// is resolved through the same path every `input.from` takes, so an
    /// undeclared producer or slot is refused identically — located at
    /// `publish.from` rather than at an input entry the author never wrote.
    #[test]
    fn a_publish_source_resolves_through_the_ordinary_value_path() {
        let publish = |from: &str| {
            format!(
                "entries = [\"a\"]\n\
                 [ritual.summon.a]\ncommand = [\"true\"]\n\
                 slots.out = {{ path = \"/out\", kind = \"file\" }}\n\
                 [ritual.summon.release]\n\
                 after = [\"a\"]\n\
                 publish = {{ from = \"{from}\", destination = \"dist/\" }}\n"
            )
        };

        let error = validate(&publish("absent.out")).expect_err("an undeclared producer refuses");
        assert_eq!(error.location(), "ritual.summon.release.publish.from");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::UndeclaredProducer(name("absent"))
        );

        let error = validate(&publish("a.absent")).expect_err("an undeclared slot refuses");
        assert_eq!(error.location(), "ritual.summon.release.publish.from");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::UndeclaredSlot(SlotRef::parse("a.absent").unwrap())
        );

        assert!(
            validate(&publish("a.out")).is_ok(),
            "a declared file slot is the ordinary Publish source"
        );
        assert!(
            validate(&publish("project.capture")).is_ok(),
            "instance-admission project state is publishable like any other immutable value"
        );
        assert!(
            validate(&publish("project.capture").replace("after = [\"a\"]\n", "")).is_err(),
            "the reserved producer derives no edge, so such a Publish still needs its own ordering"
        );

        let error = validate(&publish("project.workspace"))
            .expect_err("the reserved producer offers exactly one slot");
        assert_eq!(error.location(), "ritual.summon.release.publish.from");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::UndeclaredProjectSlot(name("workspace"))
        );
    }

    /// Safe Publish applies one immutable file or tree. A collection is a set
    /// of values with no single destination shape, so it is refused at
    /// authoring rather than arbitrated at the boundary.
    #[test]
    fn a_collection_is_not_a_publishable_value() {
        let text = format!(
            "{EXPANSION}[ritual.summon.release]\n\
             publish = {{ from = \"results.population\", destination = \"dist/\" }}\n"
        );
        let error = validate(&text).expect_err("a gather population is not one value");
        assert_eq!(error.location(), "ritual.summon.release.publish.from");
        assert_eq!(
            error.kind(),
            &GraphErrorKind::CollectionCannotBePublished(
                SlotRef::parse("results.population").unwrap()
            )
        );
    }

    /// Evidence is what a failed Waking left behind. A boundary Summon creates
    /// no Waking at all, so an `evidence-from` naming one is not a recovery
    /// edge with nothing in it — it is an edge that can never exist.
    #[test]
    fn a_boundary_summon_supplies_no_waking_evidence() {
        let text = concat!(
            "entries = [\"snapshot\"]\n",
            "[ritual.summon.snapshot]\n",
            "capture = { source = \"results/\" }\n",
            "slots.tree = { kind = \"tree\" }\n",
            "[ritual.summon.diagnose]\n",
            "command = [\"true\"]\n",
            "after = [\"snapshot\"]\n",
            "input = [{ evidence-from = \"snapshot.tree\", target = \"/e/\", access = \"read\" }]\n"
        );
        assert_eq!(
            kind(text),
            GraphErrorKind::EvidenceProducerIsNotAWaking(name("snapshot"))
        );
    }

    /// The derived edge records where a value comes from, and a Capture Summon
    /// is a third source class beside a Waking's resolution and its retained
    /// evidence: the value is a Capture observation, and provenance has to say
    /// so rather than claim an `ActivationResolution` that never existed.
    #[test]
    fn a_capture_summons_value_edge_records_the_capture_source_class() {
        assert_eq!(ValueSource::Capture.keyword(), "capture");
        assert_eq!(
            ValueSource::ALL,
            [
                ValueSource::Resolution,
                ValueSource::Capture,
                ValueSource::Evidence
            ]
        );

        let graph = validate(concat!(
            "entries = [\"snapshot\"]\n",
            "[ritual.summon.snapshot]\n",
            "capture = { source = \"results/\" }\n",
            "slots.tree = { kind = \"tree\" }\n",
            "[ritual.summon.audit]\n",
            "command = [\"true\"]\n",
            "input = [{ from = \"snapshot.tree\", target = \"/in/\", access = \"read\" }]\n"
        ))
        .expect("an explicit Capture Summon may feed ordinary work");

        let sources: Vec<ValueSource> = graph
            .edges()
            .iter()
            .flat_map(|edge| edge.bindings.iter().map(|binding| binding.source))
            .collect();
        assert_eq!(sources, vec![ValueSource::Capture]);
    }

    /// Publish consumes its source through `publish.from` rather than through
    /// an `input` entry, so the ordering the graph needs is derived from that
    /// key: the producer runs before the Publish that applies its value.
    #[test]
    fn a_publish_summon_orders_itself_after_the_producer_it_applies() {
        let graph = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.out = { path = \"/out\", kind = \"file\" }\n",
            "[ritual.summon.release]\n",
            "publish = { from = \"a.out\", destination = \"dist/\" }\n"
        ))
        .expect("a Publish sink is admitted");

        let routed: Vec<(&str, &str, bool)> = graph
            .edges()
            .iter()
            .map(|edge| {
                (
                    edge.producer.as_str(),
                    edge.consumer.as_str(),
                    edge.is_order_only(),
                )
            })
            .collect();
        assert_eq!(
            routed,
            [("a", "release", true)],
            "Publish takes its value outside the private-view dataflow, so the derived edge orders without binding"
        );
    }

    #[test]
    fn only_summons_retain_the_evidence_an_evidence_input_binds() {
        let evidence = |reference: &str| {
            format!(
                "{EXPANSION}[ritual.summon.diagnose]\ncommand = [\"true\"]\nafter = [\"list\"]\n\
                 input = [{{ evidence-from = \"{reference}\", target = \"/e/\", access = \"read\" }}]\n"
            )
        };

        assert_rejections(&[
            (
                evidence("results.population"),
                GraphErrorKind::EvidenceProducerIsNotASummon(name("results")),
            ),
            (
                evidence("runs.result"),
                GraphErrorKind::EvidenceProducerIsNotASummon(name("runs")),
            ),
        ]);
        assert!(
            validate(&evidence("run.result")).is_ok(),
            "a Summon slot is the ordinary evidence source"
        );
    }

    #[test]
    fn an_expansion_site_is_wiring_rather_than_a_value_producer() {
        let consuming = |reference: &str| {
            format!(
                "{EXPANSION}[ritual.summon.peek]\ncommand = [\"true\"]\nafter = [\"list\"]\n\
                 input = [{{ from = \"{reference}\", target = \"/r\", access = \"read\" }}]\n"
            )
        };

        assert_rejections(&[
            (
                consuming("runs.result"),
                GraphErrorKind::ExpansionIsNotAValueProducer(
                    SlotRef::parse("runs.result").unwrap(),
                ),
            ),
            (
                consuming("results.missing"),
                GraphErrorKind::UndeclaredSlot(SlotRef::parse("results.missing").unwrap()),
            ),
        ]);
    }

    #[test]
    fn an_expansion_maps_a_declared_summon_over_a_declared_collection() {
        let site = |body: &str| {
            format!(
                "{EXPANSION_BASE}[ritual.expansion.runs]\n{body}\
                 key = \"id\"\nitem = {{ target = \"/item.json\", access = \"read\" }}\n"
            )
        };

        // A boundary Summon is a template nothing can expand: the frozen
        // population encoding describes a member attempt, and a Capture or
        // Publish Activation has none.
        for boundary in [
            concat!(
                "[ritual.summon.snapshot]\n",
                "capture = { source = \"incoming/\" }\n",
                "slots.tree = { kind = \"tree\" }\n",
            ),
            concat!(
                "[ritual.summon.snapshot]\n",
                "publish = { from = \"run.result\", destination = \"dist/\" }\n",
            ),
        ] {
            let refused = error(&format!(
                "{}{boundary}",
                site("template = \"snapshot\"\ncollection = \"list.items\"\n")
            ));
            assert_eq!(refused.location(), "ritual.expansion.runs.template");
            assert_eq!(
                refused.kind(),
                &GraphErrorKind::TemplateIsABoundarySummon(name("snapshot"))
            );
        }

        let unknown = error(&site(
            "template = \"absent\"\ncollection = \"list.items\"\n",
        ));
        assert_eq!(unknown.location(), "ritual.expansion.runs.template");
        assert_eq!(
            unknown.kind(),
            &GraphErrorKind::TemplateIsNotASummon(name("absent"))
        );

        let wrong_kind = error(&site("template = \"run\"\ncollection = \"run.result\"\n"));
        assert_eq!(wrong_kind.location(), "ritual.expansion.runs.collection");
        assert_eq!(
            wrong_kind.kind(),
            &GraphErrorKind::CollectionSlotIsNotACollection {
                reference: SlotRef::parse("run.result").unwrap(),
                kind: SlotKind::File,
            }
        );

        assert_rejections(&[
            (
                site("template = \"run\"\ncollection = \"absent.items\"\n"),
                GraphErrorKind::CollectionProducerIsNotASummon(name("absent")),
            ),
            (
                site("template = \"run\"\ncollection = \"list.absent\"\n"),
                GraphErrorKind::UndeclaredSlot(SlotRef::parse("list.absent").unwrap()),
            ),
        ]);
    }

    #[test]
    fn a_gather_names_its_expansion_and_a_slot_of_that_expansions_template() {
        let unknown = error(&format!(
            "{EXPANSION_BASE}[ritual.gather.results]\nexpansion = \"absent\"\n\
             member-slot = \"result\"\nslots.population = {{ kind = \"collection\" }}\n"
        ));
        assert_eq!(unknown.location(), "ritual.gather.results.expansion");
        assert_eq!(
            unknown.kind(),
            &GraphErrorKind::UndeclaredExpansion(name("absent"))
        );

        let missing =
            error(&EXPANSION.replace("member-slot = \"result\"", "member-slot = \"absent\""));
        assert_eq!(missing.location(), "ritual.gather.results.member-slot");
        assert_eq!(
            missing.kind(),
            &GraphErrorKind::UndeclaredMemberSlot {
                template: name("run"),
                slot: name("absent"),
            }
        );
    }

    #[test]
    fn activation_routing_may_only_name_declared_summons() {
        let entry = error(&PAIR.replace("entries = [\"a\"]", "entries = [\"absent\"]"));
        assert_eq!(entry.location(), "ritual.entries");
        assert_eq!(
            entry.kind(),
            &GraphErrorKind::UndeclaredEntry(name("absent"))
        );

        let successor = error(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"a\"]\n",
            "policy.resolved = [\"absent\"]\n"
        )));
        assert_eq!(successor.location(), "ritual.summon.c.policy.resolved");
        assert_eq!(
            successor.kind(),
            &GraphErrorKind::UndeclaredSuccessor(name("absent"))
        );

        let predecessor = error(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"absent\"]\n"
        )));
        assert_eq!(predecessor.location(), "ritual.summon.c.after");
        assert_eq!(
            predecessor.kind(),
            &GraphErrorKind::UndeclaredPredecessor(name("absent"))
        );
    }

    #[test]
    fn a_template_is_activated_by_expansion_membership_only() {
        let rejected = error(&format!(
            "{EXPANSION}[ritual.summon.trigger]\ncommand = [\"true\"]\n\
             after = [\"list\"]\npolicy.contract_failed = [\"run\"]\n"
        ));
        assert_eq!(
            rejected.location(),
            "ritual.summon.trigger.policy.contract_failed"
        );
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::SuccessorIsAnExpansionTemplate(name("run"))
        );
    }

    /// One reusable template mapped by two expansion sites: each gather names
    /// the site whose authoritative population it projects, so the two
    /// populations never cross-wire through the shared template.
    #[test]
    fn one_template_may_be_mapped_by_two_expansion_sites() {
        let graph = validate(concat!(
            "entries = [\"list\"]\n",
            "[ritual.summon.list]\n",
            "command = [\"true\"]\n",
            "slots.smoke = { path = \"/smoke.json\", kind = \"collection\" }\n",
            "slots.full = { path = \"/full.json\", kind = \"collection\" }\n",
            "[ritual.summon.run]\n",
            "command = [\"true\"]\n",
            "binding = [{ kind = \"create\", path = \"/result.json\" }]\n",
            "slots.result = { path = \"/result.json\", kind = \"file\" }\n",
            "[ritual.summon.report]\n",
            "command = [\"true\"]\n",
            "input = [\n",
            "  { from = \"smoke-results.population\", target = \"/smoke/\", access = \"read\" },\n",
            "  { from = \"full-results.population\", target = \"/full/\", access = \"read\" },\n",
            "]\n",
            "[ritual.expansion.smoke-runs]\n",
            "template = \"run\"\n",
            "collection = \"list.smoke\"\n",
            "key = \"id\"\n",
            "item = { target = \"/item.json\", access = \"read\" }\n",
            "[ritual.expansion.full-runs]\n",
            "template = \"run\"\n",
            "collection = \"list.full\"\n",
            "key = \"id\"\n",
            "item = { target = \"/item.json\", access = \"read\" }\n",
            "[ritual.gather.smoke-results]\n",
            "expansion = \"smoke-runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\" }\n",
            "[ritual.gather.full-results]\n",
            "expansion = \"full-runs\"\n",
            "member-slot = \"result\"\n",
            "slots.population = { kind = \"collection\" }\n"
        ))
        .unwrap();

        assert_eq!(
            graph.templates(),
            &BTreeSet::from([name("run")]),
            "the reused template is one template, mapped twice"
        );
        assert_eq!(
            graph
                .relations()
                .iter()
                .filter(|relation| relation.kind == RelationKind::Gathered)
                .map(|relation| (relation.producer.as_str(), relation.consumer.as_str()))
                .collect::<Vec<_>>(),
            [
                ("full-runs", "full-results"),
                ("smoke-runs", "smoke-results")
            ],
            "each gather is wired to its own expansion site, never to the shared template"
        );
    }

    /// A gather is a projection over a population, not a Summon: it has no
    /// terminal disposition to branch on and no activation to route.
    #[test]
    fn a_gather_may_not_stand_where_a_summon_routes_activation() {
        assert_rejections(&[
            (
                format!(
                    "{EXPANSION}[ritual.summon.trigger]\ncommand = [\"true\"]\n\
                     after = [\"list\"]\npolicy.resolved = [\"results\"]\n"
                ),
                GraphErrorKind::UndeclaredSuccessor(name("results")),
            ),
            (
                format!(
                    "{EXPANSION}[ritual.summon.trigger]\ncommand = [\"true\"]\n\
                     after = [\"results\"]\n"
                ),
                GraphErrorKind::UndeclaredPredecessor(name("results")),
            ),
            (
                EXPANSION.replace("entries = [\"list\"]", "entries = [\"results\"]"),
                GraphErrorKind::UndeclaredEntry(name("results")),
            ),
        ]);
    }

    #[test]
    fn one_relation_carries_every_slot_authored_between_a_pair() {
        let graph = validate(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "slots.first = { path = \"/first\", kind = \"file\" }\n",
            "slots.second = { path = \"/second\", kind = \"file\" }\n",
            "[ritual.summon.b]\n",
            "command = [\"true\"]\n",
            "after = [\"a\"]\n",
            "input = [\n",
            "  { from = \"a.first\", target = \"/in/first\", access = \"read\" },\n",
            "  { from = \"a.second\", target = \"/in/second\", access = \"read\" },\n",
            "]\n"
        ))
        .unwrap();

        assert_eq!(graph.edges().len(), 1, "one producer/consumer relation");
        let edge = &graph.edges()[0];
        assert!(!edge.is_order_only());
        assert_eq!(
            edge.bindings
                .iter()
                .map(|binding| binding.slot.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"],
            "an ordering declaration beside value bindings adds no second edge"
        );
    }

    #[test]
    fn an_entry_may_not_wait_on_a_predecessor() {
        let rejected = error(&PAIR.replace("entries = [\"a\"]", "entries = [\"a\", \"b\"]"));
        assert_eq!(rejected.location(), "ritual.entries");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::EntryHasIncomingEdge {
                entry: name("b"),
                producer: name("a"),
            }
        );
    }

    #[test]
    fn a_root_that_declares_no_entry_role_is_never_silently_accepted() {
        let silent = error(&beside_pair("[ritual.summon.c]\ncommand = [\"true\"]\n"));
        assert_eq!(silent.location(), "ritual.summon.c");
        assert_eq!(silent.kind(), &GraphErrorKind::SilentRoot(name("c")));

        let graph = validate(EXPANSION).unwrap();
        assert_eq!(graph.templates(), &BTreeSet::from([name("run")]));
        assert!(
            graph
                .edges()
                .iter()
                .all(|edge| edge.consumer != name("run")),
            "a template is a root with no incoming edge and no entry declaration"
        );
    }

    #[test]
    fn every_summon_must_be_reachable_from_a_declared_entry() {
        let unreachable = error(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "[ritual.summon.b]\n",
            "command = [\"true\"]\n",
            "after = [\"c\"]\n",
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"b\"]\n"
        ));
        assert_eq!(unreachable.location(), "ritual.summon.b");
        assert_eq!(
            unreachable.kind(),
            &GraphErrorKind::UnreachableSummon(name("b"))
        );
    }

    #[test]
    fn a_dependency_cycle_is_a_chant_circle_with_a_witness_path() {
        let circle = error(concat!(
            "entries = [\"a\"]\n",
            "[ritual.summon.a]\n",
            "command = [\"true\"]\n",
            "policy.resolved = [\"b\"]\n",
            "[ritual.summon.b]\n",
            "command = [\"true\"]\n",
            "after = [\"c\"]\n",
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"b\"]\n"
        ));
        assert_eq!(circle.location(), "ritual");
        assert_eq!(
            circle.kind(),
            &GraphErrorKind::ChantCircle(vec![name("b"), name("c"), name("b")])
        );
        assert_eq!(
            circle.to_string(),
            "ritual: chant circle: dependencies cycle through b -> c -> b"
        );

        assert_eq!(
            kind(concat!(
                "entries = [\"a\"]\n",
                "[ritual.summon.a]\n",
                "command = [\"true\"]\n",
                "policy.resolved = [\"b\"]\n",
                "[ritual.summon.b]\n",
                "command = [\"true\"]\n",
                "policy.resolved = [\"b\"]\n"
            )),
            GraphErrorKind::ChantCircle(vec![name("b"), name("b")]),
            "a Summon may not activate itself"
        );
    }

    #[test]
    fn a_deep_chain_is_validated_without_a_stack_proportional_to_its_depth() {
        use std::fmt::Write as _;

        const DEPTH: usize = 50_000;
        let mut body = String::from("entries = [\"s00000\"]\n");
        for step in 0..DEPTH {
            let after = step
                .checked_sub(1)
                .map(|prior| format!("after = [\"s{prior:05}\"]\n"))
                .unwrap_or_default();
            write!(
                body,
                "[ritual.summon.s{step:05}]\ncommand = [\"true\"]\n{after}"
            )
            .expect("writing to a String cannot fail");
        }
        assert_eq!(
            validate(&body).unwrap().summons().len(),
            DEPTH,
            "a machine-generated chain is depth, not an input-size limit"
        );
    }

    #[test]
    fn expansion_wiring_participates_in_cycle_detection() {
        let body = EXPANSION
            .replace("entries = [\"list\"]\n", "entries = [\"start\"]\n")
            .replace(
                "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
                concat!(
                    "slots.items = { path = \"/items.json\", kind = \"collection\" }\n",
                    "input = [{ from = \"results.population\", target = \"/prior/\",",
                    " access = \"read\" }]\n"
                ),
            )
            + "[ritual.summon.start]\ncommand = [\"true\"]\npolicy.resolved = [\"list\"]\n";
        assert_eq!(
            kind(&body),
            GraphErrorKind::ChantCircle(vec![
                name("list"),
                name("runs"),
                name("results"),
                name("list"),
            ]),
            "the witness walks the expansion wiring, not only the derived edges"
        );
    }

    #[test]
    fn overlapping_input_targets_are_runtime_coherence_assertions() {
        for inputs in [
            concat!(
                "  { from = \"a.out\", target = \"/in/\", access = \"read\" },\n",
                "  { from = \"b.out\", target = \"/in/nested\", access = \"read\" },\n"
            ),
            concat!(
                "  { from = \"a.out\", target = \"/same\", access = \"read\" },\n",
                "  { from = \"b.out\", target = \"/same/\", access = \"read\" },\n"
            ),
        ] {
            assert!(
                validate(&beside_pair(&format!(
                    "[ritual.summon.c]\ncommand = [\"true\"]\ninput = [\n{inputs}]\n"
                )))
                .is_ok(),
                "static validation cannot know whether the exact immutable projections agree"
            );
        }
    }

    /// Two entries binding one value into one node are one binding written
    /// twice, whichever way each was spelled: `/in` and `/in/` name one node,
    /// so the pair remains an authored repetition. Distinct source facts at
    /// one node are legal declarations whose runtime values may converge or
    /// terminalize the Activation as `input_conflicted`.
    #[test]
    fn duplicate_inputs_are_rejected_but_distinct_sources_may_assert_one_node() {
        let twice = |first: &str, second: &str| {
            beside_pair(&format!(
                "[ritual.summon.c]\ncommand = [\"true\"]\ninput = [\n\
                   {{ {first} }},\n\
                   {{ {second} }},\n\
                 ]\n"
            ))
        };

        let respelled = error(&twice(
            "from = \"a.out\", target = \"/in\", access = \"read\"",
            "from = \"a.out\", target = \"/in/\", access = \"read\"",
        ));
        assert_eq!(respelled.location(), "ritual.summon.c.input[1]");
        assert_eq!(
            respelled.kind(),
            &GraphErrorKind::DuplicateInputEntry {
                declared_at: "ritual.summon.c.input[0]".to_owned(),
            },
            "both spellings name one node, so this is one entry written twice"
        );

        assert!(
            validate(&twice(
                "from = \"a.out\", target = \"/in\", access = \"read\"",
                "evidence-from = \"a.out\", target = \"/in\", access = \"read\"",
            ))
            .is_ok(),
            "different source classes can only be compared after their immutable values resolve"
        );
    }

    #[test]
    fn one_summon_may_not_declare_the_same_input_entry_twice() {
        let repeated = error(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "input = [\n",
            "  { from = \"a.out\", target = \"/in\", access = \"read\" },\n",
            "  { from = \"a.out\", target = \"/in\", access = \"read\" },\n",
            "]\n"
        )));
        assert_eq!(repeated.location(), "ritual.summon.c.input[1]");
        assert_eq!(
            repeated.kind(),
            &GraphErrorKind::DuplicateInputEntry {
                declared_at: "ritual.summon.c.input[0]".to_owned(),
            },
            "a repeated entry would derive a binding the digested graph carries once"
        );

        assert!(
            validate(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "input = [\n",
                "  { from = \"a.out\", target = \"/in/a\", access = \"read\" },\n",
                "  { from = \"b.out\", target = \"/in/b\", access = \"read\" },\n",
                "]\n"
            )))
            .is_ok(),
            "fan-in from distinct producers is ordinary, not a repetition"
        );
    }

    #[test]
    fn a_template_may_not_be_routed_into_by_any_derived_edge() {
        let ordered = error(&EXPANSION.replace(
            "[ritual.summon.run]\ncommand = [\"true\"]\n",
            "[ritual.summon.run]\ncommand = [\"true\"]\nafter = [\"list\"]\n",
        ));
        assert_eq!(ordered.location(), "ritual.summon.run");
        assert_eq!(
            ordered.kind(),
            &GraphErrorKind::TemplateHasIncomingEdge {
                template: name("run"),
                producer: name("list"),
            },
            "an implicit ordering edge is the routing an explicit policy already refuses"
        );

        assert_eq!(
            kind(&EXPANSION.replace(
                "[ritual.summon.run]\ncommand = [\"true\"]\n",
                concat!(
                    "[ritual.summon.run]\ncommand = [\"true\"]\n",
                    "input = [{ from = \"list.items\", target = \"/all.json\",",
                    " access = \"read\" }]\n"
                ),
            )),
            GraphErrorKind::TemplateHasIncomingEdge {
                template: name("run"),
                producer: name("list"),
            },
            "a value binding routes into the template just as an ordering declaration does"
        );
    }

    #[test]
    fn a_template_may_not_also_be_a_declared_entry() {
        let rejected =
            error(&EXPANSION.replace("entries = [\"list\"]", "entries = [\"list\", \"run\"]"));
        assert_eq!(rejected.location(), "ritual.entries");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::EntryIsAnExpansionTemplate(name("run"))
        );
    }

    /// The old file-versus-directory rejection is gone with the distinction
    /// that produced it: `/x` beside `/x/y` is now an ordinary ancestor and
    /// descendant, settled by the refinement table like any other pair.
    #[test]
    fn a_scope_holds_its_declared_descendants_whichever_way_it_is_spelled() {
        let bindings = |first: &str, second: &str| {
            beside_pair(&format!(
                "[ritual.summon.c]\ncommand = [\"true\"]\nafter = [\"a\"]\nbinding = [\n\
                   {{ {first} }},\n\
                   {{ {second} }},\n\
                 ]\n"
            ))
        };

        for (ancestor, descendant) in [
            (
                "kind = \"create\", path = \"/x\"",
                "kind = \"create\", path = \"/x/y\"",
            ),
            (
                "kind = \"create\", path = \"/x/\"",
                "kind = \"create\", path = \"/x/y\"",
            ),
            (
                "kind = \"create\", path = \"/x/y\"",
                "kind = \"create\", path = \"/x\"",
            ),
        ] {
            assert!(
                validate(&bindings(ancestor, descendant)).is_ok(),
                "a create ancestor hosting a create descendant is a settled refinement"
            );
        }

        let rejected = error(&bindings(
            "kind = \"create\", path = \"/x\"",
            "kind = \"edit\", path = \"/x/y\"",
        ));
        assert_eq!(rejected.location(), "ritual.summon.c.binding[1].path");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::IncoherentRefinement {
                broad: BindingKind::Create,
                broad_path: ViewPath::new("/x").unwrap(),
                narrow: BindingKind::Edit,
                narrow_path: ViewPath::new("/x/y").unwrap(),
            },
            "the refinement table still governs the pair, unslashed ancestor and all"
        );

        assert!(
            validate(&bindings(
                "kind = \"create\", path = \"/x\"",
                "kind = \"create\", path = \"/xy\"",
            ))
            .is_ok(),
            "containment is settled on segment boundaries, so '/xy' is a disjoint node"
        );
    }

    #[test]
    fn equal_scopes_compose_only_when_the_algebra_defines_a_join() {
        let contradiction = error(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"a\"]\n",
            "binding = [\n",
            "  { kind = \"edit\", path = \"/app/src/\" },\n",
            "  { kind = \"create\", path = \"/app/src/\" },\n",
            "]\n"
        )));
        assert_eq!(contradiction.location(), "ritual.summon.c.binding[1].path");
        assert_eq!(
            contradiction.kind(),
            &GraphErrorKind::ContradictoryScopes {
                path: ViewPath::new("/app/src/").unwrap(),
                declared_at: "ritual.summon.c.binding[0].path".to_owned(),
            }
        );

        assert_eq!(
            kind(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "after = [\"a\"]\n",
                "binding = [\n",
                "  { kind = \"read\", path = \"/app/src\" },\n",
                "  { kind = \"read\", path = \"/app/src/\" },\n",
                "]\n"
            ))),
            GraphErrorKind::ContradictoryScopes {
                path: ViewPath::new("/app/src/").unwrap(),
                declared_at: "ritual.summon.c.binding[0].path".to_owned(),
            },
            "two local read declarations are still one redundant authority stated twice"
        );

        assert_eq!(
            kind(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"a.out\", target = \"/in/\", access = \"read\" }]\n",
                "binding = [{ kind = \"read\", path = \"/in/\" }]\n"
            ))),
            GraphErrorKind::ContradictoryScopes {
                path: ViewPath::new("/in/").unwrap(),
                declared_at: "ritual.summon.c.input[0].target".to_owned(),
            },
            "an input target already implies its read binding and is not declared twice"
        );

        assert!(
            validate(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"a.out\", target = \"/workspace/\", access = \"read\" }]\n",
                "binding = [{ kind = \"edit\", path = \"/workspace\" }]\n"
            )))
            .is_ok(),
            "the input supplies the immutable base and equal-scope edit grants whole-tree mutation"
        );

        assert!(
            validate(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "after = [\"a\"]\n",
                "binding = [\n",
                "  { kind = \"edit\", path = \"/workspace\" },\n",
                "  { kind = \"read\", path = \"/workspace/\" },\n",
                "]\n"
            )))
            .is_ok(),
            "the equal-scope join is symmetric rather than an authored-order priority"
        );
    }

    #[test]
    fn a_fresh_namespace_may_not_host_an_edit_that_needs_inherited_content() {
        for (ancestor, broad) in [
            ("create", BindingKind::Create),
            ("scratch", BindingKind::Scratch),
        ] {
            let rejected = error(&beside_pair(&format!(
                "[ritual.summon.c]\ncommand = [\"true\"]\nafter = [\"a\"]\nbinding = [\n\
                   {{ kind = \"{ancestor}\", path = \"/app/src/\" }},\n\
                   {{ kind = \"edit\", path = \"/app/src/cli/\" }},\n\
                 ]\n"
            )));
            assert_eq!(rejected.location(), "ritual.summon.c.binding[1].path");
            assert_eq!(
                rejected.kind(),
                &GraphErrorKind::IncoherentRefinement {
                    broad,
                    broad_path: ViewPath::new("/app/src/").unwrap(),
                    narrow: BindingKind::Edit,
                    narrow_path: ViewPath::new("/app/src/cli/").unwrap(),
                },
                "a fresh ancestor must reject an edit descendant"
            );
        }

        assert!(
            validate(&beside_pair(concat!(
                "[ritual.summon.c]\n",
                "command = [\"true\"]\n",
                "input = [{ from = \"a.out\", target = \"/app/\", access = \"read\" }]\n",
                "binding = [\n",
                "  { kind = \"edit\", path = \"/app/src/\" },\n",
                "  { kind = \"create\", path = \"/app/src/cli/\" },\n",
                "]\n"
            )))
            .is_ok(),
            "the settled private-view refinement chain composes"
        );
    }

    #[test]
    fn the_broader_scope_is_the_ancestor_whichever_side_declares_it_first() {
        let rejected = error(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"a\"]\n",
            "binding = [\n",
            "  { kind = \"edit\", path = \"/app/src/cli/\" },\n",
            "  { kind = \"create\", path = \"/app/src/\" },\n",
            "]\n"
        )));
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::IncoherentRefinement {
                broad: BindingKind::Create,
                broad_path: ViewPath::new("/app/src/").unwrap(),
                narrow: BindingKind::Edit,
                narrow_path: ViewPath::new("/app/src/cli/").unwrap(),
            }
        );
    }

    #[test]
    fn the_mapped_item_binding_composes_into_the_template_view() {
        let rejected = error(&EXPANSION.replace(
            "item = { target = \"/item.json\", access = \"read\" }",
            "item = { target = \"/result.json\", access = \"read\" }",
        ));
        assert_eq!(rejected.location(), "ritual.expansion.runs.item.target");
        assert_eq!(
            rejected.kind(),
            &GraphErrorKind::ContradictoryScopes {
                path: ViewPath::new("/result.json").unwrap(),
                declared_at: "ritual.summon.run.binding[0].path".to_owned(),
            }
        );
    }

    #[test]
    fn an_explicit_policy_is_deduplicated_and_absent_classes_activate_nothing() {
        let graph = validate(&beside_pair(concat!(
            "[ritual.summon.c]\n",
            "command = [\"true\"]\n",
            "after = [\"a\"]\n",
            "policy.contract_failed = [\"b\", \"b\"]\n"
        )))
        .unwrap();

        let policy = graph.policy(&name("c")).unwrap();
        assert!(policy.is_explicit());
        assert_eq!(
            policy.successors(Disposition::ContractFailed),
            [name("b")],
            "a successor named twice in one class is one successor"
        );
        assert!(
            policy.successors(Disposition::Resolved).is_empty(),
            "a declared policy never falls back to the default class"
        );
    }
}
