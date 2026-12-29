//! Stable human and machine-readable awaken result reports.

use giwri_grammar::Disposition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One Activation's outcome, as reported to `--json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenVisit {
    pub summon: String,
    /// The mapped key of the member of an expansion this Activation ran.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub member: Option<String>,
    pub disposition: String,
    pub attempted: bool,
    /// The live reason for an end the engine brought about itself, rendered for
    /// the operator: an attempt known never to have launched, or a payload the
    /// scratch watchdog stopped. An annotation, not a recorded fact: the durable `WakingResult`
    /// carries the registered detail code, and this carries the prose the
    /// engine still held when the attempt was decided — a refused sandbox
    /// specification, an unstartable image, an undeliverable secret — which
    /// would otherwise be invisible until someone re-derived it. Absent for
    /// every attempt whose payload ran and was left to end itself. A retried
    /// attempt's reason is kept, after `try <n>: `, however the last one ends.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub diagnostic: Option<String>,
    /// How many destination paths an engine-side boundary crossing brought
    /// into existence. Absent for every ordinary command Activation, which
    /// creates nothing outside its own private view — so a reader never has to
    /// tell "created nothing" from "is not a boundary crossing".
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub created: Option<usize>,
    /// One diagnostic line per cache binding that did not publish — a
    /// discard, a miss, or the empty fallback the Waking ran against instead.
    /// Each is what the attempt's `WakingResult` records of it; the cache's
    /// contents are tool-owned and never enter history. A retried attempt's line
    /// follows `try <n>: `. Absent for a visit whose
    /// caches all published, or that bound none.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub caches: Vec<String>,
}

impl AwakenVisit {
    /// The Summon, and which member of its expansion this was.
    fn name(&self) -> String {
        self.member.as_ref().map_or_else(
            || self.summon.clone(),
            |member| giwri_protocol::mapped_name(&self.summon, member),
        )
    }
}

pub(super) fn disposition_keyword(disposition: Disposition) -> &'static str {
    match disposition {
        Disposition::Resolved => "resolved",
        Disposition::ExecutionFailed => "execution_failed",
        Disposition::ContractFailed => "contract_failed",
        Disposition::Abandoned => "abandoned",
        Disposition::Cancelled => "cancelled",
        Disposition::PublishAmbiguous => "publish_ambiguous",
        Disposition::PublishConflict => "publish_conflict",
    }
}

/// The `--json` payload of an `invoke` or `resume` invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AwakenPayload {
    /// The `GraphInstance` this run admitted, or, for a resume, the one it
    /// continues, typed `graph_instance:<uuid>` exactly as `report` prints it.
    pub graph_instance: String,
    pub entries: Vec<String>,
    pub sandbox: String,
    pub visits: Vec<AwakenVisit>,
    /// Project-local scratch paths retained by an explicit invoke debug option.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_scratch: Vec<String>,
    pub outcome: OutcomeReport,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub resume: Option<ResumeReport>,
}

/// The branch's derived leaves and live claimants (plan §6). Counts are
/// derived from durable records, not inferred from the number or order of
/// Summon visits.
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
    /// Whether the branch is quiescent: no claimant active, admissible or
    /// waiting (a held one does not prevent it). Its leaves are complete
    /// only then.
    pub quiescent: bool,
    /// The branch's terminal leaves (plan §6), each a settled fact nothing
    /// claims or ever can: all of them once quiescent, before that only
    /// those no continuation can change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaves: Vec<LeafReport>,
    /// A branch that is not quiescent: every other settled fact nothing has
    /// claimed so far. None is a leaf yet, and none is counted among the
    /// successes or failures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unclaimed: Vec<UnclaimedReport>,
    /// The branch's potential claimants not yet settled, each with its live
    /// class and, unless active or held, why each of its alternatives does
    /// not admit it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claimants: Vec<ClaimantReport>,
}

/// A branch's leaf, claimant and miss: the runtime overlay's shapes (plan
/// §7.4), defined once in `giwri-protocol`.
pub use giwri_protocol::{
    OverlayClaimant as ClaimantReport, OverlayLeaf as LeafReport, OverlayMiss as ClaimantMiss,
    OverlayUnclaimed as UnclaimedReport,
};

/// The highest admitted visit and frozen budget for one recurrence scope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleProgress {
    pub scope_continuation: String,
    pub entry: String,
    pub current_visit: u32,
    pub budget: u32,
}

