//! The plan's §2 specimens, the spike plan's §4 cases, and the finding cases.
//! Each is built literally from the plan's TOML, with result alphabets chosen
//! to keep exploration bounded (documented per specimen).

use crate::cohort::{all, at_least, fewer_than, Threshold};
use crate::ritual::{after, any, disp, exhausted, fail_fast, outcome, Disp, Ritual};

/// §2.1 repair on a bad artifact.
#[must_use]
pub fn repair() -> Ritual {
    let mut r = Ritual::new("repair");
    r.summon("a")
        .input("project.capture")
        .ok(&["context"])
        .crash();
    r.summon("b")
        .input("a.context")
        .ok(&["file"])
        .contract("slot_missing", &[])
        .contract("slot_kind_mismatch", &["file"])
        .crash();
    r.summon("d").input("b.file").ok(&[]);
    r.summon("c")
        .when(any(vec![
            disp("b", Disp::ContractFailed, Some("slot_missing")),
            disp("b", Disp::ContractFailed, Some("slot_kind_mismatch")),
        ]))
        .input("a.context")
        .input("b.disposition")
        .evidence_opt("b.file")
        .ok(&[]);
    r
}

/// §2.2 review loop. `check_crash` adds `execution_failed` to `check`.
#[must_use]
pub fn review_loop(check_crash: bool) -> Ritual {
    let mut r = Ritual::new("review-loop");
    r.summon("prepare").input("project.capture").ok(&["plan"]);
    r.summon("review")
        .max(10)
        .again(outcome("decide", "revise"))
        .state("plan", "prepare.plan", "fold.plan")
        .input("review.state.plan")
        .input("review.iteration.number")
        .ok(&["notes"]);
    r.summon("summarize").input("review.notes").ok(&["summary"]);
    let c = r.summon("check");
    c.input("review.notes").ok(&["findings"]);
    if check_crash {
        c.crash();
    }
    r.summon("decide")
        .input("summarize.summary")
        .input("check.findings")
        .input("review.iteration.number")
        .input("review.iteration.max_visits")
        .out("revise", &["assessment"])
        .out("done", &["assessment"]);
    r.summon("fold")
        .when(outcome("decide", "revise"))
        .input("review.state.plan")
        .input("decide.assessment")
        .ok(&["plan"]);
    r.summon("report")
        .when(any(vec![outcome("decide", "done"), exhausted("review")]))
        .input("review.state.plan")
        .input("decide.assessment")
        .ok(&["out"]);
    r
}

#[derive(Clone, Debug)]
pub struct FeatureOpts {
    /// Model the fan-out as an expansion site (else a static two-member group).
    pub expansion: bool,
    pub populations: Vec<u32>,
    /// Which suites may answer `fail` (unit, integration, e2e).
    pub suite_fail: [bool; 3],
    /// Whether suites may also crash.
    pub suite_crash: bool,
    /// Whether `plan_check` may say `revise`.
    pub plan_revise: bool,
    /// Whether the outer `review` may say `revise`.
    pub outer_revise: bool,
    /// Whether a code review may ask for changes.
    pub review_changes: bool,
}

impl Default for FeatureOpts {
    fn default() -> Self {
        Self {
            expansion: true,
            populations: vec![0, 1, 2],
            suite_fail: [true, true, false],
            suite_crash: false,
            plan_revise: true,
            outer_revise: true,
            review_changes: true,
        }
    }
}

/// §2.3 feature loop.
#[must_use]
pub fn feature_loop(o: &FeatureOpts) -> Ritual {
    let mut r = Ritual::new("feature");
    let pop = if o.expansion {
        "code_review_results.population"
    } else {
        "code_review_results.disposition"
    };
    r.summon("prep")
        .max(5)
        .again(outcome("review", "revise"))
        .state("feedback", "invocation.brief", "review.feedback")
        .input("prep.state.feedback")
        .input("prep.iteration.number")
        .ok(&["brief"]);
    r.summon("plan")
        .max(5)
        .again(outcome("plan_check", "revise"))
        .state("draft", "prep.brief", "plan.draft")
        .input("plan.state.draft")
        .opt("plan_check.notes")
        .input("plan.iteration.number")
        .ok(&["draft"]);
    let pc = r.summon("plan_check");
    pc.input("plan.draft").out("ready", &["verdict", "notes"]);
    if o.plan_revise {
        pc.out("revise", &["verdict", "notes"]);
    }
    r.summon("implement")
        .max(10)
        .when(any(vec![outcome("plan_check", "ready"), exhausted("plan")]))
        .again(any(vec![
            outcome("test_shards", "fail"),
            outcome("code_review_results", "changes"),
        ]))
        .state("work", "project.capture", "implement.work")
        .input("implement.state.work")
        .input("plan.draft")
        .opt("test_shards.disposition")
        .opt("unit_tests.report")
        .opt("integration_tests.report")
        .opt("e2e_tests.report")
        .opt(pop)
        .input("implement.iteration.number")
        .ok(&["work"]);
    for (i, s) in ["unit_tests", "integration_tests", "e2e_tests"]
        .iter()
        .enumerate()
    {
        let t = r.summon(s);
        t.input("implement.work").out("pass", &["report"]);
        if o.suite_fail[i] {
            t.out("fail", &["report"]);
        }
        if o.suite_crash {
            t.crash();
        }
    }
    r.group(
        "test_shards",
        &["unit_tests", "integration_tests", "e2e_tests"],
        fail_fast(
            &["fail", "execution_failed", "contract_failed"],
            Threshold::Count(0),
        ),
        vec![
            ("pass", all("pass")),
            ("fail", crate::cohort::CohortForm::Stopped),
        ],
    );
    r.summon("split")
        .when(outcome("test_shards", "pass"))
        .input("implement.work")
        .input("plan.draft")
        .ok(&["groups"]);
    if o.expansion {
        r.site(
            "code_reviews",
            "code_review",
            "split.groups",
            &o.populations,
        );
        let cr = r.summon("code_review");
        cr.input("expansion.item")
            .input("implement.work")
            .out("approve", &["notes"]);
        if o.review_changes {
            cr.out("changes", &["notes"]);
        }
        r.gather(
            "code_review_results",
            "code_reviews",
            vec![
                ("approved", all("approve")),
                ("changes", fewer_than("100%", &["approve"])),
            ],
        );
    } else {
        for s in ["code_review_a", "code_review_b"] {
            let cr = r.summon(s);
            cr.input("split.groups")
                .input("implement.work")
                .out("approve", &["notes"]);
            if o.review_changes {
                cr.out("changes", &["notes"]);
            }
        }
        r.group(
            "code_review_results",
            &["code_review_a", "code_review_b"],
            None,
            vec![
                ("approved", all("approve")),
                ("changes", fewer_than("100%", &["approve"])),
            ],
        );
    }
    let rv = r.summon("review");
    rv.when(outcome("code_review_results", "approved"))
        .input(pop)
        .input("implement.work")
        .input("plan.draft")
        .input("prep.iteration.number")
        .out("accept", &["decision"]);
    if o.outer_revise {
        rv.out("revise", &["decision", "feedback"]);
    }
    r.summon("deliver")
        .when(outcome("review", "accept"))
        .input("implement.work")
        .ok(&[]);
    r.summon("escalate")
        .when(exhausted("implement"))
        .input("implement.work")
        .input("test_shards.disposition")
        .opt("unit_tests.report")
        .opt("integration_tests.report")
        .opt("e2e_tests.report")
        .opt(pop)
        .ok(&[]);
    r
}

/// §2.4 a static group without fail-fast that tolerates dissent.
#[must_use]
pub fn reviewers_quorum() -> Ritual {
    let mut r = Ritual::new("reviewers");
    r.summon("pr").input("project.capture").ok(&["diff"]);
    for s in ["security_review", "perf_review", "api_review"] {
        r.summon(s)
            .input("pr.diff")
            .out("approve", &["notes"])
            .out("changes", &["notes"])
            .crash();
    }
    r.group(
        "reviewers",
        &["security_review", "perf_review", "api_review"],
        None,
        vec![
            ("approve", at_least("2", &["approve"])),
            ("changes", fewer_than("2", &["approve"])),
        ],
    );
    r.summon("merge")
        .when(outcome("reviewers", "approve"))
        .input("pr.diff")
        .ok(&[]);
    r.summon("rework")
        .when(outcome("reviewers", "changes"))
        .input("reviewers.disposition")
        .ok(&[]);
    r
}

/// §2.4 a fail-fast group over a dynamic population with tolerance.
#[must_use]
pub fn shards(populations: &[u32]) -> Ritual {
    let mut r = Ritual::new("shards");
    r.summon("build").input("project.capture").ok(&["shards"]);
    r.site("shard_runs", "shard", "build.shards", populations);
    r.summon("shard")
        .input("expansion.item")
        .out("pass", &["log"])
        .out("fail", &["log"])
        .crash();
    r.group(
        "shards",
        &["shard_runs"],
        fail_fast(
            &["fail", "execution_failed", "contract_failed"],
            Threshold::parse("2%"),
        ),
        vec![
            ("pass", at_least("98%", &["pass"])),
            ("fail", crate::cohort::CohortForm::Stopped),
        ],
    );
    r.summon("ship")
        .when(outcome("shards", "pass"))
        .input("build.shards")
        .ok(&[]);
    r
}

