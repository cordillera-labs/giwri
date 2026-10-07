//! Static validation for bounded recurrence, typed values, and value routes.
//!
//! This module only derives and checks graph facts. It never evaluates a route
//! at runtime and never weakens an unknown source contract into a guess.

use super::{DerivedEdge, structural_relations};
use crate::graph_error::{GraphError, GraphErrorKind};
use crate::recurrence::{InferredCycle, RecurrenceError, infer_bounded_cycle};
use giwri_grammar::{
    ClassifiedTest, InputDelivery, InputValueSource, JsonShape, Name, Ritual, RouteComparison,
    RouteWhen, SlotKind, SlotRef, ValueContract, ValueSource, VisitValue,
};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, GraphError>;
const MAX_SUCCESSORS_PER_DECISION: usize = 256;

/// Infers the one bounded recurrence admitted by the first slice.
pub(super) fn infer_recurrence(
    ritual: &Ritual,
    edges: &[DerivedEdge],
) -> Result<Option<InferredCycle>> {
    let annotations = ritual
        .summons
        .iter()
        .filter_map(|(name, summon)| summon.max_visits.as_ref().map(|_| name.clone()))
        .collect::<Vec<_>>();
    if annotations.len() > 1 {
        return Err(GraphError::new(
            "ritual",
            GraphErrorKind::InvalidRecurrence {
                reason: "the first bounded-recurrence slice admits exactly one max_visits entry"
                    .to_owned(),
            },
        ));
    }

    let nodes = ritual.summons.keys().cloned().collect::<BTreeSet<_>>();
    let control_edges = edges
        .iter()
        .filter(|edge| nodes.contains(&edge.producer) && nodes.contains(&edge.consumer))
        .map(|edge| (edge.producer.clone(), edge.consumer.clone()))
        .collect::<BTreeSet<_>>();
    let annotated = annotations.first();
    let cycle = match infer_bounded_cycle(&nodes, &control_edges, annotated) {
        Ok(cycle) => cycle,
        // Preserve the established chant-circle diagnostic for ordinary
        // unannotated cycles. The later DAG check rejects it before a graph is
        // returned; recurrence-specific errors cover annotated invalid forms.
        Err(RecurrenceError::UnboundedCycle) => None,
        Err(error) => {
            return Err(GraphError::new(
                "ritual",
                GraphErrorKind::InvalidRecurrence {
                    reason: recurrence_error_message(&error),
                },
            ));
        }
    };

    for (name, summon) in &ritual.summons {
        if !summon.carry.is_empty() && cycle.as_ref().is_none_or(|cycle| &cycle.entry != name) {
            return Err(GraphError::new(
                format!("ritual.summon.{name}.carry"),
                GraphErrorKind::InvalidRecurrence {
                    reason:
                        "carry declarations are allowed only on the inferred bounded-cycle entry"
                            .to_owned(),
                },
            ));
        }
    }

    if let Some(cycle) = &cycle
        && !ritual.entries.contains(&cycle.entry)
    {
        return Err(GraphError::new(
            format!("ritual.summon.{}.max_visits", cycle.entry),
            GraphErrorKind::InvalidRecurrence {
                reason: "the bounded-cycle entry must be a declared Ritual entry; its only legal incoming edge is the inferred back edge"
                    .to_owned(),
            },
        ));
    }
    Ok(cycle)
}

fn recurrence_error_message(error: &RecurrenceError) -> String {
    match error {
        RecurrenceError::UnknownEdgeEndpoint => {
            "bounded recurrence contains an edge to an undeclared Summon".to_owned()
        }
        RecurrenceError::UnboundedCycle => {
            "dependency cycle has no max_visits annotation and would be unbounded".to_owned()
        }
        RecurrenceError::BoundOutsideCycle => {
            "max_visits is declared outside the graph's unique control cycle".to_owned()
        }
        RecurrenceError::MultipleCycles => {
            "the first bounded-recurrence slice admits one cyclic component only".to_owned()
        }
        RecurrenceError::MultipleEntries => {
            "the bounded cycle has more than one external entry".to_owned()
        }
        RecurrenceError::AmbiguousBackEdge => {
            "the bounded cycle does not have exactly one edge whose removal makes its body acyclic"
                .to_owned()
        }
    }
}