/// Whether the branch's leaves are complete, claimants remain live, or it
/// has no leaf and no live claimant at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeFrontier {
    Open,
    Closed,
    Unfinished,
}

impl OutcomeReport {
    /// A branch's report, from its derived frontier (plan §6): only leaves
    /// are counted, a held claimant is an ambiguous outcome, and every
    /// claimant not closed is pending.
    pub(crate) fn of_consumer(
        cycles: Vec<CycleProgress>,
        quiescent: bool,
        leaves: Vec<LeafReport>,
        unclaimed: Vec<UnclaimedReport>,
        claimants: Vec<ClaimantReport>,
    ) -> Self {
        let class = |name: &str| leaves.iter().filter(|leaf| leaf.class == name).count();
        let successes = class("success");
        let failures = leaves.len() - successes;
        let ambiguous = claimants
            .iter()
            .filter(|claimant| claimant.class == "held")
            .count();
        let pending = claimants
            .iter()
            .filter(|claimant| claimant.class != "closed")
            .count();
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
            cycles,
            successes,
            failures,
            ambiguous,
            pending,
            exhausted: class("exhausted"),
            blocked: class("blocked"),
            success_fraction: (frontier == OutcomeFrontier::Closed)
                .then(|| format!("{successes}/{total}")),
            provisional_success_fraction: (frontier == OutcomeFrontier::Open && total > 0)
                .then(|| format!("{successes}/{total}")),
            quiescent,
            leaves,
            unclaimed,
            claimants,
        }
    }

    /// The instance-level report of leaf branches: their
    /// leaves, unclaimed facts and claimants united, a fact shared by
    /// sibling lineages counted once; quiescent when every branch is.
    pub(crate) fn of_consumer_branches(branches: &[Self]) -> Self {
        let mut cycles = BTreeMap::new();
        let mut quiescent = true;
        let mut leaves = Vec::new();
        let mut unclaimed = Vec::new();
        let mut claimants = Vec::new();
        for branch in branches {
            for cycle in &branch.cycles {
                merge_cycle_progress(&mut cycles, cycle.clone());
            }
            quiescent &= branch.quiescent;
            for leaf in &branch.leaves {
                if !leaves.contains(leaf) {
                    leaves.push(leaf.clone());
                }
            }
            for fact in &branch.unclaimed {
                if !unclaimed.contains(fact) {
                    unclaimed.push(fact.clone());
                }
            }
            for claimant in &branch.claimants {
                if !claimants.contains(claimant) {
                    claimants.push(claimant.clone());
                }
            }
        }
        Self::of_consumer(
            cycles.into_values().collect(),
            quiescent,
            leaves,
            unclaimed,
            claimants,
        )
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
    /// Each attempted Activation that left a cache unpublished.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unpublished_caches: Vec<UnpublishedCacheReport>,
}

/// The caches one Activation's attempts bound and did not publish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnpublishedCacheReport {
    /// The `Activation` record.
    pub activation: String,
    pub summon: String,
    /// The mapped key of the member of an expansion this Activation ran.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub member: Option<String>,
    /// One line per cache and attempt, spelled as `invoke` spells it.
    pub caches: Vec<String>,
}

/// The highest recorded visit of each loop, from its `LoopVisit` records.
pub(super) fn cycle_progress<'v>(
    visits: impl IntoIterator<Item = &'v giwri_engine::LoopVisitRecord>,
) -> Vec<CycleProgress> {
    let mut cycles = std::collections::BTreeMap::new();
    for visit in visits {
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
        render_consumer_frontier(&branch.outcome, &mut lines);
    }
    lines.join("\n")
}

/// A visit path as text, naming the root.
fn scope_or_root(scope: &str) -> &str {
    if scope.is_empty() { "root" } else { scope }
}

