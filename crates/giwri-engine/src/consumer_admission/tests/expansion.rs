//! Expansion sites, their members, and the cohorts over them, scheduled over
//! real validated plans.

use super::*;

/// `split` → `parts` (template `part`) → Gather `collected` → `fold`, with a
/// handler of the site's failure.
const MAPPED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "mapped"
entries = ["split"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.split]
command = ["true"]
binding = [{ kind = "create", path = "/out/" }]
slots.items = { path = "/out/items", kind = "collection" }
slots.guide = { path = "/out/guide", kind = "file" }
[ritual.expansion.parts]
template = "part"
collection = "split.items"
key = "id"
[ritual.summon.part]
command = ["true"]
input = [
  { from = "expansion.item", target = "/in/item", access = "read" },
  { from = "split.guide", target = "/in/guide", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.gather.collected]
expansion = "parts"
member-slot = "report"
slots.population = { kind = "collection" }
outcomes.good = { all = "pass" }
outcomes.bad = { fewer-than = "100%", of = ["pass"] }
[ritual.summon.fold]
command = ["true"]
input = [{ from = "collected.population", target = "/in/parts", access = "read" }]
[ritual.summon.repair]
command = ["true"]
when = { producer = "parts", disposition = "contract_failed" }
"#
);

fn answer(node: &str, keys: &[&str], guide: bool) -> SettledResult {
    match node {
        "parts" => resolved(keys, &[]),
        "split" if guide => resolved(&[], &["items", "guide"]),
        "split" => resolved(&[], &["items"]),
        "part" => resolved(&["pass"], &["report"]),
        _ => resolved(&[], &[]),
    }
}

fn fact_of<'r>(run: &'r Run, node: &str) -> (RecordId, &'r ConsumerFact) {
    let node = node_of(&run.plan, node);
    let mut found = ConsumerScheduler::facts_of(&run.facts, node);
    let only = found.next().expect("the node settled");
    assert!(found.next().is_none());
    only
}

fn frontier_of(run: &Run) -> DerivedFrontier {
    ConsumerScheduler::new(&run.plan, run.budgets.clone())
        .unwrap()
        .frontier(&run.facts, &HashSet::new())
        .unwrap()
}

#[test]
fn members_follow_their_membership_and_the_gather_follows_them_all() {
    let run = run(MAPPED, &[], |node, _| answer(node, &["a", "b", "c"], true));
    let (split, _) = fact_of(&run, "split");
    let (expansion, site) = fact_of(&run, "parts");
    assert_eq!(site.family, FactFamily::Expansion);
    assert_eq!((&site.anchors, &site.reads), (&vec![split], &vec![split]));
    let members: Vec<&Admitted> = run
        .admitted
        .iter()
        .filter(|item| item.name == "part")
        .collect();
    let occurrences: Vec<Option<RecordId>> = members
        .iter()
        .map(|item| item.admission.occurrence)
        .collect();
    let recorded: Vec<_> = site.occurrences.iter().copied().map(Some).collect();
    assert_eq!(occurrences, recorded, "one admission per occurrence");
    for member in &members {
        assert_eq!(member.admission.kind, AdmissionKind::Member);
        assert_eq!(member.admission.anchors, [expansion]);
        assert_eq!(member.admission.inputs[0], PinnedInput::Given);
        assert_eq!(member.admission.inputs[1].fact(), Some(split));
    }
    let (gather, fact) = fact_of(&run, "collected");
    assert_eq!(fact.family, FactFamily::Gather);
    assert_eq!(fact.anchors, [expansion]);
    let ids: Vec<RecordId> = members.iter().map(|item| item.id).collect();
    assert_eq!(fact.reads, ids, "in the collection's order");
    let result = fact.result.as_ref().unwrap();
    assert_eq!(result.labels, Some(BTreeSet::from([name("good")])));
    assert_eq!(result.slots, BTreeSet::from([name("population")]));
    assert_eq!(run.of("fold", 0).admission.inputs[0].fact(), Some(gather));
    assert_eq!(run.count("repair"), 0);
    assert_eq!(run.leaves(), (1, 0, 0), "only the fold is unclaimed");
}