pub(super) fn check_route_edges(ritual: &Ritual, edges: &[DerivedEdge]) -> Result<()> {
    let existing = edges
        .iter()
        .map(|edge| (edge.producer.clone(), edge.consumer.clone()))
        .collect::<BTreeSet<_>>();
    for (source, summon) in &ritual.summons {
        if let Some(policy) = &summon.policy {
            for (disposition, successors) in &policy.successors {
                let distinct_successors = successors.iter().collect::<BTreeSet<_>>();
                if distinct_successors.len() > MAX_SUCCESSORS_PER_DECISION {
                    return Err(typed_control_error(
                        format!("ritual.summon.{source}.policy.{}", disposition.key()),
                        "a route decision may select at most 256 distinct successor edges",
                    ));
                }
            }
        }
        let Some(route) = &summon.route else {
            continue;
        };
        let targets = route
            .0
            .iter()
            .flat_map(|rule| rule.targets.iter().cloned())
            .collect::<BTreeSet<_>>();
        if targets.len() > MAX_SUCCESSORS_PER_DECISION {
            return Err(typed_control_error(
                format!("ritual.summon.{source}.route"),
                "a route decision may select at most 256 distinct successor edges",
            ));
        }
        for target in targets {
            if !existing.contains(&(source.clone(), target.clone())) {
                return Err(GraphError::new(
                    format!("ritual.summon.{source}.route"),
                    GraphErrorKind::RouteTargetHasNoDerivedEdge {
                        source: source.clone(),
                        target,
                    },
                ));
            }
        }
    }
    Ok(())
}

fn typed_control_error(location: impl Into<String>, reason: impl Into<String>) -> GraphError {
    GraphError::new(
        location,
        GraphErrorKind::InvalidTypedControl {
            reason: reason.into(),
        },
    )
}

/// Proves invocation, visit, carry, and route references against the complete
/// graph. Unknown or weakly constrained JSON is never treated as a predicate
/// or cast into a stronger carry contract.
pub(super) fn check_typed_control_references(
    ritual: &Ritual,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
) -> Result<()> {
    if let Some(cycle) = cycle {
        check_cycle_carry_contracts(ritual, cycle, edges)?;
    }

    for (consumer, summon) in &ritual.summons {
        check_typed_inputs(ritual, consumer, summon, cycle, edges)?;
        check_typed_stdin(ritual, consumer, summon, cycle, edges)?;
        check_route_predicates(ritual, consumer, summon, cycle, edges)?;
    }
    check_structured_joins(ritual, cycle, edges)?;
    Ok(())
}

