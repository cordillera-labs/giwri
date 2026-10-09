//! Stable human and machine-readable awaken result reports.

use super::BoundaryProgress;
use crate::exec_error::ExecError;
use giwri_domain::{ActivationId, WakingId};
use giwri_engine::{
    BranchRecovery, FrontierState, TerminalOccurrenceCategory, TerminalOccurrenceCause, Traversal,
};
use giwri_grammar::{Disposition, Name};
use giwri_protocol::EventEnvelope;
use giwri_sandbox::SandboxKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;

/// One Activation's outcome, as reported to `--json`/`--events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenVisit {
    pub summon: String,
    pub disposition: String,
    pub attempted: bool,
    /// The live reason a known-never-launched attempt gave, rendered for the
    /// operator. An annotation, not a recorded fact: the durable `WakingResult`
    /// carries the registered detail code, and this carries the prose the
    /// engine still held when the attempt was decided — a refused sandbox
    /// specification, an unstartable image, an undeliverable secret — which
    /// would otherwise be invisible until someone re-derived it. Absent for
    /// every attempt whose payload actually ran.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub diagnostic: Option<String>,
    /// How many destination paths an engine-side boundary crossing brought
    /// into existence. Absent for every ordinary command Activation, which
    /// creates nothing outside its own private view — so a reader never has to
    /// tell "created nothing" from "is not a boundary crossing".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub created: Option<usize>,
}

pub(super) fn disposition_keyword(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Resolved => "resolved",
        Disposition::ExecutionFailed => "execution_failed",
        Disposition::ContractFailed => "contract_failed",
        Disposition::InputConflicted => "input_conflicted",
        Disposition::Abandoned => "abandoned",
        Disposition::Skipped => "skipped",
        Disposition::PublishAmbiguous => "publish_ambiguous",
    }
}

/// The `--json`/`--events`-terminal payload of an `awaken` invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenPayload {
    pub entries: Vec<String>,
    pub sandbox: String,
    pub visits: Vec<AwakenVisit>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub outcome: Option<OutcomeReport>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub resume: Option<ResumeReport>,
}

/// The branch's authoritative terminal-leaf and open-frontier projection.
/// Counts are reconstructed from durable records, not inferred from the
/// number or order of Summon visits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutcomeReport {
    pub frontier: OutcomeFrontier,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cycles: Vec<CycleProgress>,
    pub successes: usize,
    pub failures: usize,
    /// Unresolved physical attempts whose current result is ambiguous.
    pub ambiguous: usize,
    pub pending: usize,
    pub exhausted: usize,
    pub blocked: usize,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub success_fraction: Option<String>,
    /// The success fraction over outcomes observed so far while the frontier
    /// remains open. This is provisional, not a terminal path reduction.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provisional_success_fraction: Option<String>,
}

/// The highest admitted visit and frozen budget for one recurrence scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleProgress {
    pub scope_continuation: String,
    pub entry: String,
    pub current_visit: u32,
    pub budget: u32,
}

/// Whether durable path accounting has closed, remains live, or has no
/// realized terminal path to account for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeFrontier {
    Open,
    Closed,
    Unfinished,
}

impl OutcomeReport {
    pub(crate) fn from_branch(branch: &BranchRecovery) -> Self {
        let (successes, failures, exhausted, blocked) = terminal_counts(branch);
        let pending = pending_paths(branch);
        let cycles = cycle_progress(branch);
        let ambiguous = ambiguous_pending_attempts(branch).len();
        let open = pending > 0;
        let total = successes + failures + ambiguous;
        let frontier = if open {
            OutcomeFrontier::Open
        } else if total == 0 {
            OutcomeFrontier::Unfinished
        } else {
            OutcomeFrontier::Closed
        };
        let success_fraction =
            (frontier == OutcomeFrontier::Closed).then(|| format!("{successes}/{total}"));
        let provisional_success_fraction = (frontier == OutcomeFrontier::Open && total > 0)
            .then(|| format!("{successes}/{total}"));

        Self {
            frontier,
            cycles,
            successes,
            failures,
            ambiguous,
            pending,
            exhausted,
            blocked,
            success_fraction,
            provisional_success_fraction,
        }
    }

    pub(crate) fn from_branches(branches: &[BranchRecovery]) -> Self {
        let mut terminal_occurrences = HashMap::new();
        let mut pending = HashSet::new();
        let mut ambiguous_attempts = HashSet::new();
        let mut cycles = BTreeMap::new();
        for branch in branches {
            for occurrence in branch.terminal_occurrences() {
                terminal_occurrences
                    .entry(occurrence.id())
                    .or_insert(occurrence.category());
            }
            pending.extend(pending_path_keys(branch));
            ambiguous_attempts.extend(ambiguous_pending_attempts(branch));
            for cycle in cycle_progress(branch) {
                merge_cycle_progress(&mut cycles, cycle);
            }
        }
        let successes = terminal_occurrences
            .values()
            .filter(|category| **category == TerminalOccurrenceCategory::Success)
            .count();
        let exhausted = terminal_occurrences
            .values()
            .filter(|category| **category == TerminalOccurrenceCategory::Exhausted)
            .count();
        let blocked = terminal_occurrences
            .values()
            .filter(|category| **category == TerminalOccurrenceCategory::Blocked)
            .count();
        let failures = terminal_occurrences.len().saturating_sub(successes);
        let ambiguous = ambiguous_attempts.len();
        let pending = pending.len();
        let total = successes + failures + ambiguous;
        let frontier = if pending > 0 {
            OutcomeFrontier::Open
        } else if total == 0 {
            OutcomeFrontier::Unfinished
        } else {
            OutcomeFrontier::Closed
        };
        Self {
            frontier,
            cycles: cycles.into_values().collect(),
            successes,
            failures,
            ambiguous,
            pending,
            exhausted,
            blocked,
            success_fraction: (frontier == OutcomeFrontier::Closed)
                .then(|| format!("{successes}/{total}")),
            provisional_success_fraction: (frontier == OutcomeFrontier::Open && total > 0)
                .then(|| format!("{successes}/{total}")),
        }
    }
}