/// A branch's leaves, unclaimed facts and claimants (plan §6), one line
/// each, every miss beneath its claimant.
fn render_consumer_frontier(outcome: &OutcomeReport, lines: &mut Vec<String>) {
    for leaf in &outcome.leaves {
        let mut line = format!(
            "    {} leaf '{}' at {}: {}",
            leaf.class,
            leaf.node,
            scope_or_root(&leaf.scope),
            leaf.fact
        );
        if let Some(claimant) = &leaf.stranded_by {
            let _ = write!(line, " (stranded: '{claimant}' became impossible)");
        }
        for gap in &leaf.unsatisfied {
            let _ = write!(line, " (unsatisfied {gap})");
        }
        lines.push(line);
    }
    for fact in &outcome.unclaimed {
        lines.push(format!(
            "    unclaimed '{}' at {}: {}",
            fact.node,
            scope_or_root(&fact.scope),
            fact.fact
        ));
    }
    if !outcome.quiescent {
        lines.push(format!(
            "    not quiescent: {} settled fact(s) unclaimed so far, not yet leaves",
            outcome.unclaimed.len()
        ));
    }
    for claimant in &outcome.claimants {
        let mut line = format!(
            "    {} claimant '{}' ({}) at {}",
            claimant.class,
            claimant.summon,
            claimant.kind,
            scope_or_root(&claimant.scope)
        );
        if let Some(activation) = &claimant.activation {
            let _ = write!(line, ": {activation}");
        }
        lines.push(line);
        for miss in &claimant.misses {
            lines.push(format!(
                "      alternative {}: {}",
                miss.alternative, miss.statement
            ));
        }
    }
}

/// How many leaves `count` is.
fn leaves(count: usize) -> String {
    if count == 1 {
        "1 leaf".to_owned()
    } else {
        format!("{count} leaves")
    }
}