/// Proves that required multi-predecessor inputs are supplied by branches
/// selected together at one route decision. Each selected branch must then
/// have a single, non-branching path to exactly one of the consumer's required
/// producers. This deliberately rejects predicate correlation across route
/// rules: only one rule's target set (or one legacy disposition target set)
/// is evidence that branches share a cohort.
fn check_structured_joins(
    ritual: &Ritual,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
) -> Result<()> {
    let mut outgoing: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
    let mut incoming: BTreeMap<Name, BTreeSet<Name>> = BTreeMap::new();
    for edge in edges {
        if !ritual.summons.contains_key(&edge.producer)
            || !ritual.summons.contains_key(&edge.consumer)
            || cycle.is_some_and(|cycle| {
                edge.producer == cycle.back_edge.0 && edge.consumer == cycle.back_edge.1
            })
        {
            continue;
        }
        outgoing
            .entry(edge.producer.clone())
            .or_default()
            .insert(edge.consumer.clone());
        incoming
            .entry(edge.consumer.clone())
            .or_default()
            .insert(edge.producer.clone());
    }
    let cycle_members = cycle.map(|cycle| &cycle.members);
    let typed_route_targets = ritual
        .summons
        .values()
        .filter_map(|summon| summon.route.as_ref())
        .flat_map(|route| route.0.iter())
        .flat_map(|rule| rule.targets.iter().cloned())
        .collect::<BTreeSet<_>>();

    for (consumer, summon) in &ritual.summons {
        let mut required = summon
            .typed_inputs
            .iter()
            .filter_map(|input| match &input.source {
                InputValueSource::Semantic(ValueSource::Resolution(reference))
                    if !reference.producer.is_reserved_producer() =>
                {
                    Some(reference.producer.clone())
                }
                InputValueSource::Semantic(
                    ValueSource::Invocation(_) | ValueSource::Visit(_) | ValueSource::Resolution(_),
                )
                | InputValueSource::Evidence(_) => None,
            })
            .collect::<BTreeSet<_>>();
        if let Some(stdin) = &summon.typed_stdin
            && let ValueSource::Resolution(reference) = &stdin.source
            && !reference.producer.is_reserved_producer()
        {
            required.insert(reference.producer.clone());
        }
        if required.len() < 2 {
            continue;
        }
        // A legacy fan-in elsewhere in a mixed Ritual retains its established
        // semantics. Apply this first-slice restriction when at least one
        // required predecessor is downstream of an authored typed-route edge.
        if !required.iter().any(|predecessor| {
            typed_route_targets
                .iter()
                .any(|target| is_reachable(target, predecessor, &outgoing))
        }) {
            continue;
        }

        let join_is_in_cycle = cycle_members.is_some_and(|members| members.contains(consumer));
        let same_visit_scope = required.iter().all(|predecessor| {
            cycle_members.is_some_and(|members| members.contains(predecessor)) == join_is_in_cycle
        });
        let is_structured = same_visit_scope
            && ritual.summons.keys().any(|fork| {
                cycle_members.is_some_and(|members| members.contains(fork)) == join_is_in_cycle
                    && co_selected_target_sets(ritual, fork, edges)
                        .into_iter()
                        .any(|targets| {
                            proves_join_branches(
                                fork,
                                &targets,
                                &required,
                                &outgoing,
                                &incoming,
                                cycle_members,
                                join_is_in_cycle,
                            )
                        })
            });
        if !is_structured {
            return Err(typed_control_error(
                format!("ritual.summon.{consumer}.input"),
                "required inputs from multiple Summons need one statically proven structured fork: a single route decision must select every branch together, with one unique path per branch to this join; alternative-subset, nested-fork, and cross-cohort or cross-visit pairings are not supported",
            ));
        }
    }
    Ok(())
}

fn is_reachable(start: &Name, goal: &Name, outgoing: &BTreeMap<Name, BTreeSet<Name>>) -> bool {
    let mut pending = vec![start.clone()];
    let mut seen = BTreeSet::new();
    while let Some(current) = pending.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        if &current == goal {
            return true;
        }
        pending.extend(outgoing.get(&current).into_iter().flatten().cloned());
    }
    false
}

/// The independently selectable target sets of one producer's terminal
/// decision. Typed route rules are intentionally kept separate; the union of
/// overlapping rules is not a statically guaranteed target set. Legacy
/// disposition lists and the derived default are each one guaranteed set.
fn co_selected_target_sets(
    ritual: &Ritual,
    source: &Name,
    edges: &[DerivedEdge],
) -> Vec<BTreeSet<Name>> {
    let summon = &ritual.summons[source];
    if let Some(route) = &summon.route {
        return route
            .0
            .iter()
            .map(|rule| rule.targets.iter().cloned().collect())
            .filter(|targets: &BTreeSet<Name>| !targets.is_empty())
            .collect();
    }
    if let Some(policy) = &summon.policy {
        return policy
            .successors
            .values()
            .map(|targets| targets.iter().cloned().collect())
            .filter(|targets: &BTreeSet<Name>| !targets.is_empty())
            .collect();
    }
    let defaults = edges
        .iter()
        .filter(|edge| &edge.producer == source && ritual.summons.contains_key(&edge.consumer))
        .map(|edge| edge.consumer.clone())
        .collect::<BTreeSet<_>>();
    (!defaults.is_empty())
        .then_some(defaults)
        .into_iter()
        .collect()
}

