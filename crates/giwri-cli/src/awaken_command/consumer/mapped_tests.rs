//! Mapped expansions and Gathers through real `invoke` and `resume` runs:
//! the plan's phases 4 and 5
//! (`agent-plans/2026-12-28-runtime-expansion-and-gather.md`).

use super::super::test_support::held;
use super::super::tests::{project, write_ritual};
use super::super::{AwakenPayload, default_workspace_root, unlinked_association_answer};
use super::explain_tests::graph_instance;
use super::overlay_tests::overlay;
use super::resume_tests::{bodies, interrupted_with};
use super::reuse_tests::{Hooked, loaded, substitute};
use super::tests::{awaken, awaken_in_flight, compared_projections, leaves, resume};
use crate::history_association::AssociationRequest;
use giwri_domain::{CanonicalJson, DetailCode, Disposition, RecordId, RecordKind};
use giwri_engine::{
    ExpansionInstanceRecord, GatherPopulation, GatherResolutionRecord, MappedOccurrenceRecord,
    MemberFate,
};
use giwri_grammar::Name;
use giwri_store::{ContentStore, DurabilityObservation, LocalObjectStore};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// `split` writes `items`; every member appends its key to `ran`, copies its
/// item to `report`, and ends as its item's `mode` says; `fold` keeps the
/// delivered directory's listing and index; `repair` handles a failed site.
pub(super) fn mapped(root: &Path, items: &str) -> String {
    concat!(
        "\n",
        giwri_grammar::schema_line!(),
        r#"[ritual]
name = "mapped"
entries = ["split"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.split]
command = ["sh", "-c", "echo split >> '__RAN__'; printf '%s' '__ITEMS__' > out/items; printf guide > out/guide"]
binding = [{ kind = "create", path = "/out/" }]
slots.items = { path = "/out/items", kind = "collection" }
slots.guide = { path = "/out/guide", kind = "file" }
[ritual.expansion.parts]
template = "part"
collection = "split.items"
key = "id"
[ritual.summon.part]
command = ["sh", "-c", "echo $(sed 's/.*\"id\":\"\\([^\"]*\\)\".*/\\1/' in/item) >> '__RAN__'; cat in/guide in/item > out/report; ! grep -q crash in/item || exit 3; ! grep -q '\"fail\"' in/item"]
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
outcomes.good = { all = "pass" }
outcomes.bad = { fewer-than = "100%", of = ["pass"] }
[ritual.summon.fold]
command = ["sh", "-c", "echo fold >> '__RAN__'; (cd in/parts && find . | LC_ALL=C sort) > out/listing; cp in/parts/index.json out/index; cp in/collected.json out/disposition; cat in/site.json > out/site"]
input = [
  { from = "collected.population", target = "/in/parts", access = "read" },
  { from = "collected.disposition", target = "/in/collected.json", access = "read" },
  { from = "parts.disposition", target = "/in/site.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.listing = { path = "/out/listing", kind = "file" }
slots.index = { path = "/out/index", kind = "file" }
slots.cohort = { path = "/out/disposition", kind = "file" }
slots.site = { path = "/out/site", kind = "file" }
[ritual.summon.repair]
command = ["sh", "-c", "cp in/site.json out/site"]
when = { producer = "parts", disposition = "contract_failed" }
input = [{ from = "parts.disposition", target = "/in/site.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.site = { path = "/out/site", kind = "file" }
"#
    )
    .replace("__RAN__", root.join("ran").to_str().unwrap())
    .replace("__ITEMS__", &items.replace('"', "\\\""))
}

pub(super) const MIXED: &str =
    r#"[{"id":"b","mode":"fail"},{"id":"a","mode":"pass"},{"id":"c","mode":"crash"}]"#;

fn store(root: &Path) -> ContentStore<LocalObjectStore> {
    ContentStore::new(LocalObjectStore::open_existing(root).unwrap().unwrap())
}

/// The bytes the one resolution of `summon`'s `slot` recorded.
fn slot(root: &Path, summon: &str, slot: &str) -> String {
    let content = store(root);
    let activations: Vec<_> = bodies(root, RecordKind::Activation)
        .iter()
        .map(|bytes| giwri_engine::ActivationRecord::decode(bytes).unwrap())
        .filter(|activation| activation.summon().as_str() == summon)
        .map(|activation| activation.id().as_uuid())
        .collect();
    let found: Vec<_> = bodies(root, RecordKind::ActivationResolution)
        .iter()
        .filter(|bytes| {
            let facts = giwri_engine::ActivationResolutionFacts::decode(bytes).unwrap();
            activations.contains(&facts.activation().as_uuid())
        })
        .flat_map(|bytes| giwri_engine::recorded_slot_values(bytes).unwrap())
        .filter(|(name, _)| name.as_str() == slot)
        .collect();
    let [(_, digest)] = found.as_slice() else {
        panic!("one {summon}.{slot}: {found:?}");
    };
    String::from_utf8(content.load(digest).unwrap()).unwrap()
}

fn json(text: &str) -> CanonicalJson {
    CanonicalJson::parse(text.as_bytes()).unwrap()
}

/// What the members and `split` and `fold` appended, sorted.
fn ran(root: &Path) -> Vec<String> {
    let mut lines: Vec<String> = std::fs::read_to_string(root.join("ran"))
        .unwrap()
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    lines.sort();
    lines
}

fn keys_of(payload: &AwakenPayload, summon: &str) -> Vec<(String, String)> {
    let mut found: Vec<_> = payload
        .visits
        .iter()
        .filter(|visit| visit.summon == summon)
        .map(|visit| {
            (
                visit.member.clone().unwrap_or_default(),
                visit.disposition.clone(),
            )
        })
        .collect();
    found.sort();
    found
}

/// The one recorded population.
fn population(root: &Path) -> GatherPopulation {
    let records = bodies(root, RecordKind::GatherResolution);
    let [record] = records.as_slice() else {
        panic!("one GatherResolution");
    };
    let record = GatherResolutionRecord::decode(record).unwrap();
    let bytes = store(root).load(&record.parts().population).unwrap();
    GatherPopulation::decode(&bytes).unwrap()
}

const MIXED_LISTING: &str = ".\n./0001\n./0001/value\n./0002\n./0002/value\n./0003\n./index.json\n";

#[test]
fn a_population_is_expanded_run_gathered_and_delivered() {
    let project = project();
    let root = project.path();
    let (payload, sound) = compared_projections(|| {
        let run = awaken_in_flight(
            root,
            &mapped(root, MIXED),
            &[],
            &[],
            AssociationRequest::Unlinked,
            3,
        );
        // Settled history resumes as no work and runs nothing.
        let (again, _) = resume(root).expect("a settled run resumes");
        assert!(again.resume.unwrap().no_work);
        run
    })
    .expect("the population runs");
    assert!(sound, "the Gather claims every member: {payload:?}");
    assert_eq!(leaves(&payload), (1, 0, 0));
    assert_eq!(ran(root), ["a", "b", "c", "fold", "split"]);
    let pair = |key: &str, disposition: &str| (key.to_owned(), disposition.to_owned());
    assert_eq!(
        keys_of(&payload, "part"),
        [
            pair("a", "resolved"),
            pair("b", "resolved"),
            pair("c", "execution_failed")
        ]
    );
    assert_eq!(slot(root, "fold", "listing"), MIXED_LISTING);
    assert_eq!(
        json(&slot(root, "fold", "index")),
        json(
            r#"{"members":[
              {"detail":null,"disposition":"resolved","folder":"0001","key":"a","outcomes":["pass"],"value":"0001/value"},
              {"detail":null,"disposition":"resolved","folder":"0002","key":"b","outcomes":["fail"],"value":"0002/value"},
              {"detail":{"code":"unclaimed_exit","terminal_evidence":{"exit_code":3}},"disposition":"execution_failed","folder":"0003","key":"c","outcomes":null,"value":null}
            ],"n":3,"outcomes":["bad"],"schema":1}"#
        )
    );
    assert_eq!(
        json(&slot(root, "fold", "cohort")),
        json(r#"{"n":3,"outcomes":["bad"],"schema":1}"#)
    );
    assert_eq!(
        json(&slot(root, "fold", "site")),
        json(r#"{"detail":null,"disposition":"resolved","n":3,"schema":1}"#)
    );
    let population = population(root);
    let member = |key: &str| {
        let mut members = population.members().iter();
        members.find(|member| member.key == key).unwrap()
    };
    let (a, c) = (member("a"), member("c"));
    assert_eq!(
        a.fate,
        MemberFate::Resolved(vec![Name::new("pass").unwrap()])
    );
    assert_eq!(a.item, json(r#"{"id":"a","mode":"pass"}"#));
    let report = a.slots[&Name::new("report").unwrap()].unwrap();
    assert_eq!(
        store(root).load(&report).unwrap(),
        br#"guide{"id":"a","mode":"pass"}"#
    );
    assert_eq!(c.fate.disposition(), Disposition::ExecutionFailed);
    assert!(c.slots[&Name::new("report").unwrap()].is_some(), "evidence");
}

#[test]
fn an_empty_collection_is_gathered_at_once() {
    let project = project();
    let root = project.path();
    let (payload, sound) = awaken(root, &mapped(root, "[]")).expect("the empty population runs");
    assert!(sound);
    assert_eq!(leaves(&payload), (1, 0, 0));
    assert_eq!(ran(root), ["fold", "split"]);
    assert_eq!(slot(root, "fold", "listing"), ".\n./index.json\n");
    assert_eq!(population(root).members(), []);
}

#[test]
fn a_bad_collection_is_a_result_its_handler_reads() {
    let project = project();
    let root = project.path();
    let text = mapped(root, r#"[{"id":"a"},{"id":"a"}]"#);
    let (payload, sound) = awaken(root, &text).expect("the failed site is handled");
    assert!(sound, "{payload:?}");
    assert_eq!(leaves(&payload), (1, 0, 0));
    assert_eq!(ran(root), ["split"]);
    assert_eq!(
        json(&slot(root, "repair", "site")),
        json(
            r#"{"detail":{"code":"mapped_key_duplicate","terminal_evidence":{"element":1}},"disposition":"contract_failed","n":null,"schema":1}"#
        )
    );
    let sites = bodies(root, RecordKind::ExpansionInstance);
    let site = ExpansionInstanceRecord::decode(&sites[0]).unwrap();
    assert_eq!(
        site.failure().unwrap().code(),
        DetailCode::MappedKeyDuplicate
    );
    for absent in [RecordKind::MappedOccurrence, RecordKind::GatherResolution] {
        assert!(bodies(root, absent).is_empty(), "{absent}");
    }
    assert!(resume(root).unwrap().0.resume.unwrap().no_work);
}

#[test]
fn a_failed_site_nothing_handles_is_a_failure_that_says_why() {
    let project = project();
    let root = project.path();
    let text = mapped(root, "[7]");
    let text = &text[..text.find("[ritual.summon.repair]").unwrap()];
    let (payload, sound) = awaken(root, text).expect("the run ends");
    assert!(!sound);
    assert_eq!(leaves(&payload), (0, 1, 0));
    let summary = super::super::report::summary_line_for_visits(&payload);
    assert!(
        summary.contains(
            "parts (contract_failed: element 0 of its collection has no JSON string 'id')"
        ),
        "{summary}"
    );
}

/// A failed member nothing reads is named by its key.
#[test]
fn a_failed_member_nothing_handles_is_named_by_its_key() {
    let project = project();
    let root = project.path();
    let text = mapped(root, MIXED);
    let (before, rest) = text.split_once("[ritual.gather.collected]").unwrap();
    let (_, repair) = rest.split_once("[ritual.summon.repair]").unwrap();
    let text = format!("{before}[ritual.summon.repair]{repair}");
    let (payload, sound) = awaken(root, &text).expect("the run ends");
    assert!(!sound);
    let summary = super::super::render_summary(&payload);
    assert!(
        summary.starts_with("ritual partly succeeded: 2 of 3 ends; 1 of 3 part failed\n"),
        "{summary}"
    );
    assert!(summary.contains(" 'part[c]'`"), "{summary}");
}

/// A handler of one detail is admitted on that detail alone, live and
/// recovered.
#[test]
fn a_handler_may_test_which_way_the_site_failed() {
    for (code, handled) in [
        ("mapped_key_invalid", true),
        ("mapped_key_duplicate", false),
    ] {
        let project = project();
        let root = project.path();
        let text = mapped(root, "[7]").replace(
            r#"disposition = "contract_failed" }"#,
            &format!(r#"disposition = "contract_failed", detail = {{ code = "{code}" }} }}"#),
        );
        let (payload, sound) = awaken(root, &text).expect("the run ends");
        assert_eq!(sound, handled, "{code}: {payload:?}");
        let (again, resumed) = resume(root).unwrap();
        assert_eq!((again.resume.unwrap().no_work, resumed), (true, handled));
    }
}

/// Refuses every registry transaction from the `cut`th on: a crash there.
struct CrashAt {
    cut: usize,
    begun: AtomicUsize,
}

impl giwri_store::DurabilityObserver for CrashAt {
    fn reach_registry(&self, point: giwri_store::RegistryFailPoint) -> giwri_store::Continue {
        if point == giwri_store::RegistryFailPoint::BeforeTransaction
            && self.begun.fetch_add(1, Ordering::SeqCst) >= self.cut
        {
            giwri_store::Continue::Abort
        } else {
            giwri_store::Continue::Proceed
        }
    }
}

/// Runs `text` until registry transaction `cut`; whether it was cut short.
fn run_to(root: &Path, text: &str, cut: usize) -> bool {
    let path = write_ritual(root, text);
    let search = crate::local_config::LocalConfigSearch::of_this_process();
    let mut choose = unlinked_association_answer;
    super::super::run_observed_with_local_config(
        &held(root),
        &path,
        &[],
        &[],
        true,
        &[],
        DurabilityObservation::by(Arc::new(CrashAt {
            cut,
            begun: AtomicUsize::new(0),
        })),
        &default_workspace_root(),
        &mut Vec::new(),
        &search,
        AssociationRequest::Unlinked,
        &mut choose,
        1,
        false,
    )
    .is_err()
}

/// How far a run got before it was cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    /// Before the run's root: there is nothing to resume.
    Unrooted,
    Collection,
    Membership,
    Members,
    Settled,
}

/// Cuts one run at registry transaction `cut` and resumes it. Returns how far
/// it got, and whether it was cut short at all.
fn cut_and_resumed(cut: usize) -> (Stage, bool) {
    let project = project();
    let root = project.path();
    let text = mapped(root, MIXED);
    let crashed = run_to(root, &text, cut);
    if bodies(root, RecordKind::ExecutionContinuation).is_empty() {
        assert!(crashed && cut < 100, "an uncut run records its root");
        return (Stage::Unrooted, crashed);
    }
    let members = bodies(root, RecordKind::MappedOccurrence);
    let settled = bodies(root, RecordKind::ActivationResolution).len()
        + bodies(root, RecordKind::TerminalDisposition).len();
    let stage = match (members.len(), settled) {
        (0, 0) => Stage::Collection,
        (0, _) => Stage::Membership,
        (_, 0..=3) => Stage::Members,
        _ => Stage::Settled,
    };
    let before = if root.join("ran").exists() {
        ran(root).len()
    } else {
        0
    };
    resume(root).expect("the cut run resumes");
    assert_eq!(slot(root, "fold", "listing"), MIXED_LISTING, "cut {cut}");
    assert_eq!(bodies(root, RecordKind::ExpansionInstance).len(), 1);
    let recorded = bodies(root, RecordKind::MappedOccurrence);
    assert_eq!(recorded.len(), 3);
    for member in &members {
        assert!(recorded.contains(member), "the membership is read back");
    }
    assert_eq!(population(root).members().len(), 3);
    // At most the one Waking in flight at the cut ran twice.
    let after = ran(root).len();
    assert!((5..=6).contains(&after), "cut {cut}: {before} then {after}");
    (stage, crashed)
}

/// Whatever transaction a run was cut at, its resume ends in the one
/// membership, population and delivery of the uninterrupted run, and runs no
/// Activation again whose result was recorded.
///
/// Four threads each take the next cut until one names a transaction no run
/// reaches. Every cut before that one was taken by then, and is finished too.
#[test]
fn every_cut_resumes_to_the_same_population() {
    let next = AtomicUsize::new(0);
    let past_the_end = AtomicBool::new(false);
    let take_cuts = || {
        let mut stages = Vec::new();
        while !past_the_end.load(Ordering::SeqCst) {
            let (stage, crashed) = cut_and_resumed(next.fetch_add(1, Ordering::SeqCst));
            stages.push(stage);
            if !crashed {
                past_the_end.store(true, Ordering::SeqCst);
            }
        }
        stages
    };
    let stages: BTreeSet<Stage> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(take_cuts)).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert_eq!(
        stages.into_iter().collect::<Vec<_>>(),
        [
            Stage::Unrooted,
            Stage::Collection,
            Stage::Membership,
            Stage::Members,
            Stage::Settled,
        ],
        "a cut before the root, before the collection, before the membership, among the \
         members, and after them"
    );
}

/// A fail-fast group over the site: `slow` runs until it is stopped, and
/// `late` is still queued behind it when `bad` fails.
fn stoppable(root: &Path) -> String {
    let text = mapped(root, r#"[{"id":"bad"},{"id":"slow"},{"id":"late"}]"#);
    let text = text.replace(
        "! grep -q crash in/item || exit 3; ! grep -q '\\\"fail\\\"' in/item",
        "case $(cat in/item) in *bad*) while ! [ -e '__READY__' ]; do sleep 0.02; done; exit 1;; *slow*) trap \\\"echo stopped > '__STOPPED__'; exit 0\\\" TERM; echo r > '__READY__'; while :; do sleep 0.02; done;; esac",
    );
    let start = text.find("[ritual.gather.collected]").unwrap();
    format!(
        r#"{}[ritual.group.watch]
members = ["parts"]
fail-fast = {{ stop-on = ["fail"] }}
outcomes.fine = {{ all = "pass" }}
outcomes.stopped = "stopped"
[ritual.gather.collected]
expansion = "parts"
member-slot = "report"
[ritual.summon.fold]
command = ["sh", "-c", "cp in/parts/index.json out/index"]
when = {{ producer = "watch", outcome = "stopped" }}
input = [{{ from = "collected.population", target = "/in/parts", access = "read" }}]
binding = [{{ kind = "create", path = "/out/" }}]
slots.index = {{ path = "/out/index", kind = "file" }}
"#,
        &text[..start]
    )
    .replace("__READY__", root.join("ready").to_str().unwrap())
    .replace("__STOPPED__", root.join("stopped").to_str().unwrap())
}

const STOPPED: &str = r#"{"members":[
  {"detail":null,"disposition":"resolved","folder":"0001","key":"bad","outcomes":["fail"],"value":"0001/value"},
  {"detail":{"code":"group_stop","terminal_evidence":{"started":false}},"disposition":"cancelled","folder":"0002","key":"late","outcomes":null,"value":null},
  {"detail":{"code":"group_stop","terminal_evidence":{"started":true}},"disposition":"cancelled","folder":"0003","key":"slow","outcomes":null,"value":null}
],"n":3,"outcomes":[],"schema":1}"#;

#[test]
fn a_fail_fast_group_stops_a_population_and_the_gather_still_settles() {
    let project = project();
    let root = project.path();
    let (payload, sound) = awaken_in_flight(
        root,
        &stoppable(root),
        &[],
        &[],
        AssociationRequest::Unlinked,
        2,
    )
    .expect("the stopped population runs");
    assert!(sound, "{payload:?}");
    assert_eq!(json(&slot(root, "fold", "index")), json(STOPPED));
    assert_eq!(bodies(root, RecordKind::GroupResult).len(), 1);
    assert_eq!(bodies(root, RecordKind::GroupStop).len(), 1);
}

#[test]
fn a_stop_cut_short_is_finished_by_the_resume() {
    let project = project();
    let root = project.path();
    let text = stoppable(root);
    interrupted_with(
        root,
        &text,
        &root.join("stopped"),
        &[],
        AssociationRequest::Unlinked,
        2,
    );
    let (payload, sound) = resume(root).expect("the stopped population resumes");
    assert!(sound, "{payload:?}");
    assert_eq!(json(&slot(root, "fold", "index")), json(STOPPED));
}

/// A second visit expands its own collection again, even an equal one.
#[test]
fn every_visit_has_its_own_membership() {
    let project = project();
    let root = project.path();
    let text = concat!(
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
default = 2
[ritual.summon.round]
command = ["sh", "-c", "printf '[{\"id\":\"a\"},{\"id\":\"b\"}]' > out/items"]
max_visits = { from = "invocation.n" }
again = { producer = "collected", outcome = "bad" }
binding = [{ kind = "create", path = "/out/" }]
slots.items = { path = "/out/items", kind = "collection" }
[ritual.expansion.parts]
template = "part"
collection = "round.items"
key = "id"
[ritual.summon.part]
command = ["sh", "-c", "exit 1"]
input = [{ from = "expansion.item", target = "/in/item", access = "read" }]
slots.report = { stream = "stdout", limit = "1MiB", kind = "file" }
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
[ritual.gather.collected]
expansion = "parts"
member-slot = "report"
outcomes.good = { all = "pass" }
outcomes.bad = { fewer-than = "100%", of = ["pass"] }
"#
    );
    let (payload, _) = awaken(root, text).expect("both visits run");
    assert_eq!(keys_of(&payload, "part").len(), 4);
    let sites: Vec<_> = bodies(root, RecordKind::ExpansionInstance)
        .iter()
        .map(|bytes| ExpansionInstanceRecord::decode(bytes).unwrap())
        .collect();
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0].parts().collection, sites[1].parts().collection);
    for bytes in bodies(root, RecordKind::MappedOccurrence) {
        let member = MappedOccurrenceRecord::decode(&bytes).unwrap();
        assert!(sites.iter().any(|site| site.id() == member.expansion()));
    }
    assert_eq!(bodies(root, RecordKind::GatherResolution).len(), 2);
    let drawn = asked(root, &["report", &graph_instance(root)]).unwrap();
    assert_lines(
        &drawn,
        &["|- 1  <- collected: bad  (2 part: fail)".to_owned()],
    );
}

/// What `giwri <arguments>` prints about the project, or its refusal.
fn asked(root: &Path, arguments: &[&str]) -> Result<String, String> {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut all = vec!["giwri", "--project", root.to_str().unwrap()];
    all.extend(arguments);
    let code = crate::execute(&all, &mut stdout, &mut stderr);
    if code == std::process::ExitCode::SUCCESS {
        Ok(String::from_utf8(stdout).unwrap())
    } else {
        Err(String::from_utf8(stderr).unwrap())
    }
}

/// The run's one overlay branch.
fn overlaid(root: &Path) -> giwri_protocol::OverlayBranch {
    let (payload, _) = overlay(root);
    let overlay: giwri_protocol::RuntimeOverlay = serde_json::from_value(payload).unwrap();
    overlay.branches.into_iter().next().unwrap()
}

fn activation_of(branch: &giwri_protocol::OverlayBranch, name: &str) -> String {
    let mut all = branch.activations.iter();
    all.find(|activation| activation.name() == name)
        .unwrap_or_else(|| panic!("{name} was admitted"))
        .activation
        .clone()
}

fn assert_lines(text: &str, lines: &[String]) {
    for line in lines {
        assert!(
            text.lines().any(|found| found.trim() == line),
            "{line:?} in\n{text}"
        );
    }
}

/// A cache a member did not publish is told of that member wherever a run is
/// told: by `invoke`, by the tree that folds its members, and by `--json`.
#[test]
fn a_members_unpublished_cache_names_the_member() {
    let project = project();
    let root = project.path();
    let text = mapped(root, r#"[{"id":"a"},{"id":"b"}]"#).replacen(
        "access = \"read\" },\n]\nbinding = [{ kind = \"create\", path = \"/out/\" }]",
        "access = \"read\" },\n]\nbinding = [{ kind = \"create\", path = \"/out/\" }, { kind = \"cache\", name = \"c\", path = \"/cache/\" }]",
        1,
    );
    let (payload, _) = awaken(root, &text).expect("the population runs");
    let summary = crate::awaken_command::render_summary(&payload);
    let tree = asked(root, &["report", "--latest"]).unwrap();
    for key in ["a", "b"] {
        assert!(
            summary.contains(&format!("\nwarning: part[\"{key}\"]: cache 'c'")),
            "{summary}"
        );
        assert!(tree.contains(&format!("- {key}: cache 'c'")), "{tree}");
    }
    let answer: serde_json::Value =
        serde_json::from_str(&asked(root, &["report", "--latest", "--json"]).unwrap()).unwrap();
    let mut told: Vec<_> = answer["payload"]["branches"][0]["unpublished_caches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|report| (report["summon"].as_str(), report["member"].as_str()))
        .collect();
    told.sort_unstable();
    assert_eq!(told, [(Some("part"), Some("a")), (Some("part"), Some("b"))]);
}

/// Every question about a mapped run names its site, its members by key and
/// its Gather, and leads from the consumer back to the collection.
#[test]
fn a_mapped_run_is_explained_by_site_member_and_gather() {
    let project = project();
    let root = project.path();
    awaken(root, &mapped(root, MIXED)).expect("the population runs");
    let branch = overlaid(root);
    let instance = graph_instance(root);
    let [site] = branch.expansions.as_slice() else {
        panic!("one expansion");
    };
    assert_eq!(site.members, ["b", "a", "c"], "in the collection's order");
    let drawn = asked(root, &["report", &instance]).unwrap();
    assert_lines(
        &drawn,
        &[
            "parts  3 members".to_owned(),
            "|- + part: pass  (1: a)".to_owned(),
            "`- x part  execution_failed  (1: c)".to_owned(),
            "collected: bad".to_owned(),
        ],
    );
    let graph = asked(root, &["graph", &instance]).unwrap();
    assert_lines(
        &graph,
        &[
            format!("expansion parts at root: 3 members ({})", site.expansion),
            "gather collected at root: [bad] of 3 members".to_owned(),
        ],
    );
    assert_member_uses(root, &branch);
    let summon = |name: &str| asked(root, &["why", "summon", name, "--instance", &instance]);
    assert_lines(
        &summon("parts").unwrap(),
        &["parts at root: admitted (expansion), settled resolved".to_owned()],
    );
    assert_eq!(
        summon("part").unwrap().matches("admitted (member)").count(),
        6,
        "each member's line and its admission"
    );
}

/// `why activation`, `why fact` and `why group-result` over the MIXED run.
fn assert_member_uses(root: &Path, branch: &giwri_protocol::OverlayBranch) {
    let site = &branch.expansions[0];
    let gather = &branch.cohorts[0].result;
    let at = |name: &str| activation_of(branch, name);
    let [a, b, c] = ["a", "b", "c"].map(|key| at(&format!("part[\"{key}\"]")));
    let (split, fold) = (at("split"), at("fold"));
    let member = asked(root, &["why", "activation", &a]).unwrap();
    let occurrence = branch
        .activations
        .iter()
        .find_map(|one| (one.activation == a).then(|| one.member.clone().unwrap().occurrence))
        .unwrap();
    assert_lines(
        &member,
        &[format!("anchored on {occurrence} (parts[\"a\"])")],
    );
    let trace = asked(root, &["why", "activation", &fold, "--trace"]).unwrap();
    assert_lines(
        &trace,
        &[
            format!("input 0 split.items: collection {split} (split at root)"),
            format!(
                "input 0 expansion.item: given {} (parts at root), from expansion_item",
                site.expansion
            ),
            format!("input 2 collected.members: member {c} (part[\"c\"] at root)"),
        ],
    );
    let items = asked(root, &["why", "fact", &format!("{split}.items")]).unwrap();
    assert_lines(
        &items,
        &[format!(
            "used by {} (parts at root, collection split.items)",
            site.expansion
        )],
    );
    assert!(!items.contains("split.guide"), "{items}");
    let membership = asked(root, &["why", "fact", &site.expansion]).unwrap();
    assert_lines(
        &membership,
        &[format!("used by {b} (part[\"b\"] at root, anchor)")],
    );
    let population = asked(root, &["why", "fact", &format!("{gather}.population")]).unwrap();
    assert_lines(
        &population,
        &[format!(
            "used by {fold} (fold at root, input 0 collected.population)"
        )],
    );
    for (fact, slot) in [(gather, "nope"), (&site.expansion, "items")] {
        let refused = asked(root, &["why", "fact", &format!("{fact}.{slot}")]).unwrap_err();
        assert!(refused.contains(slot), "{refused}");
    }
    let member = asked(root, &["why", "fact", &a]).unwrap();
    assert!(member.contains("(part[\"a\"] at root)"), "{member}");
    let cohort = asked(root, &["why", "group-result", gather]).unwrap();
    assert_lines(
        &cohort,
        &[
            format!("member {b} (part[\"b\"] at root): settled resolved [fail]"),
            "bad (fewer_than 100% of pass): held".to_owned(),
        ],
    );
    let absent = RecordId::generate(RecordKind::ExpansionInstance).to_string();
    let refused = asked(root, &["why", "fact", &absent]).unwrap_err();
    assert!(refused.contains("ExpansionInstance"), "{refused}");
    let absent = RecordId::generate(RecordKind::GatherResolution).to_string();
    let refused = asked(root, &["why", "fact", &absent]).unwrap_err();
    assert!(refused.contains("GatherResolution"), "{refused}");
}

/// A site with no membership says why, and its template why it never ran.
#[test]
fn a_site_without_members_is_explained() {
    let project = project();
    let root = project.path();
    awaken(root, &mapped(root, "[7]")).expect("the failed site is handled");
    let instance = graph_instance(root);
    let detail = "contract_failed/mapped_key_invalid";
    let drawn = asked(root, &["report", &instance]).unwrap();
    assert!(drawn.contains(&format!("x parts  {detail}")), "{drawn}");
    let graph = asked(root, &["graph", &instance]).unwrap();
    assert!(graph.contains(detail), "{graph}");
    let why = asked(root, &["why", "summon", "part", "--instance", &instance]).unwrap();
    assert_lines(
        &why,
        &[
            "part: never reachable: no recorded expansion of 'parts' has a member in this branch"
                .to_owned(),
        ],
    );
}

/// The stop of a group over a site names the members by key.
#[test]
fn a_stopped_population_is_explained() {
    let project = project();
    let root = project.path();
    awaken_in_flight(
        root,
        &stoppable(root),
        &[],
        &[],
        AssociationRequest::Unlinked,
        2,
    )
    .expect("the stopped population runs");
    let branch = overlaid(root);
    let at = |key: &str| activation_of(&branch, &format!("part[\"{key}\"]"));
    let stop = asked(root, &["why", "group-stop", &branch.stops[0].stop]).unwrap();
    assert_lines(
        &stop,
        &[
            format!("cancelled {} (part[\"slow\"] at root)", at("slow")),
            format!("cancelled {} (part[\"late\"] at root)", at("late")),
            format!(
                "stopped by {} (part[\"bad\"] at root): resolved [fail]",
                at("bad")
            ),
        ],
    );
    let drawn = asked(root, &["report", &graph_instance(root)]).unwrap();
    assert_lines(
        &drawn,
        &[
            "watch: stopped  stopped early".to_owned(),
            "`- - part  cancelled  (2: late, slow)".to_owned(),
        ],
    );
}

/// Recovery refuses a history whose membership or Gather contradicts
/// itself, whichever record is wrong.
#[test]
fn a_contradictory_population_is_refused() {
    let project = project();
    let root = project.path();
    let text = mapped(root, MIXED);
    awaken(root, &text).expect("the population runs");
    let document = giwri_grammar::ConsumerRitualDocument::parse(&text).unwrap();
    let validated =
        giwri_ritual::ValidatedConsumerRitual::validate(document.into_plain().unwrap()).unwrap();
    let refusal = |changed: RecordKind, bytes: Vec<Vec<u8>>| {
        let load = |kind: RecordKind| {
            Ok(if kind == changed {
                bytes.clone()
            } else {
                bodies(root, kind)
            })
        };
        super::mapped::recover(&load, validated.execution_plan(), &|_| Ok(Vec::new()))
            .map(|_| ())
            .unwrap_err()
    };

    let site = &bodies(root, RecordKind::ExpansionInstance)[0];
    let parts = ExpansionInstanceRecord::decode(site)
        .unwrap()
        .parts()
        .clone();
    let short = giwri_engine::ExpansionInstanceParts {
        result: giwri_engine::ExpansionResult::Resolved(
            ExpansionInstanceRecord::decode(site)
                .unwrap()
                .occurrences()
                .unwrap()[..2]
                .to_vec(),
        ),
        ..parts.clone()
    };
    let same = ExpansionInstanceRecord::decode(site).unwrap().id();
    let short = ExpansionInstanceRecord::new(same, short).unwrap();
    let load = |kind: RecordKind| {
        Ok(if kind == RecordKind::ExpansionInstance {
            vec![short.to_canonical_bytes()]
        } else {
            bodies(root, kind)
        })
    };
    let (mut populations, _) =
        super::mapped::recover(&load, validated.execution_plan(), &|_| Ok(Vec::new())).unwrap();
    let refused = populations.load_items(&store(root)).unwrap_err();
    assert!(
        refused.contains("records 2 members, which is not its collection's size"),
        "{refused}"
    );

    let rival = RecordId::generate(RecordKind::ExpansionInstance);
    let failed = giwri_engine::ExpansionInstanceParts {
        result: giwri_engine::ExpansionResult::Failed(
            giwri_engine::DispositionDetail::mapped_key_invalid(0),
        ),
        ..parts
    };
    let failed = ExpansionInstanceRecord::new(rival, failed).unwrap();
    let both = vec![site.clone(), failed.to_canonical_bytes()];
    let refused = refusal(RecordKind::ExpansionInstance, both);
    assert!(
        refused.contains("both claim one occurrence of 'parts'"),
        "{refused}"
    );

    let gather = &bodies(root, RecordKind::GatherResolution)[0];
    let parts = GatherResolutionRecord::decode(gather)
        .unwrap()
        .parts()
        .clone();
    let rival = RecordId::generate(RecordKind::GatherResolution);
    let rival = GatherResolutionRecord::new(rival, parts).unwrap();
    let both = vec![gather.clone(), rival.to_canonical_bytes()];
    let refused = refusal(RecordKind::GatherResolution, both);
    assert!(
        refused.contains("both claim one occurrence of 'collected'"),
        "{refused}"
    );

    let mut members = bodies(root, RecordKind::MappedOccurrence);
    members.pop();
    let refused = refusal(RecordKind::MappedOccurrence, members);
    assert!(refused.contains("has no recorded member"), "{refused}");
}

/// The mapped key of the member an Activation runs.
fn mapped_key(load: &dyn Fn(RecordKind) -> Vec<Vec<u8>>, activation: RecordId) -> Option<String> {
    let occurrence = load(RecordKind::AdmissionDecision)
        .iter()
        .map(|bytes| giwri_engine::AdmissionRecord::decode(bytes).unwrap())
        .find(|decision| decision.activation() == activation)?
        .key()
        .anchors()
        .first()
        .copied()?;
    load(RecordKind::MappedOccurrence)
        .iter()
        .map(|bytes| MappedOccurrenceRecord::decode(bytes).unwrap())
        .find(|member| member.id() == occurrence)
        .map(|member| member.key().to_owned())
}

/// The collection's producer and each member are reused or run on their own
/// (freeze fixtures 8 and 10): a second run reuses `split`, records a
/// membership of its own from the reused collection, reuses `a`, runs `b`,
/// and its Gather states the one population either way. The test Runtime
/// never hits by itself, so a hit is answered through the executor's own
/// record of one (see `reuse_tests`).
#[test]
fn a_producer_and_one_member_are_reused_beside_a_member_that_runs() {
    let project = project();
    let root = project.path();
    let text = mapped(
        root,
        r#"[{"id":"a","mode":"pass"},{"id":"b","mode":"fail"}]"#,
    )
    .replace("summon.split]\n", "summon.split]\nreuse = \"exact\"\n")
    .replace("summon.part]\n", "summon.part]\nreuse = \"exact\"\n");
    awaken(root, &text).expect("the first run executes");
    let earlier: Vec<_> = bodies(root, RecordKind::Activation)
        .iter()
        .map(|bytes| giwri_engine::ActivationRecord::decode(bytes).unwrap())
        .map(|record| (record.summon().as_str().to_owned(), record.id()))
        .collect();
    let (payload, sound) = {
        let _hooked = Hooked::with(Box::new(move |plan, content, registry| {
            let load = |kind| loaded(content, registry, kind);
            let own = RecordId::new(RecordKind::Activation, plan.activation().as_uuid()).unwrap();
            let summon = plan.summon().as_str();
            let key = mapped_key(&load, own);
            if summon != "split" && key.as_deref() != Some("a") {
                return None;
            }
            let (_, source) = earlier
                .iter()
                .find(|(name, id)| name == summon && mapped_key(&load, *id) == key)
                .expect("the first run had the same Activation");
            let evidence = (summon != "split")
                .then_some(giwri_engine::OutcomeSelectionEvidence::Exit { exit_code: 0 });
            Some(substitute(plan, content, registry, *source, evidence))
        }));
        awaken(root, &text).expect("the second run executes")
    };
    assert!(sound, "{payload:?}");
    let mut attempted: Vec<_> = payload
        .visits
        .iter()
        .filter(|visit| visit.summon == "split" || visit.summon == "part")
        .map(|visit| (visit.member.as_deref(), visit.attempted))
        .collect();
    attempted.sort_unstable();
    assert_eq!(
        attempted,
        [(None, false), (Some("a"), false), (Some("b"), true)]
    );
    let mut populations: Vec<_> = bodies(root, RecordKind::GatherResolution)
        .iter()
        .map(|bytes| GatherResolutionRecord::decode(bytes).unwrap())
        .map(|record| (record.parts().population, record.parts().delivery))
        .collect();
    assert_eq!(populations.len(), 2, "each run observed its own");
    populations.dedup();
    assert_eq!(populations.len(), 1, "of one population");
    assert_eq!(bodies(root, RecordKind::ExpansionInstance).len(), 2);
}

/// Two replicas of one unfinished run resume apart: each keeps the
/// membership it inherited, and their Gathers state one population.
#[test]
fn replicas_gather_the_membership_they_inherited() {
    // Cut at the first transaction after a member settled.
    let mut cut = 0;
    let project = loop {
        let project = project();
        let text = mapped(project.path(), r#"[{"id":"a"},{"id":"b"}]"#);
        assert!(run_to(project.path(), &text, cut), "the run is cut short");
        if bodies(project.path(), RecordKind::ActivationResolution).len() >= 2 {
            break project;
        }
        cut += 1;
    };
    let elsewhere = tempfile::tempdir().unwrap();
    let copy = elsewhere.path().join("replica");
    let copied = std::process::Command::new("cp")
        .arg("-a")
        .args([project.path(), &copy])
        .status()
        .unwrap();
    assert!(copied.success());
    let [here, there] = [project.path(), &copy].map(|root| {
        let (_, sound) = resume(root).expect("the frontier resumes");
        assert!(sound);
        assert_eq!(bodies(root, RecordKind::ExpansionInstance).len(), 1);
        assert_eq!(bodies(root, RecordKind::MappedOccurrence).len(), 2);
        bodies(root, RecordKind::GatherResolution)
            .iter()
            .map(|bytes| GatherResolutionRecord::decode(bytes).unwrap())
            .map(|record| (record.id(), record.parts().population))
            .collect::<Vec<_>>()
    });
    assert_eq!((here.len(), there.len()), (1, 1));
    assert_ne!(here[0].0, there[0].0, "two observations");
    assert_eq!(here[0].1, there[0].1, "of one population");
}
