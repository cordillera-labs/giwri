//! The execution-understanding questions about one recorded 0.6 run
//! (`agent-plans/2026-11-28-execution-understanding-commands.md`): `why
//! summon`, `why activation --trace`, `why fact`, `why exhaustion`, `why
//! group-result` and `why group-stop`.
//!
//! Each answer is a filtered view of the instance's runtime overlay
//! ([`super::overlay::instance_view`]), which is `report`'s frontier and
//! `why activation`'s recorded admissions under the pinned definition: an
//! admitted Activation is explained by its recorded `AdmissionDecision`, a
//! claimant not admitted by the frontier's own first miss, and a leaf by
//! `report`'s classification, so no answer can disagree with them. Forward
//! use is read off consumers' recorded admissions alone ([`BranchPins`]),
//! and on a branch that is not quiescent it is the use so far. Nothing is
//! stored and nothing is re-derived from the current Ritual file.

use super::overlay::{InstanceView, instance_view};
use super::pins::{BranchPins, ExhaustionUse, Use, UseKind};
use super::{Recorded, corrupt_provenance, typed_id};
use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{RecordId, RecordKind};
use giwri_engine::ProjectAnchor;
use giwri_grammar::{
    AdmissionValuePath, AdmissionValueSource, BoundarySummon, ConsumerInputSource, ConsumerRitual,
    ConsumerSummon, Name, SlotRef, StateDeclaration,
};
use giwri_protocol::{
    ACTIVATION_TRACE_SCHEMA, ActivationTrace, CohortCriterion, EXHAUSTION_EXPLANATION_SCHEMA,
    ExhaustionBranch, ExhaustionExplanation, FACT_USE_SCHEMA, FactUse, FactUseBranch, FactUser,
    GROUP_RESULT_EXPLANATION_SCHEMA, GROUP_STOP_EXPLANATION_SCHEMA, GroupResultBranch,
    GroupResultExplanation, GroupStopBranch, GroupStopExplanation, MachineEnvelope,
    OverlayActivation, OverlayBranch, OverlayFact, OverlayInput, OverlayResult,
    SUMMON_EXPLANATION_SCHEMA, SummonBranch, SummonExplanation, SummonScope, TopologyThreshold,
    TraceNode, TraceStep,
};
use giwri_ritual::PlanNodeKind;
use std::collections::{BTreeSet, HashSet, VecDeque};
use std::fmt::Write as _;

/// One execution-understanding question, narrowed from the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplainedQuestion<'a> {
    /// `why summon <name> --instance <graph_instance>`.
    Summon { name: &'a str, instance: &'a str },
    /// `why activation <id> --trace`.
    Trace(&'a str),
    /// `why fact <fact>[.<slot>] [--instance <graph_instance>]`.
    Fact {
        fact: &'a str,
        instance: Option<&'a str>,
    },
    /// `why exhaustion <id>`.
    Exhaustion(&'a str),
    /// `why group-result <id>`.
    GroupResult(&'a str),
    /// `why group-stop <id>`.
    GroupStop(&'a str),
}

impl ExplainedQuestion<'_> {
    /// Where a rejection of this question is located.
    #[must_use]
    pub const fn location(self) -> &'static str {
        match self {
            Self::Summon { .. } => "why.summon",
            Self::Trace(_) => "why.activation",
            Self::Fact { .. } => "why.fact",
            Self::Exhaustion(_) => "why.exhaustion",
            Self::GroupResult(_) => "why.group-result",
            Self::GroupStop(_) => "why.group-stop",
        }
    }
}

/// Answers one execution-understanding question against the project the
/// caller holds: the canonical envelope under `--json`, the text view
/// derived from the same answer otherwise.
///
/// # Errors
///
/// The recorded history cannot be read, or the question names what the
/// recorded facts or the pinned definition do not hold.
pub(crate) fn run_explained_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    question: ExplainedQuestion<'_>,
) -> Result<String, GiwriError> {
    let location = question.location();
    let recorded = Recorded::read(location, anchored)?;
    let root = anchored.path();
    Ok(match question {
        ExplainedQuestion::Summon { name, instance } => rendered(
            json,
            explain_summon(&recorded, name, instance, root)?,
            summon_text,
        ),
        ExplainedQuestion::Trace(activation) => rendered(
            json,
            explain_trace(&recorded, activation, root)?,
            trace_text,
        ),
        ExplainedQuestion::Fact { fact, instance } => rendered(
            json,
            explain_fact(&recorded, fact, instance, root)?,
            fact_text,
        ),
        ExplainedQuestion::Exhaustion(id) => rendered(
            json,
            explain_exhaustion(&recorded, id, root)?,
            exhaustion_text,
        ),
        ExplainedQuestion::GroupResult(id) => rendered(
            json,
            explain_group_result(&recorded, id, root)?,
            group_result_text,
        ),
        ExplainedQuestion::GroupStop(id) => rendered(
            json,
            explain_group_stop(&recorded, id, root)?,
            group_stop_text,
        ),
    })
}

fn rendered<T: serde::Serialize>(json: bool, answer: T, text: fn(&T) -> String) -> String {
    if json {
        crate::graph_command::canonical(&MachineEnvelope::new(answer))
    } else {
        text(&answer)
    }
}

/// A visit path, or the root.
fn place(scope: &str) -> &str {
    if scope.is_empty() { "root" } else { scope }
}

const fn quiescence(quiescent: bool) -> &'static str {
    if quiescent {
        "quiescent"
    } else {
        "so far: branch not quiescent"
    }
}

// ── Locating a fact ─────────────────────────────────────────────────────

/// The `GraphInstance` an `ExecutionContinuation` belongs to.
fn instance_of(
    recorded: &Recorded,
    continuation: RecordId,
    location: &str,
) -> Result<String, GiwriError> {
    recorded
        .continuations
        .iter()
        .find(|record| record.id() == continuation)
        .map(|record| record.graph_instance().to_string())
        .ok_or_else(|| corrupt_provenance(location, "a fact names no recorded continuation"))
}

fn unknown(location: &str, family: &'static str, value: &str) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.to_owned(),
        ExecErrorKind::UnknownRecord {
            family,
            value: value.to_owned(),
        },
    ))
}

fn outside(location: &str, fact: RecordId, instance: RecordId) -> GiwriError {
    GiwriError::from(ExecError::new(
        location.to_owned(),
        ExecErrorKind::FactOutsideBranches {
            fact: fact.to_string(),
            graph_instance: instance.to_string(),
        },
    ))
}