fn proves_join_branches(
    fork: &Name,
    targets: &BTreeSet<Name>,
    required: &BTreeSet<Name>,
    outgoing: &BTreeMap<Name, BTreeSet<Name>>,
    incoming: &BTreeMap<Name, BTreeSet<Name>>,
    cycle_members: Option<&BTreeSet<Name>>,
    expected_cycle_membership: bool,
) -> bool {
    let mut target_destinations: BTreeMap<&Name, Vec<&Name>> = BTreeMap::new();
    for target in targets {
        for predecessor in required {
            if has_unique_linear_path(
                fork,
                target,
                predecessor,
                outgoing,
                incoming,
                cycle_members,
                expected_cycle_membership,
            ) {
                target_destinations
                    .entry(target)
                    .or_default()
                    .push(predecessor);
            }
        }
    }

    // One fork-selected obligation cannot stand in for two required branches,
    // and two selected obligations cannot ambiguously claim the same join edge.
    if target_destinations
        .values()
        .any(|destinations| destinations.len() > 1)
    {
        return false;
    }
    required.iter().all(|predecessor| {
        target_destinations
            .values()
            .filter(|destinations| destinations.contains(&predecessor))
            .count()
            == 1
    })
}

/// A path is accepted only when every node after the fork target has exactly
/// one predecessor and one successor through the corresponding join producer.
/// That excludes nested forks and reconvergence before the consumer.
fn has_unique_linear_path(
    fork: &Name,
    start: &Name,
    goal: &Name,
    outgoing: &BTreeMap<Name, BTreeSet<Name>>,
    incoming: &BTreeMap<Name, BTreeSet<Name>>,
    cycle_members: Option<&BTreeSet<Name>>,
    expected_cycle_membership: bool,
) -> bool {
    let in_cycle = |name: &Name| cycle_members.is_some_and(|members| members.contains(name));
    if in_cycle(fork) != expected_cycle_membership
        || in_cycle(start) != expected_cycle_membership
        || in_cycle(goal) != expected_cycle_membership
    {
        return false;
    }
    if incoming
        .get(start)
        .is_none_or(|parents| parents != &BTreeSet::from([fork.clone()]))
    {
        return false;
    }

    let mut current = start;
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(current.clone()) {
            return false;
        }
        if current == goal {
            return outgoing
                .get(current)
                .is_none_or(|children| children.len() == 1);
        }
        let Some(children) = outgoing.get(current) else {
            return false;
        };
        if children.len() != 1 {
            return false;
        }
        let Some(next) = children.iter().next() else {
            return false;
        };
        if in_cycle(next) != expected_cycle_membership {
            return false;
        }
        if incoming
            .get(next)
            .is_none_or(|parents| parents != &BTreeSet::from([current.clone()]))
        {
            return false;
        }
        current = next;
    }
}

fn check_cycle_carry_contracts(
    ritual: &Ritual,
    cycle: &InferredCycle,
    edges: &[DerivedEdge],
) -> Result<()> {
    let location = format!("ritual.summon.{}.max_visits", cycle.entry);
    let annotation = ritual.summons[&cycle.entry]
        .max_visits
        .as_ref()
        .expect("inferred cycle has its annotated entry");
    let argument = ritual.arguments.get(&annotation.argument).ok_or_else(|| {
        typed_control_error(
            format!("{location}.from"),
            format!(
                "max_visits names undeclared invocation argument '{}'",
                annotation.argument
            ),
        )
    })?;
    let valid_budget_shape = matches!(
        argument.shape.as_ref(),
        Some(JsonShape::Integer { min, max }) if *min >= 1 && *max <= 100
    );
    if !valid_budget_shape {
        return Err(typed_control_error(
            format!("{location}.from"),
            "max_visits requires an invocation argument constrained to integers from 1 through 100",
        ));
    }

    for (carry_name, carry) in &ritual.summons[&cycle.entry].carry {
        check_one_carry(ritual, cycle, edges, carry_name, carry)?;
    }
    Ok(())
}