fn merge_cycle_progress(
    cycles: &mut BTreeMap<(String, String), CycleProgress>,
    cycle: CycleProgress,
) {
    let key = (cycle.scope_continuation.clone(), cycle.entry.clone());
    cycles
        .entry(key)
        .and_modify(|progress| {
            if cycle.current_visit > progress.current_visit {
                *progress = cycle.clone();
            }
        })
        .or_insert(cycle);
}

/// The durable outcome of one `GraphInstance`, with leaf continuations retained
/// as separate branch projections.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphInstanceOutcomeReport {
    pub graph_instance: String,
    pub outcome: OutcomeReport,
    pub branches: Vec<LeafOutcomeReport>,
}

/// One selected leaf continuation and its independently reconstructed result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeafOutcomeReport {
    pub leaf_continuation: String,
    pub outcome: OutcomeReport,
}

fn cycle_progress(branch: &BranchRecovery) -> Vec<CycleProgress> {
    let mut cycles = std::collections::BTreeMap::new();
    for visit in branch.loop_visits() {
        let key = (
            visit.scope_continuation().to_string(),
            visit.cycle_entry().as_str().to_owned(),
        );
        cycles
            .entry(key)
            .and_modify(|progress: &mut CycleProgress| {
                if visit.ordinal() > progress.current_visit {
                    progress.current_visit = visit.ordinal();
                }
            })
            .or_insert_with(|| CycleProgress {
                scope_continuation: visit.scope_continuation().to_string(),
                entry: visit.cycle_entry().as_str().to_owned(),
                current_visit: visit.ordinal(),
                budget: visit.budget(),
            });
    }
    cycles.into_values().collect()
}

fn terminal_counts(branch: &BranchRecovery) -> (usize, usize, usize, usize) {
    let occurrences = branch.terminal_occurrences();
    let successes = occurrences
        .iter()
        .filter(|occurrence| occurrence.category() == TerminalOccurrenceCategory::Success)
        .count();
    let exhausted = occurrences
        .iter()
        .filter(|occurrence| occurrence.category() == TerminalOccurrenceCategory::Exhausted)
        .count();
    let blocked = occurrences
        .iter()
        .filter(|occurrence| occurrence.category() == TerminalOccurrenceCategory::Blocked)
        .count();
    (
        successes,
        occurrences.len().saturating_sub(successes),
        exhausted,
        blocked,
    )
}

fn pending_paths(branch: &BranchRecovery) -> usize {
    pending_path_keys(branch).len()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PendingPathKey {
    Obligation(giwri_domain::RecordId),
    Activation(ActivationId),
}

fn terminal_activation(cause: TerminalOccurrenceCause) -> Option<giwri_domain::RecordId> {
    match cause {
        TerminalOccurrenceCause::ResolvedActivation { activation, .. }
        | TerminalOccurrenceCause::FailedActivation { activation, .. } => Some(activation),
        TerminalOccurrenceCause::ExhaustedRoute { .. }
        | TerminalOccurrenceCause::ClosedRoute { .. }
        | TerminalOccurrenceCause::BlockedJoin { .. } => None,
    }
}

fn pending_path_keys(branch: &BranchRecovery) -> HashSet<PendingPathKey> {
    let occurrences = branch.terminal_occurrences();
    let closed_tokens: HashSet<_> = occurrences
        .iter()
        .map(|occurrence| occurrence.path().token())
        .collect();
    let terminal_activations: HashSet<_> = occurrences
        .iter()
        .filter_map(|occurrence| terminal_activation(occurrence.cause()))
        .collect();
    let terminalized_obligations: HashSet<_> = branch
        .activation_records()
        .iter()
        .filter(|activation| {
            branch
                .frontier()
                .of(activation.activation_id())
                .is_terminal()
                || activation_was_skipped(activation)
        })
        .flat_map(|activation| activation.obligations().iter().copied())
        .collect();
    let pending_obligations = branch
        .unclaimed_edge_obligations()
        .filter_map(|obligation| {
            pending_obligation_key(obligation, &closed_tokens, &terminalized_obligations)
        });

    let routed_sources: HashSet<_> = branch
        .route_decisions()
        .iter()
        .map(giwri_engine::RouteDecisionRecord::source_activation)
        .collect();
    let ambiguous_activations: HashSet<_> = branch
        .frontier()
        .activations()
        .iter()
        .filter(|activation| match activation.state() {
            FrontierState::Ambiguous(_) => true,
            FrontierState::TerminalWithoutValue { disposition } => {
                *disposition == Disposition::PublishAmbiguous
            }
            _ => false,
        })
        .map(giwri_engine::ActivationFrontier::activation)
        .collect();
    let pending_activations: Vec<_> = branch
        .activation_records()
        .iter()
        .filter(|activation| {
            !routed_sources.contains(&activation.activation_id())
                && !terminal_activations.contains(&activation.id())
                && !branch
                    .frontier()
                    .of(activation.activation_id())
                    .is_terminal()
                && !activation_was_skipped(activation)
                && !ambiguous_activations.contains(&activation.activation_id())
        })
        .map(|activation| PendingPathKey::Activation(activation.activation_id()))
        .collect();
    pending_obligations
        .chain(pending_activations)
        .chain(
            ambiguous_activations
                .iter()
                .copied()
                .map(PendingPathKey::Activation),
        )
        .collect()
}

fn pending_obligation_key(
    obligation: &giwri_engine::EdgeObligationRecord,
    closed_tokens: &HashSet<giwri_domain::RecordId>,
    terminalized_obligations: &HashSet<giwri_domain::RecordId>,
) -> Option<PendingPathKey> {
    (!closed_tokens.contains(&obligation.path_token())
        && !terminalized_obligations.contains(&obligation.id()))
    .then_some(PendingPathKey::Obligation(obligation.id()))
}

/// Ambiguity contributes one provisional observed outcome per physical
/// attempt, not per Activation. Sibling continuations can independently retry
/// the same unresolved Activation and leave distinct Waking identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum AmbiguousPhysicalAttempt {
    Waking(WakingId),
    Publish(ActivationId),
}