/// The continuation that recorded a fact of any family a question takes.
fn continuation_of(recorded: &Recorded, fact: RecordId) -> Option<RecordId> {
    match fact.kind() {
        RecordKind::Activation => recorded
            .activations
            .iter()
            .find(|record| record.id() == fact)
            .map(giwri_engine::ActivationRecord::continuation),
        RecordKind::Exhaustion => recorded
            .exhaustions
            .iter()
            .find(|record| record.id() == fact)
            .map(giwri_engine::ExhaustionRecord::continuation),
        RecordKind::GroupResult => recorded
            .group_results
            .iter()
            .find(|record| record.id() == fact)
            .map(giwri_engine::GroupResultRecord::owner),
        RecordKind::ExpansionInstance => recorded
            .populations
            .expansions
            .iter()
            .find(|record| record.id() == fact)
            .map(|record| record.parts().owner),
        RecordKind::GatherResolution => recorded
            .populations
            .gathers
            .iter()
            .find(|record| record.id() == fact)
            .map(|record| record.parts().owner),
        _ => recorded
            .group_stops
            .iter()
            .find(|record| record.id() == fact)
            .map(giwri_engine::GroupStopRecord::continuation),
    }
}

/// The family name a refusal of an unrecorded `fact` names.
const fn family_name(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::Activation => "Activation",
        RecordKind::Exhaustion => "Exhaustion",
        RecordKind::GroupResult => "GroupResult",
        RecordKind::ExpansionInstance => "ExpansionInstance",
        RecordKind::GatherResolution => "GatherResolution",
        _ => "GroupStop",
    }
}

/// The instance view of the run that recorded `fact`, and the positions of
/// its selected branches that hold it. `instance`, when given, must be
/// that run.
fn located(
    recorded: &Recorded,
    fact: RecordId,
    instance: Option<&str>,
    location: &str,
    root: &std::path::Path,
) -> Result<(InstanceView, Vec<usize>), GiwriError> {
    let continuation = continuation_of(recorded, fact)
        .ok_or_else(|| unknown(location, family_name(fact.kind()), &fact.to_string()))?;
    let own = instance_of(recorded, continuation, location)?;
    let named = match instance {
        Some(named) => typed_id::GRAPH_INSTANCE.resolve(location, named)?,
        None => own
            .parse()
            .expect("a recorded GraphInstance identity parses"),
    };
    let view = instance_view(recorded, &named.to_string(), location, root)?;
    let holding: Vec<usize> = view
        .branches
        .iter()
        .enumerate()
        .filter(|(_, branch)| branch.contains(fact))
        .map(|(index, _)| index)
        .collect();
    if holding.is_empty() {
        return Err(outside(location, fact, view.id));
    }
    Ok((view, holding))
}

/// The pins of one branch, read off its consumers' recorded facts.
fn branch_pins<'v>(recorded: &Recorded, view: &'v InstanceView, index: usize) -> BranchPins<'v> {
    let branch = &view.overlay.branches[index];
    let anchors: Vec<(String, Vec<String>)> = recorded
        .exhaustions
        .iter()
        .filter(|record| view.branches[index].contains(record.id()))
        .map(|record| {
            (
                record.id().to_string(),
                record.anchors().iter().map(ToString::to_string).collect(),
            )
        })
        .collect();
    let exhaustions: Vec<ExhaustionUse<'_>> = anchors
        .iter()
        .map(|(exhaustion, anchors)| ExhaustionUse {
            exhaustion,
            anchors,
        })
        .collect();
    BranchPins::of(
        &branch.activations,
        &branch.expansions,
        &branch.cohorts,
        &exhaustions,
    )
}

// ── What a pinned position reads ────────────────────────────────────────

/// What one pinned position of a Summon reads, as authored.
enum Reads<'r> {
    /// An input or stdin reading a value path.
    Path(&'r AdmissionValuePath),
    /// An `evidence-from` input, or the slot a Publish publishes: a
    /// producer slot spelled as authored.
    Slot(String, &'r SlotRef),
    /// A loop entry's own state selection.
    State { entry: &'r Name, name: &'r Name },
}

/// The authored source of `position` of `summon`: a Publish's one
/// published slot, or its inputs, then stdin, then a loop entry's states by
/// name, as admission pins them.
fn reads_of<'r>(name: &'r Name, summon: &'r ConsumerSummon, position: usize) -> Reads<'r> {
    if let Some(BoundarySummon::Publish(publish)) = &summon.boundary {
        return Reads::Slot(format!("publish.from {}", publish.from), &publish.from);
    }
    let control = &summon.control;
    if let Some(input) = control.inputs.get(position) {
        return match &input.source {
            ConsumerInputSource::Semantic(path) => Reads::Path(path),
            ConsumerInputSource::Evidence(slot) => {
                Reads::Slot(format!("evidence-from {slot}"), slot)
            }
        };
    }
    control
        .stdin
        .iter()
        .map(|stdin| Reads::Path(&stdin.source))
        .chain(control.state.keys().map(|state| Reads::State {
            entry: name,
            name: state,
        }))
        .nth(position - control.inputs.len())
        .expect("a pinned position is an input, stdin, or a declared state")
}

/// The root of a position that reads its member's item, which a trace follows
/// on to the expansion that recorded it.
const EXPANSION_ITEM: &str = "expansion_item";

/// One position's authored source, the loop state it selects, its root,
/// and the producer slot it reads.
struct Position {
    source: String,
    state: Option<&'static str>,
    root: Option<&'static str>,
    seed: Option<String>,
    slot: Option<Name>,
}

/// The state declaration a state-reading position reads.
fn declaration<'r>(ritual: &'r ConsumerRitual, entry: &Name, name: &Name) -> &'r StateDeclaration {
    &ritual.summons[entry].control.state[name]
}

/// The producer a value path reads, and the slot.
fn slot_of(path: &AdmissionValuePath) -> Option<(&Name, &Name)> {
    match &path.source {
        AdmissionValueSource::Slot(slot) => Some((&slot.producer, &slot.slot)),
        _ => None,
    }
}