fn check_one_carry(
    ritual: &Ritual,
    cycle: &InferredCycle,
    edges: &[DerivedEdge],
    carry_name: &Name,
    carry: &giwri_grammar::CarryDeclaration,
) -> Result<()> {
    let location = format!("ritual.summon.{}.carry.{carry_name}", cycle.entry);
    let valid_first = match &carry.first {
        ValueSource::Invocation(_) => true,
        ValueSource::Resolution(reference) => {
            reference.producer.is_reserved_producer()
                && reference.slot.as_str() == giwri_grammar::RESERVED_PROJECT_SLOT
        }
        ValueSource::Visit(_) => false,
    };
    if !valid_first {
        return Err(typed_control_error(
            format!("{location}.first"),
            "carry.first must be an invocation value or project.capture; it cannot depend on a prior Summon or visit",
        ));
    }

    let target = ValueContract {
        kind: carry.kind,
        shape: carry.shape.clone(),
    };
    for (field, source) in [("first", &carry.first), ("next", &carry.next)] {
        let field_location = format!("{location}.{field}");
        if field == "next" {
            let ValueSource::Resolution(reference) = source else {
                return Err(typed_control_error(
                    &field_location,
                    "carry.next must name a resolved slot on the inferred back-edge path",
                ));
            };
            if reference.producer != cycle.back_edge.0 {
                return Err(typed_control_error(
                    &field_location,
                    format!(
                        "carry.next must be supplied by the inferred back-edge source '{}'",
                        cycle.back_edge.0
                    ),
                ));
            }
        }
        let source_contract = semantic_source_contract(
            ritual,
            source,
            &cycle.entry,
            Some(cycle),
            edges,
            &field_location,
        )?
        .ok_or_else(|| {
            typed_control_error(
                &field_location,
                format!("carry.{field} has no statically known source contract"),
            )
        })?;
        validate_refinement(&source_contract, &target, &field_location)?;
    }
    Ok(())
}

fn check_typed_inputs(
    ritual: &Ritual,
    consumer: &Name,
    summon: &giwri_grammar::Summon,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
) -> Result<()> {
    for (index, input) in summon.typed_inputs.iter().enumerate() {
        let location = format!("ritual.summon.{consumer}.input[{index}]");
        let source_contract = match &input.source {
            InputValueSource::Semantic(source) => semantic_source_contract(
                ritual,
                source,
                consumer,
                cycle,
                edges,
                &format!("{location}.from"),
            )?,
            InputValueSource::Evidence(reference) => {
                if reference.producer.is_reserved_producer()
                    || !ritual.summons.contains_key(&reference.producer)
                {
                    return Err(typed_control_error(
                        format!("{location}.evidence-from"),
                        "evidence input requires a command Summon that creates a Waking",
                    ));
                }
                if ritual.summons[&reference.producer].boundary().is_some() {
                    return Err(typed_control_error(
                        format!("{location}.evidence-from"),
                        "boundary Summons do not create Waking evidence",
                    ));
                }
                slot_value_contract(ritual, reference, &format!("{location}.evidence-from"))?
            }
        };
        if matches!(input.delivery, InputDelivery::Environment(_)) {
            check_environment_source(source_contract.as_ref(), &location)?;
        }
    }
    Ok(())
}

fn check_environment_source(source_contract: Option<&ValueContract>, location: &str) -> Result<()> {
    let source_contract = source_contract.ok_or_else(|| {
        typed_control_error(
            format!("{location}.env"),
            "environment delivery requires a statically known JSON scalar source",
        )
    })?;
    if source_contract.kind != SlotKind::Json {
        return Err(typed_control_error(
            format!("{location}.env"),
            "environment delivery requires a statically constrained JSON scalar",
        ));
    }
    let shape = source_contract.shape.as_ref().unwrap_or(&JsonShape::Any);
    if !matches!(
        shape,
        JsonShape::Boolean
            | JsonShape::Integer { .. }
            | JsonShape::String { .. }
            | JsonShape::Enum { .. }
    ) {
        return Err(typed_control_error(
            format!("{location}.env"),
            "environment delivery accepts only constrained strings, enums, integers, or booleans",
        ));
    }
    Ok(())
}