fn outcome_summary(subject: &str, outcome: &OutcomeReport) -> String {
    match outcome.frontier {
        OutcomeFrontier::Open => {
            let observed = outcome.successes + outcome.failures + outcome.ambiguous;
            if let Some(fraction) = &outcome.provisional_success_fraction {
                format!(
                    "open frontier; {} live claimant(s); {} successes, {} failures, {} ambiguous among {} observed outcomes (provisional {fraction})",
                    outcome.pending,
                    outcome.successes,
                    outcome.failures,
                    outcome.ambiguous,
                    observed
                )
            } else {
                format!(
                    "open frontier; {} live claimant(s); no observed outcomes",
                    outcome.pending
                )
            }
        }
        OutcomeFrontier::Unfinished => "unfinished; no leaves".to_owned(),
        OutcomeFrontier::Closed if outcome.successes == 0 => format!(
            "{subject} failed: 0 successes out of {} ({} failures, {} exhausted, {} blocked)",
            leaves(outcome.failures),
            outcome.failures,
            outcome.exhausted,
            outcome.blocked
        ),
        OutcomeFrontier::Closed if outcome.failures > 0 => format!(
            "{subject} partially succeeded: {} successes out of {} ({} failures, {} exhausted, {} blocked)",
            outcome.successes,
            leaves(outcome.successes + outcome.failures + outcome.ambiguous),
            outcome.failures,
            outcome.exhausted,
            outcome.blocked
        ),
        OutcomeFrontier::Closed => format!(
            "{subject} succeeded: {} successes out of {}",
            outcome.successes,
            leaves(outcome.successes + outcome.failures + outcome.ambiguous)
        ),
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

/// Whether the run's leaves are complete and none of them failed.
pub(super) fn is_sound(payload: &AwakenPayload) -> bool {
    payload.outcome.frontier == OutcomeFrontier::Closed && payload.outcome.failures == 0
}

pub(super) fn summary_line(payload: &AwakenPayload) -> String {
    let mut summary = run_summary_line(payload);
    // A cache that ran empty or threw its writes away is worth a line of its
    // own whatever the Ritual came to: a run that succeeded says nothing else
    // of it, and the next one starts colder than the operator may expect.
    for visit in &payload.visits {
        for cache in &visit.caches {
            let _ = write!(summary, "\nwarning: {}: {cache}", visit.name());
        }
    }
    let instance = &payload.graph_instance;
    let _ = write!(
        summary,
        "\nGraphInstance: {instance} (inspect with `giwri report {instance}`)"
    );
    summary
}

fn run_summary_line(payload: &AwakenPayload) -> String {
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

pub(super) fn summary_line_for_visits(payload: &AwakenPayload) -> String {
    let outcome = &payload.outcome;
    let mut summary = if outcome.frontier == OutcomeFrontier::Open {
        let observed = outcome.successes + outcome.failures + outcome.ambiguous;
        if let Some(fraction) = &outcome.provisional_success_fraction {
            format!(
                "ritual still open: {} successes, {} failures, and {} ambiguous among {} observed outcomes; {} live claimant(s) (provisional success fraction {fraction}, no final fraction)",
                outcome.successes, outcome.failures, outcome.ambiguous, observed, outcome.pending
            )
        } else {
            format!(
                "ritual still open: no observed outcomes; {} live claimant(s) (no final fraction)",
                outcome.pending
            )
        }
    } else if outcome.frontier == OutcomeFrontier::Unfinished {
        "ritual unfinished: no leaf and no live claimant recorded".to_owned()
    } else if outcome.successes == 0 {
        let total = leaves(outcome.successes + outcome.failures + outcome.ambiguous);
        format!(
            "ritual failed: 0/{total} succeeded ({} failures; {} exhausted, {} blocked)",
            outcome.failures, outcome.exhausted, outcome.blocked
        )
    } else {
        let total = leaves(outcome.successes + outcome.failures + outcome.ambiguous);
        let state = if outcome.failures == 0 {
            "ritual succeeded"
        } else {
            "ritual partially succeeded"
        };
        format!(
            "{state}: {} successes out of {total} ({} failures; {} exhausted, {} blocked)",
            outcome.successes, outcome.failures, outcome.exhausted, outcome.blocked
        )
    };
    if !outcome.unclaimed.is_empty() {
        let _ = write!(
            summary,
            "; {} settled fact(s) unclaimed so far, not yet leaves",
            outcome.unclaimed.len()
        );
    }
    if outcome.frontier == OutcomeFrontier::Open || outcome.failures + outcome.ambiguous > 0 {
        // Everything that did not resolve, except a member cancelled before
        // it began: a Waking attempted, a boundary crossing, or an expansion
        // site whose collection has no membership.
        let details: Vec<String> = payload
            .visits
            .iter()
            .filter(|visit| {
                visit.disposition != "resolved"
                    && (visit.attempted || visit.disposition != "cancelled")
            })
            .map(render_unresolved_visit)
            .collect();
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
    for path in &payload.retained_scratch {
        let quoted = format!("'{}'", path.replace('\'', "'\\''"));
        let _ = write!(
            summary,
            "; retained scratch: {path} (cleanup: rm -rf -- {quoted})"
        );
    }
    summary
}

/// One attempted visit that did not resolve. A Publish that may have
/// changed its destination says so, and says that a Summon declaring that
/// outcome is what consumes it.
fn render_unresolved_visit(visit: &AwakenVisit) -> String {
    let name = visit.name();
    let mut rendered = match &visit.diagnostic {
        Some(diagnostic) => format!("{name} ({}: {diagnostic})", visit.disposition),
        None => format!("{name} ({})", visit.disposition),
    };
    if visit.disposition == disposition_keyword(Disposition::PublishAmbiguous) {
        rendered.push_str(
            " [the destination may have changed; no automatic re-Publish — a Summon may claim it for diagnosis, Capture, notification, or review]",
        );
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::{
        AwakenPayload, AwakenVisit, CycleProgress, GraphInstanceOutcomeReport, LeafOutcomeReport,
        OutcomeFrontier, OutcomeReport, ResumeReport, is_sound, merge_cycle_progress,
        outcome_summary, render_graph_instance_outcome, summary_line, summary_line_for_visits,
    };
    use std::collections::BTreeMap;

    const INSTANCE: &str = "graph_instance:01920000-0000-7000-8000-000000000001";
    const POINTER: &str = "GraphInstance: graph_instance:01920000-0000-7000-8000-000000000001 (inspect with `giwri report graph_instance:01920000-0000-7000-8000-000000000001`)";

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
            quiescent: true,
            leaves: Vec::new(),
            unclaimed: Vec::new(),
            claimants: Vec::new(),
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
            "unfinished; no leaves"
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

    /// A partial run names its unresolved visits and each loop's progress.
    #[test]
    fn a_partial_summary_names_its_failures_and_each_loops_visit() {
        let mut report = outcome(OutcomeFrontier::Closed, 1, 1, 0, 0, Some("1/2"), None);
        report.cycles.push(CycleProgress {
            scope_continuation: "c".to_owned(),
            entry: "review".to_owned(),
            current_visit: 2,
            budget: 3,
        });
        let summary = summary_line_for_visits(&AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: vec![AwakenVisit {
                summon: "review".to_owned(),
                member: None,
                disposition: "execution_failed".to_owned(),
                attempted: true,
                diagnostic: None,
                created: None,
                caches: Vec::new(),
            }],
            retained_scratch: Vec::new(),
            outcome: report,
            resume: None,
        });
        assert_eq!(
            summary,
            "ritual partially succeeded: 1 successes out of 2 leaves (1 failures; 0 exhausted, 0 blocked); \
             not resolved: review (execution_failed); review visit 2/3"
        );
    }

    #[test]
    fn retained_scratch_is_visible_with_a_cleanup_command() {
        let payload = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            retained_scratch: vec!["/project with space/.giwri/scratch/id".to_owned()],
            outcome: outcome(OutcomeFrontier::Closed, 0, 1, 0, 0, Some("0/1"), None),
            resume: None,
        };
        let rendered = summary_line(&payload);
        assert!(rendered.contains("retained scratch: /project with space/.giwri/scratch/id"));
        assert!(rendered.contains("cleanup: rm -rf -- '/project with space/.giwri/scratch/id'"));
        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("/project with space/.giwri/scratch/id"));
    }

    /// An outcome counts §6's leaves, and says so.
    #[test]
    fn summaries_count_leaves() {
        let consumer = |frontier, successes, failures| {
            outcome(frontier, successes, failures, 0, 0, None, None)
        };
        let summarize = |report: OutcomeReport| {
            summary_line_for_visits(&AwakenPayload {
                graph_instance: INSTANCE.to_owned(),
                entries: Vec::new(),
                sandbox: "linux".to_owned(),
                visits: Vec::new(),
                retained_scratch: Vec::new(),
                outcome: report,
                resume: None,
            })
        };
        assert_eq!(
            outcome_summary("ritual", &consumer(OutcomeFrontier::Unfinished, 0, 0)),
            "unfinished; no leaves"
        );
        assert_eq!(
            outcome_summary("ritual", &consumer(OutcomeFrontier::Closed, 0, 1)),
            "ritual failed: 0 successes out of 1 leaf (1 failures, 0 exhausted, 0 blocked)"
        );
        assert_eq!(
            outcome_summary("branch", &consumer(OutcomeFrontier::Closed, 1, 1)),
            "branch partially succeeded: 1 successes out of 2 leaves (1 failures, 0 exhausted, 0 blocked)"
        );
        assert_eq!(
            outcome_summary("ritual", &consumer(OutcomeFrontier::Closed, 3, 0)),
            "ritual succeeded: 3 successes out of 3 leaves"
        );
        assert_eq!(
            summarize(consumer(OutcomeFrontier::Unfinished, 0, 0)),
            "ritual unfinished: no leaf and no live claimant recorded"
        );
        assert_eq!(
            summarize(consumer(OutcomeFrontier::Closed, 0, 2)),
            "ritual failed: 0/2 leaves succeeded (2 failures; 0 exhausted, 0 blocked)"
        );
        assert_eq!(
            summarize(consumer(OutcomeFrontier::Closed, 1, 0)),
            "ritual succeeded: 1 successes out of 1 leaf (0 failures; 0 exhausted, 0 blocked)"
        );
    }

    #[test]
    fn a_visit_summary_names_each_unresolved_attempt_and_every_unclaimed_fact() {
        let resolved = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: vec!["build".to_owned()],
            sandbox: "linux".to_owned(),
            visits: vec![AwakenVisit {
                summon: "build".to_owned(),
                member: None,
                disposition: "resolved".to_owned(),
                attempted: true,
                diagnostic: None,
                created: None,
                caches: Vec::new(),
            }],
            retained_scratch: Vec::new(),
            outcome: outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None),
            resume: None,
        };
        assert!(is_sound(&resolved));
        assert_eq!(
            summary_line(&resolved),
            format!(
                "ritual succeeded: 1 successes out of 1 leaf (0 failures; 0 exhausted, 0 blocked)\n{POINTER}"
            )
        );

        // An outcome nothing claims is a leaf: the note says what may claim
        // it, and the summary counts the facts not yet claimed, which are
        // not outcomes.
        let mut pulled = outcome(OutcomeFrontier::Open, 0, 1, 0, 1, None, Some("0/1"));
        pulled.quiescent = false;
        pulled.unclaimed = vec![super::UnclaimedReport {
            fact: "activation:x".to_owned(),
            node: "prepare".to_owned(),
            scope: String::new(),
        }];
        let not_resolved = AwakenPayload {
            visits: vec![
                AwakenVisit {
                    summon: "prepare".to_owned(),
                    member: None,
                    disposition: "execution_failed".to_owned(),
                    attempted: true,
                    diagnostic: Some("sandbox unavailable".to_owned()),
                    created: None,
                    caches: Vec::new(),
                },
                AwakenVisit {
                    summon: "publish".to_owned(),
                    member: None,
                    disposition: "publish_ambiguous".to_owned(),
                    attempted: true,
                    diagnostic: None,
                    created: Some(1),
                    caches: Vec::new(),
                },
                AwakenVisit {
                    summon: "never".to_owned(),
                    member: None,
                    disposition: "cancelled".to_owned(),
                    attempted: false,
                    diagnostic: None,
                    created: None,
                    caches: Vec::new(),
                },
            ],
            retained_scratch: Vec::new(),
            outcome: pulled,
            ..resolved
        };
        assert!(!is_sound(&not_resolved));
        let summary = summary_line(&not_resolved);
        assert!(summary.contains("prepare (execution_failed: sandbox unavailable)"));
        assert!(summary.contains("publish (publish_ambiguous)"));
        assert!(
            summary.contains("no automatic re-Publish — a Summon may claim it"),
            "{summary}"
        );
        assert!(!summary.contains("never (cancelled)"), "{summary}");
        assert!(!summary.contains("route"), "{summary}");
        assert!(
            summary.contains("; 1 settled fact(s) unclaimed so far, not yet leaves"),
            "{summary}"
        );
    }

    /// A successful run says nothing else of a cache that ran empty, so each
    /// gets a line of its own rather than the tail of the summary.
    #[test]
    fn each_unpublished_cache_is_a_warning_line_of_its_own() {
        let payload = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: vec![AwakenVisit {
                summon: "build".to_owned(),
                member: Some("a".to_owned()),
                disposition: "resolved".to_owned(),
                attempted: true,
                diagnostic: None,
                created: None,
                caches: vec![
                    "try 1: cache 'c': discarded: timed out".to_owned(),
                    "cache 'c': ran empty and unpublished: no overlay".to_owned(),
                ],
            }],
            retained_scratch: Vec::new(),
            outcome: outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None),
            resume: None,
        };
        assert_eq!(
            summary_line(&payload),
            format!(
                "ritual succeeded: 1 successes out of 1 leaf (0 failures; 0 exhausted, 0 blocked)\n\
                 warning: build[\"a\"]: try 1: cache 'c': discarded: timed out\n\
                 warning: build[\"a\"]: cache 'c': ran empty and unpublished: no overlay\n\
                 {POINTER}"
            )
        );
    }

    #[test]
    fn a_resumed_summary_names_its_parent_and_child() {
        let payload = |resume| AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            retained_scratch: Vec::new(),
            outcome: outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None),
            resume: Some(resume),
        };
        assert!(
            summary_line(&payload(ResumeReport {
                parent: "p".to_owned(),
                child: Some("c".to_owned()),
                no_work: false,
            }))
            .starts_with("resumed p as c; ritual succeeded")
        );
        assert!(
            summary_line(&payload(ResumeReport {
                parent: "p".to_owned(),
                child: None,
                no_work: true,
            }))
            .starts_with("resume: no work remains in continuation p; ritual succeeded")
        );
    }

    /// Invoke and resume each name their `GraphInstance` on one line, the
    /// last of the human summary, and carry it as a required JSON field.
    #[test]
    fn the_summary_and_json_name_the_graph_instance() {
        let fresh = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            retained_scratch: Vec::new(),
            outcome: outcome(OutcomeFrontier::Closed, 1, 0, 0, 0, Some("1/1"), None),
            resume: None,
        };
        let resumed = AwakenPayload {
            resume: Some(ResumeReport {
                parent: "p".to_owned(),
                child: Some("c".to_owned()),
                no_work: false,
            }),
            ..fresh.clone()
        };
        let no_work = AwakenPayload {
            resume: Some(ResumeReport {
                parent: "p".to_owned(),
                child: None,
                no_work: true,
            }),
            ..fresh.clone()
        };
        for payload in [&fresh, &resumed, &no_work] {
            let summary = summary_line(payload);
            let (rest, last) = summary.rsplit_once('\n').expect("two lines");
            assert_eq!(last, POINTER);
            assert!(!rest.contains(INSTANCE), "{summary}");

            let json = serde_json::to_value(payload).unwrap();
            assert_eq!(json["graph_instance"], INSTANCE);
            let mut without = json;
            without.as_object_mut().unwrap().remove("graph_instance");
            assert!(
                serde_json::from_value::<AwakenPayload>(without).is_err(),
                "the GraphInstance is a required field"
            );
        }
    }

    #[test]
    fn open_summary_without_observed_outcomes_names_the_live_claimant_count() {
        let payload = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            retained_scratch: Vec::new(),
            outcome: outcome(OutcomeFrontier::Open, 0, 0, 0, 2, None, None),
            resume: None,
        };
        assert_eq!(
            summary_line_for_visits(&payload),
            "ritual still open: no observed outcomes; 2 live claimant(s) (no final fraction)"
        );
    }

    #[test]
    fn empty_branch_aggregate_is_unfinished_and_has_a_human_summary() {
        let report = OutcomeReport::of_consumer_branches(&[]);
        assert_eq!(report.frontier, OutcomeFrontier::Unfinished);
        assert_eq!(report.successes, 0);
        assert_eq!(report.failures, 0);
        assert_eq!(report.success_fraction, None);

        let payload = AwakenPayload {
            graph_instance: INSTANCE.to_owned(),
            entries: Vec::new(),
            sandbox: "linux".to_owned(),
            visits: Vec::new(),
            retained_scratch: Vec::new(),
            outcome: report,
            resume: None,
        };
        assert_eq!(
            summary_line_for_visits(&payload),
            "ritual unfinished: no leaf and no live claimant recorded"
        );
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
                unpublished_caches: Vec::new(),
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

    /// Sibling lineages share the facts recorded before they forked: the
    /// instance-level report counts a shared leaf, and lists a shared
    /// claimant, once, while each lineage keeps its own.
    #[test]
    fn consumer_branches_unite_into_one_instance_outcome() {
        let leaf = |fact: &str, class: &str| super::LeafReport {
            fact: fact.to_owned(),
            node: "n".to_owned(),
            scope: String::new(),
            class: class.to_owned(),
            stranded_by: None,
            unsatisfied: Vec::new(),
        };
        let closed = super::ClaimantReport {
            summon: "never".to_owned(),
            kind: "when".to_owned(),
            scope: String::new(),
            class: "closed".to_owned(),
            activation: None,
            misses: Vec::new(),
        };
        let cycle = |visit| CycleProgress {
            scope_continuation: "c".to_owned(),
            entry: "loop".to_owned(),
            current_visit: visit,
            budget: 3,
        };
        let one = OutcomeReport::of_consumer(
            vec![cycle(1)],
            true,
            vec![leaf("shared", "success"), leaf("one", "blocked")],
            Vec::new(),
            vec![closed.clone()],
        );
        let two = OutcomeReport::of_consumer(
            vec![cycle(2)],
            true,
            vec![leaf("shared", "success"), leaf("two", "exhausted")],
            Vec::new(),
            vec![closed.clone()],
        );
        assert_eq!((one.successes, one.failures, one.blocked), (1, 1, 1));
        let united = OutcomeReport::of_consumer_branches(&[one.clone(), two.clone()]);
        assert_eq!(united.leaves.len(), 3);
        assert_eq!(united.claimants.len(), 1);
        assert_eq!(
            (
                united.successes,
                united.failures,
                united.exhausted,
                united.blocked
            ),
            (1, 2, 1, 1)
        );
        assert_eq!(united.frontier, OutcomeFrontier::Closed);
        assert_eq!(united.success_fraction.as_deref(), Some("1/3"));
        assert_eq!(united.cycles, vec![cycle(2)]);
        assert!(united.quiescent);
        assert_eq!(united.unclaimed, Vec::new());

        // A lineage still working makes the instance not quiescent; a fact
        // unclaimed in two lineages is listed once and counted nowhere.
        let unclaimed = super::UnclaimedReport {
            fact: "pending".to_owned(),
            node: "n".to_owned(),
            scope: String::new(),
        };
        let working = || {
            OutcomeReport::of_consumer(
                Vec::new(),
                false,
                Vec::new(),
                vec![unclaimed.clone()],
                vec![super::ClaimantReport {
                    class: "waiting".to_owned(),
                    ..closed.clone()
                }],
            )
        };
        let united = OutcomeReport::of_consumer_branches(&[one, working(), working(), two]);
        assert!(!united.quiescent);
        assert_eq!(united.unclaimed, vec![unclaimed]);
        assert_eq!((united.successes, united.failures), (1, 2));
        assert_eq!(united.frontier, OutcomeFrontier::Open);
    }
}