fn ambiguous_pending_attempts(branch: &BranchRecovery) -> HashSet<AmbiguousPhysicalAttempt> {
    branch
        .frontier()
        .activations()
        .iter()
        .filter_map(|activation| match activation.state() {
            FrontierState::Ambiguous(decision) => Some(AmbiguousPhysicalAttempt::Waking(
                decision.ambiguous().waking(),
            )),
            FrontierState::TerminalWithoutValue { disposition }
                if *disposition == Disposition::PublishAmbiguous =>
            {
                Some(AmbiguousPhysicalAttempt::Publish(activation.activation()))
            }
            _ => None,
        })
        .collect()
}

pub(super) fn outcome_report(branch: &BranchRecovery) -> OutcomeReport {
    OutcomeReport::from_branch(branch)
}

#[must_use]
pub(crate) fn render_graph_instance_outcome(answer: &GraphInstanceOutcomeReport) -> String {
    let mut lines = vec![format!(
        "graph instance {}: {}",
        answer.graph_instance,
        outcome_summary("ritual", &answer.outcome)
    )];
    for cycle in &answer.outcome.cycles {
        lines.push(format!(
            "  {} visit {}/{} (scope {})",
            cycle.entry, cycle.current_visit, cycle.budget, cycle.scope_continuation
        ));
    }
    for branch in &answer.branches {
        lines.push(format!(
            "  leaf {}: {}",
            branch.leaf_continuation,
            outcome_summary("branch", &branch.outcome)
        ));
    }
    lines.join("\n")
}

fn outcome_summary(subject: &str, outcome: &OutcomeReport) -> String {
    match outcome.frontier {
        OutcomeFrontier::Open => {
            let observed = outcome.successes + outcome.failures + outcome.ambiguous;
            if let Some(fraction) = &outcome.provisional_success_fraction {
                format!(
                    "open frontier; {} pending path(s); {} successes, {} failures, {} ambiguous among {} observed outcomes (provisional {fraction})",
                    outcome.pending,
                    outcome.successes,
                    outcome.failures,
                    outcome.ambiguous,
                    observed
                )
            } else {
                format!(
                    "open frontier; {} pending path(s); no observed outcomes",
                    outcome.pending
                )
            }
        }
        OutcomeFrontier::Unfinished => "unfinished; no terminal occurrences".to_owned(),
        OutcomeFrontier::Closed if outcome.successes == 0 => format!(
            "{subject} failed: 0 successes out of {} terminal occurrence(s) ({} failures, {} exhausted, {} blocked)",
            outcome.failures, outcome.failures, outcome.exhausted, outcome.blocked
        ),
        OutcomeFrontier::Closed if outcome.failures > 0 => format!(
            "{subject} partially succeeded: {} successes out of {} terminal occurrence(s) ({} failures, {} exhausted, {} blocked)",
            outcome.successes,
            outcome.successes + outcome.failures + outcome.ambiguous,
            outcome.failures,
            outcome.exhausted,
            outcome.blocked
        ),
        OutcomeFrontier::Closed => format!(
            "{subject} succeeded: {} successes out of {} terminal occurrence(s)",
            outcome.successes,
            outcome.successes + outcome.failures + outcome.ambiguous
        ),
    }
}

fn activation_was_skipped(activation: &giwri_engine::ActivationRecord) -> bool {
    match activation.origin() {
        giwri_engine::ActivationOrigin::Entry { selected, .. } => !selected,
        giwri_engine::ActivationOrigin::IncomingEdges(edges) => {
            edges.iter().any(|edge| !edge.activated())
        }
    }
}

/// The selected branch and child created by `resume`. `child` is absent only
/// when the branch had no resumable work, in which case no continuation is
/// admitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeReport {
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub child: Option<String>,
    pub no_work: bool,
}

pub(super) fn payload(
    entries: &[String],
    sandbox: SandboxKind,
    traversal: &Traversal,
    diagnostics: &BTreeMap<Name, String>,
    boundaries: &BTreeMap<Name, BoundaryProgress>,
) -> AwakenPayload {
    AwakenPayload {
        entries: entries.to_vec(),
        sandbox: sandbox.keyword().to_owned(),
        visits: traversal
            .visits()
            .iter()
            .map(|visit| AwakenVisit {
                summon: visit.summon().as_str().to_owned(),
                disposition: disposition_keyword(visit.disposition()).to_owned(),
                attempted: visit.attempted(),
                diagnostic: diagnostics.get(visit.summon()).cloned(),
                created: boundaries
                    .get(visit.summon())
                    .map(|progress| progress.created),
            })
            .collect(),
        outcome: None,
        resume: None,
    }
}