fn check_typed_stdin(
    ritual: &Ritual,
    consumer: &Name,
    summon: &giwri_grammar::Summon,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
) -> Result<()> {
    let Some(stdin) = &summon.typed_stdin else {
        return Ok(());
    };
    let location = format!("ritual.summon.{consumer}.stdin.from");
    let contract =
        semantic_source_contract(ritual, &stdin.source, consumer, cycle, edges, &location)?
            .ok_or_else(|| {
                typed_control_error(
                    &location,
                    "stdin source has no statically known value contract",
                )
            })?;
    if contract.kind != SlotKind::File {
        return Err(typed_control_error(
            location,
            "stdin requires a value statically proven to be one immutable file",
        ));
    }
    Ok(())
}

fn check_route_predicates(
    ritual: &Ritual,
    consumer: &Name,
    summon: &giwri_grammar::Summon,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
) -> Result<()> {
    let Some(route) = &summon.route else {
        return Ok(());
    };
    let context = RouteValueContext {
        ritual,
        consumer,
        summon,
        cycle,
        edges,
    };
    for (index, rule) in route.0.iter().enumerate() {
        let location = format!("ritual.summon.{consumer}.route[{index}].when");
        match &rule.when {
            RouteWhen::Output { path, comparison } => {
                let Some(slot) = summon.slots.get(&path.slot) else {
                    return Err(typed_control_error(
                        &location,
                        format!("output predicate names undeclared own slot '{}'", path.slot),
                    ));
                };
                if slot.kind != SlotKind::Json {
                    return Err(typed_control_error(
                        &location,
                        "output predicates require a JSON slot",
                    ));
                }
                let shape = slot.shape.as_ref().unwrap_or(&JsonShape::Any);
                validate_predicate_shape(shape, &path.fields, comparison, &location)?;
            }
            RouteWhen::Classified {
                test: ClassifiedTest::Value { source, comparison },
                ..
            } => check_value_predicate(&context, source, comparison, &location)?,
            RouteWhen::Classified {
                test: ClassifiedTest::Attempt(_),
                ..
            } if summon.reuse == Some(giwri_grammar::ReusePolicy::Exact) => {
                return Err(typed_control_error(
                    &location,
                    "an exact-reuse Summon has no governing Waking attempt for an attempt predicate",
                ));
            }
            RouteWhen::Classified {
                test: ClassifiedTest::Attempt(_),
                ..
            } if summon.boundary().is_some() => {
                return Err(typed_control_error(
                    &location,
                    "attempt predicates require a command Summon with a Waking",
                ));
            }
            RouteWhen::Classified { .. } | RouteWhen::Otherwise => {}
        }
    }
    Ok(())
}

struct RouteValueContext<'a> {
    ritual: &'a Ritual,
    consumer: &'a Name,
    summon: &'a giwri_grammar::Summon,
    cycle: Option<&'a InferredCycle>,
    edges: &'a [DerivedEdge],
}

