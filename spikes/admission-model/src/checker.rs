//! §7 guardrails, implemented independently of the explorer: structural rules
//! (§4.3, §4.4, §4.7–§4.9, §7.2) and the §7.1 abstract reachable-state checker
//! (one scope at a time, visits abstracted by first/later × final/not, inner
//! loops summarized by projected exit snapshots).
//!
//! It shares only the compiled `Model` (graph, alternatives, frontiers) with
//! the explorer; it has its own state representation, its own admission rule
//! and its own result evaluation.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::cohort::{
    evaluate_members, is_disposition, stop_fires_members, validate_members, CohortForm, Validation,
};
use crate::config::{
    AgainRule, AlternativeScopes, BackEdgeDecided, BypassQuantifier, CheckerMode, CoConjunct,
    DecidedCurrent, PerScopeRule, SingleAttachment, TemplateInputs, TimingFlag,
};
use crate::model::{
    AgainAtom, AltC, AtomC, FactScope, Kind, Model, Refusal, ScopeAltKind, ScopeInfo, SrcC,
};
use crate::ritual::{Disp, ResultSpec};

#[derive(Clone, Debug, Default)]
pub struct CheckReport {
    pub refusals: Vec<Refusal>,
    /// §4.8/§7.3 timing-dependent inputs: (consumer, input index).
    pub flagged: BTreeSet<(String, usize)>,
    /// `giwri check` reports (not refusals).
    pub notes: Vec<String>,
    /// Abstract state-space size per scope.
    pub sizes: Vec<(String, usize)>,
}

impl CheckReport {
    #[must_use]
    pub fn accepted(&self) -> bool {
        self.refusals.is_empty()
    }
    #[must_use]
    pub fn has(&self, code: &str) -> bool {
        self.refusals.iter().any(|r| r.code == code)
    }
    #[must_use]
    pub fn noted(&self, needle: &str) -> bool {
        self.notes.iter().any(|n| n.contains(needle))
    }
    fn refuse(&mut self, code: &'static str, msg: String) {
        self.refusals.push(Refusal { code, msg });
    }
}

/// The abstract scope-state limit (§7.1 "Limits"); a larger space is refused.
pub const ABSTRACT_LIMIT: usize = 2_000_000;

#[must_use]
pub fn check(m: &Model) -> CheckReport {
    let mut rep = CheckReport {
        refusals: m.refusals.clone(),
        ..CheckReport::default()
    };
    if !m.acyclic
        || ["OverlappingLoops", "ParallelSiblingLoops"]
            .iter()
            .any(|c| m.has_refusal(c))
    {
        return rep;
    }
    structural(m, &mut rep);
    scope_checks(m, &mut rep);
    if m.cfg.timing_flag == TimingFlag::Syntactic {
        flag_timing(m, &mut rep);
    }
    let mut conditional = BTreeSet::new();
    match m.cfg.checker_mode {
        CheckerMode::JointSpace => joint_space(m, &mut rep),
        CheckerMode::Reachable => {
            let mut an = Analyzer::new(m);
            an.gen = m.cfg.per_scope == PerScopeRule::EveryLoop;
            an.run(&mut rep);
            conditional = an.conditional_prev.take();
        }
    }
    exact_reuse(m, &conditional, &mut rep);
    rep.refusals.sort();
    rep.refusals.dedup();
    rep.notes.sort();
    rep.notes.dedup();
    rep
}

/// Revision 8.2 (§4.4 step 3's second clause, V3): the optional in-loop
/// inputs, as (reader, input index), whose producer is a required-skeleton
/// ancestor of the reader and is impossible in the reader's visit under
/// some admission alternative (`Config::bypass_quantifier` saying in which
/// states). Inputs already in `m.bypassed` are re-examined, so the answer on
/// a model compiled with them can be compared.
#[must_use]
pub fn bypassed(m: &Model) -> BTreeSet<(usize, usize)> {
    let mut rep = CheckReport::default();
    if !m.acyclic
        || ["OverlappingLoops", "ParallelSiblingLoops"]
            .iter()
            .any(|c| m.has_refusal(c))
        || m.cfg.checker_mode != CheckerMode::Reachable
    {
        return BTreeSet::new();
    }
    let mut an = Analyzer::new(m);
    an.gen = m.cfg.per_scope == PerScopeRule::EveryLoop;
    an.run(&mut rep);
    let q = m.cfg.bypass_quantifier;
    an.bypass
        .take()
        .into_iter()
        .filter(|(_, (imp, pos))| match q {
            BypassQuantifier::SomeState => *imp,
            BypassQuantifier::EveryState => *imp && !*pos,
        })
        .map(|((x, i, _), _)| (x, i))
        .collect()
}

/// §4.4 exact reuse. Revision 8.2 (V2): a previous-visit input counts as
/// varying only when its producer is admitted under every `again`
/// alternative (`conditional` lists those that are not).
fn exact_reuse(m: &Model, conditional: &BTreeSet<(usize, usize)>, rep: &mut CheckReport) {
    if !m.acyclic {
        return;
    }
    for (x, node) in m.nodes.iter().enumerate() {
        if !node.reuse_exact {
            continue;
        }
        let Some(l) = m.ctx[x] else { continue };
        let e = m.loops[l].entry;
        let mut feeders: BTreeSet<usize> = m.again_alts[e]
            .iter()
            .flat_map(|a| a.atoms.iter().map(AtomC::producer))
            .collect();
        if m.cfg.reuse_feeds_transitive {
            // Revision 8.2 reading (fixture 33): an outcome feeds `again`
            // through the predicates of the Summons whose outcomes do.
            loop {
                let more: BTreeSet<usize> = feeders
                    .iter()
                    .flat_map(|&y| {
                        m.alts[y]
                            .iter()
                            .flat_map(|a| a.atoms.iter().map(AtomC::producer))
                    })
                    .filter(|&z| m.loops[l].members.contains(&z))
                    .collect();
                if more.is_subset(&feeders) {
                    break;
                }
                feeders.extend(more);
            }
        }
        let mut feeds_again = feeders.contains(&x);
        if m.cfg.reuse_feeds_data {
            // Finding X1: any required path within the loop to a producer
            // `again` names (data reads included).
            feeds_again |= feeders
                .iter()
                .any(|&f| m.loops[l].members.contains(&f) && m.req_anc[x][f]);
        }
        let varying = node.inputs.iter().enumerate().any(|(i, inp)| {
            (inp.back_edge && !(m.cfg.reuse_previous_every_again && conditional.contains(&(x, i))))
                || matches!(inp.src, SrcC::IterNumber(q) if q == e)
                || matches!(inp.src, SrcC::State(q, k)
                    if q == e && !m.nodes[q].states[k].direct)
        });
        if feeds_again && !varying {
            let why = if node.inputs.iter().any(|i| i.back_edge) {
                " (its previous-visit inputs' producers are not admitted under every again alternative)"
            } else {
                ""
            };
            rep.refuse(
                "ExactReuseWithoutVaryingInput",
                format!(
                    "{} feeds its loop's again with reuse = exact and no varying input{why}",
                    node.name
                ),
            );
        }
    }
}

// ── result tables ────────────────────────────────────────────────────────

const CANCEL: u16 = 250;

/// The abstract result alphabet of a node.
fn results(m: &Model, x: usize) -> Vec<ResultSpec> {
    results_over(m, x, false)
}

/// The alphabet of a node, a cohort's derived from its members' derived
/// results, or (`all`) from their alphabet with every failure (S3).
fn results_over(m: &Model, x: usize, all: bool) -> Vec<ResultSpec> {
    let n = &m.nodes[x];
    let plain = |slots: &[&str]| ResultSpec {
        disp: Disp::Resolved,
        outcome: None,
        outcomes: vec![],
        detail: None,
        slots: slots.iter().map(|s| (*s).to_string()).collect(),
        evidence: vec![],
    };
    match n.kind {
        Kind::Summon => n.alphabet.clone(),
        // A site resolves, or its collection has no membership (runtime
        // semantics, "A site can fail").
        Kind::Site => std::iter::once(plain(&[]))
            .chain(m.site_failures(x))
            .collect(),
        Kind::Exhaustion => vec![plain(&[])],
        Kind::Group | Kind::Gather => {
            let c = n.cohort.as_ref().unwrap();
            let slots: &[&str] = if n.kind == Kind::Gather {
                &["population"]
            } else {
                &[]
            };
            if c.outcomes.is_empty() {
                return vec![plain(slots)];
            }
            // The reachable outcome sets, each one resolved result.
            cohort_validation(m, x, all)
                .sets
                .into_iter()
                .map(|set| ResultSpec {
                    outcomes: set.into_iter().collect(),
                    ..plain(slots)
                })
                .collect()
        }
    }
}

/// §4.7 validation of one cohort over every feasible n and the union of its
/// members' results.
fn cohort_validation(m: &Model, x: usize, all: bool) -> Validation {
    let c = m.nodes[x].cohort.as_ref().unwrap();
    let template = c.site.map(|s| m.nodes[s].site.as_ref().unwrap().template);
    let ns: Vec<u64> = match c.site {
        Some(s) => (0..=u64::from(m.nodes[s].site.as_ref().unwrap().ceiling)).collect(),
        None => vec![c.members.len() as u64],
    };
    let mut alphabet: BTreeSet<Vec<String>> = BTreeSet::new();
    for &mm in c.members.iter().chain(template.iter()) {
        let member = if all {
            all_failures(m, mm)
        } else {
            m.nodes[mm].alphabet.clone()
        };
        for r in &member {
            alphabet.insert(r.member_labels());
        }
    }
    let alphabet: Vec<Vec<String>> = alphabet.into_iter().collect();
    validate_members(
        &c.outcomes,
        &ns,
        &alphabet,
        c.fail_fast.as_ref(),
        m.cfg.allow_rev2_forms,
    )
}

/// §5.2 revision 7 "Alphabet-independent" (S3): a Summon's resolved results
/// plus every failure disposition, whatever its derived alphabet says. A
/// `contract_failed` is added once without detail and once per detail some
/// atom names, so the set depends on the authored surface only.
fn all_failures(m: &Model, x: usize) -> Vec<ResultSpec> {
    let mut v: Vec<ResultSpec> = results_over(m, x, true);
    if m.nodes[x].kind != Kind::Summon {
        return v;
    }
    v.retain(|r| r.disp == Disp::Resolved);
    let fail = |disp: Disp, detail: Option<String>| ResultSpec {
        disp,
        outcome: None,
        outcomes: vec![],
        detail,
        slots: vec![],
        evidence: vec![],
    };
    v.push(fail(Disp::ExecutionFailed, None));
    v.push(fail(Disp::ContractFailed, None));
    let mut details: BTreeSet<String> = BTreeSet::new();
    for alt in m.alts.iter().chain(m.again_alts.iter()).flatten() {
        for a in &alt.atoms {
            if let AtomC::Disp(p, Disp::ContractFailed, Some(d)) = a {
                if *p == x {
                    details.insert(d.clone());
                }
            }
        }
    }
    v.extend(
        details
            .into_iter()
            .map(|d| fail(Disp::ContractFailed, Some(d))),
    );
    v
}

fn atom_ok(a: &AtomC, sp: &ResultSpec) -> bool {
    match a {
        AtomC::Outcome(_, o) => sp.has_outcome(o),
        AtomC::OutcomeAny(_, labels) => labels.iter().any(|o| sp.has_outcome(o)),
        AtomC::Disp(_, d, det) => {
            sp.disp == *d && det.as_ref().is_none_or(|x| sp.detail.as_ref() == Some(x))
        }
        AtomC::Resolved(_) => sp.disp == Disp::Resolved,
        AtomC::Exhausted(_) => true,
    }
}