/// §2.4 a Gather quorum.
#[must_use]
pub fn votes(populations: &[u32]) -> Ritual {
    let mut r = Ritual::new("votes");
    r.summon("ballot_box")
        .input("project.capture")
        .ok(&["voters"]);
    r.site("voters", "voter", "ballot_box.voters", populations);
    r.summon("voter")
        .input("expansion.item")
        .out("yes", &["ballot"])
        .out("no", &["ballot"])
        .crash();
    r.gather(
        "votes",
        "voters",
        vec![
            ("accept", at_least("75%", &["yes"])),
            ("reject", fewer_than("75%", &["yes"])),
        ],
    );
    r.summon("enact")
        .when(outcome("votes", "accept"))
        .input("votes.population")
        .ok(&[]);
    r
}

/// A small fail-fast group (stand-in for `test_shards` outside a loop), with
/// a consumer that reads member artifacts optionally under `"stopped"`.
#[must_use]
pub fn fail_fast_group() -> Ritual {
    let mut r = Ritual::new("fail-fast-group");
    r.summon("work").input("project.capture").ok(&["tree"]);
    for s in ["unit", "integ", "e2e"] {
        r.summon(s)
            .input("work.tree")
            .out("pass", &["report"])
            .out("fail", &["report"]);
    }
    r.group(
        "suites",
        &["unit", "integ", "e2e"],
        fail_fast(
            &["fail", "execution_failed", "contract_failed"],
            Threshold::Count(0),
        ),
        vec![
            ("pass", all("pass")),
            ("fail", crate::cohort::CohortForm::Stopped),
        ],
    );
    r.summon("next")
        .when(outcome("suites", "pass"))
        .input("unit.report")
        .input("work.tree")
        .ok(&[]);
    r.summon("fixit")
        .when(outcome("suites", "fail"))
        .input("suites.disposition")
        .opt("unit.report")
        .opt("integ.report")
        .opt("e2e.report")
        .ok(&[]);
    r
}

/// The lead-in chain `fetch → normalize → prepare → review`.
#[must_use]
pub fn lead_in_chain() -> Ritual {
    let mut r = Ritual::new("lead-in-chain");
    r.summon("fetch")
        .input("project.capture")
        .ok(&["raw"])
        .crash();
    r.summon("normalize").input("fetch.raw").ok(&["out"]);
    r.summon("prepare")
        .input("normalize.out")
        .ok(&["plan"])
        .crash();
    review_tail(&mut r, "prepare.plan", &["normalize.out"]);
    r
}

/// Two lead-in branches AND-joined.
#[must_use]
pub fn two_branch_lead_in() -> Ritual {
    let mut r = Ritual::new("two-branch-lead-in");
    r.summon("left")
        .input("project.capture")
        .ok(&["plan"])
        .crash();
    r.summon("right")
        .input("project.capture")
        .ok(&["rules"])
        .crash();
    review_tail(&mut r, "left.plan", &["right.rules"]);
    r
}

/// A lead-in gated by a decision (the gate may say `stop`): blocked-vs-success.
#[must_use]
pub fn gated_lead_in() -> Ritual {
    let mut r = Ritual::new("gated-lead-in");
    r.summon("gate")
        .input("project.capture")
        .out("go", &[])
        .out("stop", &[]);
    r.summon("left").input("project.capture").ok(&["plan"]);
    review_tail(&mut r, "left.plan", &[]);
    r.get("review").when(outcome("gate", "go"));
    r
}

fn review_tail(r: &mut Ritual, initial: &str, extra: &[&str]) {
    let rv = r.summon("review");
    rv.max(10)
        .again(outcome("decide", "revise"))
        .state("plan", initial, "fold.plan")
        .input("review.state.plan");
    for e in extra {
        rv.input(e);
    }
    rv.ok(&["notes"]);
    r.summon("decide")
        .input("review.notes")
        .out("revise", &["assessment"])
        .out("done", &["assessment"]);
    r.summon("fold")
        .when(outcome("decide", "revise"))
        .input("review.state.plan")
        .input("decide.assessment")
        .ok(&["plan"]);
    r.summon("report")
        .when(any(vec![outcome("decide", "done"), exhausted("review")]))
        .input("review.state.plan")
        .ok(&["out"]);
}

/// §4.4 stateless retry. `reuse` adds `reuse = "exact"`; `varying` adds the
/// `iteration.number` input.
#[must_use]
pub fn stateless_retry(reuse: bool, varying: bool) -> Ritual {
    let mut r = Ritual::new("stateless-retry");
    let j = r.summon("job");
    j.max(10)
        .again(outcome("job", "retry"))
        .input("project.capture")
        .out("ok", &["result"])
        .out("retry", &[]);
    if varying {
        j.input("job.iteration.number");
    }
    if reuse {
        j.reuse();
    }
    r.summon("publish_result")
        .when(outcome("job", "ok"))
        .input("job.result")
        .ok(&[]);
    r
}

/// An iteration-spanning side branch: `log` reads every review visit's notes.
#[must_use]
pub fn side_branch() -> Ritual {
    let mut r = review_loop(false);
    r.name = "side-branch".into();
    r.summon("log").input("review.notes").ok(&["out"]);
    r
}

/// The side branch joined with the loop's real exit downstream.
#[must_use]
pub fn side_branch_join() -> Ritual {
    let mut r = side_branch();
    r.name = "side-branch-join".into();
    r.summon("sink")
        .input("log.out")
        .input("report.out")
        .input("review.notes")
        .ok(&[]);
    r
}

// ── Review-finding mutations (§4 of the spike plan) ───────────────────────

/// Mo3 is `stateless_retry(true, false)`; M1–M4, Mo1, Mo2a are configuration
/// switches over the specimens.
///
/// Guardrail: `split` without `when`.
#[must_use]
pub fn split_without_when() -> Ritual {
    let mut r = feature_loop(&FeatureOpts::default());
    r.get("split").when = None;
    r
}

/// Guardrail: the outer `review` anchored on `implement.work`.
#[must_use]
pub fn review_on_implement_work() -> Ritual {
    let mut r = feature_loop(&FeatureOpts::default());
    let rv = r.get("review");
    rv.when = None;
    rv.inputs.retain(
        |i| !matches!(&i.source, crate::ritual::Source::Slot(p, _) if p == "code_review_results"),
    );
    r
}

/// Guardrail: an `any` over independent parallel producers.
#[must_use]
pub fn any_over_parallel() -> Ritual {
    let mut r = Ritual::new("any-parallel");
    r.summon("a").input("project.capture").ok(&["o"]);
    r.summon("x").input("a.o").out("ok", &[]).out("no", &[]);
    r.summon("y").input("a.o").out("ok", &[]).out("no", &[]);
    r.summon("z")
        .when(any(vec![outcome("x", "ok"), outcome("y", "ok")]))
        .ok(&[]);
    r
}

/// Guardrail: a predicate naming a group member.
#[must_use]
pub fn predicate_names_member() -> Ritual {
    let mut r = fail_fast_group();
    r.get("next").when(outcome("unit", "pass"));
    r
}

/// Guardrail: a non-optional back-edge input.
#[must_use]
pub fn non_optional_back_edge() -> Ritual {
    let mut r = review_loop(false);
    r.get("review").input("decide.assessment");
    r
}

/// Guardrail: an optional input from a loop member that may still be running
/// at the anchor (`lint` feeds `fold`, so it is a member; `report` reads it).
#[must_use]
pub fn optional_from_running_member() -> Ritual {
    let mut r = review_loop(false);
    r.summon("lint").input("review.notes").ok(&["out"]);
    r.get("fold").input("lint.out");
    r.get("report").opt("lint.out");
    r
}

/// Guardrail: an optional input from a root side branch that may still be running.
#[must_use]
pub fn optional_from_side_branch() -> Ritual {
    let mut r = side_branch();
    r.get("report").opt("log.out");
    r
}

/// Guardrail: parallel sibling loops.
#[must_use]
pub fn parallel_sibling_loops() -> Ritual {
    let mut r = Ritual::new("parallel-siblings");
    r.summon("p").input("project.capture").ok(&["x"]);
    for (e, g) in [("la", "ga"), ("lb", "gb")] {
        r.summon(e)
            .max(3)
            .again(outcome(g, "again"))
            .input("p.x")
            .ok(&["y"]);
        r.summon(g)
            .input(&format!("{e}.y"))
            .out("again", &[])
            .out("done", &[]);
    }
    r
}

/// Guardrail: overlapping loops (`la` = {la, lb, ga}; `lb` = {lb, ga, gb}).
#[must_use]
pub fn overlapping_loops() -> Ritual {
    let mut r = Ritual::new("overlapping");
    r.summon("la")
        .max(3)
        .again(outcome("ga", "again"))
        .input("project.capture")
        .ok(&["y"]);
    r.summon("lb")
        .max(3)
        .again(outcome("gb", "again"))
        .input("la.y")
        .ok(&["y"]);
    r.summon("ga")
        .input("lb.y")
        .out("again", &["y"])
        .out("done", &["y"]);
    r.summon("gb")
        .input("ga.y")
        .out("again", &[])
        .out("done", &[]);
    r
}

// ── Finding cases ─────────────────────────────────────────────────────────