/// Whether every attempted Activation resolved. A visit the AND-join itself
/// skipped is not a failure; a visit that was attempted and did not resolve
/// is.
pub(super) fn is_sound(payload: &AwakenPayload) -> bool {
    if let Some(outcome) = &payload.outcome {
        return outcome.frontier == OutcomeFrontier::Closed && outcome.failures == 0;
    }
    payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .all(|visit| visit.disposition == "resolved")
}

pub(super) fn summary_line(payload: &AwakenPayload) -> String {
    if let Some(resume) = &payload.resume {
        if resume.no_work {
            return format!(
                "resume: no work remains in continuation {}; {}",
                resume.parent,
                summary_line_for_visits(payload)
            );
        }
        let child = resume
            .child
            .as_deref()
            .expect("a resumed traversal admits exactly one child continuation");
        return format!(
            "resumed {} as {}; {}",
            resume.parent,
            child,
            summary_line_for_visits(payload)
        );
    }
    summary_line_for_visits(payload)
}

// clone-accepted: The compact summary repeats terminal rendering from detailed reporting but adds aggregate counts and a different ambiguity explanation for operators.
pub(super) fn summary_line_for_visits(payload: &AwakenPayload) -> String {
    if let Some(outcome) = &payload.outcome {
        let mut summary = if outcome.frontier == OutcomeFrontier::Open {
            let observed = outcome.successes + outcome.failures + outcome.ambiguous;
            if let Some(fraction) = &outcome.provisional_success_fraction {
                format!(
                    "ritual still open: {} successes, {} failures, and {} ambiguous among {} observed outcomes; {} pending path(s) (provisional success fraction {fraction}, no final fraction)",
                    outcome.successes,
                    outcome.failures,
                    outcome.ambiguous,
                    observed,
                    outcome.pending
                )
            } else {
                format!(
                    "ritual still open: no observed outcomes; {} pending path(s) (no final fraction)",
                    outcome.pending
                )
            }
        } else if outcome.frontier == OutcomeFrontier::Unfinished {
            "ritual unfinished: no terminal occurrence and no pending path recorded".to_owned()
        } else if outcome.successes == 0 {
            let total = outcome.successes + outcome.failures + outcome.ambiguous;
            format!(
                "ritual failed: 0/{total} terminal occurrences succeeded ({} failures; {} exhausted, {} blocked)",
                outcome.failures, outcome.exhausted, outcome.blocked
            )
        } else {
            let total = outcome.successes + outcome.failures + outcome.ambiguous;
            let state = if outcome.failures == 0 {
                "ritual succeeded"
            } else {
                "ritual partially succeeded"
            };
            format!(
                "{state}: {} successes out of {total} terminal occurrences ({} failures; {} exhausted, {} blocked)",
                outcome.successes, outcome.failures, outcome.exhausted, outcome.blocked
            )
        };
        if outcome.frontier == OutcomeFrontier::Open || outcome.failures > 0 {
            let details = terminal_visit_details(payload);
            if !details.is_empty() {
                summary.push_str("; not resolved: ");
                summary.push_str(&details.join(", "));
            }
        }
        if !outcome.cycles.is_empty() {
            let visits = outcome
                .cycles
                .iter()
                .map(|cycle| {
                    format!(
                        "{} visit {}/{}",
                        cycle.entry, cycle.current_visit, cycle.budget
                    )
                })
                .collect::<Vec<_>>();
            summary.push_str("; ");
            summary.push_str(&visits.join(", "));
        }
        return summary;
    }
    let attempted = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted)
        .count();
    let resolved = payload
        .visits
        .iter()
        .filter(|visit| visit.attempted && visit.disposition == "resolved")
        .count();
    if is_sound(payload) {
        format!("awakened: {resolved}/{attempted} summon(s) resolved")
    } else {
        let failing: Vec<String> = payload
            .visits
            .iter()
            .filter(|visit| visit.attempted && visit.disposition != "resolved")
            .map(|visit| {
                let mut rendered = match &visit.diagnostic {
                    Some(diagnostic) => {
                        format!("{} ({}: {diagnostic})", visit.summon, visit.disposition)
                    }
                    None => format!("{} ({})", visit.summon, visit.disposition),
                };
                // An ambiguous Publish is the one disposition whose meaning an
                // operator cannot act on without being told what it implies:
                // the destination moved, and nothing may replay it.
                if visit.disposition == disposition_keyword(Disposition::PublishAmbiguous) {
                    rendered.push_str(
                        " [the destination may have changed; no automatic replay — route \
                         diagnosis, Capture, notification, or review]",
                    );
                }
                rendered
            })
            .collect();
        format!(
            "awakened: {resolved}/{attempted} summon(s) resolved; not resolved: {}",
            failing.join(", ")
        )
    }
}