// ── structural rules ─────────────────────────────────────────────────────

fn is_member_of(m: &Model, x: usize, l: usize) -> bool {
    m.loops[l].members.contains(&x) || m.nodes[x].exh_of.is_some_and(|el| m.loop_encloses(l, el))
}

/// §7.2: X can reach a continuation (a back-edge dependency of an enclosing
/// loop, or a later sibling loop's entry of `l`).
fn reaches_continuation(m: &Model, x: usize, l: usize) -> bool {
    if m.ctx[x].is_some() {
        return true;
    }
    m.loops.iter().enumerate().any(|(j, lj)| {
        j != l && lj.parent == m.loops[l].parent && (lj.entry == x || m.anc[x][lj.entry])
    })
}

/// A guarded input is decided by its classifier inside one occurrence: the
/// selected branch delivers the source's value of the reader's current
/// occurrence. So the reader, its classifier and its source occur in one
/// scope, the source is a producer's slot or disposition, the reader is not
/// its own source, and the classifier is no cohort member, whose own result
/// is not a fact of the occurrence its readers see.
fn guarded_input(
    m: &Model,
    x: usize,
    i: usize,
    inp: &crate::model::InputC,
    classifier: usize,
    rep: &mut CheckReport,
) {
    let name = &m.nodes[x].name;
    if m.nodes[classifier].group_of.is_some() || m.nodes[classifier].template_of.is_some() {
        rep.refuse(
            "PredicateNamesCohortMember",
            format!(
                "{name} input {i} is guarded by cohort member {}",
                m.nodes[classifier].name
            ),
        );
    }
    let (SrcC::Slot(p, _) | SrcC::Disp(p)) = &inp.src else {
        rep.refuse(
            "UnsupportedGuardedInput",
            format!("{name} input {i}: only a producer's slot or disposition can be guarded"),
        );
        return;
    };
    if *p == x {
        rep.refuse(
            "GuardedSelfRead",
            format!("{name} input {i}: a guarded input cannot read its own Summon"),
        );
        return;
    }
    if m.scope[classifier] != m.scope[x] || m.scope[*p] != m.scope[x] {
        rep.refuse(
            "UnsupportedGuardedInput",
            format!(
                "{name} input {i}, its classifier {} and its source {} must occur in one scope",
                m.nodes[classifier].name, m.nodes[*p].name
            ),
        );
    }
}

fn structural(m: &Model, rep: &mut CheckReport) {
    let n = m.nodes.len();
    for x in 0..n {
        let node = &m.nodes[x];
        for (i, inp) in node.inputs.iter().enumerate() {
            if inp.back_edge && !inp.optional {
                rep.refuse(
                    "NonOptionalBackEdgeInput",
                    format!(
                        "{} input {i} is a back-edge input and must be optional",
                        node.name
                    ),
                );
            }
            if let Some(guard) = &inp.selected_by {
                guarded_input(m, x, i, inp, guard.producer(), rep);
            }
            if let SrcC::Slot(p, _) | SrcC::Evidence(p, _) = &inp.src {
                if m.nodes[*p].template_of.is_some() && node.kind == Kind::Summon {
                    rep.refuse(
                        "TemplateSlotReadOutside",
                        format!(
                            "{} reads a template slot of {}",
                            node.name, m.nodes[*p].name
                        ),
                    );
                }
                if let Some(g) = m.nodes[*p].group_of {
                    if !inp.optional && m.nodes[*p].template_of.is_none() {
                        let under_all = !m.alts[x].is_empty()
                            && m.alts[x].iter().all(|a| {
                                a.atoms.iter().any(|at| match at {
                                    AtomC::Outcome(q, o) if *q == g => {
                                        m.nodes[g].cohort.as_ref().unwrap().outcomes.iter().any(
                                            |(on, f)| {
                                                on == o
                                                    && matches!(
                                                        f,
                                                        CohortForm::AtLeast(
                                                            crate::cohort::Threshold::Percent {
                                                                num: 100,
                                                                den: 1
                                                            },
                                                            _
                                                        )
                                                    )
                                            },
                                        )
                                    }
                                    _ => false,
                                })
                            });
                        if !under_all {
                            rep.refuse(
                                "MemberReadNotUnderAll",
                                format!(
                                    "{} reads member {} non-optionally outside an `all` outcome",
                                    node.name, m.nodes[*p].name
                                ),
                            );
                        }
                    }
                }
            }
        }
        for alt in m.alts[x].iter().chain(&m.again_alts[x]) {
            for a in &alt.atoms {
                let p = a.producer();
                if m.nodes[p].group_of.is_some() || m.nodes[p].template_of.is_some() {
                    rep.refuse(
                        "PredicateNamesCohortMember",
                        format!(
                            "{} predicates on cohort member {}",
                            node.name, m.nodes[p].name
                        ),
                    );
                }
            }
        }
        if let (Some(l), AgainRule::Lifted) = (node.entry_of, m.cfg.again_rule) {
            // §7.2 rule 1, revision 6: each atom's fact lifts to the loop itself.
            let atoms = m.scopes.as_ref().map_or(&[][..], |i| &i.again_atoms[x][..]);
            for a in atoms {
                let (p, lifted) = (a.producer, a.lifted);
                if !a.occurs && m.cfg.satisfiability_first {
                    rep.notes.push(format!(
                        "{}'s again names {}, whose fact no reachable state has (§7.3 satisfiability)",
                        node.name, m.nodes[p].name
                    ));
                    continue;
                }
                if a.gate && lifted == Some(l) {
                    continue;
                }
                // With max_visits=1 the abstract state space has only a
                // final visit: every matching result becomes a once-fact and
                // therefore lifts to root. That must not make a correctly
                // local, named gate invalid. Its 'again' still produces the
                // ordinary Exhaustion fact at the budget boundary.
                let one_visit_gate =
                    m.nodes[x].max_visits == Some(1) && a.gate && m.ctx[p] == Some(l);
                if one_visit_gate {
                    continue;
                }
                let nested = lifted.is_some_and(|ll| ll != l && m.loop_encloses(l, ll));
                rep.refuse(
                    if nested {
                        "AgainNamesNestedGate"
                    } else {
                        "UngatedAgain"
                    },
                    format!(
                        "{}'s again names {}, whose fact lifts to {}, not to {} itself",
                        node.name,
                        m.nodes[p].name,
                        m.loop_name(lifted),
                        node.name
                    ),
                );
            }
        } else if let Some(l) = node.entry_of {
            for alt in &m.again_alts[x] {
                for a in &alt.atoms {
                    let p = a.producer();
                    let is_gate = m.nodes[p].cohort.is_some()
                        || m.nodes[p].alphabet.iter().any(|r| r.is_gate());
                    if m.cfg.again_rule == AgainRule::OwnLevel {
                        // §7.2 rule 1, revision 5: the loop's own level only.
                        let own_gate = matches!(a, AtomC::Outcome(..) | AtomC::OutcomeAny(..))
                            && m.ctx[p] == Some(l)
                            && is_gate;
                        let nested_exh = matches!(a, AtomC::Exhausted(_))
                            && m.nodes[p]
                                .exh_of
                                .is_some_and(|il| m.loops[il].parent == Some(l));
                        if own_gate || nested_exh {
                            continue;
                        }
                        let nested = is_member_of(m, p, l) && m.ctx[p] != Some(l);
                        rep.refuse(
                            if nested {
                                "AgainNamesNestedGate"
                            } else {
                                "UngatedAgain"
                            },
                            format!(
                                "{}'s again names {}, not a gate outcome at its own level or a directly nested loop's exhaustion",
                                node.name, m.nodes[p].name
                            ),
                        );
                        continue;
                    }
                    let gated = matches!(a, AtomC::Outcome(..) | AtomC::OutcomeAny(..))
                        && is_member_of(m, p, l)
                        && is_gate;
                    if !gated {
                        rep.refuse(
                            "UngatedAgain",
                            format!(
                                "{}'s again names {}, not a member gate outcome",
                                node.name, m.nodes[p].name
                            ),
                        );
                    }
                }
            }
        }
        // Exact reuse (§4.4) is checked after the analysis (`exact_reuse`).
        // Decision 7 of the 2026-11-26 amendment: disposition spellings are
        // reserved as outcome names on every Summon.
        let reserved: BTreeSet<&String> = node
            .alphabet
            .iter()
            .flat_map(|r| r.outcomes.iter().chain(r.outcome.iter()))
            .filter(|label| is_disposition(label))
            .collect();
        for label in reserved {
            rep.refuse(
                "OutcomeNamedLikeDisposition",
                format!(
                    "{}: outcome {label} is spelled like a disposition",
                    node.name
                ),
            );
        }
        // Cohorts (§4.7–§4.9).
        if let Some(c) = &node.cohort {
            let template = c.site.map(|s| m.nodes[s].site.as_ref().unwrap().template);
            let v = cohort_validation(m, x, false);
            for r in &v.removed {
                rep.refuse(
                    "RemovedCountForm",
                    format!("{}: outcome {r} uses a removed form", node.name),
                );
            }
            for r in &v.trivial {
                rep.refuse(
                    "TrivialCohortThreshold",
                    format!(
                        "{}: outcome {r} has a trivial threshold; depend on the cohort instead",
                        node.name
                    ),
                );
            }
            for r in &v.cancelled {
                rep.refuse(
                    "CancelledInCohortCriterion",
                    format!(
                        "{}: {r} names cancelled, which can never be counted",
                        node.name
                    ),
                );
            }
            // The model's member alphabets are exploration oracles, not the
            // authored surface: `record` declares every criterion label on a
            // member that declares any outcome. A label is unproducible only
            // when no member declares an outcome at all.
            let declares = c.members.iter().chain(template.iter()).any(|&mm| {
                m.nodes[mm]
                    .alphabet
                    .iter()
                    .any(|r| r.outcome.is_some() || !r.outcomes.is_empty())
            });
            for r in v.unproducible.iter().filter(|_| !declares) {
                rep.refuse(
                    "UnproducibleCohortLabel",
                    format!("{}: no member can produce the label {r}", node.name),
                );
            }
            for (r, _) in &c.outcomes {
                if is_disposition(r) {
                    rep.refuse(
                        "OutcomeNamedLikeDisposition",
                        format!("{}: outcome {r} is spelled like a disposition", node.name),
                    );
                }
            }
            for r in &v.uncounted {
                rep.notes.push(format!(
                    "{}: a member ending {r} is named by no outcome or stop-on, so it only ever counts as a non-match",
                    node.name
                ));
            }
            if !v.gaps.is_empty() {
                rep.notes.push(format!(
                    "{}: no declared outcome holds, so the cohort resolves with no label, for {} result combinations, e.g. {:?}",
                    node.name,
                    v.gaps.len(),
                    v.gaps[0]
                ));
            }
            if node.kind == Kind::Group && c.site.is_some() && c.fail_fast.is_none() {
                rep.refuse("GroupOverExpansionWithoutFailFast", node.name.clone());
            }
            if c.is_gather && !c.outcomes.is_empty() {
                let site = c.site.unwrap();
                let under_ff = (0..n).any(|g| {
                    m.nodes[g].cohort.as_ref().is_some_and(|gc| {
                        !gc.is_gather && gc.site == Some(site) && gc.fail_fast.is_some()
                    })
                });
                if under_ff {
                    rep.refuse("GatherOutcomesUnderFailFast", node.name.clone());
                }
            }
            if c.fail_fast.is_some() {
                for &mm in c.members.iter().chain(template.iter()) {
                    if m.nodes[mm].effects {
                        rep.refuse("EffectfulFailFastMember", m.nodes[mm].name.clone());
                    }
                    if m.nodes[mm].unsafe_retry && m.cfg.unsafe_fail_fast_refused {
                        rep.refuse(
                            "UnsafeFailFastMember",
                            format!(
                                "{}: fail-fast member {} declares ambiguous_retry = \"unsafe\", so recovery cannot fence it",
                                node.name, m.nodes[mm].name
                            ),
                        );
                    }
                }
            }
            if !c.is_gather && c.site.is_none() {
                let first = &m.alts[c.members[0]];
                for &mm in &c.members {
                    if m.alts[mm] != *first {
                        rep.refuse(
                            "GroupMembersNotCoAdmitted",
                            format!("{}: {} differs", node.name, m.nodes[mm].name),
                        );
                    }
                    for &o in &c.members {
                        if m.anc[mm][o] {
                            rep.refuse(
                                "GroupMemberAncestor",
                                format!(
                                    "{}: {} precedes {}",
                                    node.name, m.nodes[mm].name, m.nodes[o].name
                                ),
                            );
                        }
                    }
                }
            }
        }
    }
    // Revision-5 refinement: a per-visit Summon reaches no continuation.
    if m.cfg.per_visit_gated {
        for x in 0..n {
            if m.per_visit[x]
                && m.nodes[x].kind == Kind::Summon
                && m.nodes[x].template_of.is_none()
                && m.reaches_any_continuation(x)
            {
                rep.refuse(
                    "PerVisitReachesContinuation",
                    format!(
                        "{} is admitted once per visit of {:?} but can reach a continuation",
                        m.nodes[x].name,
                        m.side_exits[x]
                            .iter()
                            .map(|&l| m.nodes[m.loops[l].entry].name.clone())
                            .collect::<Vec<_>>()
                    ),
                );
            }
        }
    }
    // §7.2 rule 2, structural part.
    for x in 0..n {
        let reads: BTreeMap<usize, Vec<&String>> = {
            let mut r: BTreeMap<usize, Vec<&String>> = BTreeMap::new();
            for inp in &m.nodes[x].inputs {
                if let SrcC::Slot(p, s) = &inp.src {
                    r.entry(*p).or_default().push(s);
                }
            }
            r
        };
        for alt in &m.alts[x] {
            for &f in &alt.frontier {
                for l in 0..m.loops.len() {
                    if !is_member_of(m, f, l) || is_member_of(m, x, l) || x == m.loops[l].entry {
                        continue;
                    }
                    if !reaches_continuation(m, x, l) {
                        continue;
                    }
                    let gated_atom = alt.atoms.iter().any(|a| {
                        matches!(a,
                    AtomC::Outcome(p, _) | AtomC::OutcomeAny(p, _) if *p == f)
                    });
                    let is_exh = m.nodes[f].exh_of == Some(l);
                    let specific = reads.get(&f).is_some_and(|slots| {
                        slots.iter().any(|s| {
                            let rs: Vec<&ResultSpec> = m.nodes[f]
                                .alphabet
                                .iter()
                                .filter(|r| r.disp == Disp::Resolved)
                                .collect();
                            rs.iter().any(|r| r.slots.contains(s))
                                && rs.iter().any(|r| !r.slots.contains(s))
                        })
                    });
                    // Finding S4's refinement: any frontier fact that lifts
                    // out of `l` is a once fact of it.
                    let lifted_out = m.cfg.exit_gate_lifted
                        && m.scopes.as_ref().is_some_and(|info| {
                            info.alts[x].iter().any(|(_, facts)| {
                                facts.iter().any(|fs| {
                                    fs.producer == f
                                        && fs.lifted.is_none_or(|fl| !m.loop_encloses(l, fl))
                                })
                            })
                        });
                    if !(gated_atom || is_exh || specific || lifted_out) {
                        rep.refuse(
                            "ExitNotGated",
                            format!(
                                "{} exits {} and can reach a continuation, but its frontier {} is not a gate outcome, outcome-specific slot, or exhaustion",
                                m.nodes[x].name,
                                m.nodes[m.loops[l].entry].name,
                                m.nodes[f].name
                            ),
                        );
                    }
                }
            }
        }
    }
    for x in 0..n {
        if m.co[x] && !m.co_skip[x] {
            rep.notes.push(format!(
                "{}: continuation-only Summon runs on the final visit (wasted Waking)",
                m.nodes[x].name
            ));
        }
    }
}