/// What one recorded position pinned, read against the pinned Ritual.
fn position_of(ritual: &ConsumerRitual, consumer: &Name, input: &OverlayInput) -> Position {
    let summon = &ritual.summons[consumer];
    let reads = reads_of(consumer, summon, input.position);
    let (source, path, state) = match reads {
        Reads::Path(path) => match &path.source {
            AdmissionValueSource::State { entry, slot } => (
                path.to_string(),
                Some(path),
                Some(declaration(ritual, entry, slot)),
            ),
            _ => (path.to_string(), Some(path), None),
        },
        Reads::Slot(source, slot) => {
            return Position {
                source,
                state: None,
                root: None,
                seed: None,
                slot: Some(slot.slot.clone()),
            };
        }
        Reads::State { entry, name } => (
            format!("{entry}.state.{name}"),
            None,
            Some(declaration(ritual, entry, name)),
        ),
    };
    let mut position = Position {
        source,
        state: None,
        root: None,
        seed: None,
        slot: path.and_then(slot_of).map(|(_, slot)| slot.clone()),
    };
    if let Some(declared) = state {
        // A state selects `initial` on a loop's first visit and `previous`
        // on every later one; which one a pin holds is what it read.
        let previous = slot_of(&declared.previous);
        let selected_previous = input
            .fact
            .as_ref()
            .is_some_and(|fact| previous.is_some_and(|(producer, _)| producer.as_str() == fact.of));
        let selected = if selected_previous {
            position.state = Some("previous");
            &declared.previous
        } else {
            position.state = Some("initial");
            &declared.initial
        };
        position.slot = slot_of(selected).map(|(_, slot)| slot.clone());
        if input.kind == "given" {
            position.root = Some("state_seed");
            position.seed = Some(declared.initial.to_string());
            return position;
        }
    }
    position.root = match input.kind.as_str() {
        "value" => None,
        "absent" => Some("absent"),
        "visit_number" | "visit_limit" => Some("visit_counter"),
        // A given value is an invocation value, a member's item or the
        // admission Capture: a state's seed is answered above.
        _ => Some(match path.map(|path| &path.source) {
            Some(AdmissionValueSource::Invocation(_)) => "invocation",
            Some(AdmissionValueSource::ExpansionItem) => EXPANSION_ITEM,
            _ => "capture",
        }),
    };
    position
}

fn name(text: &str) -> Name {
    Name::new(text).expect("an overlay node is a pinned plan's name")
}

// ── why summon ──────────────────────────────────────────────────────────

/// Answers `why summon <name> --instance <graph_instance>`.
///
/// # Errors
///
/// The instance is not recorded, or `summon` is not a Summon of the
/// definition it pinned.
pub fn explain_summon(
    recorded: &Recorded,
    summon: &str,
    instance: &str,
    root: &std::path::Path,
) -> Result<SummonExplanation, GiwriError> {
    let location = ExplainedQuestion::Summon {
        name: summon,
        instance,
    }
    .location();
    let id = typed_id::GRAPH_INSTANCE.resolve(location, instance)?;
    let view = instance_view(recorded, &id.to_string(), location, root)?;
    let plan = view.pinned.validated().execution_plan();
    let node = Name::new(summon)
        .ok()
        .and_then(|name| plan.node_named(&name))
        .filter(|node| {
            matches!(
                plan.nodes()[*node].kind,
                PlanNodeKind::Summon | PlanNodeKind::Site
            )
        })
        .ok_or_else(|| {
            GiwriError::from(ExecError::new(
                location,
                ExecErrorKind::UnknownSummon {
                    summon: summon.to_owned(),
                    definition: view.overlay.definition_text.clone(),
                },
            ))
        })?;
    let branches = view
        .overlay
        .branches
        .iter()
        .map(|branch| summon_branch(&view, branch, summon, node))
        .collect();
    Ok(SummonExplanation {
        summon_schema: SUMMON_EXPLANATION_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        summon: summon.to_owned(),
        branches,
    })
}

fn summon_branch(
    view: &InstanceView,
    branch: &OverlayBranch,
    summon: &str,
    node: usize,
) -> SummonBranch {
    let mut scopes: Vec<SummonScope> = branch
        .activations
        .iter()
        .filter(|activation| activation.node == summon)
        .map(|activation| SummonScope {
            scope: activation.scope.clone(),
            kind: activation.admission.kind.clone(),
            admitted: true,
            class: activation.state.clone(),
            activation: Some(activation.activation.clone()),
            admission: Some(activation.admission.clone()),
            result: activation.result.clone(),
            misses: Vec::new(),
        })
        .chain(
            branch
                .expansions
                .iter()
                .filter(|expansion| expansion.site == summon)
                .map(|expansion| SummonScope {
                    scope: expansion.scope.clone(),
                    kind: "expansion".to_owned(),
                    admitted: true,
                    class: "settled".to_owned(),
                    activation: None,
                    admission: None,
                    result: Some(OverlayResult {
                        fate: expansion.expansion.clone(),
                        disposition: expansion.disposition.clone(),
                        outcomes: None,
                        exit_code: None,
                    }),
                    misses: Vec::new(),
                }),
        )
        .chain(
            branch
                .claimants
                .iter()
                .filter(|claimant| claimant.summon == summon && claimant.activation.is_none())
                .map(|claimant| SummonScope {
                    scope: claimant.scope.clone(),
                    kind: claimant.kind.clone(),
                    admitted: false,
                    class: claimant.class.clone(),
                    activation: None,
                    admission: None,
                    result: None,
                    misses: claimant.misses.clone(),
                }),
        )
        .collect();
    scopes.sort_by(|left, right| {
        crate::awaken_command::path_key(&left.scope)
            .cmp(&crate::awaken_command::path_key(&right.scope))
    });
    let never_reachable = scopes.is_empty().then(|| {
        let plan = view.pinned.validated().execution_plan();
        // A template is claimed only by its site's recorded members.
        if let Some(site) = plan.nodes()[node].template_of {
            return format!(
                "no recorded expansion of '{}' has a member in this branch",
                plan.nodes()[site].name
            );
        }
        // A Summon in the root scope always has a claimant or a fact, and
        // so does one in a loop with a recorded visit: with neither, some
        // enclosing loop was never entered. Name the outermost.
        let mut enclosing = Vec::new();
        let mut scope = plan.nodes()[node].scope;
        while let Some(loop_index) = scope {
            enclosing.push(loop_index);
            scope = plan.loops()[loop_index].parent;
        }
        let entry = enclosing
            .iter()
            .rev()
            .map(|loop_index| plan.nodes()[plan.loops()[*loop_index].entry].name.as_str())
            .find(|entry| !branch.visits.iter().any(|visit| visit.entry == *entry))
            .expect("a Summon with no scope in a branch is in a loop the branch never entered");
        format!("its loop '{entry}' was never entered in this branch")
    });
    SummonBranch {
        leaf_continuation: branch.leaf_continuation.clone(),
        quiescent: branch.quiescent,
        scopes,
        never_reachable,
    }
}