#[test]
fn an_empty_membership_settles_its_gather_at_once() {
    let run = run(MAPPED, &[], |node, _| answer(node, &[], true));
    assert_eq!(run.count("part"), 0);
    assert_eq!(run.count("fold"), 1);
    assert_eq!(fact_of(&run, "collected").1.reads, []);
    assert_eq!(run.leaves(), (1, 0, 0));
}

#[test]
fn a_failed_site_has_no_members_and_no_gather() {
    let run = run(MAPPED, &[], |node, _| match node {
        "parts" => failed(Disposition::ContractFailed),
        node => answer(node, &[], true),
    });
    for absent in ["part", "fold"] {
        assert_eq!(run.count(absent), 0, "{absent}");
    }
    let gather = node_of(&run.plan, "collected");
    assert_eq!(ConsumerScheduler::facts_of(&run.facts, gather).count(), 0);
    assert_eq!(run.count("repair"), 1);
    assert_eq!(run.leaves(), (1, 0, 0));

    let unhandled = self::run(
        &MAPPED.replace(
            "when = { producer = \"parts\", disposition = \"contract_failed\" }",
            "when = { producer = \"split\", disposition = \"contract_failed\" }",
        ),
        &[],
        |node, _| match node {
            "parts" => failed(Disposition::ContractFailed),
            node => answer(node, &[], true),
        },
    );
    assert_eq!(unhandled.leaves(), (0, 1, 0));
}

#[test]
fn a_gather_waits_for_its_last_member() {
    let settled = std::cell::Cell::new(0);
    let run = run_until(MAPPED, &[], |node, _| {
        if node == "part" && settled.replace(settled.get() + 1) == 2 {
            return None;
        }
        Some(answer(node, &["a", "b", "c"], true))
    });
    assert_eq!(run.count("part"), 3, "every member is admitted at once");
    assert_eq!(run.count("fold"), 0);
    let frontier = frontier_of(&run);
    assert!(!frontier.quiescent());
    let part = node_of(&run.plan, "part");
    let member = frontier.claimant(part, &[]).unwrap();
    assert_eq!(member.kind, AdmissionKind::Member);
    assert_eq!(member.class, ClaimantClass::Active);
    let fold = node_of(&run.plan, "fold");
    assert_eq!(
        frontier.claimant(fold, &[]).unwrap().class,
        ClaimantClass::Waiting
    );
}

#[test]
fn a_member_input_nothing_supplies_strands_the_expansion() {
    let run = run(MAPPED, &[], |node, _| answer(node, &["a", "b"], false));
    assert_eq!(run.count("part"), 0);
    let part = node_of(&run.plan, "part");
    let frontier = frontier_of(&run);
    let member = frontier.claimant(part, &[]).unwrap();
    assert_eq!(member.class, ClaimantClass::Closed);
    assert_eq!(
        member.misses,
        [(0, AdmissionMiss::InputUnavailable { input: 1 })]
    );
    assert!(frontier.quiescent());
    let leaf = &frontier.leaves[0];
    assert_eq!(leaf.fact, fact_of(&run, "parts").0);
    assert_eq!(leaf.class, LeafClass::Blocked);
    assert_eq!(
        leaf.annotation,
        Some(LeafAnnotation::Stranded { claimant: part })
    );
}