fn flag_timing(m: &Model, rep: &mut CheckReport) {
    for x in 0..m.nodes.len() {
        for (i, inp) in m.nodes[x].inputs.iter().enumerate() {
            if !inp.optional {
                continue;
            }
            let p = match &inp.src {
                SrcC::Slot(p, _) | SrcC::Evidence(p, _) | SrcC::Disp(p) => *p,
                _ => continue,
            };
            let ff = m.nodes[p]
                .group_of
                .is_some_and(|g| m.nodes[g].cohort.as_ref().unwrap().fail_fast.is_some());
            if ff {
                rep.flagged.insert((m.nodes[x].name.clone(), i));
                rep.notes.push(format!(
                    "{} input {i}: timing-dependent member read of {}",
                    m.nodes[x].name, m.nodes[p].name
                ));
            }
        }
    }
}

/// §5.2 revision 5: for each node, the loops whose visits distinguish its
/// admissions (empty for a per-scope node), decided with §7.1's
/// once-per-parent-visit facts.
///
/// - `PerScopeRule::DeepestVisit` (literal): only the deepest attached loops
///   are tested, with the plain once facts (an exit-gate outcome that excludes
///   `again`, or the loop's `Exhaustion`). A per-visit node then names every
///   attached loop, as the ceiling sentence reads.
/// - `PerScopeRule::EveryLoop` (refinement): each attached loop is tested
///   with the generalized once facts, and only the failing ones are named.
#[must_use]
pub fn per_visit_loops(m: &Model) -> Vec<BTreeSet<usize>> {
    let n = m.nodes.len();
    if !m.acyclic
        || ["OverlappingLoops", "ParallelSiblingLoops"]
            .iter()
            .any(|c| m.has_refusal(c))
    {
        return vec![BTreeSet::new(); n];
    }
    let mut an = Analyzer::new(m);
    let mut rep = CheckReport::default();
    let mut order: Vec<usize> = (0..m.loops.len()).collect();
    order.sort_by_key(|&l| std::cmp::Reverse(m.loops[l].depth));
    for l in order {
        an.analyze(Some(l), &mut rep);
    }
    let every = m.cfg.per_scope == PerScopeRule::EveryLoop;
    an.gen = every;
    (0..n)
        .map(|x| {
            // A record or template is classified with what it summarizes.
            let x = match m.nodes[x].exh_of {
                Some(l) => m.loops[l].entry,
                None => x,
            };
            let loops = m.attached_loops(x);
            if every {
                loops
                    .iter()
                    .copied()
                    .filter(|&l| !an.node_some(x, l))
                    .collect()
            } else {
                let deepest = loops
                    .iter()
                    .copied()
                    .filter(|&l| !loops.iter().any(|&o| o != l && m.loop_encloses(l, o)));
                if deepest.into_iter().all(|l| an.node_some(x, l)) {
                    BTreeSet::new()
                } else {
                    loops
                }
            }
        })
        .collect()
}

// ── revision 2: joint outcome space (finding M4) ─────────────────────────

fn joint_space(m: &Model, rep: &mut CheckReport) {
    for x in 0..m.nodes.len() {
        for alts in [&m.alts[x], &m.again_alts[x]] {
            if alts.len() < 2 {
                continue;
            }
            let prods: Vec<usize> = alts
                .iter()
                .flat_map(|a| a.atoms.iter().map(AtomC::producer))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            let dims: Vec<Vec<Option<ResultSpec>>> = prods
                .iter()
                .map(|&p| {
                    std::iter::once(None)
                        .chain(results(m, p).into_iter().map(Some))
                        .collect()
                })
                .collect();
            let mut idx = vec![0usize; prods.len()];
            'outer: loop {
                let holds = alts
                    .iter()
                    .filter(|a| {
                        a.atoms.iter().all(|at| {
                            let i = prods.iter().position(|&p| p == at.producer()).unwrap();
                            dims[i][idx[i]].as_ref().is_some_and(|sp| atom_ok(at, sp))
                        })
                    })
                    .count();
                if holds >= 2 {
                    rep.refuse(
                        "NonExclusiveAlternatives",
                        format!(
                            "{}: alternatives co-hold in the joint outcome space",
                            m.nodes[x].name
                        ),
                    );
                    break;
                }
                for d in 0..idx.len() {
                    idx[d] += 1;
                    if idx[d] < dims[d].len() {
                        continue 'outer;
                    }
                    idx[d] = 0;
                }
                break;
            }
        }
    }
}

// ── §7.1 abstract reachable-state analysis ───────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum AS {
    /// Not admitted; `may` = could still be admitted in some extension.
    Unadm {
        may: bool,
    },
    Pending,
    Settled(u16),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct AState {
    first: bool,
    last: bool,
    v: Vec<u16>,
}

struct ScopeAn {
    lp: Option<usize>,
    locals: Vec<usize>,
    children: Vec<usize>,
    outer: Vec<usize>,
    /// Visible set for the parent, and its projections.
    visible: Vec<usize>,
    projs: Vec<Vec<AS>>,
    proj_succ: Vec<BTreeSet<usize>>,
    /// The reachable abstract states, kept for the revision-6 once-fact
    /// queries of lifting.
    states: Vec<AState>,
}

struct Analyzer<'m> {
    m: &'m Model,
    res: Vec<Vec<ResultSpec>>,
    scopes: HashMap<Option<usize>, ScopeAn>,
    /// Per loop, the gate outcomes `(gate, result)` that occur at most once
    /// per parent visit: no reachable state has the outcome and a continuing
    /// decision point (§5.4 rule 5's "exit-gate outcome that excludes again").
    once: HashMap<usize, BTreeSet<(usize, u16)>>,
    /// Revision-5 refinement (`PerScopeRule::EveryLoop`): every fact visible
    /// in the loop's scope, a nested loop's `Exhaustion` (as `u16::MAX`) and
    /// nested gate outcomes included, that no reachable state has settled on
    /// a continuing visit.
    once_gen: HashMap<usize, BTreeSet<(usize, u16)>>,
    /// Use `once_gen` for once-fact queries.
    gen: bool,
    /// Revision 8.2 (V3): per (reader, input, alternative), whether some
    /// reachable state satisfying the alternative has the producer
    /// impossible in the visit, and whether some has it possible.
    bypass: RefCell<BypassStats>,
    /// Revision 8.2 (V2): previous-visit inputs, as (reader, input), whose
    /// producer is impossible in some continuing visit.
    conditional_prev: RefCell<BTreeSet<(usize, usize)>>,
}

/// Revision 8.2 (V3): per (reader, input, alternative), (some state has the
/// producer impossible, some state has it possible).
type BypassStats = BTreeMap<(usize, usize, usize), (bool, bool)>;

/// A once-per-parent-visit fact of a loop: a gate outcome, or (`u16::MAX`)
/// the loop's `Exhaustion`.
type Once = (usize, u16);

/// A node's admission alternatives on the skeleton (no `again`): its `when`
/// or visit-1 alternatives, a group's first member's, a Gather's or a
/// template's site's.
fn skeleton_alts(m: &Model, x: usize) -> Vec<&AltC> {
    if let Some(c) = &m.nodes[x].cohort {
        return c
            .members
            .first()
            .copied()
            .or(c.site)
            .map_or(vec![], |y| skeleton_alts(m, y));
    }
    if let Some(site) = m.nodes[x].template_of {
        return skeleton_alts(m, site);
    }
    m.alts[x].iter().collect()
}