fn check_value_predicate(
    context: &RouteValueContext<'_>,
    source: &giwri_grammar::ValuePath,
    comparison: &RouteComparison,
    location: &str,
) -> Result<()> {
    let contract = semantic_source_contract(
        context.ritual,
        &source.source,
        context.consumer,
        context.cycle,
        context.edges,
        location,
    )?
    .ok_or_else(|| {
        typed_control_error(
            location,
            "predicate source has no statically known value contract",
        )
    })?;
    if let ValueSource::Resolution(reference) = &source.source
        && &reference.producer != context.consumer
        && !context.summon.typed_inputs.iter().any(|input| {
            matches!(
                &input.source,
                InputValueSource::Semantic(ValueSource::Resolution(bound)) if bound == reference
            )
        })
    {
        return Err(typed_control_error(
            location,
            format!(
                "route value '{reference}' must also be bound as an input of '{}'",
                context.consumer
            ),
        ));
    }
    if contract.kind != SlotKind::Json {
        return Err(typed_control_error(
            location,
            "value predicates require a JSON value",
        ));
    }
    let shape = contract.shape.as_ref().unwrap_or(&JsonShape::Any);
    validate_predicate_shape(shape, &source.fields, comparison, location)
}

fn validate_predicate_shape(
    shape: &JsonShape,
    fields: &[Name],
    comparison: &RouteComparison,
    location: &str,
) -> Result<()> {
    let Some(field_shape) = shape.field(fields) else {
        return Err(typed_control_error(
            location,
            "predicate field path is not a required field of the declared JSON shape",
        ));
    };
    if !comparison.is_compatible_with(field_shape) || !comparison_can_match(comparison, field_shape)
    {
        return Err(typed_control_error(
            location,
            "predicate comparison is incompatible with, or can never match, the declared JSON shape",
        ));
    }
    Ok(())
}

fn comparison_can_match(comparison: &RouteComparison, shape: &JsonShape) -> bool {
    match (comparison, shape) {
        (RouteComparison::Lt(value), JsonShape::Integer { min, .. }) => min < value,
        (RouteComparison::Le(value), JsonShape::Integer { min, .. }) => min <= value,
        (RouteComparison::Gt(value), JsonShape::Integer { max, .. }) => max > value,
        (RouteComparison::Ge(value), JsonShape::Integer { max, .. }) => max >= value,
        (RouteComparison::Eq(_) | RouteComparison::In(_), _) => true,
        _ => false,
    }
}

fn semantic_source_contract(
    ritual: &Ritual,
    source: &ValueSource,
    consumer: &Name,
    cycle: Option<&InferredCycle>,
    edges: &[DerivedEdge],
    location: &str,
) -> Result<Option<ValueContract>> {
    match source {
        ValueSource::Invocation(argument) => {
            let definition = ritual.arguments.get(argument).ok_or_else(|| {
                typed_control_error(
                    location,
                    format!("undeclared invocation argument '{argument}'"),
                )
            })?;
            Ok(Some(ValueContract::json(definition.shape.clone())))
        }
        ValueSource::Visit(value) => {
            let Some(cycle) = cycle else {
                return Err(typed_control_error(
                    location,
                    "visit-scoped values require one inferred bounded cycle",
                ));
            };
            if !in_visit_scope(ritual, edges, cycle, consumer) {
                return Err(typed_control_error(
                    location,
                    format!("'{consumer}' is outside the bounded cycle's visit scope"),
                ));
            }
            match value {
                VisitValue::Carry(name) => {
                    let Some(carry) = ritual.summons[&cycle.entry].carry.get(name) else {
                        return Err(typed_control_error(
                            location,
                            format!("visit.{name} is not declared as carry on '{}'", cycle.entry),
                        ));
                    };
                    Ok(Some(ValueContract {
                        kind: carry.kind,
                        shape: carry.shape.clone(),
                    }))
                }
                VisitValue::Number => Ok(Some(ValueContract::json(Some(JsonShape::Integer {
                    min: 1,
                    max: 100,
                })))),
                VisitValue::MaxVisits => {
                    let declaration = ritual.summons[&cycle.entry]
                        .max_visits
                        .as_ref()
                        .expect("inferred cycle has max_visits");
                    let definition = &ritual.arguments[&declaration.argument];
                    Ok(Some(ValueContract::json(definition.shape.clone())))
                }
            }
        }
        ValueSource::Resolution(reference) => slot_value_contract(ritual, reference, location),
    }
}