// clone-accepted: Structured terminal details retain their own rendering and Publish ambiguity advisory so callers do not depend on parsing the human summary string.
fn terminal_visit_details(payload: &AwakenPayload) -> Vec<String> {
    payload
        .visits
        .iter()
        .filter(|visit| visit.attempted && visit.disposition != "resolved")
        .map(|visit| {
            let mut rendered = match &visit.diagnostic {
                Some(diagnostic) => {
                    format!("{} ({}: {diagnostic})", visit.summon, visit.disposition)
                }
                None => format!("{} ({})", visit.summon, visit.disposition),
            };
            if visit.disposition == disposition_keyword(Disposition::PublishAmbiguous) {
                rendered.push_str(
                    " [the destination may have changed; no automatic replay — route diagnosis, Capture, notification, or review]",
                );
            }
            rendered
        })
        .collect()
}

/// One authoritative fact this decider reports, before it becomes an
/// [`EventEnvelope`] line.
pub(super) struct EventFact {
    pub(super) kind: &'static str,
    pub(super) summon: String,
    pub(super) activation: ActivationId,
    pub(super) disposition: Disposition,
    /// The attempt this fact reports, absent when the Activation was
    /// terminalized before any Waking existed (an input conflict, or a skip).
    ///
    /// A conservative, additive anchor rather than a duplication of `why
    /// waking`'s whole rendering into every NDJSON line: the full Runtime
    /// realization, payload-secret status, and weak-enforcement warning for
    /// this attempt are one `giwri why waking <id>` call away.
    pub(super) waking: Option<giwri_domain::WakingId>,
    /// What a boundary Activation did at the mutable filesystem. Absent for
    /// every ordinary Waking terminal and every skip.
    pub(super) boundary: Option<BoundaryProgress>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct EventDetail {
    pub(super) summon: String,
    pub(super) activation: String,
    pub(super) disposition: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) waking: Option<String>,
    /// How many destination paths a boundary Publish brought into existence.
    /// Absent for every fact that is not a boundary terminal, so the lines the
    /// stream already emitted are byte-identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<usize>,
    /// Whether the destination may now differ from both its prior state and
    /// the complete intended state. Carried rather than derived, so a consumer
    /// never has to know which disposition keyword means that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ambiguous: Option<bool>,
}