fn is_ff_member(m: &Model, p: usize) -> bool {
    m.nodes[p]
        .group_of
        .is_some_and(|g| m.nodes[g].cohort.as_ref().unwrap().fail_fast.is_some())
}

impl<'m> Analyzer<'m> {
    fn new(m: &'m Model) -> Self {
        let res = (0..m.nodes.len()).map(|x| results(m, x)).collect();
        Self::with_res(m, res)
    }

    /// The analysis with every failure disposition possible (S3).
    fn all_failures(m: &'m Model) -> Self {
        let res = (0..m.nodes.len()).map(|x| all_failures(m, x)).collect();
        Self::with_res(m, res)
    }

    fn with_res(m: &'m Model, res: Vec<Vec<ResultSpec>>) -> Self {
        Self {
            m,
            res,
            scopes: HashMap::new(),
            once: HashMap::new(),
            once_gen: HashMap::new(),
            gen: false,
            bypass: RefCell::new(BTreeMap::new()),
            conditional_prev: RefCell::new(BTreeSet::new()),
        }
    }

    fn once_of(&self, l: usize) -> Option<&BTreeSet<Once>> {
        if self.gen {
            self.once_gen.get(&l)
        } else {
            self.once.get(&l)
        }
    }

    /// `f` is `l`'s `Exhaustion`, or (generalized) a nested loop's exhaustion
    /// that occurs at most once per visit of `l`'s parent.
    fn is_once_exh(&self, f: usize, l: usize) -> bool {
        self.m.loops[l].exh == f
            || (self.gen
                && self.m.nodes[f].exh_of.is_some()
                && self.once_of(l).is_some_and(|s| s.contains(&(f, u16::MAX))))
    }

    /// Once-facts of `l` that alternative `alt` contributes for frontier fact
    /// `f`: an atom naming a once outcome of `f`, or `f` being `l`'s exhaustion.
    fn atoms_once(&self, alt: &AltC, f: usize, l: usize) -> BTreeSet<Once> {
        let mut out = BTreeSet::new();
        if self.is_once_exh(f, l) {
            out.insert((f, u16::MAX));
        }
        let once = self.once_of(l);
        for a in &alt.atoms {
            let labels = match a {
                AtomC::Outcome(g, o) if *g == f => vec![o],
                AtomC::OutcomeAny(g, labels) if *g == f => labels.iter().collect(),
                _ => continue,
            };
            for (r, sp) in self.res[f].iter().enumerate() {
                let r = u16::try_from(r).unwrap();
                if labels.iter().any(|label| sp.has_outcome(label))
                    && once.is_some_and(|s| s.contains(&(f, r)))
                {
                    out.insert((f, r));
                }
            }
        }
        out
    }

    /// The once-facts of `l` that every admission of `f` descends from
    /// (literal "one fact": intersected over `f`'s alternatives).
    /// Revision 5 (`AttachmentRule::Sets`): the loop of an `Exhaustion` node,
    /// whose admission history is its entry's.
    fn exh_through(&self, f: usize) -> Option<usize> {
        if self.m.cfg.attachment == crate::config::AttachmentRule::Sets {
            self.m.nodes[f].exh_of
        } else {
            None
        }
    }

    fn node_once(&self, f: usize, l: usize) -> BTreeSet<Once> {
        if self.m.loops[l].exh == f {
            return BTreeSet::from([(f, u16::MAX)]);
        }
        let alts = skeleton_alts(self.m, f);
        let mut acc: Option<BTreeSet<Once>> = None;
        for alt in alts {
            let mut u = BTreeSet::new();
            for &h in &alt.frontier {
                u.extend(self.atoms_once(alt, h, l));
                u.extend(self.node_once(h, l));
            }
            acc = Some(match acc {
                None => u,
                Some(a) => a.intersection(&u).copied().collect(),
            });
        }
        acc.unwrap_or_default()
    }

    /// Whether every admission of `f` descends from SOME once-fact of `l`.
    fn node_some(&self, f: usize, l: usize) -> bool {
        if self.is_once_exh(f, l) {
            return true;
        }
        if let Some(fl) = self.exh_through(f) {
            // An `Exhaustion` descends, through its loop's visits, from the
            // entry's lead-in.
            return self.node_some(self.m.loops[fl].entry, l);
        }
        let alts = skeleton_alts(self.m, f);
        !alts.is_empty()
            && alts.iter().all(|alt| {
                alt.frontier
                    .iter()
                    .any(|&h| !self.atoms_once(alt, h, l).is_empty() || self.node_some(h, l))
            })
    }