#[test]
fn the_frontier_shows_a_site_and_its_members_before_they_are_admitted() {
    let plan = plan(MAPPED);
    let scheduler = ConsumerScheduler::new(&plan, Vec::new()).unwrap();
    let class = |facts: &AdmissionProjection, node: &str| {
        let frontier = scheduler.frontier(facts, &HashSet::new()).unwrap();
        let found = frontier.claimant(node_of(&plan, node), &[]).cloned();
        found.map(|claimant| (claimant.kind, claimant.class))
    };
    let mut facts = AdmissionProjection::default();
    let split = put(&mut facts, node_of(&plan, "split"), &[], &[], None);
    let site = |class| Some((AdmissionKind::When, class));
    assert_eq!(class(&facts, "parts"), site(ClaimantClass::Waiting));
    assert_eq!(class(&facts, "part"), None);
    facts
        .settle(split, resolved(&[], &["items", "guide"]))
        .unwrap();
    assert_eq!(class(&facts, "parts"), site(ClaimantClass::Admissible));
    let decisions = scheduler.decide(&facts).unwrap();
    let [ConsumerDecision::Expand(admission)] = decisions.as_slice() else {
        panic!("one expansion: {decisions:?}")
    };
    assert_eq!(decisions[0].fact(&plan), None);
    let occurrence = RecordId::generate(RecordKind::MappedOccurrence);
    let expansion = RecordId::generate(RecordKind::ExpansionInstance);
    let fact = admission.expansion_fact(SettledResult::recorded(None), vec![occurrence]);
    facts.insert(expansion, fact).unwrap();
    assert_eq!(class(&facts, "parts"), None);
    assert_eq!(
        class(&facts, "part"),
        Some((AdmissionKind::Member, ClaimantClass::Admissible))
    );
}

/// A fail-fast group over the site, in place of the Gather and the handler.
fn grouped() -> String {
    let start = MAPPED.find("[ritual.gather.collected]").unwrap();
    format!(
        "{}[ritual.group.watch]\nmembers = [\"parts\"]\nfail-fast = {{ stop-on = [\"fail\"], tolerate = 1 }}\noutcomes.fine = {{ all = \"pass\" }}\noutcomes.stopped = \"stopped\"\n[ritual.summon.after]\ncommand = [\"true\"]\nwhen = {{ producer = \"watch\", outcome = \"stopped\" }}\n",
        &MAPPED[..start]
    )
}

#[test]
fn a_group_over_a_site_stops_its_remaining_members() {
    let run = run(&grouped(), &[], |node, _| match node {
        "part" => resolved(&["fail"], &["report"]),
        node => answer(node, &["a", "b", "c", "d"], true),
    });
    assert_eq!(run.count("part"), 4);
    assert_eq!(run.stops, 1);
    let (_, group) = fact_of(&run, "watch");
    assert_eq!(group.family, FactFamily::Group);
    assert_eq!(group.anchors, [fact_of(&run, "parts").0]);
    let cancelled = group
        .reads
        .iter()
        .filter_map(|id| run.facts.settled_result(*id))
        .filter(|result| result.disposition == Disposition::Cancelled)
        .count();
    assert_eq!(cancelled, 2, "the stop fired at the second failure");
    assert_eq!(run.count("after"), 1);
}

const LOOPED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "looped"
entries = ["round"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.argument.n]
kind = "json"
shape = { type = "integer", min = 1, max = 3 }
default = 3
[ritual.summon.round]
command = ["true"]
max_visits = { from = "invocation.n" }
again = { producer = "collected", outcome = "bad" }
binding = [{ kind = "create", path = "/out/" }]
slots.items = { path = "/out/items", kind = "collection" }
[ritual.expansion.parts]
template = "part"
collection = "round.items"
key = "id"
[ritual.summon.part]
command = ["true"]
input = [{ from = "expansion.item", target = "/in/item", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.gather.collected]
expansion = "parts"
member-slot = "report"
slots.population = { kind = "collection" }
outcomes.good = { all = "pass" }
outcomes.bad = { fewer-than = "100%", of = ["pass"] }
"#
);

#[test]
fn every_visit_expands_again() {
    let run = run(LOOPED, &[3], |node, visit| match node {
        "round" => resolved(&[], &["items"]),
        "parts" => resolved(&["a", "b"], &[]),
        _ => resolved(&[if visit < 2 { "fail" } else { "pass" }], &["report"]),
    });
    assert_eq!((run.count("round"), run.count("part")), (2, 4));
    let sites: Vec<_> =
        ConsumerScheduler::facts_of(&run.facts, node_of(&run.plan, "parts")).collect();
    assert_eq!(sites.len(), 2);
    assert_ne!(sites[0].1.occurrences, sites[1].1.occurrences);
    for (id, site) in sites {
        let members = run
            .admitted
            .iter()
            .filter(|item| item.admission.anchors == [id] && item.admission.scope == site.scope);
        assert_eq!(members.count(), 2);
    }
    assert_eq!(run.exhaustions, 0);
}