/// The text of `why summon`, derived from its answer.
#[must_use]
pub fn summon_text(answer: &SummonExplanation) -> String {
    let mut lines = vec![format!(
        "summon '{}' of graph instance {}",
        answer.summon, answer.graph_instance
    )];
    for branch in &answer.branches {
        lines.push(format!(
            "branch {}: {}",
            branch.leaf_continuation,
            quiescence(branch.quiescent)
        ));
        for scope in &branch.scopes {
            let status = if scope.admitted {
                "admitted"
            } else {
                "not admitted"
            };
            let mut line = format!(
                "  {} at {}: {status} ({}), {}",
                answer.summon,
                place(&scope.scope),
                scope.kind,
                scope.class
            );
            if let Some(result) = &scope.result {
                let _ = write!(line, " {}", result.disposition);
                if let Some(outcomes) = &result.outcomes {
                    let _ = write!(line, " [{}]", outcomes.join(", "));
                }
            }
            if let Some(activation) = &scope.activation {
                let _ = write!(line, " as {activation}");
            }
            lines.push(line);
            if let Some(admission) = &scope.admission {
                let mut admitted = Vec::new();
                super::admission::render(admission, &mut admitted);
                lines.extend(admitted.into_iter().map(|line| format!("  {line}")));
            }
            for miss in &scope.misses {
                lines.push(format!("    {}: {}", miss.kind, miss.statement));
            }
        }
        if let Some(reason) = &branch.never_reachable {
            lines.push(format!("  {}: never reachable: {reason}", answer.summon));
        }
    }
    lines.join("\n")
}

// ── why activation --trace ──────────────────────────────────────────────

/// One fact of a trace and the producers its positions read: an
/// Activation's pins, or, for a group's result a position read as
/// `<group>.disposition`, the members it counted.
fn trace_node(
    branch: &OverlayBranch,
    pins: &BranchPins<'_>,
    ritual: &ConsumerRitual,
    current: String,
    continuation: String,
) -> TraceNode {
    if let Some(cohort) = branch
        .cohorts
        .iter()
        .find(|cohort| cohort.result == current)
    {
        let steps = cohort
            .members
            .iter()
            .enumerate()
            .map(|(position, member)| TraceStep {
                position,
                source: format!("{}.members", cohort.group),
                state: None,
                resolution: "member".to_owned(),
                fact: Some(member.clone()),
                root: None,
                seed: None,
            })
            .collect();
        return TraceNode {
            fact: current,
            summon: cohort.group.clone(),
            scope: cohort.scope.clone(),
            continuation,
            boundary: None,
            steps,
        };
    }
    if let Some(expansion) = branch
        .expansions
        .iter()
        .find(|expansion| expansion.expansion == current)
    {
        let step = TraceStep {
            position: 0,
            source: collection_of(ritual, &expansion.site).to_string(),
            state: None,
            resolution: "collection".to_owned(),
            fact: Some(expansion.producer.fact.clone()),
            root: None,
            seed: None,
        };
        return TraceNode {
            fact: current,
            summon: expansion.site.clone(),
            scope: expansion.scope.clone(),
            continuation,
            boundary: None,
            steps: vec![step],
        };
    }
    let activation = branch
        .activations
        .iter()
        .find(|item| item.activation == current)
        .expect("a pinned fact of a branch is an Activation, an expansion or a cohort's result");
    let consumer = name(&activation.node);
    let steps = pins
        .backward(&current)
        .iter()
        .map(|input| {
            let position = position_of(ritual, &consumer, input);
            let item = activation
                .member
                .as_ref()
                .filter(|_| position.root == Some(EXPANSION_ITEM));
            TraceStep {
                position: input.position,
                source: position.source,
                state: position.state.map(str::to_owned),
                resolution: input
                    .resolution
                    .clone()
                    .unwrap_or_else(|| input.kind.clone()),
                fact: item
                    .map(|member| member.expansion.clone())
                    .or_else(|| input.fact.as_ref().map(|fact| fact.fact.clone())),
                root: position.root.map(str::to_owned),
                seed: position.seed,
            }
        })
        .collect();
    TraceNode {
        fact: current,
        summon: activation.name(),
        scope: activation.scope.clone(),
        continuation,
        boundary: ritual.summons[&consumer]
            .boundary
            .as_ref()
            .map(|boundary| match boundary {
                BoundarySummon::Capture(_) => "capture".to_owned(),
                BoundarySummon::Publish(_) => "publish".to_owned(),
            }),
        steps,
    }
}

/// Answers `why activation <id> --trace`.
///
/// # Errors
///
/// The identity is not an Activation's, or names none recorded.
pub fn explain_trace(
    recorded: &Recorded,
    value: &str,
    root: &std::path::Path,
) -> Result<ActivationTrace, GiwriError> {
    let location = ExplainedQuestion::Trace(value).location();
    let activation = super::resolve_activation(recorded, location, value)?;
    let id = RecordId::new(RecordKind::Activation, activation.as_uuid())
        .expect("an ActivationId is a UUIDv7");
    let (view, holding) = located(recorded, id, None, location, root)?;
    let index = holding[0];
    let branch = &view.overlay.branches[index];
    let pins = branch_pins(recorded, &view, index);
    let ritual = view.pinned.validated().ritual();
    let traced = id.to_string();
    let mut nodes = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([traced.clone()]);
    let mut queue = VecDeque::from([traced.clone()]);
    while let Some(current) = queue.pop_front() {
        let record: RecordId = current.parse().expect("an overlay identity parses");
        let continuation = continuation_of(recorded, record)
            .expect("a fact of a branch is recorded")
            .to_string();
        let node = trace_node(branch, &pins, ritual, current, continuation);
        for fact in node.steps.iter().filter_map(|step| step.fact.as_ref()) {
            if seen.insert(fact.clone()) {
                queue.push_back(fact.clone());
            }
        }
        nodes.push(node);
    }
    Ok(ActivationTrace {
        trace_schema: ACTIVATION_TRACE_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        leaf_continuation: branch.leaf_continuation.clone(),
        activation: traced,
        admission_capture: view.branches[index]
            .admission_capture_record()
            .id()
            .to_string(),
        nodes,
    })
}