    /// Finding N5's refinement: an `again` atom on a member of a loop nested in
    /// the entry's loop names a once-per-parent-visit fact of that loop.
    fn again_exit_gated(&self, rep: &mut CheckReport) {
        let m = self.m;
        for (le, lo) in m.loops.iter().enumerate() {
            let e = lo.entry;
            for alt in &m.again_alts[e] {
                for a in &alt.atoms {
                    let f = a.producer();
                    for l in m.enclosing(m.ctx[f]) {
                        if l == le || !m.loop_encloses(le, l) {
                            continue;
                        }
                        if self.atoms_once(alt, f, l).is_empty() && !self.node_some(f, l) {
                            rep.refuse(
                                "AgainNotExitGated",
                                format!(
                                    "{}'s again names {} inside nested loop {}, which is not an exit-gate outcome or exhaustion of it",
                                    m.nodes[e].name,
                                    m.nodes[f].name,
                                    m.nodes[m.loops[l].entry].name
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    /// §5.4 rule 5's single-attachment rule over every alternative's frontier.
    fn single_attachment(&self, rep: &mut CheckReport) {
        let m = self.m;
        let mode = m.cfg.single_attachment;
        for x in 0..m.nodes.len() {
            let enc = m.enclosing(m.ctx[x]);
            for alt in m.alts[x].iter().chain(&m.again_alts[x]) {
                let fr = &alt.frontier;
                for (i, &f1) in fr.iter().enumerate() {
                    for &f2 in &fr[i + 1..] {
                        let common: Vec<usize> = m.att_loops[f1]
                            .intersection(&m.att_loops[f2])
                            .copied()
                            .filter(|l| !enc.contains(l))
                            .collect();
                        for l in common {
                            let ok = match mode {
                                SingleAttachment::Off => true,
                                SingleAttachment::OneFact => {
                                    let mut o1 = self.atoms_once(alt, f1, l);
                                    o1.extend(self.node_once(f1, l));
                                    let mut o2 = self.atoms_once(alt, f2, l);
                                    o2.extend(self.node_once(f2, l));
                                    !o1.is_disjoint(&o2)
                                }
                                SingleAttachment::AnyOnceFact => [f1, f2].iter().all(|&f| {
                                    !self.atoms_once(alt, f, l).is_empty() || self.node_some(f, l)
                                }),
                            };
                            if !ok {
                                rep.refuse(
                                    "SingleAttachmentViolated",
                                    format!(
                                        "{} joins {} and {}, which exit {} but cannot be shown to come from its exiting visit",
                                        m.nodes[x].name,
                                        m.nodes[f1].name,
                                        m.nodes[f2].name,
                                        m.nodes[m.loops[l].entry].name
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn in_subtree(&self, x: usize, lp: Option<usize>) -> bool {
        match lp {
            None => true,
            Some(l) => self.m.scope[x].is_some_and(|c| self.m.loop_encloses(l, c)),
        }
    }

    /// Producers a node refers to (requirements, atoms, optional inputs, states).
    fn refs(&self, x: usize) -> BTreeSet<usize> {
        let m = self.m;
        let mut r = BTreeSet::new();
        for alt in m.alts[x].iter().chain(&m.again_alts[x]) {
            r.extend(alt.reqs.iter().copied());
            r.extend(alt.atoms.iter().map(AtomC::producer));
        }
        for i in &m.nodes[x].inputs {
            r.extend(i.src.producer());
        }
        for s in &m.nodes[x].states {
            r.extend(s.initial.producer());
            r.extend(s.previous.producer());
        }
        if let Some(c) = &m.nodes[x].cohort {
            r.extend(c.members.iter().copied());
            r.extend(c.site);
        }
        if let Some(sc) = &m.nodes[x].site {
            r.extend(sc.collection.producer());
        }
        r.remove(&x);
        r
    }

    fn run(&mut self, rep: &mut CheckReport) {
        // Bottom-up over the loop forest.
        let mut order: Vec<usize> = (0..self.m.loops.len()).collect();
        order.sort_by_key(|&l| std::cmp::Reverse(self.m.loops[l].depth));
        for l in order {
            self.analyze(Some(l), rep);
        }
        self.analyze(None, rep);
        if self.m.cfg.single_attachment != SingleAttachment::Off {
            self.single_attachment(rep);
        }
        if self.m.cfg.again_exit_gated {
            self.again_exit_gated(rep);
        }
    }

    fn slot(sc: &ScopeAn, x: usize) -> Option<usize> {
        if let Some(i) = sc.locals.iter().position(|&y| y == x) {
            return Some(i);
        }
        if let Some(i) = sc.outer.iter().position(|&y| y == x) {
            return Some(sc.locals.len() + sc.children.len() + i);
        }
        None
    }

    /// Status of node `y` in scope state `s`.
    fn status(&self, sc: &ScopeAn, s: &AState, y: usize, fa: Option<&BTreeSet<usize>>) -> AS {
        let m = self.m;
        if let Some(l) = sc.lp {
            if m.nodes[y].exh_of == Some(l) {
                return if self.exhausted(sc, s) {
                    AS::Settled(0)
                } else {
                    AS::Unadm { may: true }
                };
            }
        }
        if let Some(i) = Self::slot(sc, y) {
            let v = s.v[i];
            return match v {
                0 => AS::Unadm {
                    may: fa.is_none_or(|f| f.contains(&y)),
                },
                1 => AS::Pending,
                r => AS::Settled(r - 2),
            };
        }
        for (ci, &c) in sc.children.iter().enumerate() {
            if self.in_subtree(y, Some(c))
                || m.nodes[y].exh_of.is_some_and(|el| m.loop_encloses(c, el))
            {
                let v = s.v[sc.locals.len() + ci];
                if v < 2 {
                    return if v == 0 && fa.is_some_and(|f| !f.contains(&(usize::MAX - ci))) {
                        AS::Unadm { may: false }
                    } else {
                        AS::Unknown
                    };
                }
                let child = &self.scopes[&Some(c)];
                return match child.visible.iter().position(|&z| z == y) {
                    Some(k) => child.projs[(v - 2) as usize][k],
                    None => AS::Unknown,
                };
            }
        }
        AS::Unknown
    }

    fn spec_of(&self, y: usize, r: u16) -> Option<&ResultSpec> {
        if r == CANCEL {
            None
        } else {
            self.res[y].get(r as usize)
        }
    }

    fn atom_true(&self, sc: &ScopeAn, s: &AState, a: &AtomC) -> bool {
        match self.status(sc, s, a.producer(), None) {
            AS::Settled(r) => self
                .spec_of(a.producer(), r)
                .is_some_and(|sp| atom_ok(a, sp)),
            _ => false,
        }
    }

    fn settled(&self, sc: &ScopeAn, s: &AState, y: usize) -> bool {
        matches!(self.status(sc, s, y, None), AS::Settled(_))
    }

    /// Whether a site settled with a membership. A failed one has no members
    /// and no cohort.
    fn expanded(&self, sc: &ScopeAn, s: &AState, site: usize) -> bool {
        matches!(self.status(sc, s, site, None), AS::Settled(0))
    }

    /// Whether an alternative of `x` holds in `s` (frontier settled, atoms
    /// true, non-optional requirements present).
    fn holds(&self, sc: &ScopeAn, s: &AState, x: usize, alt: &AltC, visit1: bool) -> bool {
        let m = self.m;
        if !alt.frontier.iter().all(|&f| {
            self.settled(sc, s, f)
                || (matches!(self.status(sc, s, f, None), AS::Pending)
                    && m.pending_projection_requirement(x, alt, f))
        }) {
            return false;
        }
        if !alt.atoms.iter().all(|a| self.atom_true(sc, s, a)) {
            return false;
        }
        let present = |src: &SrcC| -> bool {
            match src {
                SrcC::Slot(p, slot) => match self.status(sc, s, *p, None) {
                    AS::Settled(r) => self
                        .spec_of(*p, r)
                        .is_some_and(|sp| sp.slots.contains(slot)),
                    _ => false,
                },
                SrcC::State(p, k) => {
                    *p == x
                        || matches!(self.status(sc, s, *p, None), AS::Settled(_))
                        || (m.nodes[*p].states[*k].projection
                            && matches!(self.status(sc, s, *p, None), AS::Pending))
                }
                SrcC::Disp(p) | SrcC::IterNumber(p) => {
                    *p == x || matches!(self.status(sc, s, *p, None), AS::Settled(_))
                }
                _ => true,
            }
        };
        // §4.9 item 2: a site's collection is a requirement, not only its
        // producer's settlement. A producer resolving without the slot
        // admits no Expansion.
        if let Some(sc_site) = &m.nodes[x].site {
            if !present(&sc_site.collection) {
                return false;
            }
        }
        for inp in &m.nodes[x].inputs {
            if let Some(AtomC::Outcome(g, label)) = &inp.selected_by {
                // The classifier must be settled successfully. An absent
                // outcome is an authoritative negative selection only then.
                let AS::Settled(r) = self.status(sc, s, *g, None) else {
                    return false;
                };
                let Some(spec) = self.spec_of(*g, r) else {
                    return false;
                };
                if spec.disp != Disp::Resolved {
                    return false;
                }
                if spec.has_outcome(label) && !present(&inp.src) {
                    return false;
                }
                continue;
            }
            if inp.optional || inp.back_edge {
                continue;
            }
            if let SrcC::State(p, _) | SrcC::IterNumber(p) = &inp.src {
                if *p == x || sc.lp.is_some_and(|l| m.loops[l].entry == *p) {
                    continue;
                }
            }
            if !present(&inp.src) {
                return false;
            }
        }
        for st in &m.nodes[x].states {
            if (visit1 || (st.projection && st.direct)) && !present(&st.initial) {
                return false;
            }
        }
        if m.co_skip[x] {
            let skip = match m.cfg.co_conjunct {
                CoConjunct::NotExhausted => self.exhausted(sc, s),
                CoConjunct::ContinuationFollows => !self.continuing(sc, s),
            };
            if skip {
                return false;
            }
        }
        true
    }

    fn dp_holds(&self, sc: &ScopeAn, s: &AState, alt: &AltC) -> bool {
        alt.dp.iter().all(|&f| self.settled(sc, s, f))
            && alt.atoms.iter().all(|a| self.atom_true(sc, s, a))
    }

    fn exhausted(&self, sc: &ScopeAn, s: &AState) -> bool {
        let Some(l) = sc.lp else { return false };
        s.last
            && self.m.again_alts[self.m.loops[l].entry]
                .iter()
                .any(|a| self.dp_holds(sc, s, a))
    }

    fn continuing(&self, sc: &ScopeAn, s: &AState) -> bool {
        let Some(l) = sc.lp else { return false };
        !s.last
            && self.m.again_alts[self.m.loops[l].entry]
                .iter()
                .any(|a| self.dp_holds(sc, s, a))
    }

    fn analyze(&mut self, lp: Option<usize>, rep: &mut CheckReport) {
        let m = self.m;
        let n = m.nodes.len();
        let locals: Vec<usize> = (0..n)
            .filter(|&x| {
                m.scope[x] == lp
                    && matches!(
                        m.nodes[x].kind,
                        Kind::Summon | Kind::Site | Kind::Group | Kind::Gather
                    )
                    && m.nodes[x].template_of.is_none()
            })
            .collect();
        let children: Vec<usize> = (0..m.loops.len())
            .filter(|&l| m.loops[l].parent == lp)
            .collect();
        let mut outer: BTreeSet<usize> = BTreeSet::new();
        let mut users: Vec<usize> = locals.clone();
        users.extend(children.iter().map(|&c| m.loops[c].entry));
        for &u in &users {
            for r in self.refs(u) {
                if !self.in_subtree(r, lp)
                    && m.nodes[r]
                        .exh_of
                        .is_none_or(|el| !lp.is_some_and(|l| m.loop_encloses(l, el)))
                {
                    outer.insert(r);
                }
            }
        }
        // Inner members also read outer facts; include those.
        for x in 0..n {
            if lp.is_some() && self.in_subtree(x, lp) {
                for r in self.refs(x) {
                    if !self.in_subtree(r, lp) {
                        outer.insert(r);
                    }
                }
            }
        }
        let outer: Vec<usize> = outer.into_iter().collect();
        let mut visible: BTreeSet<usize> = BTreeSet::new();
        if let Some(l) = lp {
            for x in 0..n {
                if self.in_subtree(x, lp) {
                    continue;
                }
                for r in self.refs(x) {
                    if self.in_subtree(r, lp)
                        || m.nodes[r].exh_of.is_some_and(|el| m.loop_encloses(l, el))
                    {
                        visible.insert(r);
                    }
                }
            }
            visible.insert(m.loops[l].exh);
            for &c in &children {
                visible.insert(m.loops[c].exh);
            }
        }
        let mut sc = ScopeAn {
            lp,
            locals: locals.clone(),
            children: children.clone(),
            outer: outer.clone(),
            visible: visible.into_iter().collect(),
            projs: vec![],
            proj_succ: vec![],
            states: vec![],
        };
        let width = locals.len() + children.len() + outer.len();
        // Initial states.
        let mut inits: Vec<AState> = vec![];
        let flags: Vec<(bool, bool)> = match lp {
            None => vec![(true, true)],
            Some(l) => {
                if m.nodes[m.loops[l].entry].max_visits == Some(1) {
                    vec![(true, true)]
                } else {
                    vec![(true, true), (true, false), (false, true), (false, false)]
                }
            }
        };
        let outer_dims: Vec<Vec<u16>> = outer
            .iter()
            .map(|&o| {
                let k = u16::try_from(self.res[o].len()).unwrap();
                (0..k).map(|r| r + 2).collect()
            })
            .collect();
        for (first, last) in flags {
            let mut base = vec![0u16; width];
            if let Some(l) = lp {
                let e = m.loops[l].entry;
                base[locals.iter().position(|&y| y == e).unwrap()] = 1;
            }
            let mut combos: Vec<Vec<u16>> = vec![base];
            for (i, d) in outer_dims.iter().enumerate() {
                let mut next = vec![];
                for c in &combos {
                    for &r in d {
                        let mut c2 = c.clone();
                        c2[locals.len() + children.len() + i] = r;
                        next.push(c2);
                    }
                }
                combos = next;
            }
            for v in combos {
                let mut s = AState { first, last, v };
                self.closure(&sc, &mut s);
                inits.push(s);
            }
        }
        // BFS.
        let mut idx: HashMap<AState, usize> = HashMap::new();
        let mut states: Vec<AState> = vec![];
        let mut succ: Vec<Vec<usize>> = vec![];
        let mut queue = std::collections::VecDeque::new();
        for s in inits {
            if !idx.contains_key(&s) {
                idx.insert(s.clone(), states.len());
                states.push(s);
                succ.push(vec![]);
                queue.push_back(states.len() - 1);
            }
        }
        while let Some(i) = queue.pop_front() {
            let s = states[i].clone();
            for mut t in self.transitions(&sc, &s) {
                self.closure(&sc, &mut t);
                let j = if let Some(&j) = idx.get(&t) {
                    j
                } else {
                    idx.insert(t.clone(), states.len());
                    states.push(t);
                    succ.push(vec![]);
                    queue.push_back(states.len() - 1);
                    states.len() - 1
                };
                if j != i {
                    succ[i].push(j);
                }
            }
            if states.len() > ABSTRACT_LIMIT {
                rep.refuse(
                    "StateSpaceTooLarge",
                    format!("scope {} exceeds {ABSTRACT_LIMIT}", self.scope_name(lp)),
                );
                return;
            }
        }
        rep.sizes.push((self.scope_name(lp), states.len()));
        // Future-admissible sets (fixpoint over the monotone state graph).
        let admitted = |s: &AState| -> BTreeSet<usize> {
            let mut a = BTreeSet::new();
            for (k, &x) in locals.iter().enumerate() {
                if s.v[k] != 0 {
                    a.insert(x);
                }
            }
            for ci in 0..children.len() {
                if s.v[locals.len() + ci] != 0 {
                    a.insert(usize::MAX - ci);
                }
            }
            a
        };
        let adm: Vec<BTreeSet<usize>> = states.iter().map(admitted).collect();
        let mut fa: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); states.len()];
        loop {
            let mut changed = false;
            for i in (0..states.len()).rev() {
                let mut acc = fa[i].clone();
                for &j in &succ[i] {
                    acc.extend(adm[j].difference(&adm[i]).copied());
                    acc.extend(fa[j].iter().copied());
                }
                if acc.len() != fa[i].len() {
                    fa[i] = acc;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        // Checks.
        for (i, s) in states.iter().enumerate() {
            self.check_state(&sc, s, &fa[i], rep);
        }
        // Once-per-parent-visit gate outcomes of this loop.
        if let Some(l) = lp {
            let mut once = BTreeSet::new();
            for &g in &locals {
                for (r, sp) in self.res[g].iter().enumerate() {
                    if sp.disp != Disp::Resolved || !sp.is_gate() {
                        continue;
                    }
                    let r = u16::try_from(r).unwrap();
                    let repeats = states.iter().any(|s| {
                        self.status(&sc, s, g, None) == AS::Settled(r) && self.continuing(&sc, s)
                    });
                    if !repeats {
                        once.insert((g, r));
                    }
                }
            }
            let mut gen = once.clone();
            for &c in &children {
                let child = &self.scopes[&Some(c)];
                for &y in &child.visible {
                    let rs: Vec<u16> = if m.nodes[y].kind == Kind::Exhaustion {
                        vec![0]
                    } else {
                        (0..u16::try_from(self.res[y].len()).unwrap()).collect()
                    };
                    for r in rs {
                        let repeats = states.iter().any(|s| {
                            self.status(&sc, s, y, None) == AS::Settled(r)
                                && self.continuing(&sc, s)
                        });
                        if !repeats {
                            let key = if m.nodes[y].kind == Kind::Exhaustion {
                                u16::MAX
                            } else {
                                r
                            };
                            gen.insert((y, key));
                        }
                    }
                }
            }
            self.once.insert(l, once);
            self.once_gen.insert(l, gen);
        }
        // Projections for the parent.
        if lp.is_some() {
            let mut pidx: HashMap<Vec<AS>, usize> = HashMap::new();
            let mut of_state = vec![0usize; states.len()];
            for (i, s) in states.iter().enumerate() {
                let p: Vec<AS> = sc
                    .visible
                    .iter()
                    .map(|&y| self.status(&sc, s, y, Some(&fa[i])))
                    .collect();
                let id = *pidx.entry(p.clone()).or_insert_with(|| {
                    sc.projs.push(p);
                    sc.proj_succ.push(BTreeSet::new());
                    sc.projs.len() - 1
                });
                of_state[i] = id;
            }
            for (i, ss) in succ.iter().enumerate() {
                for &j in ss {
                    if of_state[i] != of_state[j] {
                        sc.proj_succ[of_state[i]].insert(of_state[j]);
                    }
                }
            }
            rep.sizes.push((
                format!("{} (projected)", self.scope_name(lp)),
                sc.projs.len(),
            ));
        }
        sc.states = states;
        self.scopes.insert(lp, sc);
    }

    fn scope_name(&self, lp: Option<usize>) -> String {
        lp.map_or("root".into(), |l| {
            self.m.nodes[self.m.loops[l].entry].name.clone()
        })
    }

    /// Deterministic cohort results (static groups) applied eagerly.
    fn closure(&self, sc: &ScopeAn, s: &mut AState) {
        let m = self.m;
        loop {
            let mut changed = false;
            for (k, &g) in sc.locals.iter().enumerate() {
                if s.v[k] != 0 {
                    continue;
                }
                let Some(c) = &m.nodes[g].cohort else {
                    continue;
                };
                if c.site.is_some() {
                    continue;
                }
                let sts: Vec<AS> = c
                    .members
                    .iter()
                    .map(|&mm| self.status(sc, s, mm, None))
                    .collect();
                if !sts.iter().all(|x| matches!(x, AS::Settled(_))) {
                    continue;
                }
                let names: Vec<Vec<String>> = c
                    .members
                    .iter()
                    .zip(&sts)
                    .map(|(&mm, st)| match st {
                        AS::Settled(r) => self
                            .spec_of(mm, *r)
                            .map_or(vec!["cancelled".into()], ResultSpec::member_labels),
                        _ => unreachable!(),
                    })
                    .collect();
                let settled_names: Vec<Vec<String>> = names
                    .iter()
                    .filter(|r| !r.contains(&"cancelled".to_string()))
                    .cloned()
                    .collect();
                let stopped = c.fail_fast.as_ref().is_some_and(|ff| {
                    stop_fires_members(ff, &settled_names, c.members.len() as u64)
                });
                let r = if c.outcomes.is_empty() {
                    0
                } else {
                    let set: Vec<String> = evaluate_members(&c.outcomes, &names, stopped)
                        .into_iter()
                        .collect();
                    let i = self.res[g]
                        .iter()
                        .position(|sp| sp.outcomes == set)
                        .expect("the cohort alphabet holds every reachable outcome set");
                    u16::try_from(i).unwrap()
                };
                s.v[k] = r + 2;
                changed = true;
            }
            if !changed {
                break;
            }
        }
    }

    fn transitions(&self, sc: &ScopeAn, s: &AState) -> Vec<AState> {
        let m = self.m;
        let mut out = vec![];
        for (k, &x) in sc.locals.iter().enumerate() {
            let node = &m.nodes[x];
            match s.v[k] {
                0 => {
                    let is_entry = sc.lp.is_some_and(|l| m.loops[l].entry == x);
                    if is_entry {
                        continue;
                    }
                    match node.kind {
                        Kind::Summon | Kind::Site => {
                            if m.alts[x].iter().any(|a| self.holds(sc, s, x, a, false)) {
                                // A site runs nothing: it settles at once.
                                let next = if node.kind == Kind::Site {
                                    2..u16::try_from(self.res[x].len()).unwrap() + 2
                                } else {
                                    1..2
                                };
                                for v in next {
                                    let mut t = s.clone();
                                    t.v[k] = v;
                                    out.push(t);
                                }
                            }
                        }
                        Kind::Gather | Kind::Group => {
                            let c = node.cohort.as_ref().unwrap();
                            if let Some(site) = c.site {
                                if self.expanded(sc, s, site) {
                                    let mut rs: Vec<u16> =
                                        (0..u16::try_from(self.res[x].len()).unwrap()).collect();
                                    if node.kind == Kind::Group && c.fail_fast.is_some() {
                                        rs = (0..u16::try_from(self.res[x].len()).unwrap())
                                            .collect();
                                    }
                                    for r in rs {
                                        let mut t = s.clone();
                                        t.v[k] = r + 2;
                                        out.push(t);
                                    }
                                }
                            }
                        }
                        Kind::Exhaustion => {}
                    }
                }
                1 => {
                    for r in 0..u16::try_from(self.res[x].len()).unwrap() {
                        let mut t = s.clone();
                        t.v[k] = r + 2;
                        out.push(t);
                    }
                    // Fail-fast cancellation of a pending member.
                    if let Some(g) = node.group_of {
                        let c = m.nodes[g].cohort.as_ref().unwrap();
                        if let Some(ff) = &c.fail_fast {
                            let names: Vec<Vec<String>> = c
                                .members
                                .iter()
                                .filter_map(|&mm| match self.status(sc, s, mm, None) {
                                    AS::Settled(r) => {
                                        self.spec_of(mm, r).map(ResultSpec::member_labels)
                                    }
                                    _ => None,
                                })
                                .collect();
                            if stop_fires_members(ff, &names, c.members.len() as u64) {
                                let mut t = s.clone();
                                t.v[k] = CANCEL + 2;
                                out.push(t);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for (ci, &c) in sc.children.iter().enumerate() {
            let k = sc.locals.len() + ci;
            let child = &self.scopes[&Some(c)];
            match s.v[k] {
                0 => {
                    let e = m.loops[c].entry;
                    if m.alts[e].iter().any(|a| self.holds(sc, s, e, a, true)) {
                        let mut t = s.clone();
                        t.v[k] = 1;
                        out.push(t);
                    }
                }
                1 => {
                    for pid in 0..child.projs.len() {
                        let mut t = s.clone();
                        t.v[k] = u16::try_from(pid).unwrap() + 2;
                        out.push(t);
                    }
                }
                v => {
                    for &pid in &child.proj_succ[(v - 2) as usize] {
                        let mut t = s.clone();
                        t.v[k] = u16::try_from(pid).unwrap() + 2;
                        out.push(t);
                    }
                }
            }
        }
        out
    }

    fn check_state(&self, sc: &ScopeAn, s: &AState, fa: &BTreeSet<usize>, rep: &mut CheckReport) {
        let m = self.m;
        let entry = sc.lp.map(|l| m.loops[l].entry);
        // Consumers evaluated in this scope: local non-entry nodes, and the
        // visit-1 alternatives of child loop entries.
        let mut consumers: Vec<(usize, bool, bool)> = vec![];
        for (k, &x) in sc.locals.iter().enumerate() {
            if Some(x) != entry && matches!(m.nodes[x].kind, Kind::Summon | Kind::Site) {
                consumers.push((x, false, s.v[k] == 0));
            }
        }
        for (ci, &c) in sc.children.iter().enumerate() {
            consumers.push((m.loops[c].entry, true, s.v[sc.locals.len() + ci] == 0));
        }
        for &(x, visit1, unadmitted) in &consumers {
            let holding: Vec<usize> = (0..m.alts[x].len())
                .filter(|&i| self.holds(sc, s, x, &m.alts[x][i], visit1))
                .collect();
            if holding.len() >= 2 {
                rep.refuse(
                    "NonExclusiveAlternatives",
                    format!(
                        "{}: alternatives {holding:?} co-hold in a reachable state",
                        m.nodes[x].name
                    ),
                );
            }
            if !unadmitted {
                continue;
            }
            for &ai in &holding {
                for (i, inp) in m.nodes[x].inputs.iter().enumerate() {
                    if !inp.optional || m.undeliverable.contains(&(x, i)) {
                        continue;
                    }
                    let Some(p) = inp.src.producer() else {
                        continue;
                    };
                    if !visit1 && self.bypass_candidate(x, i, p) {
                        // Revision 8.2 (V3): is `p` impossible in this visit
                        // in this state satisfying alternative `ai`?
                        let imp =
                            matches!(self.status(sc, s, p, Some(fa)), AS::Unadm { may: false });
                        let mut b = self.bypass.borrow_mut();
                        let e = b.entry((x, i, ai)).or_insert((false, false));
                        if imp {
                            e.0 = true;
                        } else {
                            e.1 = true;
                        }
                    }
                    if inp.back_edge {
                        // §4.1 revision 8.2: the decided rule in the reader's
                        // current visit, for previous-visit inputs too.
                        let here = match m.cfg.decided_current {
                            DecidedCurrent::Skip => false,
                            DecidedCurrent::Literal => !visit1,
                            DecidedCurrent::Ancestors => !visit1 && m.upstream_in_visit(p, x),
                        };
                        if !here {
                            continue;
                        }
                    }
                    self.flag_if_cancelled(sc, s, x, i, p, rep);
                    if !self.decided(sc, s, p, fa) {
                        rep.refuse(
                            "UndecidedOptionalInput",
                            format!(
                                "{} input {i}: {} may still be running at the anchor",
                                m.nodes[x].name, m.nodes[p].name
                            ),
                        );
                    }
                }
            }
        }
        // §4.9 item 2 / §5.2 "Templates", revision 8 (round 3, Mo6): in a
        // state where the site has a membership, each template input other than
        // `expansion.item` comes from a strict skeleton ancestor of the
        // site, or from a producer that can never be admitted in this visit.
        if m.cfg.template_inputs == TemplateInputs::Ancestors {
            for t in 0..m.nodes.len() {
                let Some(site) = m.nodes[t].template_of else {
                    continue;
                };
                if !sc.locals.contains(&site) || !self.expanded(sc, s, site) {
                    continue;
                }
                for (i, inp) in m.nodes[t].inputs.iter().enumerate() {
                    let Some(p) = inp.src.producer() else {
                        continue;
                    };
                    if p == site || m.anc[p][site] {
                        continue;
                    }
                    if !matches!(self.status(sc, s, p, Some(fa)), AS::Unadm { may: false }) {
                        rep.refuse(
                            "TemplateInputNotAncestor",
                            format!(
                                "{} input {i}: {} is not a skeleton ancestor of site {} and can be admitted in its visit; nothing orders the read",
                                m.nodes[t].name, m.nodes[p].name, m.nodes[site].name
                            ),
                        );
                    }
                }
            }
        }
        if let Some(e) = entry {
            let dp_alts: Vec<usize> = (0..m.again_alts[e].len())
                .filter(|&i| self.dp_holds(sc, s, &m.again_alts[e][i]))
                .collect();
            if dp_alts.len() >= 2 {
                rep.refuse(
                    "NonExclusiveAlternatives",
                    format!(
                        "{}: again alternatives {dp_alts:?} co-hold",
                        m.nodes[e].name
                    ),
                );
            }
            // Revision 8.2 (V2): a previous-visit input of an exact-reuse
            // member whose producer can never be admitted in some
            // continuing visit does not vary.
            if !s.last && !dp_alts.is_empty() {
                for x in 0..m.nodes.len() {
                    if !m.nodes[x].reuse_exact {
                        continue;
                    }
                    for (i, inp) in m.nodes[x].inputs.iter().enumerate() {
                        let (true, Some(p)) = (inp.back_edge, inp.src.producer()) else {
                            continue;
                        };
                        if inp.be_loop == sc.lp
                            && matches!(self.status(sc, s, p, Some(fa)), AS::Unadm { may: false })
                        {
                            self.conditional_prev.borrow_mut().insert((x, i));
                        }
                    }
                }
            }
            // Back-edge inputs decided (§4.4 / §4.1).
            if !s.last && !dp_alts.is_empty() {
                let at_anchor = m.cfg.back_edge_decided == BackEdgeDecided::Anchor;
                let prev_ok = m.nodes[e].states.iter().all(|stc| match &stc.previous {
                    SrcC::Slot(p, slot) => match self.status(sc, s, *p, None) {
                        AS::Settled(r) => self
                            .spec_of(*p, r)
                            .is_some_and(|sp| sp.slots.contains(slot)),
                        _ => false,
                    },
                    _ => true,
                });
                if !at_anchor || prev_ok {
                    // Revision 8: previous-visit inputs of any member of
                    // this loop, decided when visit n+1 is admitted (§4.4).
                    for x in 0..m.nodes.len() {
                        for (i, inp) in m.nodes[x].inputs.iter().enumerate() {
                            if !inp.back_edge
                                || (x != e && inp.be_loop != sc.lp)
                                || m.undeliverable.contains(&(x, i))
                            {
                                continue;
                            }
                            let Some(p) = inp.src.producer() else {
                                continue;
                            };
                            self.flag_if_cancelled(sc, s, x, i, p, rep);
                            if !self.decided(sc, s, p, fa) {
                                rep.refuse(
                                    "UndecidedBackEdgeInput",
                                    format!(
                                        "{} input {i}: {} may still be running at the decision point",
                                        m.nodes[x].name, m.nodes[p].name
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            // §7.1/§7.2: again alternatives exclude continuation-reaching exits.
            if self.continuing(sc, s) {
                let l = sc.lp.unwrap();
                for x in 0..m.nodes.len() {
                    if self.in_subtree(x, sc.lp) || !reaches_continuation(m, x, l) {
                        continue;
                    }
                    for alt in &m.alts[x] {
                        let inner: Vec<usize> = alt
                            .frontier
                            .iter()
                            .copied()
                            .filter(|&f| self.in_subtree(f, sc.lp))
                            .collect();
                        if inner.is_empty() {
                            continue;
                        }
                        let ok = inner.iter().all(|&f| self.settled(sc, s, f))
                            && alt
                                .atoms
                                .iter()
                                .filter(|a| self.in_subtree(a.producer(), sc.lp))
                                .all(|a| self.atom_true(sc, s, a));
                        if ok {
                            rep.refuse(
                                "ExitNotExclusiveWithAgain",
                                format!(
                                    "{} can exit {} on a continuing visit",
                                    m.nodes[x].name, m.nodes[e].name
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    /// §4.1 revision 4: an optional input is timing-dependent when its
    /// producer can be cancelled in a reachable state satisfying the
    /// alternative.
    fn flag_if_cancelled(
        &self,
        sc: &ScopeAn,
        s: &AState,
        x: usize,
        i: usize,
        p: usize,
        rep: &mut CheckReport,
    ) {
        let m = self.m;
        if m.cfg.timing_flag != TimingFlag::Reachable || !is_ff_member(m, p) {
            return;
        }
        if self.status(sc, s, p, None) == AS::Settled(CANCEL) {
            rep.flagged.insert((m.nodes[x].name.clone(), i));
            rep.notes.push(format!(
                "{} input {i}: timing-dependent member read of {}",
                m.nodes[x].name, m.nodes[p].name
            ));
        }
    }

    /// Revision 8.2 (§4.4 step 3, V3): an optional in-loop input that the
    /// required-skeleton construction left same-visit (or that an earlier
    /// pass classified as bypassed): its producer is a required-skeleton
    /// ancestor of the reader, and they share a loop.
    fn bypass_candidate(&self, x: usize, i: usize, p: usize) -> bool {
        let m = self.m;
        let inp = &m.nodes[x].inputs[i];
        m.cfg.prev_visit == crate::config::PrevVisitRule::RequiredSkeletonBypass
            && (!inp.back_edge || m.bypassed.contains(&(x, i)))
            && matches!(inp.src, SrcC::Slot(..) | SrcC::Evidence(..) | SrcC::Disp(_))
            && m.nodes[x].kind == Kind::Summon
            && m.nodes[x].template_of.is_none()
            && p != x
            && m.upstream_in_visit(p, x)
    }

    /// The optional source's producer is settled, or can never be admitted
    /// in this visit (§4.1 "decided at the anchor").
    fn decided(&self, sc: &ScopeAn, s: &AState, p: usize, fa: &BTreeSet<usize>) -> bool {
        let m = self.m;
        if Self::slot(sc, p).is_some_and(|i| i >= sc.locals.len()) {
            // Outer: decided only if it precedes this scope's visit.
            return sc.lp.is_some_and(|l| m.anc[p][m.loops[l].entry]);
        }
        match self.status(sc, s, p, Some(fa)) {
            AS::Settled(_) | AS::Unadm { may: false } => true,
            AS::Pending | AS::Unknown | AS::Unadm { may: true } => false,
        }
    }
}

// ── §5.2 revision 6: computed scope ──────────────────────────────────────

impl Analyzer<'_> {
    /// Node `y`'s settlement in scope state `s`: `Some(Some(r))` settled with
    /// result `r`, `Some(None)` not (yet) settled, `None` not visible here.
    fn settled_as(&self, sc: &ScopeAn, s: &AState, y: usize) -> Option<Option<u16>> {
        let m = self.m;
        if let Some(l) = sc.lp {
            if m.nodes[y].exh_of == Some(l) {
                return Some(self.exhausted(sc, s).then_some(0));
            }
        }
        if let Some(i) = Self::slot(sc, y) {
            let v = s.v[i];
            return Some((v >= 2).then(|| v - 2));
        }
        for (ci, &c) in sc.children.iter().enumerate() {
            if self.in_subtree(y, Some(c))
                || m.nodes[y].exh_of.is_some_and(|el| m.loop_encloses(c, el))
            {
                let v = s.v[sc.locals.len() + ci];
                if v < 2 {
                    return Some(None);
                }
                let child = &self.scopes[&Some(c)];
                let k = child.visible.iter().position(|&z| z == y)?;
                return match child.projs[(v - 2) as usize][k] {
                    AS::Settled(r) => Some(Some(r)),
                    AS::Unknown => None,
                    AS::Pending | AS::Unadm { .. } => Some(None),
                };
            }
        }
        None
    }

    /// §5.2: the fact "`p` settled with a result in `rs`" is a once fact of
    /// loop `l` when no reachable state of `l`'s §7.1 scope has it settled on
    /// a visit that continues. A fact the scope cannot see is not shown once.
    fn once_in(&self, l: usize, p: usize, rs: &[u16]) -> bool {
        let sc = &self.scopes[&Some(l)];
        !sc.states.iter().any(|s| {
            self.continuing(sc, s)
                && match self.settled_as(sc, s, p) {
                    Some(Some(r)) => rs.contains(&r),
                    Some(None) => false,
                    None => true,
                }
        })
    }

    /// The fact occurs in some reachable state of its producer's scope.
    fn occurs(&self, p: usize, rs: &[u16]) -> bool {
        let Some(l) = self.m.scope[p] else {
            return true;
        };
        let sc = &self.scopes[&Some(l)];
        sc.states
            .iter()
            .any(|s| matches!(self.settled_as(sc, s, p), Some(Some(r)) if rs.contains(&r)))
    }

    /// §5.2 lifting: start at the producer's scope and move out while the
    /// fact is a once fact of the current loop.
    fn lift(&self, p: usize, rs: &[u16]) -> Option<usize> {
        let mut cur = self.m.scope[p];
        while let Some(l) = cur {
            if !self.once_in(l, p, rs) {
                break;
            }
            cur = self.m.loops[l].parent;
        }
        cur
    }
}

/// The scope alternatives of a node: what each of its admissions (or, for a
/// record, what it summarizes) is anchored on, with the `AltC` whose atoms
/// and slots restrict the facts.
fn scope_alts(m: &Model, x: usize) -> Vec<(ScopeAltKind, Vec<usize>, Option<&AltC>)> {
    let node = &m.nodes[x];
    if let Some(l) = node.exh_of {
        let e = m.loops[l].entry;
        let mut dp: Vec<usize> = m.again_alts[e]
            .iter()
            .flat_map(|a| a.dp.iter().copied())
            .collect();
        dp.sort_unstable();
        dp.dedup();
        return vec![(ScopeAltKind::Record, dp, None)];
    }
    if let Some(c) = &node.cohort {
        let fr = match c.site {
            Some(site) => vec![m.nodes[site].site.as_ref().unwrap().template],
            None => c.members.clone(),
        };
        return vec![(ScopeAltKind::Record, fr, None)];
    }
    if let Some(site) = node.template_of {
        match m.cfg.template_inputs {
            // Revision 8: template inputs come from site ancestors (or
            // impossible producers, checked per state) and resolve through
            // the site's history; only the site anchors a member.
            TemplateInputs::Off | TemplateInputs::Ancestors => {
                return vec![(ScopeAltKind::Record, vec![site], None)]
            }
            TemplateInputs::ScopeConsistency => {
                // §5.2 revision 7: every input other than `expansion.item`
                // counts as a frontier fact, for scope consistency only.
                let mut ins: Vec<usize> = node
                    .inputs
                    .iter()
                    .filter_map(|i| i.src.producer())
                    .collect();
                ins.sort_unstable();
                ins.dedup();
                return vec![
                    (ScopeAltKind::Record, vec![site], None),
                    (ScopeAltKind::TemplateInputs, ins, None),
                ];
            }
            TemplateInputs::Frontier | TemplateInputs::Pruned => {
                let mut reqs = vec![site];
                for i in &node.inputs {
                    if !i.optional || m.cfg.template_inputs == TemplateInputs::Pruned {
                        reqs.extend(i.src.producer());
                    }
                }
                reqs.sort_unstable();
                reqs.dedup();
                return vec![(ScopeAltKind::Template, m.frontier(&reqs), None)];
            }
        }
    }
    m.alts[x]
        .iter()
        .map(|a| (ScopeAltKind::When, a.frontier.clone(), Some(a)))
        .chain(
            m.again_alts[x]
                .iter()
                .map(|a| (ScopeAltKind::Again, a.frontier.clone(), Some(a))),
        )
        .collect()
}

/// The results of `p` under which consumer `x`'s alternative can be anchored
/// on it: its atoms on `p` hold, and the slots `x` requires of `p` exist.
fn fact_results(
    an: &Analyzer,
    x: usize,
    kind: ScopeAltKind,
    alt: Option<&AltC>,
    p: usize,
) -> Vec<u16> {
    let m = an.m;
    if m.nodes[p].kind == Kind::Exhaustion {
        return vec![0];
    }
    let mut slots: Vec<&String> = vec![];
    if kind != ScopeAltKind::Record {
        for i in &m.nodes[x].inputs {
            // A guarded slot is required only when its label holds, so it
            // does not narrow the results this admission is anchored on.
            if let SrcC::Slot(q, sl) = &i.src {
                if *q == p && !i.optional && !i.back_edge && i.selected_by.is_none() {
                    slots.push(sl);
                }
            }
        }
        for st in &m.nodes[x].states {
            let src = match kind {
                ScopeAltKind::Again => &st.previous,
                _ => &st.initial,
            };
            if let SrcC::Slot(q, sl) = src {
                if *q == p {
                    slots.push(sl);
                }
            }
        }
    }
    let mut out: Vec<u16> = an.res[p]
        .iter()
        .enumerate()
        .filter(|(_, sp)| {
            alt.is_none_or(|a| {
                a.atoms
                    .iter()
                    .filter(|at| at.producer() == p)
                    .all(|at| atom_ok(at, sp))
            }) && slots.iter().all(|sl| sp.slots.contains(sl))
        })
        .map(|(r, _)| u16::try_from(r).unwrap())
        .collect();
    if kind == ScopeAltKind::Record {
        out.push(CANCEL);
    }
    out
}

/// The deepest of several scopes (the root is the shallowest).
fn deepest(m: &Model, v: &[Option<usize>]) -> Option<usize> {
    v.iter()
        .copied()
        .max_by_key(|l| l.map_or(0, |l| m.loops[l].depth + 1))
        .flatten()
}

/// Scope `a` is `b` or encloses it.
fn scope_encloses(m: &Model, a: Option<usize>, b: Option<usize>) -> bool {
    match a {
        None => true,
        Some(la) => b.is_some_and(|lb| m.loop_encloses(la, lb)),
    }
}

/// Every pair of scopes is comparable: they lie on one nesting chain.
fn on_one_chain(m: &Model, v: &[Option<usize>]) -> bool {
    v.iter().all(|&a| {
        v.iter()
            .all(|&b| scope_encloses(m, a, b) || scope_encloses(m, b, a))
    })
}

/// A scope alternative's frontier facts as (producer, lifted scope).
type LiftedAlt = (ScopeAltKind, Vec<(usize, Option<usize>)>);

/// One round of §5.2 revision 6 under the model's current placement: the
/// lifted scope of every frontier fact, the scope that implies for every
/// non-member, and the loops each fact lifted out of.
#[must_use]
pub fn computed_scopes(m: &Model) -> (Vec<Option<usize>>, ScopeInfo) {
    let n = m.nodes.len();
    let mut rep = CheckReport::default();
    let mut order: Vec<usize> = (0..m.loops.len()).collect();
    order.sort_by_key(|&l| std::cmp::Reverse(m.loops[l].depth));
    // Once facts (and so lifting) come from `an`; §7.3 satisfiability of an
    // `again` atom from `derived`, the analysis over the derived alphabets.
    let mut an = if m.cfg.alphabet_independent {
        Analyzer::all_failures(m)
    } else {
        Analyzer::new(m)
    };
    let mut derived = m.cfg.alphabet_independent.then(|| Analyzer::new(m));
    for &l in &order {
        an.analyze(Some(l), &mut rep);
        if let Some(d) = &mut derived {
            d.analyze(Some(l), &mut rep);
        }
    }
    let lifted: Vec<Vec<LiftedAlt>> = (0..n)
        .map(|x| {
            scope_alts(m, x)
                .into_iter()
                .map(|(kind, fr, alt)| {
                    let v = fr
                        .iter()
                        .map(|&p| (p, an.lift(p, &fact_results(&an, x, kind, alt, p))))
                        .collect();
                    (kind, v)
                })
                .collect()
        })
        .collect();
    let mut scope = m.scope.clone();
    for x in 0..n {
        let node = &m.nodes[x];
        if m.ctx[x].is_some() || node.exh_of.is_some() || node.template_of.is_some() {
            continue;
        }
        let all: Vec<Option<usize>> = lifted[x]
            .iter()
            .flat_map(|(_, v)| v.iter().map(|f| f.1))
            .collect();
        scope[x] = deepest(m, &all);
    }
    for x in 0..n {
        if let (Some(site), None) = (m.nodes[x].template_of, m.ctx[x]) {
            scope[x] = scope[site];
        }
    }
    // The loops a fact lifted out of: directly (`own`), or inherited from its
    // producer's frontier facts. An entry's `again` facts come from the
    // previous visit of its own loop, so exits of loops inside it there are
    // other instances and are not inherited.
    let own = |p: usize, l: Option<usize>| -> BTreeSet<usize> {
        let inner = m.enclosing(scope[p]);
        let outer = m.enclosing(l);
        inner.difference(&outer).copied().collect()
    };
    let mut nx: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    loop {
        let mut changed = false;
        for p in 0..n {
            let mut acc = BTreeSet::new();
            for (kind, facts) in &lifted[p] {
                if *kind == ScopeAltKind::TemplateInputs {
                    continue;
                }
                for &(q, lq) in facts {
                    let mut e = own(q, lq);
                    e.extend(nx[q].iter().copied());
                    if *kind == ScopeAltKind::Again {
                        let lp = m.nodes[p].entry_of.unwrap();
                        e.retain(|&l| !m.loop_encloses(lp, l));
                    }
                    acc.extend(e);
                }
            }
            let enc = m.enclosing(scope[p]);
            acc.retain(|l| !enc.contains(l));
            if acc != nx[p] {
                nx[p] = acc;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let alts = (0..n)
        .map(|x| {
            lifted[x]
                .iter()
                .map(|(kind, facts)| {
                    let fs = facts
                        .iter()
                        .map(|&(q, lq)| {
                            let mut exits = own(q, lq);
                            exits.extend(nx[q].iter().copied());
                            if *kind == ScopeAltKind::Again {
                                let lp = m.nodes[x].entry_of.unwrap();
                                exits.retain(|&l| !m.loop_encloses(lp, l));
                            }
                            FactScope {
                                producer: q,
                                lifted: lq,
                                exits,
                            }
                        })
                        .collect();
                    (*kind, fs)
                })
                .collect()
        })
        .collect();
    let again_atoms = (0..n)
        .map(|x| {
            let mut v = vec![];
            for alt in &m.again_alts[x] {
                for a in &alt.atoms {
                    let p = a.producer();
                    let rs: Vec<u16> = an.res[p]
                        .iter()
                        .enumerate()
                        .filter(|(_, sp)| atom_ok(a, sp))
                        .map(|(r, _)| u16::try_from(r).unwrap())
                        .collect();
                    let gate = match a {
                        AtomC::Outcome(..) | AtomC::OutcomeAny(..) => {
                            m.nodes[p].cohort.is_some()
                                || m.nodes[p].alphabet.iter().any(|r| r.is_gate())
                        }
                        AtomC::Exhausted(_) => true,
                        _ => false,
                    };
                    let occurs = match &derived {
                        None => an.occurs(p, &rs),
                        Some(d) => {
                            let rs: Vec<u16> = d.res[p]
                                .iter()
                                .enumerate()
                                .filter(|(_, sp)| atom_ok(a, sp))
                                .map(|(r, _)| u16::try_from(r).unwrap())
                                .collect();
                            d.occurs(p, &rs)
                        }
                    };
                    v.push(AgainAtom {
                        producer: p,
                        lifted: an.lift(p, &rs),
                        gate,
                        occurs,
                    });
                }
            }
            v
        })
        .collect();
    (
        scope,
        ScopeInfo {
            alts,
            again_atoms,
            converged: false,
        },
    )
}

/// The revision-6 checks of §7.1: every node's computed scope is well defined
/// (one nesting chain, agreeing alternatives, scope consistency), and every
/// join satisfies §5.4 rule 5's uniform-lifting rule. Also §7.2 rule 2 in
/// §5.2's terms, and the §7.3 side-branch report.
fn scope_checks(m: &Model, rep: &mut CheckReport) {
    let Some(info) = &m.scopes else { return };
    if !info.converged {
        rep.refuse(
            "ScopeNotConverged",
            "computed scopes did not reach a fixpoint".into(),
        );
    }
    let names =
        |v: &[Option<usize>]| -> Vec<String> { v.iter().map(|&l| m.loop_name(l)).collect() };
    for x in 0..m.nodes.len() {
        let node = &m.nodes[x];
        if node.exh_of.is_some() {
            continue;
        }
        let name = &node.name;
        let free = m.ctx[x].is_none() && node.template_of.is_none();
        let alts = &info.alts[x];
        if free {
            let mut per_alt = vec![];
            for (_, facts) in alts {
                let ls: Vec<Option<usize>> = facts.iter().map(|f| f.lifted).collect();
                if !on_one_chain(m, &ls) {
                    rep.refuse(
                        "ScopesNotOnOneChain",
                        format!(
                            "{name}: frontier facts {:?} lift to {:?}, which are not on one nesting chain",
                            facts.iter().map(|f| m.nodes[f.producer].name.clone()).collect::<Vec<_>>(),
                            names(&ls)
                        ),
                    );
                }
                per_alt.push(deepest(m, &ls));
            }
            let all: Vec<Option<usize>> = alts
                .iter()
                .flat_map(|(_, facts)| facts.iter().map(|f| f.lifted))
                .collect();
            if m.cfg.alternative_scopes == AlternativeScopes::DeepestOnOneChain
                && alts.len() > 1
                && !on_one_chain(m, &all)
                && alts.iter().all(|(_, facts)| {
                    on_one_chain(m, &facts.iter().map(|f| f.lifted).collect::<Vec<_>>())
                })
            {
                // §5.2 revision 7: one nesting chain across all alternatives.
                rep.refuse(
                    "ScopesNotOnOneChain",
                    format!(
                        "{name}: its alternatives lift to {:?}, which are not on one nesting chain",
                        names(&per_alt)
                    ),
                );
            }
            if m.cfg.alternative_scopes == AlternativeScopes::Agree
                && per_alt.iter().any(|&a| a != per_alt[0])
            {
                rep.refuse(
                    "AlternativeScopesDisagree",
                    format!(
                        "{name}: its alternatives give the scopes {:?}",
                        names(&per_alt)
                    ),
                );
            }
            if let (Some(l), Kind::Summon) = (m.scope[x], node.kind) {
                rep.notes.push(format!(
                    "{name}: side branch, admitted once per visit of {}",
                    m.loop_name(Some(l))
                ));
                // §7.2 rule 2 in §5.2's terms: a non-member scoped to a loop
                // reaches no later sibling's entry of any loop on its chain.
                for k in m.enclosing(Some(l)) {
                    for (j, lj) in m.loops.iter().enumerate() {
                        if j != k && lj.parent == m.loops[k].parent && m.anc[x][lj.entry] {
                            rep.refuse(
                                "ExitNotGated",
                                format!(
                                    "{name} has scope {} and reaches {}, the entry of a later sibling of {}",
                                    m.loop_name(Some(l)),
                                    m.nodes[lj.entry].name,
                                    m.loop_name(Some(k))
                                ),
                            );
                        }
                    }
                }
            }
        } else {
            for (kind, facts) in alts {
                if *kind == ScopeAltKind::Record {
                    continue;
                }
                for f in facts {
                    if !scope_encloses(m, f.lifted, m.scope[x]) {
                        rep.refuse(
                            "ScopeInconsistent",
                            format!(
                                "{name}: frontier fact {} is local to {}, which is neither {name}'s scope {} nor encloses it; anchor it on a once fact of {}",
                                m.nodes[f.producer].name,
                                m.loop_name(f.lifted),
                                m.loop_name(m.scope[x]),
                                m.loop_name(f.lifted)
                            ),
                        );
                    }
                }
            }
        }
        if m.cfg.uniform_lifting {
            for (kind, facts) in alts {
                if matches!(kind, ScopeAltKind::Record | ScopeAltKind::TemplateInputs) {
                    continue;
                }
                for l in 0..m.loops.len() {
                    let local = facts
                        .iter()
                        .find(|f| f.lifted.is_some_and(|fl| m.loop_encloses(l, fl)));
                    let out = facts.iter().find(|f| f.exits.contains(&l));
                    if let (Some(a), Some(b)) = (local, out) {
                        rep.refuse(
                            "UniformLiftingViolated",
                            format!(
                                "{name} joins {}, local to each visit of {}, with {}, which lifted out of it",
                                m.nodes[a.producer].name,
                                m.loop_name(Some(l)),
                                m.nodes[b.producer].name
                            ),
                        );
                    }
                }
            }
        }
    }
}