/// Rule 1 / `previous` / `again` with a producer nested in an inner loop.
#[must_use]
pub fn nested_back_edge() -> Ritual {
    let mut r = Ritual::new("nested-back-edge");
    r.summon("outer")
        .max(3)
        .again(outcome("og", "again"))
        .input("project.capture")
        .opt("ic.notes")
        .ok(&["seed"]);
    r.summon("inner")
        .max(3)
        .again(outcome("ic", "revise"))
        .state("d", "outer.seed", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("ic")
        .input("inner.d")
        .out("ready", &["notes"])
        .out("revise", &["notes"]);
    r.summon("og")
        .when(any(vec![outcome("ic", "ready"), exhausted("inner")]))
        .out("again", &[])
        .out("done", &[]);
    r
}

/// §6 claims: an outer-loop fact consumed only by an inner-loop member.
#[must_use]
pub fn deep_consumer() -> Ritual {
    let mut r = Ritual::new("deep-consumer");
    r.summon("outer")
        .max(2)
        .again(outcome("og", "again"))
        .input("project.capture")
        .ok(&["seed"]);
    r.summon("side").input("outer.seed").ok(&["extra"]);
    r.summon("inner")
        .max(2)
        .again(outcome("ic", "revise"))
        .state("d", "outer.seed", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("ic")
        .input("inner.d")
        .input("side.extra")
        .out("ready", &[])
        .out("revise", &[]);
    r.summon("og")
        .when(any(vec![outcome("ic", "ready"), exhausted("inner")]))
        .out("again", &[])
        .out("done", &[]);
    r
}

/// §4.1 vs §4.4: a back-edge input from `fold`, which settles after the
/// decision point but before visit n+1's anchor.
#[must_use]
pub fn back_edge_from_fold() -> Ritual {
    let mut r = review_loop(false);
    r.get("fold").clear_alphabet().ok(&["plan", "note"]);
    r.get("review").opt("fold.note");
    r
}

/// §4.4 continuation-only skipping when `fold` has no `when`.
#[must_use]
pub fn fold_without_when() -> Ritual {
    let mut r = review_loop(false);
    r.get("fold").when = None;
    r
}

/// §2.2's review loop nested inside an outer round loop. `fold` feeds only the
/// inner continuation, so it is on no path to the outer back edge.
#[must_use]
pub fn nested_review_loop() -> Ritual {
    let mut r = Ritual::new("nested-review-loop");
    r.summon("round")
        .max(3)
        .again(outcome("judge", "again"))
        .input("project.capture")
        .ok(&["plan"]);
    review_tail(&mut r, "round.plan", &[]);
    r.remove("report");
    r.summon("judge")
        .when(any(vec![outcome("decide", "done"), exhausted("review")]))
        .input("review.state.plan")
        .out("again", &[])
        .out("done", &[]);
    r
}

// ── Revision-4 finding cases ──────────────────────────────────────────────

/// N1: a consumer of a side branch. `log` reads every review visit's notes;
/// `log2` reads `log.out`, and `tally` reads `log2.out` and (non-frontier)
/// `log.out`. Under revision 4's literal attachment, `log2`'s frontier fact
/// `log` has root scope, so `log2` attaches to root and is not a side branch.
#[must_use]
pub fn side_branch_chain() -> Ritual {
    let mut r = side_branch();
    r.name = "side-branch-chain".into();
    r.summon("log2").input("log.out").ok(&["out"]);
    r.summon("tally").input("log2.out").input("log.out").ok(&[]);
    r
}

/// N3: two final consumers with §2.2's `any [done, exhausted]` idiom, joined
/// downstream. Both always come from the loop's exiting visit.
#[must_use]
pub fn final_join() -> Ritual {
    let mut r = review_loop(false);
    r.name = "final-join".into();
    r.summon("summary2")
        .when(any(vec![outcome("decide", "done"), exhausted("review")]))
        .input("review.state.plan")
        .ok(&["out"]);
    r.summon("archive")
        .input("report.out")
        .input("summary2.out")
        .ok(&[]);
    r
}

// ── Revision-5 cases ──────────────────────────────────────────────────────

/// §7.2 rule 1, revision 5: an outer loop continued by the `Exhaustion` of a
/// directly nested loop ("retry the round when the inner loop ran out").
/// `ship` takes the inner loop's real exit.
#[must_use]
pub fn again_on_inner_exhaustion() -> Ritual {
    let mut r = Ritual::new("again-on-inner-exhaustion");
    r.summon("outer")
        .max(3)
        .again(exhausted("inner"))
        .input("project.capture")
        .ok(&["seed"]);
    r.summon("inner")
        .max(3)
        .again(outcome("ic", "revise"))
        .state("d", "outer.seed", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("ic")
        .input("inner.d")
        .out("ready", &["notes"])
        .out("revise", &["notes"]);
    r.summon("ship")
        .when(outcome("ic", "ready"))
        .input("ic.notes")
        .ok(&[]);
    r
}

/// §7.2 rule 1, revision 5: an outer `again` naming an inner gate outcome
/// that excludes the inner `again` (`ic: restart`), so it holds at most once
/// per outer visit. Revision 5 refuses it; the workaround is a direct member.
#[must_use]
pub fn again_on_inner_exit_gate() -> Ritual {
    let mut r = Ritual::new("again-on-inner-exit-gate");
    r.summon("outer")
        .max(3)
        .again(outcome("ic", "restart"))
        .input("project.capture")
        .ok(&["seed"]);
    r.summon("inner")
        .max(3)
        .again(outcome("ic", "revise"))
        .state("d", "outer.seed", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("ic")
        .input("inner.d")
        .out("ready", &["notes"])
        .out("revise", &["notes"])
        .out("restart", &["notes"]);
    r.summon("ship")
        .when(outcome("ic", "ready"))
        .input("ic.notes")
        .ok(&[]);
    r
}

/// The same with the workaround §7.2 rule 1 names: an exit consumer of the
/// inner loop that is a direct member of the outer one.
#[must_use]
pub fn again_on_direct_member() -> Ritual {
    let mut r = again_on_inner_exit_gate();
    r.name = "again-on-direct-member".into();
    r.get("outer").again(outcome("og", "restart"));
    r.summon("og")
        .when(outcome("ic", "restart"))
        .out("restart", &[]);
    r
}

/// §5.2 per-scope proof for a nested exit: `esc` at the root takes the inner
/// loop's `Exhaustion`, which is once per *outer* visit, and the outer loop
/// can continue after it (`og` reads `any [ic: ready, exhausted inner]`).
#[must_use]
pub fn nested_exit() -> Ritual {
    let mut r = nested_back_edge();
    r.name = "nested-exit".into();
    r.summon("esc")
        .when(exhausted("inner"))
        .input("ic.notes")
        .ok(&["out"]);
    r
}

/// Attachment through records: a static group and a Gather whose members are
/// per-visit (they read every review visit's notes), each consumed downstream.
#[must_use]
pub fn per_visit_cohorts() -> Ritual {
    let mut r = side_branch();
    r.name = "per-visit-cohorts".into();
    for s in ["s1", "s2"] {
        r.summon(s).input("review.notes").out("ok", &["out"]);
    }
    r.group("g", &["s1", "s2"], None, vec![("ok", all("ok"))]);
    r.summon("tally")
        .when(outcome("g", "ok"))
        .input("s1.out")
        .ok(&[]);
    r.site("fan", "w", "log.out", &[1]);
    r.summon("w").input("expansion.item").out("ok", &["v"]);
    r.gather("gw", "fan", vec![("ok", all("ok"))]);
    r.summon("tally2").when(outcome("gw", "ok")).ok(&[]);
    r
}

/// A loop whose entry is downstream of a per-visit fact: `relog` starts once
/// per `review` visit, but `LoopVisitKey` and visit paths carry no attachment.
#[must_use]
pub fn per_visit_loop() -> Ritual {
    let mut r = side_branch();
    r.name = "per-visit-loop".into();
    r.summon("relog")
        .max(2)
        .again(outcome("rg", "again"))
        .input("log.out")
        .ok(&["x"]);
    r.summon("rg")
        .input("relog.x")
        .out("again", &[])
        .out("done", &[]);
    r
}

/// A per-visit fact entering a loop body: `m2`, a member of the later loop
/// `q`, reads every review visit's `log.out`. `log` is not a member of
/// `review`, so §7.2 rule 2 does not gate it, and `q`'s entry reads only the
/// capture, so rule 5 has no common loop to check.
#[must_use]
pub fn per_visit_member() -> Ritual {
    let mut r = side_branch();
    r.name = "per-visit-member".into();
    r.summon("q")
        .max(2)
        .again(outcome("gq", "again"))
        .input("project.capture")
        .ok(&["x"]);
    r.summon("m2").input("q.x").input("log.out").ok(&["y"]);
    r.summon("gq")
        .input("m2.y")
        .out("again", &[])
        .out("done", &[]);
    r
}

// ── Revision-6 cases ──────────────────────────────────────────────────────

/// N1's sibling-loop join under computed scope. Two sequential root loops
/// `la` and `lb` (`lb`'s entry reads `la`'s exit `ea`), each with a side
/// branch (`sa`, `sb`) and a real exit (`ea`, `eb`).
/// - `exits` joins the two real exits: its frontier is `eb` alone, and `ea`
///   resolves through history (accepted).
/// - `sides` joins the two side branches: lifted scopes `la` and `lb`, which
///   are not on one nesting chain (refused).
/// - `mixed` joins `la`'s side branch with `lb`'s exit, which descends from
///   `la`'s exit through `lb`'s lead-in (refused by uniform lifting).
/// - `alts` takes either side branch as two alternatives, which lift to the
///   sibling scopes `la` and `lb` (revision 7: not on one chain).
#[must_use]
pub fn sibling_loops_join(which: &str) -> Ritual {
    let mut r = Ritual::new(&format!("sibling-loops-join-{which}"));
    r.summon("la")
        .max(3)
        .again(outcome("ga", "again"))
        .input("project.capture")
        .ok(&["y"]);
    r.summon("ga")
        .input("la.y")
        .out("again", &["y"])
        .out("done", &["y"]);
    r.summon("ea")
        .when(any(vec![outcome("ga", "done"), exhausted("la")]))
        .input("la.y")
        .ok(&["out"]);
    r.summon("lb")
        .max(3)
        .again(outcome("gb", "again"))
        .input("ea.out")
        .ok(&["y"]);
    r.summon("gb")
        .input("lb.y")
        .out("again", &["y"])
        .out("done", &["y"]);
    r.summon("eb")
        .when(any(vec![outcome("gb", "done"), exhausted("lb")]))
        .input("lb.y")
        .ok(&["out"]);
    r.summon("sa").input("la.y").ok(&["out"]);
    r.summon("sb").input("lb.y").ok(&["out"]);
    match which {
        "exits" => {
            r.summon("join").input("ea.out").input("eb.out").ok(&[]);
        }
        "sides" => {
            r.summon("join").input("sa.out").input("sb.out").ok(&[]);
        }
        "mixed" => {
            r.summon("join").input("sa.out").input("eb.out").ok(&[]);
        }
        "alts" => {
            r.summon("join")
                .when(any(vec![
                    disp("sa", Disp::Resolved, None),
                    disp("sb", Disp::Resolved, None),
                ]))
                .ok(&[]);
        }
        other => panic!("unknown sibling join {other}"),
    }
    r
}

/// Hunting (revision 6): a non-member whose alternatives lift to different
/// scopes. §2.2's loop nested in `round`, whose `judge` runs only on
/// `decide: done`. `report` keeps §2.2's `any [done, exhausted review]`.
/// - `decide: done` lifts out of `review`, but `round` can continue after it
///   (`judge: again`), so it stops at `round`.
/// - `exhausted review` lifts out of `review`, and `round` can never continue
///   after it (no `done`, so no `judge`), so it lifts to the root.
#[must_use]
pub fn alternatives_disagree() -> Ritual {
    let mut r = Ritual::new("alternatives-disagree");
    r.summon("round")
        .max(3)
        .again(outcome("judge", "again"))
        .input("project.capture")
        .ok(&["plan"]);
    review_tail(&mut r, "round.plan", &[]);
    r.summon("judge")
        .when(outcome("decide", "done"))
        .input("review.state.plan")
        .out("again", &[])
        .out("done", &[]);
    r
}

/// Hunting (revision 6): a template input lifted out of its member's visit.
/// The side branch `log` (scope `review`) emits the collection of the site
/// `fan`, so `fan`, its template `w` and the Gather `gw` have scope `review`.
/// `w` also reads `report.out`, a root fact produced on the exiting visit.
/// Every template input is non-frontier, so neither scope consistency nor the
/// uniform-lifting rule sees it.
#[must_use]
pub fn template_cross_visit() -> Ritual {
    template_cross_visit_with(false)
}

/// Hunting (revision 7): `template_cross_visit` with `report.out` read
/// optionally.
#[must_use]
pub fn template_cross_visit_with(optional: bool) -> Ritual {
    let mut r = side_branch();
    r.name = format!("template-cross-visit{}", if optional { "-opt" } else { "" });
    r.site("fan", "w", "log.out", &[1]);
    let w = r.summon("w");
    w.input("expansion.item");
    if optional {
        w.opt("report.out");
    } else {
        w.input("report.out");
    }
    w.out("ok", &["v"]);
    r.gather("gw", "fan", vec![("ok", all("ok"))]);
    r.summon("tally2").when(outcome("gw", "ok")).ok(&[]);
    r
}

/// Hunting (revision 6): `Exhaustion` lifting through two levels. `outer` ⊃
/// `mid` ⊃ `inner`; `esc` takes `exhausted inner`.
/// - `mid_continues = true`: `mid`'s gate reads `any [ic: ready, exhausted
///   inner]` and may say `again`, so the exhaustion stops at `mid`.
/// - `false`: `mid`'s gate runs only on `ic: ready`, so `mid` cannot continue
///   after the exhaustion and it lifts to `outer`, which can still continue:
///   `og` also takes `exhausted inner` and may say `again`.
#[must_use]
pub fn three_level_exit(mid_continues: bool) -> Ritual {
    let mut r = Ritual::new(&format!("three-level-exit-{mid_continues}"));
    r.summon("outer")
        .max(2)
        .again(outcome("og", "again"))
        .input("project.capture")
        .ok(&["seed"]);
    r.summon("mid")
        .max(2)
        .again(outcome("mg", "again"))
        .state("m", "outer.seed", "mid.m")
        .input("mid.state.m")
        .ok(&["m"]);
    r.summon("inner")
        .max(2)
        .again(outcome("ic", "revise"))
        .state("d", "mid.m", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("ic")
        .input("inner.d")
        .out("ready", &["notes"])
        .out("revise", &["notes"]);
    if mid_continues {
        r.summon("mg")
            .when(any(vec![outcome("ic", "ready"), exhausted("inner")]))
            .out("again", &[])
            .out("done", &[]);
    } else {
        r.summon("mg")
            .when(outcome("ic", "ready"))
            .out("again", &[])
            .out("done", &[]);
    }
    let mut og_when = vec![outcome("mg", "done"), exhausted("mid")];
    if !mid_continues {
        og_when.push(exhausted("inner"));
    }
    r.summon("og")
        .when(any(og_when))
        .out("again", &[])
        .out("done", &[]);
    r.summon("esc")
        .when(exhausted("inner"))
        .input("ic.notes")
        .ok(&["out"]);
    r
}

/// Hunting (revision 6): lifting depends on a derived failure disposition.
/// A stateless loop `job` continues on `g: retry`, or on `recover: retry`
/// after a crash of `aux` (before `g`) or of `post` (after `g: done`). `seen`
/// takes `g: done`. Whether `job` can continue after `done` depends only on
/// whether `post`'s Runtime can fail, so `seen`'s scope (`job` or the root),
/// identity path and ceiling follow `post`'s failure alphabet.
#[must_use]
pub fn alphabet_lifting(post_can_fail: bool) -> Ritual {
    let mut r = Ritual::new(&format!("alphabet-lifting-{post_can_fail}"));
    r.summon("job")
        .max(3)
        .again(any(vec![
            outcome("g", "retry"),
            outcome("recover", "retry"),
        ]))
        .input("project.capture")
        .ok(&["out"]);
    r.summon("aux").input("job.out").ok(&["x"]).crash();
    r.summon("g")
        .input("aux.x")
        .out("retry", &[])
        .out("done", &[]);
    let post = r.summon("post");
    post.when(outcome("g", "done")).ok(&[]);
    if post_can_fail {
        post.crash();
    }
    r.summon("recover")
        .when(any(vec![
            disp("aux", Disp::ExecutionFailed, None),
            disp("post", Disp::ExecutionFailed, None),
        ]))
        .out("retry", &[])
        .out("stop", &[]);
    r.summon("seen").when(outcome("g", "done")).ok(&[]);
    r
}

/// Hunting (revision 6): a back-edge input from a side branch of a nested
/// loop. `iside` reads `ic.notes` on every `inner` visit; `outer` reads it
/// optionally, which makes it a back-edge input, so `iside` becomes a member
/// of `outer` (scope `outer` by membership) although its frontier fact is
/// local to `inner`.
#[must_use]
pub fn back_edge_from_nested_side_branch() -> Ritual {
    let mut r = nested_back_edge();
    r.name = "back-edge-from-nested-side-branch".into();
    r.summon("iside").input("ic.notes").ok(&["out"]);
    r.get("outer").opt("iside.out");
    r
}

/// Hunting (revision 7, S3): `alphabet_lifting(false)` nested in `outer`,
/// whose `again` names `job`'s gate outcome `g: done`. With `post` unable to
/// fail, `done` never co-occurs with `job` continuing, so it lifts to
/// `outer` (R4's pattern).
#[must_use]
pub fn alphabet_lifting_nested() -> Ritual {
    let mut r = alphabet_lifting(false);
    r.name = "alphabet-lifting-nested".into();
    r.summon("outer")
        .max(2)
        .again(outcome("g", "done"))
        .input("project.capture")
        .ok(&["seed"]);
    let job = r.get("job");
    job.inputs.clear();
    job.input("outer.seed");
    r
}

/// Hunting (revision 7, S2): an expansion in a nested loop.
/// - `in_inner = true`: the site is a member of `inner`; its template reads
///   `outer.seed` and `inner.d`, and the Gather `gw` gates `inner`. `og`
///   reads the last `gw`'s population after `inner` exits.
/// - `false`: the site follows `inner`'s exit inside `outer`, its template
///   reads `inner.d` (which a Summon reads through history, §5.4 rule 3),
///   and `gw: changes` continues `outer`.
#[must_use]
pub fn nested_expansion(in_inner: bool) -> Ritual {
    let mut r = Ritual::new(&format!("nested-expansion-{in_inner}"));
    r.summon("inner")
        .max(2)
        .state("d", "outer.seed", "inner.d")
        .input("inner.state.d")
        .ok(&["d"]);
    r.summon("w")
        .input("expansion.item")
        .input("inner.d")
        .out("approve", &["notes"])
        .out("changes", &["notes"]);
    r.gather(
        "gw",
        "fan",
        vec![
            ("approved", all("approve")),
            ("changes", fewer_than("100%", &["approve"])),
        ],
    );
    if in_inner {
        r.summon("outer")
            .max(2)
            .again(outcome("og", "again"))
            .input("project.capture")
            .ok(&["seed"]);
        r.get("inner").again(outcome("gw", "changes"));
        r.summon("split").input("inner.d").ok(&["groups"]);
        r.site("fan", "w", "split.groups", &[0, 1]);
        r.get("w").input("outer.seed");
        r.summon("og")
            .when(any(vec![outcome("gw", "approved"), exhausted("inner")]))
            .input("gw.population")
            .out("again", &[])
            .out("done", &[]);
    } else {
        r.summon("outer")
            .max(2)
            .again(outcome("gw", "changes"))
            .input("project.capture")
            .ok(&["seed"]);
        r.get("inner").again(outcome("ic", "revise"));
        r.summon("ic")
            .input("inner.d")
            .out("ready", &[])
            .out("revise", &[]);
        r.summon("split")
            .when(any(vec![outcome("ic", "ready"), exhausted("inner")]))
            .input("inner.d")
            .ok(&["groups"]);
        r.site("fan", "w", "split.groups", &[0, 1]);
        r.summon("fin")
            .when(any(vec![outcome("gw", "approved"), exhausted("outer")]))
            .input("outer.seed")
            .ok(&[]);
    }
    r
}

// ── Revision 8 (phase 0.5) ────────────────────────────────────────────────

/// §2.5's attempt loop body: `attempt` (entry), `code` (a non-entry member
/// reading the previous attempt's `code.work` and `review.notes`), and the
/// `review` gate. `extra` adds inputs to `code` (e.g. `prep.state.work`).
fn attempt_loop(r: &mut Ritual, lead: &str, extra: &[&str]) {
    r.summon("attempt")
        .max(10)
        .again(outcome("review", "changes"))
        .input(lead)
        .ok(&["context"]);
    let c = r.summon("code");
    c.input("attempt.context")
        .opt("code.work")
        .opt("review.notes")
        .input("attempt.iteration.number");
    for e in extra {
        c.input(e);
    }
    c.ok(&["work"]);
    r.summon("review")
        .input("code.work")
        .out("done", &["verdict", "notes"])
        .out("changes", &["verdict", "notes"]);
}

/// §2.5 standalone: a coding agent that corrects its own work. The lead-in
/// is `plan` → `plan_check: ready`, as in the plan; `ship` takes the result.
#[must_use]
pub fn coding_agent() -> Ritual {
    let mut r = Ritual::new("coding-agent");
    r.summon("plan").input("project.capture").ok(&["draft"]);
    r.summon("plan_check")
        .input("plan.draft")
        .out("ready", &[])
        .out("hold", &[]);
    attempt_loop(&mut r, "plan.draft", &[]);
    r.get("attempt").when(outcome("plan_check", "ready"));
    r.summon("ship")
        .when(any(vec![outcome("review", "done"), exhausted("attempt")]))
        .input("code.work")
        .ok(&[]);
    r
}

/// §2.5 nested in an outer feature loop, with `prep.state.work` carrying the
/// work across rounds (`initial = project.capture`, `previous = code.work`).
#[must_use]
pub fn coding_agent_nested() -> Ritual {
    let mut r = Ritual::new("coding-agent-nested");
    r.summon("prep")
        .max(5)
        .again(outcome("judge", "again"))
        .state("work", "project.capture", "code.work")
        .input("prep.iteration.number")
        .ok(&["brief"]);
    attempt_loop(&mut r, "prep.brief", &["prep.state.work"]);
    r.summon("judge")
        .when(any(vec![outcome("review", "done"), exhausted("attempt")]))
        .input("code.work")
        .out("accept", &[])
        .out("again", &[]);
    r
}

/// §2.5 with `review` also reading the attempt's context (natural for a
/// reviewer). `code` and `review` are then both anchored on `attempt`, and
/// read each other: `code` the previous `review.notes` (optional), `review`
/// this attempt's `code.work` (non-optional). Two classifications are
/// fixpoints of §4.4's test (finding U3).
#[must_use]
pub fn coding_agent_review_context() -> Ritual {
    let mut r = coding_agent();
    r.name = "coding-agent-review-context".into();
    r.get("review").inputs.insert(
        0,
        crate::ritual::Input {
            source: crate::ritual::src("attempt.context"),
            optional: false,
            selected_by: None,
        },
    );
    r
}

/// Two members anchored on the entry that read each other optionally: the
/// shape §4.4's classification cannot order (finding U3).
#[must_use]
pub fn mutual_readers() -> Ritual {
    let mut r = Ritual::new("mutual-readers");
    r.summon("e")
        .max(10)
        .again(outcome("g", "again"))
        .input("project.capture")
        .ok(&["ctx"]);
    r.summon("a").input("e.ctx").opt("b.out").ok(&["out"]);
    r.summon("b").input("e.ctx").opt("a.out").ok(&["out"]);
    r.summon("g")
        .input("a.out")
        .input("b.out")
        .out("done", &[])
        .out("again", &[]);
    r.summon("fin")
        .when(any(vec![outcome("g", "done"), exhausted("e")]))
        .input("a.out")
        .ok(&[]);
    r
}

/// A member of an outer loop reading a producer in a loop nested downstream
/// of it: `m` reads `ic.notes`, and `inner` runs after `m` in every `outer`
/// visit. Its read is a previous-visit input of `outer`, and descends by
/// `inner`'s exiting visit.
#[must_use]
pub fn nested_downstream_reader() -> Ritual {
    let mut r = Ritual::new("nested-downstream-reader");
    r.summon("oe")
        .max(5)
        .again(outcome("og", "again"))
        .input("project.capture")
        .ok(&["ctx"]);
    r.summon("m").input("oe.ctx").opt("ic.notes").ok(&["out"]);
    r.summon("ie")
        .max(5)
        .again(outcome("ic", "revise"))
        .input("m.out")
        .ok(&["d"]);
    r.summon("ic")
        .input("ie.d")
        .out("revise", &["notes"])
        .out("ok", &["notes"]);
    r.summon("og")
        .when(any(vec![outcome("ic", "ok"), exhausted("ie")]))
        .input("m.out")
        .out("done", &[])
        .out("again", &[]);
    r
}

/// Finding U1's minimal case: an in-loop producer `p` admitted only on some
/// visits (`when = g: pass`). `e` reads `p.out` as a previous-visit input.
/// Visit 1 passes and `q` asks for changes; visit 2 fails `g`. The case rules
/// give `e#3` nothing (visit 2 produced no `p`); the walk gives `p#1`.
#[must_use]
pub fn conditional_previous() -> Ritual {
    let mut r = Ritual::new("conditional-previous");
    r.summon("e")
        .max(10)
        .again(any(vec![outcome("g", "fail"), outcome("q", "changes")]))
        .input("project.capture")
        .opt("p.out")
        .ok(&["w"]);
    r.summon("g").input("e.w").out("pass", &[]).out("fail", &[]);
    r.summon("p")
        .when(outcome("g", "pass"))
        .input("e.w")
        .ok(&["out"]);
    r.summon("q")
        .input("p.out")
        .out("approve", &[])
        .out("changes", &[]);
    r.summon("done")
        .when(any(vec![outcome("q", "approve"), exhausted("e")]))
        .input("e.w")
        .ok(&[]);
    r
}

/// §11 case 28: a fail-fast member declaring `ambiguous_retry = "unsafe"`.
#[must_use]
pub fn unsafe_fail_fast_member() -> Ritual {
    let mut r = fail_fast_group();
    r.name = "unsafe-fail-fast-member".into();
    r.get("integ").unsafe_retry();
    r
}

/// A two-member fail-fast group: `fail_fast_group` without `e2e`, small
/// enough to explore crashes at any point (§11 case 29).
#[must_use]
pub fn fail_fast_pair() -> Ritual {
    let mut r = fail_fast_group();
    r.name = "fail-fast-pair".into();
    r.remove("e2e");
    r.groups[0].members.retain(|m| m != "e2e");
    r.get("fixit").inputs.pop();
    r
}

// ── Revision 8.1 (phase 0.5b) ────────────────────────────────────────────

/// U3: two members anchored on the entry that read each other
/// NON-optionally. Under revision 8.1 the required skeleton holds the cycle,
/// and no loop closes it, so it must be refused.
#[must_use]
pub fn mutual_required_readers() -> Ritual {
    let mut r = mutual_readers();
    r.name = "mutual-required-readers".into();
    for (n, other) in [("a", "b.out"), ("b", "a.out")] {
        let s = r.get(n);
        s.inputs.retain(|i| i.source != crate::ritual::src(other));
        s.input(other);
    }
    r
}

/// Hunt H1 (nested restart): a member of an inner loop reads, optionally,
/// a producer of the OUTER loop that runs after the inner loop. §4.4 makes
/// it a previous-visit input of `outer` ("the innermost loop containing
/// both"), to the most recent `og` in an earlier outer visit. §5.4's walk is
/// bounded by `ic`'s enclosing visit, `oe#n`, and never reaches `oe#(n−1)`.
#[must_use]
pub fn nested_outer_previous() -> Ritual {
    let mut r = Ritual::new("nested-outer-previous");
    r.summon("oe")
        .max(5)
        .again(outcome("og", "again"))
        .input("project.capture")
        .ok(&["ctx"]);
    r.summon("ie")
        .max(5)
        .again(outcome("ic", "revise"))
        .input("oe.ctx")
        .ok(&["d"]);
    r.summon("ic")
        .input("ie.d")
        .opt("og.notes")
        .out("revise", &[])
        .out("ok", &[]);
    r.summon("og")
        .when(any(vec![outcome("ic", "ok"), exhausted("ie")]))
        .input("oe.ctx")
        .out("done", &["notes"])
        .out("again", &["notes"]);
    r
}

/// Hunt H2 (decided at admission, latest fact two visits back): `p` runs
/// in parallel with the gate `g`, and only `q` (which reads `p`) is
/// downstream of it. When visit n−1 continues through `g: fail`, `p#(n−1)`
/// is not in `e#n`'s history, so the walk returns `p#(n−2)`, while
/// `p#(n−1)` exists (or is still running).
#[must_use]
pub fn parallel_previous() -> Ritual {
    let mut r = Ritual::new("parallel-previous");
    r.summon("e")
        .max(10)
        .again(any(vec![outcome("g", "fail"), outcome("q", "changes")]))
        .input("project.capture")
        .opt("p.out")
        .ok(&["w"]);
    r.summon("g").input("e.w").out("pass", &[]).out("fail", &[]);
    r.summon("p").input("e.w").ok(&["out"]);
    r.summon("q")
        .when(outcome("g", "pass"))
        .input("p.out")
        .out("approve", &[])
        .out("changes", &[]);
    r.summon("done")
        .when(any(vec![outcome("q", "approve"), exhausted("e")]))
        .input("e.w")
        .ok(&[]);
    r
}

/// Hunt H3 (reuse keys): a stateless retry `job` with `reuse = "exact"`
/// whose only varying input is a previous-visit read of `p`, and `p` runs
/// only on visits where `job` says `a`. Under U1 every visit after one that
/// skipped `p` reads the same `p` Activation, so its reuse key repeats.
#[must_use]
pub fn reuse_conditional_previous() -> Ritual {
    let mut r = Ritual::new("reuse-conditional-previous");
    r.summon("job")
        .max(4)
        .again(outcome("g", "retry"))
        .input("project.capture")
        .opt("p.note")
        .out("a", &[])
        .out("b", &[])
        .reuse();
    r.summon("p")
        .when(outcome("job", "a"))
        .input("project.capture")
        .ok(&["note"]);
    r.summon("g")
        .when(any(vec![after("p"), outcome("job", "b")]))
        .out("retry", &[])
        .out("done", &[]);
    r.summon("fin")
        .when(any(vec![outcome("g", "done"), exhausted("job")]))
        .ok(&[]);
    r
}

/// Hunt H4 (nested restart with U1): `conditional_previous` as the inner
/// loop of an outer loop. Within one outer round the inner read reaches back
/// past a visit that skipped `p`; it never reaches the previous round.
#[must_use]
pub fn conditional_previous_nested() -> Ritual {
    let mut r = conditional_previous();
    r.name = "conditional-previous-nested".into();
    r.summon("oe")
        .max(5)
        .again(outcome("og", "again"))
        .input("project.capture")
        .ok(&["ctx"]);
    let e = r.get("e");
    e.inputs[0] = crate::ritual::Input {
        source: crate::ritual::src("oe.ctx"),
        optional: false,
        selected_by: None,
    };
    r.remove("done");
    r.summon("og")
        .when(any(vec![outcome("q", "approve"), exhausted("e")]))
        .input("oe.ctx")
        .out("ok", &[])
        .out("again", &[]);
    r
}

/// Hunt H5 (decided at admission, a same-visit read): `m` reads `p.out`
/// optionally, and `p` is a required-skeleton ancestor of `m` (its `when`
/// names `p`), so §4.4 classifies the read as same-visit. But `m` has a
/// second alternative, `g: fail`, under which `p` is never admitted in this
/// visit. Then the walk does not stop: `m#n` receives `p#(n−1)`.
#[must_use]
pub fn same_visit_bypass() -> Ritual {
    let mut r = Ritual::new("same-visit-bypass");
    r.summon("e")
        .max(10)
        .again(outcome("q", "changes"))
        .input("project.capture")
        .ok(&["w"]);
    r.summon("g").input("e.w").out("pass", &[]).out("fail", &[]);
    r.summon("p")
        .when(outcome("g", "pass"))
        .input("e.w")
        .ok(&["out"]);
    r.summon("m")
        .when(any(vec![after("p"), outcome("g", "fail")]))
        .opt("p.out")
        .ok(&["r"]);
    r.summon("q")
        .input("m.r")
        .out("approve", &[])
        .out("changes", &[]);
    r.summon("done")
        .when(any(vec![outcome("q", "approve"), exhausted("e")]))
        .input("e.w")
        .ok(&[]);
    r
}

// ── Revision 8.2 (phase 0.5d) ────────────────────────────────────────────

/// §11 case 31's accepted form (V1): `nested_outer_previous` with the outer
/// gate's notes carried as outer `state` (`oe.state.notes`, `previous =
/// og.notes`), which `ic` reads in place of `og.notes`.
#[must_use]
pub fn nested_outer_state() -> Ritual {
    let mut r = nested_outer_previous();
    r.name = "nested-outer-state".into();
    r.get("oe").state("notes", "project.capture", "og.notes");
    let ic = r.get("ic");
    ic.inputs
        .retain(|i| i.source != crate::ritual::src("og.notes"));
    ic.input("oe.state.notes");
    r
}

/// §11 case 33's accepted form (V2): `reuse_conditional_previous` with `p`
/// admitted on every visit (after `job`, whatever it said) and `g` after
/// `p`, so every continuing visit reads a fresh `p`.
#[must_use]
pub fn reuse_always_previous() -> Ritual {
    let mut r = reuse_conditional_previous();
    r.name = "reuse-always-previous".into();
    r.get("p").when(after("job"));
    r.get("g").when(after("p"));
    r
}

/// Hunt (V3's quantifier): the bypass one step removed. `m` has ONE
/// alternative (its required read of `k`), and `k` runs after `p` or on
/// `g: fail`. In a state where `m` is admissible, `p` has run or is
/// impossible, so no alternative of `m` excludes `p` in every state, but
/// the walk passes visit n without `p` on every `g: fail` visit.
#[must_use]
pub fn transitive_bypass() -> Ritual {
    let mut r = Ritual::new("transitive-bypass");
    r.summon("e")
        .max(10)
        .again(outcome("q", "changes"))
        .input("project.capture")
        .ok(&["w"]);
    r.summon("g").input("e.w").out("pass", &[]).out("fail", &[]);
    r.summon("p")
        .when(outcome("g", "pass"))
        .input("e.w")
        .ok(&["out"]);
    r.summon("k")
        .when(any(vec![after("p"), outcome("g", "fail")]))
        .ok(&["r"]);
    r.summon("m").input("k.r").opt("p.out").ok(&["r"]);
    r.summon("q")
        .input("m.r")
        .out("approve", &[])
        .out("changes", &[]);
    r.summon("done")
        .when(any(vec![outcome("q", "approve"), exhausted("e")]))
        .input("e.w")
        .ok(&[]);
    r
}

/// Hunt (V3, the decided check): `same_visit_bypass` with `p` running on
/// every visit, in parallel with `g`. Under `g: fail`, `p` may still be
/// running at `m`'s anchor, so the read is timing-dependent as authored and
/// must stay refused.
#[must_use]
pub fn bypass_racing() -> Ritual {
    let mut r = same_visit_bypass();
    r.name = "bypass-racing".into();
    r.get("p").when = None;
    r.get("m").when(any(vec![
        crate::ritual::all(vec![after("p"), outcome("g", "pass")]),
        outcome("g", "fail"),
    ]));
    r
}

/// Hunt (V3 meets U5): `same_visit_bypass` with `m` a side branch: `q`
/// reads `g`'s disposition, not `m`. This visit's `p` reaches `m` after
/// `g: pass`; no earlier visit's `p` is ever in `m`'s history.
#[must_use]
pub fn bypass_side_branch() -> Ritual {
    let mut r = same_visit_bypass();
    r.name = "bypass-side-branch".into();
    let q = r.get("q");
    q.inputs.clear();
    q.input("g.disposition");
    r
}

/// V4's negative case: two root Summons reading each other non-optionally.
/// No loop closes the cycle, so the refusal suggests nothing.
#[must_use]
pub fn loopless_required_readers() -> Ritual {
    let mut r = Ritual::new("loopless-required-readers");
    r.summon("a")
        .input("project.capture")
        .input("b.out")
        .ok(&["out"]);
    r.summon("b")
        .input("project.capture")
        .input("a.out")
        .ok(&["out"]);
    r
}

/// Hunt (V3 for a non-member): `same_visit_bypass`'s read made by a side
/// branch `m` of the loop (nothing in the loop reads it), while `q`, the
/// loop's gate, runs after `p` or on `g: fail`, so `p` is upstream of the
/// next visit. `m` and `p` share no loop by membership (§5.2), so §4.4 step
/// 3 does not classify the read, but `m` lives in `e`'s visit and its walk
/// reaches `e#(n−1)` on a `g: fail` visit.
#[must_use]
pub fn bypass_side_reader() -> Ritual {
    let mut r = same_visit_bypass();
    r.name = "bypass-side-reader".into();
    let q = r.get("q");
    q.inputs.clear();
    q.when(any(vec![after("p"), outcome("g", "fail")]));
    r
}

/// Hunt (V3, the decided check in the current visit): under `g: fail`, `p`
/// is impossible when `h` said `no` but may still be running when `h` said
/// `yes`. The read is bypassed (some state excludes `p`), and §4.1's rule
/// in the reader's current visit must still refuse it. The gate `q` runs
/// after `p` (or on `h: no`), so the check at the next visit's admission
/// passes: only the current-visit check refuses it.
#[must_use]
pub fn bypass_mixed() -> Ritual {
    let mut r = same_visit_bypass();
    r.name = "bypass-mixed".into();
    r.summon("h").input("e.w").out("yes", &[]).out("no", &[]);
    r.get("p").when(outcome("h", "yes"));
    r.get("m").when(any(vec![
        crate::ritual::all(vec![after("p"), outcome("g", "pass")]),
        outcome("g", "fail"),
    ]));
    r.get("q").when(any(vec![after("p"), outcome("h", "no")]));
    r
}

// ── Revision 8.3 (phase 0.5f) ────────────────────────────────────────────

/// Hunt X1 ("feeds" through a data read): `job` declares `reuse = "exact"`
/// and has no varying input, and nothing names its outcome: the gate `g`
/// reads its artifact `job.out` and decides `again`. Under 8.3's "feeds"
/// (`again` and `when` atoms only) the eligibility rule does not apply, so
/// every visit after the first replays `job#1`, and `g` re-judges the same
/// artifact. This is `stateless_retry(true, false)` with the decision moved
/// one data read away.
#[must_use]
pub fn reuse_data_gate() -> Ritual {
    let mut r = Ritual::new("reuse-data-gate");
    r.summon("job")
        .max(4)
        .again(outcome("g", "retry"))
        .input("project.capture")
        .ok(&["out"])
        .reuse();
    r.summon("g")
        .input("job.out")
        .out("retry", &[])
        .out("done", &[]);
    r.summon("fin")
        .when(any(vec![outcome("g", "done"), exhausted("job")]))
        .input("job.out")
        .ok(&[]);
    r
}

/// X1 with the varying input the rule would demand: `job` also reads
/// `job.iteration.number`.
#[must_use]
pub fn reuse_data_gate_varying() -> Ritual {
    let mut r = reuse_data_gate();
    r.name = "reuse-data-gate-varying".into();
    r.get("job").input("job.iteration.number");
    r
}

/// Hunt (8.3's first clause for a non-member): a side branch `s` in `e`'s
/// visit optionally reads the gate's disposition `q.disposition`. `q` is a
/// member and not upstream of `s`, so under 8.3 the read is previous-visit
/// (`q#(n−1)`, absent on visit 1). Under 8.2 only members were classified,
/// so it was a same-visit read of a producer that may still be running.
#[must_use]
pub fn side_reads_gate() -> Ritual {
    let mut r = same_visit_bypass();
    r.name = "side-reads-gate".into();
    r.summon("s").input("e.w").opt("q.disposition").ok(&[]);
    r
}

// ── State-free CAS-backed slot-projection alternatives (2026-11-09) ──────

/// Rewrites only the §2.2 state declaration and its consumers. This leaves
/// every gate, control edge, budget, Waking alphabet and exit path unchanged,
/// making the two admission traces directly comparable.
#[must_use]
pub fn review_loop_projected(check_crash: bool) -> Ritual {
    let mut r = review_loop(check_crash);
    for s in &mut r.summons {
        if s.name == "review" {
            s.states.clear();
            s.project_visits("plan", "prepare.plan", "fold.plan");
        }
        for input in &mut s.inputs {
            if input.source == crate::ritual::Source::State("review".into(), "plan".into()) {
                input.source = crate::ritual::src("review.plan");
            }
        }
    }
    r
}

/// §2.3 with three ordinary slots for selected CAS values instead of a
/// recurrence-only namespace. In particular, plan.seed does not conflict
/// with the Waking-produced plan.draft.
#[must_use]
pub fn feature_loop_projected(o: &FeatureOpts) -> Ritual {
    let mut r = feature_loop(o);
    for s in &mut r.summons {
        match s.name.as_str() {
            "prep" => {
                s.states.clear();
                s.project_visits("feedback", "invocation.brief", "review.feedback");
            }
            "plan" => {
                s.states.clear();
                s.project_visits("seed", "prep.brief", "plan.draft");
            }
            "implement" => {
                s.states.clear();
                s.project_visits("seed", "project.capture", "implement.work");
            }
            _ => {}
        }
        for input in &mut s.inputs {
            let path = match &input.source {
                crate::ritual::Source::State(e, v) if e == "prep" && v == "feedback" => {
                    Some("prep.feedback")
                }
                crate::ritual::Source::State(e, v) if e == "plan" && v == "draft" => {
                    Some("plan.seed")
                }
                crate::ritual::Source::State(e, v) if e == "implement" && v == "work" => {
                    Some("implement.seed")
                }
                _ => None,
            };
            if let Some(path) = path {
                input.source = crate::ritual::src(path);
            }
        }
    }
    r
}

/// Ordinary optional CAS self-reads, no projection or state at all. Standalone
/// equivalent of the §2.5 coding-agent fragment with Capture as the seed.
#[must_use]
pub fn coding_agent_self_read() -> Ritual {
    let mut r = Ritual::new("coding-agent-retry");
    r.summon("attempt")
        .max(3)
        .again(outcome("review", "changes"))
        .input("project.capture")
        .input("attempt.iteration.number")
        .ok(&["context"]);
    r.summon("code")
        .input("attempt.context")
        .opt("code.work")
        .opt("review.notes")
        .input("attempt.iteration.number")
        .ok(&["work"]);
    r.summon("review")
        .input("code.work")
        .out("done", &["verdict", "notes"])
        .out("changes", &["verdict", "notes"]);
    r
}

/// First-visit absence for a transcript; later inputs are exact immutable CAS
/// output facts. No pipes between nodes and no mutable transcript state.
#[must_use]
pub fn transcript_self_read() -> Ritual {
    let mut r = Ritual::new("transcript");
    r.summon("review")
        .max(3)
        .again(outcome("judge", "revise"))
        .input("project.capture")
        .opt("review.transcript")
        .input("review.iteration.number")
        .ok(&["transcript"]);
    r.summon("judge")
        .input("review.transcript")
        .out("done", &["verdict"])
        .out("revise", &["verdict"]);
    r
}

/// Generic projection from an already resolved slot, with an independently
/// running command on the projecting Summon. A required consumer may be
/// admitted while that command is pending, and survives its later failure.
#[must_use]
pub fn early_cas_projection() -> Ritual {
    let mut r = Ritual::new("early-projection");
    r.summon("prepare").input("project.capture").ok(&["plan"]);
    r.summon("audit")
        .project("source_plan", "prepare.plan")
        .input("audit.source_plan")
        .ok(&[])
        .crash();
    r.summon("preview").input("audit.source_plan").ok(&[]);
    r
}

// ── 2026-11-10 conditional eligibility + recurrence stress graphs ────

/// Graph C1: a completed classifier can select or exclude a branch in each
/// visit, and a current-occurrence join must never substitute older work.
///
/// ```text
/// round#n → classify#n → security#n? → join#n → decide#n
///               │                         │
///               └─────────────────────────┘
///         outcome-set auth_changed determines eligibility
/// ```
///
/// The optional "history" reader is deliberately *not* current-occurrence:
/// it may read an earlier successful security report after join#n settles.
#[must_use]
pub fn conditional_recurrence_security() -> Ritual {
    let mut r = Ritual::new("conditional-recurrence-security");
    r.summon("round")
        .max(3)
        .again(outcome("decide", "again"))
        .input("project.capture")
        .input("round.iteration.number")
        .ok(&["context"]);
    r.summon("classify")
        .input("round.context")
        .out_set(&["auth_changed"], &["flags"])
        .out_set(&[], &["flags"]);
    r.summon("security")
        .when(outcome("classify", "auth_changed"))
        .input("classify.flags")
        .ok(&["report"])
        .crash();
    r.summon("join")
        .input("classify.flags")
        .require_if("security.report", "classify", "auth_changed")
        .ok(&["joined"]);
    r.summon("history")
        .input("join.joined")
        .opt("security.report")
        .ok(&["observation"]);
    r.summon("decide")
        .input("join.joined")
        .out("again", &["verdict"])
        .out("done", &["verdict"]);
    r
}

/// Graph C2: any of three independent, heterogeneous routes may be selected
/// on each round. The canonical outcome-set is finite and *not* exclusive.
///
/// classify#n -+-> security#n? -+
///             +-> api#n? ------+-> join#n -> decide#n -> round#(n+1)
///             +-> docs#n? -----+
///
/// In the zero-selected case the join still admits after classification.
/// A selected failed member prevents the join, rather than borrowing an older
/// successful output. Every selected member is required; no optional booleans
/// are abused as scheduler completion tests.
#[must_use]
pub fn conditional_three_way_fanin(rounds: u32) -> Ritual {
    let mut r = Ritual::new("conditional-three-way-fanin");
    r.summon("round")
        .max(rounds)
        .again(outcome("decide", "again"))
        .input("project.capture")
        .ok(&["context"]);
    let labels = ["auth_changed", "api_changed", "docs_changed"];
    let classify = r.summon("classify");
    classify.input("round.context");
    for mask in 0usize..8 {
        let subset: Vec<&str> = labels
            .iter()
            .enumerate()
            .filter_map(|(i, &label)| (mask & (1 << i) != 0).then_some(label))
            .collect();
        classify.out_set(&subset, &["flags"]);
    }
    for (name, label) in [
        ("security", "auth_changed"),
        ("api_review", "api_changed"),
        ("docs_review", "docs_changed"),
    ] {
        r.summon(name)
            .when(outcome("classify", label))
            .input("classify.flags")
            .ok(&["report"])
            .crash();
    }
    let join = r.summon("join");
    join.input("classify.flags");
    for (name, label) in [
        ("security", "auth_changed"),
        ("api_review", "api_changed"),
        ("docs_review", "docs_changed"),
    ] {
        join.require_if(&format!("{name}.report"), "classify", label);
    }
    join.ok(&["joined"]);
    r.summon("decide")
        .input("join.joined")
        .out("again", &["verdict"])
        .out("done", &["verdict"]);
    r
}

/// Graph C3: a classifier may fail. Failure is *not* an empty outcome set.
/// The join may not regard every branch as excluded when classification
/// never completed authoritatively.
#[must_use]
pub fn conditional_failed_classifier() -> Ritual {
    let mut r = conditional_three_way_fanin(1);
    let class = r.summons.iter_mut().find(|s| s.name == "classify").unwrap();
    class.crash();
    r
}

/// Graph C4: an inner loop's classification is completely scoped to the
/// current parent visit. Outer#2 / Inner#1 must not read any branch output
/// of Outer#1, whether that inner visit selected the branch or not.
#[must_use]
pub fn conditional_nested_recurrence() -> Ritual {
    let mut r = Ritual::new("conditional-nested-recurrence");
    r.summon("outer")
        .max(2)
        .again(outcome("outer_decide", "more"))
        .input("project.capture")
        .ok(&["context"]);
    r.summon("inner")
        .max(2)
        .again(outcome("inner_decide", "next"))
        .input("outer.context")
        .ok(&["context"]);
    r.summon("classify")
        .input("inner.context")
        .out_set(&["auth_changed"], &["flags"])
        .out_set(&[], &["flags"]);
    r.summon("security")
        .when(outcome("classify", "auth_changed"))
        .input("classify.flags")
        .ok(&["report"]);
    r.summon("join")
        .input("classify.flags")
        .require_if("security.report", "classify", "auth_changed")
        .ok(&["joined"]);
    r.summon("inner_decide")
        .input("join.joined")
        .out("next", &["decision"])
        .out("exit", &["decision"]);
    r.summon("outer_decide")
        .when(outcome("inner_decide", "exit"))
        .input("join.joined")
        .out("more", &["decision"])
        .out("done", &["decision"]);
    r
}

/// Graph C11: independent classifiers settle in any order. The join's
/// frontier consists of both classifier facts; each selected branch
/// produces an occurrence-local required input. No first-writer-wins.
#[must_use]
pub fn conditional_independent_classifiers() -> Ritual {
    let mut r = Ritual::new("independent-conditional-classifiers");
    r.summon("auth_classify")
        .input("project.capture")
        .out_set(&["auth_changed"], &["flags"])
        .out_set(&[], &["flags"]);
    r.summon("docs_classify")
        .input("project.capture")
        .out_set(&["docs_changed"], &["flags"])
        .out_set(&[], &["flags"]);
    r.summon("security")
        .when(outcome("auth_classify", "auth_changed"))
        .input("auth_classify.flags")
        .ok(&["report"]);
    r.summon("docs")
        .when(outcome("docs_classify", "docs_changed"))
        .input("docs_classify.flags")
        .ok(&["report"]);
    r.summon("join")
        .require_if("security.report", "auth_classify", "auth_changed")
        .require_if("docs.report", "docs_classify", "docs_changed")
        .ok(&["combined"]);
    r
}

/// C12: one completed classifier may select an ordinary Summon, a mapped
/// Expansion/Gather branch, both, or neither. The join is conditional on
/// exactly the closed current-occurrence populations.
#[must_use]
pub fn conditional_mixed_gather() -> Ritual {
    let mut r = Ritual::new("conditional-mixed-gather");
    r.summon("classify")
        .input("project.capture")
        .out_set(&[], &["flags"])
        .out_set(&["map_changed"], &["flags"])
        .out_set(&["static_changed"], &["flags"])
        .out_set(&["map_changed", "static_changed"], &["flags"]);
    r.summon("prepare_collection")
        .when(outcome("classify", "map_changed"))
        .input("classify.flags")
        .ok(&["items"]);
    r.site("tasks", "task", "prepare_collection.items", &[0, 2]);
    r.summon("task")
        .input("expansion.item")
        .out("ok", &["report"])
        .crash();
    r.gather("collected", "tasks", vec![]);
    r.summon("static_review")
        .when(outcome("classify", "static_changed"))
        .input("classify.flags")
        .ok(&["report"]);
    r.summon("join")
        .input("classify.flags")
        .require_if("collected.population", "classify", "map_changed")
        .require_if("static_review.report", "classify", "static_changed")
        .ok(&["joined"]);
    r
}

/// C13: the mixed conditional static/mapped join repeats. A Gather from the
/// previous round cannot satisfy a selected requirement or a proven absence
/// in the new round, even when the mapped template name is identical.
#[must_use]
pub fn conditional_mixed_gather_recurrence() -> Ritual {
    let mut r = conditional_mixed_gather();
    r.name = "conditional-mixed-gather-recurrence".into();
    r.summon("round")
        .max(2)
        .again(outcome("decide", "again"))
        .input("project.capture")
        .ok(&["context"]);
    r.get("classify").input("round.context");
    r.summon("decide")
        .input("join.joined")
        .out("again", &["verdict"])
        .out("done", &["verdict"]);
    r
}

/// C14: a loop gate classifies its own visit, and a reader in the loop
/// reads one gate slot unconditionally and the label-only one under a
/// guard. A guarded slot is required only when its label holds, so it does
/// not narrow the results the reader is anchored on: the reader runs in
/// every visit, not once outside the loop.
#[must_use]
pub fn guarded_gate_slot() -> Ritual {
    let mut r = Ritual::new("guarded-gate-slot");
    r.summon("round")
        .max(2)
        .again(outcome("decide", "again"))
        .input("project.capture")
        .ok(&["context"]);
    r.summon("decide")
        .input("round.context")
        .out("again", &["n"])
        .out("done", &["n", "summary"]);
    r.summon("report")
        .input("decide.n")
        .require_if("decide.summary", "decide", "done")
        .ok(&["r"]);
    r
}

/// C15: a guarded source in a loop read after the loop exits. The selected
/// branch must deliver the current occurrence's value, and the reader has
/// no current occurrence of the loop to select it from.
#[must_use]
pub fn guarded_source_outside_scope() -> Ritual {
    let mut r = Ritual::new("guarded-source-outside-scope");
    r.summon("round")
        .max(2)
        .again(outcome("decide", "again"))
        .input("project.capture")
        .ok(&["context"]);
    r.summon("decide")
        .input("round.context")
        .out_set(&["again"], &[])
        .out_set(&["done"], &["notes"])
        .out_set(&["done", "x"], &["notes"]);
    r.summon("sec")
        .when(outcome("decide", "x"))
        .input("decide.notes")
        .ok(&["report"]);
    r.summon("after")
        .when(outcome("decide", "done"))
        .input("decide.notes")
        .require_if("sec.report", "decide", "x")
        .ok(&["o"]);
    r
}

/// C16: a guard classified by a group member. A member's own result is not
/// a fact of the occurrence its readers see; only the group's is.
#[must_use]
pub fn guarded_by_member() -> Ritual {
    let mut r = Ritual::new("guarded-by-member");
    r.summon("a")
        .input("project.capture")
        .out_set(&["x"], &["ra"])
        .out_set(&[], &["ra"]);
    r.summon("b").input("project.capture").ok(&["rb"]);
    r.group(
        "both",
        &["a", "b"],
        None,
        vec![("ok", at_least("2", &["resolved"]))],
    );
    r.summon("c").input("project.capture").ok(&["rc"]);
    r.summon("join").require_if("c.rc", "a", "x").ok(&["o"]);
    r
}

/// C17: a guarded read of the reader's own slot. A guard selects a value of
/// the reader's current occurrence, which its own Activation cannot yet
/// have produced.
#[must_use]
pub fn guarded_self_read() -> Ritual {
    let mut r = Ritual::new("guarded-self-read");
    r.summon("classify")
        .input("project.capture")
        .out_set(&["x"], &["flags"])
        .out_set(&[], &["flags"]);
    r.summon("me")
        .input("classify.flags")
        .require_if("me.o", "classify", "x")
        .ok(&["o"]);
    r
}

/// C18: an expansion whose collection may have no membership. The Gather
/// and its reader exist only beside a membership, the handler and the
/// detail-only handler only beside the failure, and `report` runs either
/// way, with the population when there is one.
#[must_use]
pub fn failed_expansion_handled() -> Ritual {
    let mut r = Ritual::new("failed-expansion-handled");
    r.summon("split").input("project.capture").ok(&["items"]);
    r.site("parts", "part", "split.items", &[0, 2]);
    r.summon("part")
        .input("expansion.item")
        .ok(&["report"])
        .crash();
    r.gather("collected", "parts", vec![]);
    r.summon("fold").input("collected.population").ok(&["o"]);
    r.summon("give_up")
        .when(disp("parts", Disp::ContractFailed, None))
        .input("split.items")
        .ok(&["note"]);
    r.summon("repair")
        .when(disp(
            "parts",
            Disp::ContractFailed,
            Some("mapped_key_invalid"),
        ))
        .input("split.items")
        .ok(&["items"]);
    r.summon("report")
        .when(any(vec![
            after("collected"),
            disp("parts", Disp::ContractFailed, None),
        ]))
        .opt("collected.population")
        .ok(&["o"]);
    r
}