/// The text of `why activation --trace`, derived from its answer.
#[must_use]
pub fn trace_text(answer: &ActivationTrace) -> String {
    let at = |activation: &str| {
        answer
            .nodes
            .iter()
            .find(|node| node.fact == activation)
            .map(|node| format!("{} at {}", node.summon, place(&node.scope)))
            .expect("every pinned fact of a trace is one of its nodes")
    };
    let mut lines = vec![format!(
        "trace of {} in branch {}, graph instance {}",
        answer.activation, answer.leaf_continuation, answer.graph_instance
    )];
    lines.push(format!("  admission Capture {}", answer.admission_capture));
    for node in &answer.nodes {
        let mut header = format!(
            "  {} at {}: {} (continuation {})",
            node.summon,
            place(&node.scope),
            node.fact,
            node.continuation
        );
        if let Some(boundary) = &node.boundary {
            let _ = write!(header, ", {boundary} boundary");
        }
        lines.push(header);
        for step in &node.steps {
            let mut line = format!("    input {} {}", step.position, step.source);
            if let Some(state) = &step.state {
                let _ = write!(line, " (state, {state})");
            }
            let _ = write!(line, ": {}", step.resolution);
            if let Some(fact) = &step.fact {
                let _ = write!(line, " {fact} ({})", at(fact));
            }
            if let Some(root) = step.root.as_ref().filter(|root| **root != step.resolution) {
                let _ = write!(line, ", from {root}");
            }
            if let Some(seed) = &step.seed {
                let _ = write!(line, " {seed}");
            }
            lines.push(line);
        }
    }
    lines.join("\n")
}

// ── why fact ────────────────────────────────────────────────────────────

/// What a consumer of a branch is a fact of, and its scope.
fn consumer_place(branch: &OverlayBranch, recorded: &Recorded, consumer: &str) -> (String, String) {
    if let Some(activation) = branch
        .activations
        .iter()
        .find(|item| item.activation == consumer)
    {
        return (activation.node.clone(), activation.scope.clone());
    }
    if let Some(cohort) = branch.cohorts.iter().find(|item| item.result == consumer) {
        return (cohort.group.clone(), cohort.scope.clone());
    }
    let mut expansions = branch.expansions.iter();
    if let Some(expansion) = expansions.find(|item| item.expansion == consumer) {
        return (expansion.site.clone(), expansion.scope.clone());
    }
    let visit = branch
        .visits
        .iter()
        .find(|visit| visit.exhaustion.as_deref() == Some(consumer))
        .expect("a consumer of a branch is an Activation, GroupResult or Exhaustion of it");
    let id: RecordId = consumer.parse().expect("an overlay identity parses");
    (recorded.fact_of(id).of, visit.path.clone())
}

/// One recorded use, as the answers render it.
fn user(
    branch: &OverlayBranch,
    recorded: &Recorded,
    ritual: &ConsumerRitual,
    item: &Use,
) -> FactUser {
    let (of, scope) = consumer_place(branch, recorded, &item.consumer);
    let source = match item.by {
        UseKind::Input | UseKind::Guard => {
            let input = position_input(branch, item);
            Some(position_of(ritual, &name(&of), input).source)
        }
        UseKind::Collection => Some(collection_of(ritual, &of).to_string()),
        UseKind::Anchor | UseKind::Evidence | UseKind::Member => None,
    };
    let member = branch
        .activations
        .iter()
        .find(|activation| activation.activation == item.consumer);
    FactUser {
        consumer: item.consumer.clone(),
        of: member.map_or(of, OverlayActivation::name),
        scope,
        by: item.by.keyword().to_owned(),
        position: item.position,
        source,
    }
}

/// The collection the site `site` maps.
fn collection_of<'r>(ritual: &'r ConsumerRitual, site: &str) -> &'r SlotRef {
    &ritual.expansions[&name(site)].collection
}

/// The pinned position an input or guard use was recorded at.
fn position_input<'b>(branch: &'b OverlayBranch, item: &Use) -> &'b OverlayInput {
    let position = item
        .position
        .expect("an input or guard use has its position");
    branch
        .activations
        .iter()
        .find(|activation| activation.activation == item.consumer)
        .and_then(|activation| {
            activation
                .admission
                .inputs
                .iter()
                .find(|input| input.position == position)
        })
        .expect("an input use is one of its consumer's pinned positions")
}

/// Every recorded use of `fact` in one branch, restricted to the pins of
/// `slot` when one is named.
fn uses_in(
    recorded: &Recorded,
    view: &InstanceView,
    index: usize,
    fact: &str,
    slot: Option<&Name>,
) -> Vec<FactUser> {
    let branch = &view.overlay.branches[index];
    let ritual = view.pinned.validated().ritual();
    let pins = branch_pins(recorded, view, index);
    pins.forward(fact)
        .filter(|item| {
            slot.is_none_or(|slot| {
                let (of, _) = consumer_place(branch, recorded, &item.consumer);
                match item.by {
                    UseKind::Input => {
                        position_of(ritual, &name(&of), position_input(branch, item))
                            .slot
                            .as_ref()
                            == Some(slot)
                    }
                    UseKind::Collection => collection_of(ritual, &of).slot == *slot,
                    _ => false,
                }
            })
        })
        .map(|item| user(branch, recorded, ritual, item))
        .collect()
}

/// The node id the static document names a fact's producer by.
fn producer_id(recorded: &Recorded, fact: RecordId, of: &str) -> String {
    match fact.kind() {
        RecordKind::Exhaustion => format!(
            "{}.exhaustion",
            recorded
                .exhaustions
                .iter()
                .find(|record| record.id() == fact)
                .expect("a located Exhaustion is recorded")
                .loop_entry()
        ),
        _ => of.to_owned(),
    }
}

/// Before quiescence, the claimants that could still claim a fact of
/// `producer`: the admissible and waiting ones the static document lists
/// among its potential claimants.
fn live_claimants(
    view: &InstanceView,
    branch: &OverlayBranch,
    producer: &str,
) -> Vec<giwri_protocol::OverlayClaimant> {
    if branch.quiescent {
        return Vec::new();
    }
    let declared: BTreeSet<&str> = view
        .topology
        .claimants
        .iter()
        .filter(|item| item.producer == producer)
        .flat_map(|item| &item.cases)
        .flat_map(|case| &case.claimants)
        .map(|claim| claim.claimant.as_str())
        .collect();
    branch
        .claimants
        .iter()
        .filter(|claimant| {
            matches!(claimant.class.as_str(), "admissible" | "waiting")
                && declared.contains(claimant.summon.as_str())
        })
        .cloned()
        .collect()
}