/// Writes one event line, whose failure is the caller's to report: the
/// `--events` stream is a machine contract, and a consumer must be able to
/// distinguish a complete stream from one truncated by a broken pipe.
pub(super) fn write_event(out: &mut dyn Write, fact: &EventFact) -> Result<(), ExecError> {
    let detail = EventDetail {
        summon: fact.summon.clone(),
        activation: fact.activation.to_string(),
        disposition: disposition_keyword(fact.disposition).to_owned(),
        waking: fact.waking.map(|waking| waking.to_string()),
        created: fact.boundary.map(|progress| progress.created),
        ambiguous: fact.boundary.map(|progress| progress.ambiguous),
    };
    let envelope = EventEnvelope::new(fact.kind, detail);
    let rendered = serde_json::to_string(&envelope).expect("an event envelope always serializes");
    writeln!(out, "{rendered}").map_err(|error| {
        ExecError::new(
            "--events",
            crate::exec_error::ExecErrorKind::EventStream(error.to_string()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{
        AmbiguousPhysicalAttempt, AwakenPayload, AwakenVisit, CycleProgress,
        GraphInstanceOutcomeReport, LeafOutcomeReport, OutcomeFrontier, OutcomeReport,
        PendingPathKey, TerminalOccurrenceCause, is_sound, merge_cycle_progress, outcome_summary,
        pending_obligation_key, render_graph_instance_outcome, summary_line,
        summary_line_for_visits, terminal_activation,
    };
    use giwri_domain::{RecordId, RecordKind, WakingId};
    use giwri_engine::{EdgeObligationOrigin, EdgeObligationRecord, ExecutionContinuationRecord};
    use giwri_grammar::Name;
    use std::collections::{BTreeMap, HashSet};
    use std::fs;
    use std::sync::Arc;
    use tempfile::TempDir;

    fn outcome(
        frontier: OutcomeFrontier,
        successes: usize,
        failures: usize,
        ambiguous: usize,
        pending: usize,
        success_fraction: Option<&str>,
        provisional_success_fraction: Option<&str>,
    ) -> OutcomeReport {
        OutcomeReport {
            frontier,
            cycles: Vec::new(),
            successes,
            failures,
            ambiguous,
            pending,
            exhausted: 0,
            blocked: 0,
            success_fraction: success_fraction.map(str::to_owned),
            provisional_success_fraction: provisional_success_fraction.map(str::to_owned),
        }
    }

    #[test]
    fn outcome_summaries_distinguish_every_frontier_and_terminal_result() {
        let open = outcome(OutcomeFrontier::Open, 1, 0, 1, 2, None, Some("1/2"));
        assert!(outcome_summary("ritual", &open).contains("1 successes, 0 failures, 1 ambiguous"));
        assert!(outcome_summary("ritual", &open).contains("provisional 1/2"));

        let open_without_observations = outcome(OutcomeFrontier::Open, 0, 0, 0, 1, None, None);
        assert!(
            outcome_summary("ritual", &open_without_observations).contains("no observed outcomes")
        );

        let unfinished = outcome(OutcomeFrontier::Unfinished, 0, 0, 0, 0, None, None);
        assert_eq!(
            outcome_summary("ritual", &unfinished),
            "unfinished; no terminal occurrences"
        );

        let failed = outcome(OutcomeFrontier::Closed, 0, 2, 0, 0, Some("0/2"), None);
        assert!(outcome_summary("ritual", &failed).contains("ritual failed: 0 successes out of 2"));

        let partial = outcome(OutcomeFrontier::Closed, 1, 1, 0, 0, Some("1/2"), None);
        assert!(
            outcome_summary("branch", &partial)
                .contains("branch partially succeeded: 1 successes out of 2")
        );

        let succeeded = outcome(OutcomeFrontier::Closed, 2, 0, 0, 0, Some("2/2"), None);
        assert!(
            outcome_summary("ritual", &succeeded)
                .contains("ritual succeeded: 2 successes out of 2")
        );
    }

    #[test]
    fn legacy_visit_summary_handles_success_diagnostics_and_ambiguous_publish() {
        let resolved = AwakenPayload {
            entries: vec!["build".to_owned()],
            sandbox: "linux".to_owned(),
            visits: vec![AwakenVisit {
                summon: "build".to_owned(),
                disposition: "resolved".to_owned(),
                attempted: true,
                diagnostic: None,
                created: None,
            }],
            outcome: None,
            resume: None,
        };
        assert!(is_sound(&resolved));
        assert_eq!(summary_line(&resolved), "awakened: 1/1 summon(s) resolved");

        let not_resolved = AwakenPayload {
            visits: vec![
                AwakenVisit {
                    summon: "prepare".to_owned(),
                    disposition: "execution_failed".to_owned(),
                    attempted: true,
                    diagnostic: Some("sandbox unavailable".to_owned()),
                    created: None,
                },
                AwakenVisit {
                    summon: "publish".to_owned(),
                    disposition: "publish_ambiguous".to_owned(),
                    attempted: true,
                    diagnostic: None,
                    created: Some(1),
                },
                AwakenVisit {
                    summon: "join".to_owned(),
                    disposition: "skipped".to_owned(),
                    attempted: false,
                    diagnostic: None,
                    created: None,
                },
            ],
            ..resolved
        };
        assert!(!is_sound(&not_resolved));
        let summary = summary_line(&not_resolved);
        assert!(summary.contains("prepare (execution_failed: sandbox unavailable)"));
        assert!(summary.contains("publish (publish_ambiguous)"));
        assert!(summary.contains("no automatic replay"));
        assert!(!summary.contains("join (skipped)"));
    }

    #[test]
    fn open_summary_without_terminal_observations_names_the_pending_path_count() {
        let payload = AwakenPayload {
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            outcome: Some(outcome(OutcomeFrontier::Open, 0, 0, 0, 2, None, None)),
            resume: None,
        };
        assert_eq!(
            summary_line_for_visits(&payload),
            "ritual still open: no observed outcomes; 2 pending path(s) (no final fraction)"
        );
    }

    #[test]
    fn empty_branch_aggregate_is_unfinished_and_has_a_human_summary() {
        let report = OutcomeReport::from_branches(&[]);
        assert_eq!(report.frontier, OutcomeFrontier::Unfinished);
        assert_eq!(report.successes, 0);
        assert_eq!(report.failures, 0);
        assert_eq!(report.success_fraction, None);

        let payload = AwakenPayload {
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            outcome: Some(report),
            resume: None,
        };
        assert_eq!(
            summary_line_for_visits(&payload),
            "ritual unfinished: no terminal occurrence and no pending path recorded"
        );
    }

    #[test]
    fn unresolved_physical_attempts_are_counted_by_waking_identity() {
        let first = AmbiguousPhysicalAttempt::Waking(WakingId::generate());
        let retry = AmbiguousPhysicalAttempt::Waking(WakingId::generate());
        let shared_history = HashSet::from([first, first]);
        let distinct_sibling_retries = HashSet::from([first, retry]);

        assert_eq!(shared_history.len(), 1);
        assert_eq!(distinct_sibling_retries.len(), 2);
    }

    #[test]
    fn graph_instance_renderer_includes_cycle_progress_and_each_leaf() {
        let mut aggregate = outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None);
        aggregate.cycles.push(CycleProgress {
            scope_continuation: "scope".to_owned(),
            entry: "review".to_owned(),
            current_visit: 2,
            budget: 3,
        });
        let answer = GraphInstanceOutcomeReport {
            graph_instance: "graph".to_owned(),
            outcome: aggregate,
            branches: vec![LeafOutcomeReport {
                leaf_continuation: "leaf".to_owned(),
                outcome: outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None),
            }],
        };

        let rendered = render_graph_instance_outcome(&answer);
        assert!(rendered.contains("graph instance graph: ritual succeeded: 1 successes out of 1"));
        assert!(rendered.contains("review visit 2/3 (scope scope)"));
        assert!(rendered.contains("leaf leaf: branch succeeded: 1 successes out of 1"));
    }

    #[test]
    fn aggregate_cycle_progress_keeps_the_highest_visit_independent_of_arrival_order() {
        let mut cycles = BTreeMap::new();
        merge_cycle_progress(
            &mut cycles,
            CycleProgress {
                scope_continuation: "scope".to_owned(),
                entry: "review".to_owned(),
                current_visit: 3,
                budget: 5,
            },
        );
        merge_cycle_progress(
            &mut cycles,
            CycleProgress {
                scope_continuation: "scope".to_owned(),
                entry: "review".to_owned(),
                current_visit: 2,
                budget: 5,
            },
        );
        assert_eq!(cycles.values().next().unwrap().current_visit, 3);

        merge_cycle_progress(
            &mut cycles,
            CycleProgress {
                scope_continuation: "scope".to_owned(),
                entry: "review".to_owned(),
                current_visit: 4,
                budget: 5,
            },
        );
        assert_eq!(cycles.values().next().unwrap().current_visit, 4);
        assert_eq!(cycles.values().next().unwrap().budget, 5);
    }

    #[test]
    fn pending_obligations_close_when_their_path_or_activation_is_terminalized() {
        let continuation = ExecutionContinuationRecord::root(
            RecordId::generate(RecordKind::ExecutionContinuation),
            RecordId::generate(RecordKind::GraphInstance),
        )
        .unwrap();
        let invocation_values = RecordId::generate(RecordKind::InvocationValues);
        let obligation = EdgeObligationRecord::new(
            RecordId::generate(RecordKind::EdgeObligation),
            &continuation,
            EdgeObligationOrigin::InitialEntry { invocation_values },
            None,
            Name::new("start").unwrap(),
            None,
            None,
            Vec::new(),
        )
        .unwrap();

        assert_eq!(
            pending_obligation_key(&obligation, &HashSet::new(), &HashSet::new()),
            Some(PendingPathKey::Obligation(obligation.id()))
        );
        assert_eq!(
            pending_obligation_key(
                &obligation,
                &HashSet::from([obligation.path_token()]),
                &HashSet::new()
            ),
            None
        );
        assert_eq!(
            pending_obligation_key(
                &obligation,
                &HashSet::new(),
                &HashSet::from([obligation.id()])
            ),
            None
        );
    }

    #[test]
    fn terminal_occurrence_causes_close_only_their_own_activation_paths() {
        let activation = RecordId::generate(RecordKind::Activation);

        assert_eq!(
            terminal_activation(TerminalOccurrenceCause::ResolvedActivation {
                activation,
                resolution: RecordId::generate(RecordKind::ActivationResolution),
            }),
            Some(activation)
        );
        assert_eq!(
            terminal_activation(TerminalOccurrenceCause::FailedActivation {
                activation,
                disposition: RecordId::generate(RecordKind::TerminalDisposition),
            }),
            Some(activation)
        );
        assert_eq!(
            terminal_activation(TerminalOccurrenceCause::ExhaustedRoute {
                decision: RecordId::generate(RecordKind::RouteDecision),
            }),
            None
        );
        assert_eq!(
            terminal_activation(TerminalOccurrenceCause::ClosedRoute {
                decision: RecordId::generate(RecordKind::RouteDecision),
            }),
            None
        );
        assert_eq!(
            terminal_activation(TerminalOccurrenceCause::BlockedJoin {
                decision: RecordId::generate(RecordKind::JoinDecision),
                blocked_path: RecordId::generate(RecordKind::EdgeObligation),
            }),
            None
        );
    }

    #[test]
    fn branch_outcome_counts_pending_activation_records() {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"coverage\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
        )
        .unwrap();
        let ritual = root.path().join("ritual.toml");
        fs::write(
            &ritual,
            concat!(
                "giwri_schema = \"0.5.1\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\n",
                "default-runtime = \"local\"\nname = \"coverage\"\nentries = [\"build\"]\n\n",
                "[ritual.summon.build]\ncommand = [\"true\"]\n",
            ),
        )
        .unwrap();
        let (payload, sound) =
            crate::awaken_command::run(root.path(), &ritual, &[], true, &[], None, &mut Vec::new())
                .unwrap();
        assert!(sound, "{payload:?}");

        let objects = giwri_store::LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(giwri_store::ContentStore::new(objects));
        let registry =
            giwri_store::DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let roots = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        let root_continuation = roots
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the invocation admitted one root continuation");
        let id = giwri_domain::ExecutionContinuationId::from_uuid(root_continuation.id().as_uuid())
            .unwrap();
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            id,
            &giwri_store::Promised::nothing(),
        )
        .unwrap();
        assert!(!branch.activation_records().is_empty());

        let report = OutcomeReport::from_branch(&branch);

        assert_eq!(report.successes, 1);
        assert_eq!(report.pending, 0);
    }

    #[test]
    fn graph_instance_outcome_merges_cycle_progress_from_its_leaf_branches() {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"coverage\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
        )
        .unwrap();
        let ritual = root.path().join("ritual.toml");
        fs::write(
            &ritual,
            concat!(
                "giwri_schema = \"0.5.1\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\ndefault-runtime = \"local\"\n",
                "name = \"coverage-cycle\"\nentries = [\"iterate\"]\n\n",
                "[ritual.argument.rounds]\nkind = \"json\"\n",
                "shape = { type = \"integer\", min = 1, max = 2 }\ndefault = 2\n\n",
                "[ritual.summon.iterate]\ncommand = [\"true\"]\n",
                "max_visits = { from = \"invocation.rounds\" }\n",
                "policy.resolved = [\"finish\", \"iterate\"]\n\n",
                "[ritual.summon.finish]\ncommand = [\"true\"]\n",
            ),
        )
        .unwrap();
        let (payload, _) =
            crate::awaken_command::run(root.path(), &ritual, &[], true, &[], None, &mut Vec::new())
                .unwrap();
        let objects = giwri_store::LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(giwri_store::ContentStore::new(objects));
        let registry =
            giwri_store::DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let continuations = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        let root_continuation = continuations
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .unwrap();
        let continuation =
            giwri_domain::ExecutionContinuationId::from_uuid(root_continuation.id().as_uuid())
                .unwrap();
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            continuation,
            &giwri_store::Promised::nothing(),
        )
        .unwrap();

        let report = OutcomeReport::from_branches(&[branch.clone(), branch]);

        assert_eq!(report.frontier, OutcomeFrontier::Closed);
        assert_eq!(report.cycles.len(), 1);
        assert_eq!(report.cycles[0].entry, "iterate");
        assert_eq!(report.cycles[0].current_visit, 2);
        assert_eq!(report.cycles[0].budget, 2);
        assert_eq!(report.successes, payload.outcome.unwrap().successes);
    }

    #[test]
    fn branch_outcome_closes_a_blocked_join_obligation() {
        let root = TempDir::new().unwrap();
        fs::write(
            root.path().join("giwri.toml"),
            "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"coverage\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
        )
        .unwrap();
        let ritual = root.path().join("ritual.toml");
        fs::write(
            &ritual,
            concat!(
                "giwri_schema = \"0.5.1\"\n\n",
                "[ritual]\nruntime.local.capabilities = []\n",
                "default-runtime = \"local\"\nname = \"coverage\"\nentries = [\"fork\"]\n\n",
                "[ritual.summon.fork]\ncommand = [\"true\"]\n",
                "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
                "[ritual.summon.left]\ncommand = [\"false\"]\nafter = [\"fork\"]\n\n",
                "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
                "[ritual.summon.join]\ncommand = [\"true\"]\nafter = [\"left\", \"right\"]\n",
            ),
        )
        .unwrap();
        let (payload, sound) =
            crate::awaken_command::run(root.path(), &ritual, &[], true, &[], None, &mut Vec::new())
                .unwrap();
        assert!(
            !sound,
            "the failed fork branch makes the ritual fail: {payload:?}"
        );

        let objects = giwri_store::LocalObjectStore::create(root.path()).unwrap();
        let content = Arc::new(giwri_store::ContentStore::new(objects));
        let registry =
            giwri_store::DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
        let roots = giwri_engine::recorded_family(
            content.as_ref(),
            &registry,
            RecordKind::ExecutionContinuation,
            ExecutionContinuationRecord::decode,
        )
        .unwrap();
        let root_continuation = roots
            .into_iter()
            .find(|continuation| continuation.parent().is_none())
            .expect("the invocation admitted one root continuation");
        let id = giwri_domain::ExecutionContinuationId::from_uuid(root_continuation.id().as_uuid())
            .unwrap();
        let branch = giwri_engine::reconstruct_branch(
            content.as_ref(),
            &registry,
            id,
            &giwri_store::Promised::nothing(),
        )
        .unwrap();
        let report = OutcomeReport::from_branch(&branch);

        assert_eq!(report.frontier, OutcomeFrontier::Closed);
        assert_eq!(report.pending, 0);
        assert_eq!(report.blocked, 1);
    }

    #[test]
    fn branch_outcome_counts_a_durable_unclaimed_route_obligation() {
        let mut reported = false;
        for nth in 1..100 {
            let root = TempDir::new().unwrap();
            fs::write(
                root.path().join("giwri.toml"),
                "giwri_schema = \"0.5.1\"\n\n[project]\nid = \"01920000-0000-7000-8000-000000000001\"\nname = \"coverage\"\n[capture]\ninclude = [\"ritual.toml\"]\n",
            )
            .unwrap();
            let ritual = root.path().join("ritual.toml");
            fs::write(
                &ritual,
                concat!(
                    "giwri_schema = \"0.5.1\"\n\n",
                    "[ritual]\nruntime.local.capabilities = []\n",
                    "default-runtime = \"local\"\nname = \"coverage\"\nentries = [\"fork\"]\n\n",
                    "[ritual.summon.fork]\ncommand = [\"true\"]\n",
                    "route = [{ when = \"otherwise\", to = [\"left\", \"right\"] }]\n\n",
                    "[ritual.summon.left]\ncommand = [\"true\"]\nafter = [\"fork\"]\n\n",
                    "[ritual.summon.right]\ncommand = [\"true\"]\nafter = [\"fork\"]\n",
                ),
            )
            .unwrap();
            let anchor = giwri_engine::ProjectAnchor::open(root.path()).unwrap();
            let observer = Arc::new(crate::awaken_command::tests::StopAtNthTransaction::new(
                giwri_store::RegistryFailPoint::BeforeTransaction,
                nth,
            ));
            let _ = crate::awaken_command::run_observed(
                &anchor,
                &ritual,
                &[],
                true,
                &[],
                None,
                giwri_store::DurabilityObservation::by(observer),
                &std::env::temp_dir(),
                &mut Vec::new(),
            );

            let objects = giwri_store::LocalObjectStore::create(root.path()).unwrap();
            let content = Arc::new(giwri_store::ContentStore::new(objects));
            let registry =
                giwri_store::DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
            let continuations = giwri_engine::recorded_family(
                content.as_ref(),
                &registry,
                RecordKind::ExecutionContinuation,
                ExecutionContinuationRecord::decode,
            )
            .unwrap();
            let Some(continuation) = continuations
                .into_iter()
                .find(|continuation| continuation.parent().is_none())
            else {
                continue;
            };
            let id = giwri_domain::ExecutionContinuationId::from_uuid(continuation.id().as_uuid())
                .unwrap();
            let branch = giwri_engine::reconstruct_branch(
                content.as_ref(),
                &registry,
                id,
                &giwri_store::Promised::nothing(),
            )
            .unwrap();
            if branch.unclaimed_edge_obligations().next().is_none() {
                continue;
            }

            let report = OutcomeReport::from_branch(&branch);
            assert_eq!(report.frontier, OutcomeFrontier::Open);
            assert!(report.pending > 0);
            reported = true;
            break;
        }

        assert!(
            reported,
            "one injected registry stop follows route admission but precedes target activation"
        );
    }
}