fn slot_value_contract(
    ritual: &Ritual,
    reference: &SlotRef,
    location: &str,
) -> Result<Option<ValueContract>> {
    if reference.producer.is_reserved_producer() {
        if reference.slot.as_str() == giwri_grammar::RESERVED_PROJECT_SLOT {
            // Every GraphInstance pins an admission-tree digest, so this
            // reserved value has a stable tree contract regardless of which
            // Project paths were captured into it.
            return Ok(Some(ValueContract {
                kind: SlotKind::Tree,
                shape: None,
            }));
        }
        return Err(typed_control_error(
            location,
            "unknown reserved producer slot",
        ));
    }
    if let Some(summon) = ritual.summons.get(&reference.producer) {
        let slot = summon.slots.get(&reference.slot).ok_or_else(|| {
            typed_control_error(location, format!("undeclared slot '{reference}'"))
        })?;
        return Ok(Some(ValueContract {
            kind: slot.kind,
            shape: slot.shape.clone(),
        }));
    }
    if let Some(gather) = ritual.gathers.get(&reference.producer) {
        let slot = gather.slots.get(&reference.slot).ok_or_else(|| {
            typed_control_error(location, format!("undeclared slot '{reference}'"))
        })?;
        return Ok(Some(ValueContract {
            kind: slot.kind,
            shape: None,
        }));
    }
    Err(typed_control_error(
        location,
        format!("no value producer declares '{reference}'"),
    ))
}

fn validate_refinement(
    source: &ValueContract,
    target: &ValueContract,
    location: &str,
) -> Result<()> {
    giwri_grammar::validate_value_contract_compatibility(source, target).map_err(|error| {
        typed_control_error(
            location,
            format!("source value does not refine the required contract: {error}"),
        )
    })
}

fn in_visit_scope(
    ritual: &Ritual,
    edges: &[DerivedEdge],
    cycle: &InferredCycle,
    consumer: &Name,
) -> bool {
    let adjacency = super::adjacency(edges, &structural_relations(ritual), Some(cycle));
    let mut pending = cycle.members.iter().cloned().collect::<Vec<_>>();
    let mut seen = BTreeSet::new();
    while let Some(node) = pending.pop() {
        if !seen.insert(node.clone()) {
            continue;
        }
        if &node == consumer {
            return true;
        }
        pending.extend(adjacency.get(&node).into_iter().flatten().cloned());
    }
    false
}

/// Checks process-environment/materialized target collisions and reserves the
/// engine-owned namespace for engine-created variables.
pub(super) fn check_typed_input_deliveries(
    ritual: &Ritual,
    runtime_selection: &std::collections::BTreeMap<Name, Name>,
) -> Result<()> {
    for (consumer, summon) in &ritual.summons {
        if summon.typed_inputs.is_empty() {
            continue;
        }
        for (index, input) in summon.typed_inputs.iter().enumerate() {
            if let InputDelivery::Environment(name) = &input.delivery
                && name.as_str().starts_with("GIWRI_")
            {
                return Err(typed_control_error(
                    format!("ritual.summon.{consumer}.input[{index}].env"),
                    format!("environment name '{}' is reserved for GIWRI", name.as_str()),
                ));
            }
        }
        let runtime_name = &runtime_selection[consumer];
        let runtime = &ritual.runtimes[runtime_name];
        let environment_indices = summon
            .typed_inputs
            .iter()
            .enumerate()
            .filter_map(|(index, input)| {
                matches!(input.delivery, InputDelivery::Environment(_)).then_some(index)
            })
            .collect::<Vec<_>>();
        let environment_inputs = environment_indices
            .iter()
            .map(|index| summon.typed_inputs[*index].clone())
            .collect::<Vec<_>>();
        giwri_grammar::validate_typed_input_deliveries(
            &environment_inputs,
            runtime,
            &[] as &[giwri_grammar::EnvironmentVariableName],
        )
        .map_err(|error| {
            let index = environment_indices[error.input_index()];
            typed_control_error(
                format!("ritual.summon.{consumer}.input[{index}]"),
                error.to_string(),
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "typed_control/tests.rs"]
mod tests;