/// The leaf a fact is, and whether nothing has claimed it so far.
fn ends(branch: &OverlayBranch, fact: &str) -> (Option<giwri_protocol::OverlayLeaf>, bool) {
    (
        branch.leaves.iter().find(|leaf| leaf.fact == fact).cloned(),
        branch.unclaimed.iter().any(|item| item.fact == fact),
    )
}

/// Answers `why fact <fact>[.<slot>] [--instance <graph_instance>]`.
///
/// # Errors
///
/// The identity is not a fact's, names none recorded, names a slot its
/// Summon does not declare, or is in no selected branch of `instance`.
pub fn explain_fact(
    recorded: &Recorded,
    value: &str,
    instance: Option<&str>,
    root: &std::path::Path,
) -> Result<FactUse, GiwriError> {
    let location = ExplainedQuestion::Fact {
        fact: value,
        instance,
    }
    .location();
    let (spelled, slot) = match value.split_once('.') {
        Some((fact, slot)) => (fact, Some(slot)),
        None => (value, None),
    };
    let id = typed_id::FACT.resolve(location, spelled)?;
    let (view, holding) = located(recorded, id, instance, location, root)?;
    let fact = id.to_string();
    let first = &view.overlay.branches[holding[0]];
    let (of, scope) = consumer_place(first, recorded, &fact);
    let slot = slot
        .map(|slot| {
            let ritual = view.pinned.validated().ritual();
            let declared = Name::new(slot).ok().filter(|slot| match id.kind() {
                RecordKind::Activation => ritual.summons[&name(&of)].slots.contains_key(slot),
                RecordKind::GatherResolution => ritual.gathers[&name(&of)].slots.contains_key(slot),
                _ => false,
            });
            declared.ok_or_else(|| {
                GiwriError::from(ExecError::new(
                    location,
                    ExecErrorKind::UnknownSlot {
                        slot: slot.to_owned(),
                        summon: of.clone(),
                    },
                ))
            })
        })
        .transpose()?;
    let producer = producer_id(recorded, id, &of);
    let branches = holding
        .iter()
        .map(|index| {
            let branch = &view.overlay.branches[*index];
            let (leaf, unclaimed) = ends(branch, &fact);
            FactUseBranch {
                leaf_continuation: branch.leaf_continuation.clone(),
                quiescent: branch.quiescent,
                uses: uses_in(recorded, &view, *index, &fact, slot.as_ref()),
                live_claimants: live_claimants(&view, branch, &producer),
                leaf,
                unclaimed,
            }
        })
        .collect();
    let mut activations = first.activations.iter();
    let of = activations
        .find(|activation| activation.activation == fact)
        .map_or(of, OverlayActivation::name);
    Ok(FactUse {
        fact_schema: FACT_USE_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        fact,
        of,
        scope,
        slot: slot.map(|slot| slot.to_string()),
        branches,
    })
}

/// The lines every answer about a fact's consumers shares.
fn use_lines(
    lines: &mut Vec<String>,
    uses: &[FactUser],
    leaf: Option<&giwri_protocol::OverlayLeaf>,
    unclaimed: bool,
    claimed: &str,
) {
    for item in uses {
        let mut line = format!(
            "  {claimed} {} ({} at {}, {}",
            item.consumer,
            item.of,
            place(&item.scope),
            item.by
        );
        if let Some(position) = item.position {
            let _ = write!(line, " {position}");
        }
        if let Some(source) = &item.source {
            let _ = write!(line, " {source}");
        }
        line.push(')');
        lines.push(line);
    }
    if let Some(leaf) = leaf {
        lines.push(format!("  {} leaf: {}", leaf.class, leaf.fact));
    }
    if unclaimed {
        lines.push("  unclaimed so far".to_owned());
    }
}

/// The text of `why fact`, derived from its answer.
#[must_use]
pub fn fact_text(answer: &FactUse) -> String {
    let mut header = format!(
        "fact {} ({} at {})",
        answer.fact,
        answer.of,
        place(&answer.scope)
    );
    if let Some(slot) = &answer.slot {
        let _ = write!(header, ", pins of .{slot}");
    }
    let _ = write!(header, " in graph instance {}", answer.graph_instance);
    let mut lines = vec![header];
    for branch in &answer.branches {
        lines.push(format!(
            "branch {}: {}",
            branch.leaf_continuation,
            quiescence(branch.quiescent)
        ));
        if branch.uses.is_empty() {
            lines.push("  no recorded use".to_owned());
        }
        use_lines(
            &mut lines,
            &branch.uses,
            branch.leaf.as_ref(),
            branch.unclaimed,
            "used by",
        );
        for claimant in &branch.live_claimants {
            lines.push(format!(
                "  could still be claimed by {} ({}) at {}",
                claimant.summon,
                claimant.class,
                place(&claimant.scope)
            ));
        }
    }
    lines.join("\n")
}

// ── why exhaustion ──────────────────────────────────────────────────────

/// Answers `why exhaustion <id>`.
///
/// # Errors
///
/// The identity is not an Exhaustion's, or names none recorded.
pub fn explain_exhaustion(
    recorded: &Recorded,
    value: &str,
    root: &std::path::Path,
) -> Result<ExhaustionExplanation, GiwriError> {
    let location = ExplainedQuestion::Exhaustion(value).location();
    let id = typed_id::EXHAUSTION.resolve(location, value)?;
    let (view, holding) = located(recorded, id, None, location, root)?;
    let record = recorded
        .exhaustions
        .iter()
        .find(|record| record.id() == id)
        .expect("a located Exhaustion is recorded");
    let exhaustion = id.to_string();
    let entry = record.loop_entry().to_string();
    let branches = holding
        .iter()
        .map(|index| {
            let branch = &view.overlay.branches[*index];
            let visit = branch
                .visits
                .iter()
                .find(|visit| visit.exhaustion.as_deref() == Some(exhaustion.as_str()))
                .expect("an Exhaustion names its branch's final visit")
                .clone();
            let (enclosing, _) = visit
                .path
                .rsplit_once('#')
                .expect("a visit path ends in its ordinal");
            let next = format!("{enclosing}#{}", visit.ordinal + 1);
            let refused = branch
                .claimants
                .iter()
                .find(|claimant| claimant.summon == entry && claimant.scope == next)
                .expect("the frontier holds the visit an exhausted loop's budget refused")
                .clone();
            let (leaf, unclaimed) = ends(branch, &exhaustion);
            ExhaustionBranch {
                leaf_continuation: branch.leaf_continuation.clone(),
                quiescent: branch.quiescent,
                visit,
                decision_point: record
                    .anchors()
                    .iter()
                    .map(|anchor| recorded.fact_of(*anchor))
                    .collect::<Vec<OverlayFact>>(),
                refused,
                claimed_by: uses_in(recorded, &view, *index, &exhaustion, None),
                leaf,
                unclaimed,
            }
        })
        .collect();
    Ok(ExhaustionExplanation {
        exhaustion_schema: EXHAUSTION_EXPLANATION_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        exhaustion,
        entry,
        branches,
    })
}

