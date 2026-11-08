//! The plan's §2 specimens, the spike plan's §4 cases, and the finding cases.
//! Each is built literally from the plan's TOML, with result alphabets chosen
//! to keep exploration bounded (documented per specimen).

use crate::cohort::{all, at_least, fewer_than, Threshold};
use crate::ritual::{any, disp, exhausted, fail_fast, outcome, Disp, Ritual};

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
        .crash()
        .conflicted();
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