/// The text of `why exhaustion`, derived from its answer.
#[must_use]
pub fn exhaustion_text(answer: &ExhaustionExplanation) -> String {
    let mut lines = vec![format!(
        "exhaustion {} of loop '{}' in graph instance {}",
        answer.exhaustion, answer.entry, answer.graph_instance
    )];
    for branch in &answer.branches {
        lines.push(format!(
            "branch {}: {}",
            branch.leaf_continuation,
            quiescence(branch.quiescent)
        ));
        lines.push(format!(
            "  loop '{}' exhausted at {} (budget {})",
            answer.entry, branch.visit.path, branch.visit.budget
        ));
        for fact in &branch.decision_point {
            lines.push(format!("  decision point {} ({})", fact.fact, fact.of));
        }
        for miss in &branch.refused.misses {
            lines.push(format!(
                "  visit {} refused: {}: {}",
                branch.refused.scope, miss.kind, miss.statement
            ));
        }
        use_lines(
            &mut lines,
            &branch.claimed_by,
            branch.leaf.as_ref(),
            branch.unclaimed,
            "claimed by",
        );
    }
    lines.join("\n")
}

// ── why group-result ────────────────────────────────────────────────────

/// Answers `why group-result <id>`.
///
/// # Errors
///
/// The identity is not a `GroupResult`'s, or names none recorded.
pub fn explain_group_result(
    recorded: &Recorded,
    value: &str,
    root: &std::path::Path,
) -> Result<GroupResultExplanation, GiwriError> {
    let location = ExplainedQuestion::GroupResult(value).location();
    let id = typed_id::GROUP_RESULT.resolve(location, value)?;
    let (view, holding) = located(recorded, id, None, location, root)?;
    let result = id.to_string();
    let branches: Vec<GroupResultBranch> = holding
        .iter()
        .map(|index| {
            let branch = &view.overlay.branches[*index];
            let cohort = branch
                .cohorts
                .iter()
                .find(|cohort| cohort.result == result)
                .expect("a located GroupResult is one of its branch's cohorts")
                .clone();
            let declared = view
                .topology
                .cohorts
                .iter()
                .find(|item| item.id == cohort.group)
                .expect("a recorded group is declared by the pinned definition");
            let outcomes = declared
                .outcomes
                .iter()
                .map(|outcome| CohortCriterion {
                    label: outcome.label.clone(),
                    form: outcome.form.clone(),
                    threshold: outcome.threshold.clone(),
                    of: outcome.of.clone(),
                    held: cohort.outcomes.contains(&outcome.label),
                })
                .collect();
            let (leaf, unclaimed) = ends(branch, &result);
            GroupResultBranch {
                leaf_continuation: branch.leaf_continuation.clone(),
                quiescent: branch.quiescent,
                members: members_of(branch, &cohort.members),
                cohort,
                outcomes,
                claimed_by: uses_in(recorded, &view, *index, &result, None),
                leaf,
                unclaimed,
            }
        })
        .collect();
    Ok(GroupResultExplanation {
        group_result_schema: GROUP_RESULT_EXPLANATION_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        group: branches[0].cohort.group.clone(),
        group_result: result,
        branches,
    })
}

/// The overlay Activations of `members`, in that order.
fn members_of(branch: &OverlayBranch, members: &[String]) -> Vec<OverlayActivation> {
    members
        .iter()
        .map(|member| {
            branch
                .activations
                .iter()
                .find(|activation| activation.activation == *member)
                .expect("a counted member is an Activation of its branch")
                .clone()
        })
        .collect()
}

fn threshold_text(threshold: &TopologyThreshold) -> String {
    match threshold {
        TopologyThreshold::Count(count) => count.to_string(),
        TopologyThreshold::Percent(percent) => percent.clone(),
    }
}

/// One member, with its state when `state` asks for it, and its settled
/// result.
fn member_line(prefix: &str, member: &OverlayActivation, state: bool) -> String {
    let mut line = format!(
        "  {prefix} {} ({} at {}):",
        member.activation,
        member.name(),
        place(&member.scope),
    );
    if state {
        let _ = write!(line, " {}", member.state);
    }
    if let Some(result) = &member.result {
        let _ = write!(line, " {}", result.disposition);
        if let Some(outcomes) = &result.outcomes {
            let _ = write!(line, " [{}]", outcomes.join(", "));
        }
    }
    line
}

/// The text of `why group-result`, derived from its answer.
#[must_use]
pub fn group_result_text(answer: &GroupResultExplanation) -> String {
    let mut lines = vec![format!(
        "group result {} of '{}' in graph instance {}",
        answer.group_result, answer.group, answer.graph_instance
    )];
    for branch in &answer.branches {
        lines.push(format!(
            "branch {}: {}",
            branch.leaf_continuation,
            quiescence(branch.quiescent)
        ));
        lines.push(format!(
            "  '{}' at {} resolved [{}] over {} members",
            branch.cohort.group,
            place(&branch.cohort.scope),
            branch.cohort.outcomes.join(", "),
            branch.members.len()
        ));
        if let Some(stop) = &branch.cohort.stop {
            lines.push(format!("  stopped by {stop}"));
        }
        for member in &branch.members {
            lines.push(member_line("member", member, true));
        }
        for outcome in &branch.outcomes {
            let mut form = outcome.form.clone();
            if let Some(threshold) = &outcome.threshold {
                let _ = write!(form, " {}", threshold_text(threshold));
            }
            if !outcome.of.is_empty() {
                let _ = write!(form, " of {}", outcome.of.join(" or "));
            }
            lines.push(format!(
                "  {} ({form}): {}",
                outcome.label,
                if outcome.held { "held" } else { "not held" }
            ));
        }
        use_lines(
            &mut lines,
            &branch.claimed_by,
            branch.leaf.as_ref(),
            branch.unclaimed,
            "claimed by",
        );
    }
    lines.join("\n")
}

// ── why group-stop ──────────────────────────────────────────────────────

/// Answers `why group-stop <id>`.
///
/// # Errors
///
/// The identity is not a `GroupStop`'s, or names none recorded.
pub fn explain_group_stop(
    recorded: &Recorded,
    value: &str,
    root: &std::path::Path,
) -> Result<GroupStopExplanation, GiwriError> {
    let location = ExplainedQuestion::GroupStop(value).location();
    let id = typed_id::GROUP_STOP.resolve(location, value)?;
    let (view, holding) = located(recorded, id, None, location, root)?;
    let spelled = id.to_string();
    let branches: Vec<GroupStopBranch> = holding
        .iter()
        .map(|index| {
            let branch = &view.overlay.branches[*index];
            let stop = branch
                .stops
                .iter()
                .find(|stop| stop.stop == spelled)
                .expect("a located GroupStop is one of its branch's stops")
                .clone();
            let declared = view
                .topology
                .cohorts
                .iter()
                .find(|item| item.id == stop.group)
                .expect("a recorded group is declared by the pinned definition");
            let fired: Vec<String> = view.stopping[*index]
                .iter()
                .find(|(recorded_stop, _)| *recorded_stop == id)
                .map(|(_, members)| members.iter().map(ToString::to_string).collect())
                .unwrap_or_default();
            let members: Vec<&OverlayActivation> = branch
                .activations
                .iter()
                .filter(|activation| {
                    // A population's members are anchored on the expansion
                    // of the site the group is over, static ones on their
                    // own facts.
                    let own = activation.admission.anchors.iter();
                    let anchors: Vec<&String> = activation.member.as_ref().map_or_else(
                        || own.map(|anchor| &anchor.fact).collect(),
                        |member| vec![&member.expansion],
                    );
                    let belongs = match &declared.template {
                        Some(template) => *template == activation.node,
                        None => declared.members.contains(&activation.node),
                    };
                    belongs
                        && activation.scope == stop.scope
                        && anchors.into_iter().eq(stop.anchors.iter())
                })
                .collect();
            let pick = |keep: &dyn Fn(&OverlayActivation) -> bool| -> Vec<OverlayActivation> {
                members
                    .iter()
                    .filter(|member| keep(member))
                    .map(|member| (*member).clone())
                    .collect()
            };
            let cancelled = |member: &OverlayActivation| {
                member
                    .result
                    .as_ref()
                    .is_some_and(|result| result.disposition == "cancelled")
            };
            GroupStopBranch {
                leaf_continuation: branch.leaf_continuation.clone(),
                quiescent: branch.quiescent,
                stopping: pick(&|member| fired.contains(&member.activation)),
                cancelled: pick(&|member| cancelled(member)),
                unsettled: pick(&|member| member.result.is_none()),
                settled: pick(&|member| {
                    member.result.is_some()
                        && !cancelled(member)
                        && !fired.contains(&member.activation)
                }),
                result: branch
                    .cohorts
                    .iter()
                    .find(|cohort| cohort.stop.as_deref() == Some(spelled.as_str()))
                    .cloned(),
                stop,
            }
        })
        .collect();
    Ok(GroupStopExplanation {
        group_stop_schema: GROUP_STOP_EXPLANATION_SCHEMA,
        graph_instance: view.overlay.graph_instance.clone(),
        group: branches[0].stop.group.clone(),
        group_stop: spelled,
        branches,
    })
}

/// The text of `why group-stop`, derived from its answer.
#[must_use]
pub fn group_stop_text(answer: &GroupStopExplanation) -> String {
    let mut lines = vec![format!(
        "group stop {} of '{}' in graph instance {}",
        answer.group_stop, answer.group, answer.graph_instance
    )];
    for branch in &answer.branches {
        lines.push(format!(
            "branch {}: {}",
            branch.leaf_continuation,
            quiescence(branch.quiescent)
        ));
        lines.push(format!(
            "  group '{}' stopped at {}",
            branch.stop.group,
            place(&branch.stop.scope)
        ));
        for member in &branch.cancelled {
            lines.push(format!(
                "  cancelled {} ({} at {})",
                member.activation,
                member.name(),
                place(&member.scope)
            ));
        }
        // A stopping or settled member is shown by its result, a member
        // not yet settled by its frontier state.
        for (prefix, members, state) in [
            ("stopped by", &branch.stopping, false),
            ("unsettled", &branch.unsettled, true),
            ("settled", &branch.settled, false),
        ] {
            lines.extend(
                members
                    .iter()
                    .map(|member| member_line(prefix, member, state)),
            );
        }
        match &branch.result {
            Some(result) => lines.push(format!(
                "  led to GroupResult {} [{}]",
                result.result,
                result.outcomes.join(", ")
            )),
            None => lines.push("  no GroupResult yet".to_owned()),
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod position_tests {
    use super::*;

    #[test]
    fn an_absent_input_is_explained_as_absent_at_its_authored_source() {
        let authored = format!(
            "giwri_schema = \"{}\"\n\
             [ritual]\nname = 'r'\nentries = ['consume']\n\
             [ritual.summon.produce]\ncommand = ['true']\n\
             slots.result = {{ kind = 'file', path = '/out/result' }}\n\
             [ritual.summon.consume]\ncommand = ['true']\n\
             input = [{{ from = 'produce.result', target = '/in/result', access = 'read' }}]\n\
             outcomes.ok = {{ exit = 0 }}\n",
            giwri_grammar::SCHEMA_VERSION
        );
        let document: toml::Value = toml::from_str(&authored).expect("the Ritual TOML parses");
        let ritual = ConsumerRitual::from_authored(&document["ritual"], "ritual")
            .expect("the authored consumer shape parses");
        let input = OverlayInput {
            position: 0,
            kind: "absent".to_owned(),
            fact: None,
            resolution: None,
            guard: None,
            number: None,
            visit: None,
        };

        let position = position_of(&ritual, &Name::new("consume").unwrap(), &input);
        assert_eq!(position.source, "produce.result");
        assert_eq!(position.root, Some("absent"));
    }
}
