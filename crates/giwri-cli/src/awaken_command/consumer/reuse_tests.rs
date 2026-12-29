//! `reuse = "exact"` on the 0.6 surface, run through a real `invoke`.
//!
//! A real hit needs a kernel-confined source under a provider's strong
//! realization identity, which the bootstrap Runtime a test can run never
//! has: every test run therefore misses with `weak_runtime_identity`, and
//! the engine's own tests (`waking`, `reuse_lookup`) cover how a hit is
//! found and recorded. What only a run can show — that the driver settles a
//! substituted Activation, admits its consumers exactly as it would a fresh
//! one, and resumes it settled — is shown here by answering one launch with
//! a substitution recorded through the engine's own `record_substitution`,
//! the way the executor records one.

use super::super::tests::project;
use super::tests::{attempted, awaken, leaves, resume};
use giwri_domain::{ContentDigest, DigestDomain, RecordId, RecordKind};
use giwri_engine::{
    ActivationOutcome, ActivationPlan, ActivationRecord, ActivationResolution,
    ActivationResolutionFacts, MissReason, OutcomeSelectionEvidence, ReuseAnswer, ReuseDecision,
    ReuseKey, SlotCandidate,
};
use giwri_store::{ContentStore, DurableRecordRegistry, LocalObjectStore, RecordRegistry};
use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;

pub(super) type Substitute = Box<
    dyn Fn(
        &ActivationPlan,
        &ContentStore<LocalObjectStore>,
        &DurableRecordRegistry,
    ) -> Option<ActivationOutcome>,
>;

thread_local! {
    /// The launch answer this thread's run gives instead of executing.
    static SUBSTITUTE: RefCell<Option<Substitute>> = const { RefCell::new(None) };
}

/// The substitution this thread's test answers `plan`'s launch with, if any.
pub(super) fn substituted(
    plan: &ActivationPlan,
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
) -> Option<ActivationOutcome> {
    SUBSTITUTE.with(|hook| {
        hook.borrow()
            .as_ref()
            .and_then(|hook| hook(plan, content, registry))
    })
}

/// Clears the hook however the test ends.
pub(super) struct Hooked;

impl Hooked {
    pub(super) fn with(hook: Substitute) -> Self {
        SUBSTITUTE.with(|slot| *slot.borrow_mut() = Some(hook));
        Self
    }
}

impl Drop for Hooked {
    fn drop(&mut self) {
        SUBSTITUTE.with(|slot| *slot.borrow_mut() = None);
    }
}

/// Two identical exact Summons classified by their exit; `second` runs once
/// `first` fails, and a consumer of each reads its report and disposition.
const REUSED: &str = concat!(
    "\n",
    giwri_grammar::schema_line!(),
    r#"[ritual]
name = "reused"
entries = ["first"]
default-runtime = "local"
[ritual.runtime.local]
[ritual.summon.first]
command = ["sh", "-c", "printf found > out/report; exit 1"]
reuse = "exact"
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.fail = { exit = 1 }
outcomes.pass = { exit = 0 }
[ritual.summon.second]
command = ["sh", "-c", "printf found > out/report; exit 1"]
reuse = "exact"
when = { producer = "first", outcome = "fail" }
binding = [{ kind = "create", path = "/out/" }]
slots.report = { path = "/out/report", kind = "file" }
outcomes.fail = { exit = 1 }
outcomes.pass = { exit = 0 }
[ritual.summon.fresh]
command = ["sh", "-c", "test \"$(cat in/report)\" = found && grep -q fail in/d.json && ! grep -q pass in/d.json"]
when = { producer = "first", outcome = "fail" }
input = [
  { from = "first.report", target = "/in/report", access = "read" },
  { from = "first.disposition", target = "/in/d.json", access = "read" },
]
[ritual.summon.reused]
command = ["sh", "-c", "test \"$(cat in/report)\" = found && grep -q fail in/d.json && ! grep -q pass in/d.json"]
when = { producer = "second", outcome = "fail" }
input = [
  { from = "second.report", target = "/in/report", access = "read" },
  { from = "second.disposition", target = "/in/d.json", access = "read" },
]
"#
);

/// Every recorded body of one family, decoded.
fn recorded<T>(root: &Path, kind: RecordKind, decode: impl Fn(&[u8]) -> T) -> Vec<T> {
    let objects = LocalObjectStore::open_existing(root).unwrap().unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root, content.clone()).unwrap();
    registry
        .enumerate(Some(kind))
        .unwrap()
        .into_iter()
        .map(|entry| decode(&content.load(&entry.digest()).unwrap()))
        .collect()
}

/// Answer `second`'s launch with `first`'s classified resolution, recorded
/// as the executor records a hit: `first` was classified with `evidence`,
/// and the substitution lends it.
fn substitute_second_from_first(
    plan: &ActivationPlan,
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
    evidence: OutcomeSelectionEvidence,
) -> Option<ActivationOutcome> {
    if plan.summon().as_str() != "second" {
        return None;
    }
    let first = loaded(content, registry, RecordKind::Activation)
        .iter()
        .map(|bytes| ActivationRecord::decode(bytes).unwrap())
        .find(|activation| activation.summon().as_str() == "first")
        .expect("first ran before second");
    Some(substitute(
        plan,
        content,
        registry,
        first.id(),
        Some(evidence),
    ))
}

/// Every recorded body of one family.
pub(super) fn loaded(
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
    kind: RecordKind,
) -> Vec<Vec<u8>> {
    registry
        .enumerate(Some(kind))
        .unwrap()
        .into_iter()
        .map(|entry| content.load(&entry.digest()).unwrap())
        .collect()
}

/// Answer `plan`'s launch with the classified resolution of the Activation
/// `source`, recorded as the executor records a hit.
pub(super) fn substitute(
    plan: &ActivationPlan,
    content: &ContentStore<LocalObjectStore>,
    registry: &DurableRecordRegistry,
    source: RecordId,
    evidence: Option<OutcomeSelectionEvidence>,
) -> ActivationOutcome {
    let (facts, values) = loaded(content, registry, RecordKind::ActivationResolution)
        .iter()
        .map(|bytes| {
            (
                ActivationResolutionFacts::decode(bytes).unwrap(),
                giwri_engine::recorded_slot_values(bytes).unwrap(),
            )
        })
        .find(|(facts, _)| facts.activation().as_uuid() == source.as_uuid())
        .expect("the source resolved");
    assert_eq!(facts.outcome_selection(), evidence);
    let key = ReuseKey::of_recorded(
        &ContentDigest::compute(DigestDomain::ReuseKey, b"the shared contract").to_string(),
    )
    .unwrap();
    let id = RecordId::generate(RecordKind::ReuseDecision);
    let decision = match evidence {
        Some(_) => ReuseDecision::hit_with_outcome_witnesses(
            id,
            plan.activation(),
            Some(key),
            facts.id(),
            1,
        ),
        None => ReuseDecision::new(
            id,
            plan.activation(),
            Some(key),
            ReuseAnswer::Hit {
                source: facts.id(),
                witnesses: 1,
            },
        ),
    }
    .in_continuation(plan.continuation());
    let slots = values
        .iter()
        .map(|(slot, value)| SlotCandidate::new(slot.clone(), plan.slots()[slot].kind, *value))
        .collect();
    let mut resolution = ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        plan.activation(),
        facts.id(),
        slots,
    )
    .in_continuation(plan.continuation());
    if let Some(evidence) = evidence {
        resolution = resolution.with_outcome_set(facts.outcomes().unwrap().clone(), evidence);
    }
    giwri_engine::record_substitution(content, registry, &decision, &resolution).unwrap();
    ActivationOutcome::Substituted {
        decision: Box::new(decision),
        resolution,
    }
}

#[test]
fn an_exact_hit_admits_its_consumers_as_a_fresh_result_would_and_resumes_settled() {
    let project = project();
    let (payload, sound) = {
        let _hooked = Hooked::with(Box::new(|plan, content, registry| {
            substitute_second_from_first(
                plan,
                content,
                registry,
                OutcomeSelectionEvidence::Exit { exit_code: 1 },
            )
        }));
        awaken(project.path(), REUSED).expect("the reused run executes")
    };
    assert!(sound, "{payload:?}");
    for summon in ["first", "second", "fresh", "reused"] {
        assert_eq!(attempted(&payload, summon), ["resolved"], "{summon}");
    }
    let second = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "second")
        .unwrap();
    assert!(!second.attempted, "a substitution runs no process");
    let show = |step| {
        let shown = super::verdict_tests::giwri(project.path(), &["show", "--latest", step]).1;
        String::from_utf8(shown).unwrap()
    };
    // It made no try, and shows the values it was given.
    let slots = |shown: &str| shown[shown.find("\n\nslot ").unwrap()..].to_owned();
    assert!(
        show("first").starts_with("first  resolved (exit 1)  "),
        "{}",
        show("first")
    );
    assert!(
        show("second").starts_with("second  resolved  "),
        "{}",
        show("second")
    );
    assert!(slots(&show("first")).starts_with(&slots(&show("second"))));

    let decisions = recorded(project.path(), RecordKind::ReuseDecision, |bytes| {
        ReuseDecision::decode(bytes).unwrap()
    });
    assert_eq!(decisions.len(), 2, "{decisions:?}");
    assert!(decisions.iter().any(|decision| {
        matches!(decision.answer(), ReuseAnswer::Hit { .. }) && decision.uses_outcome_witnesses()
    }));

    let (resumed, _) = resume(project.path()).expect("the substituted branch is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(leaves(&resumed), leaves(&payload));
}

#[test]
fn an_exact_miss_runs_physically_records_why_and_resumes_settled() {
    let project = project();
    let (payload, sound) = awaken(project.path(), REUSED).expect("the exact run executes");
    assert!(sound, "{payload:?}");
    for summon in ["first", "second", "fresh", "reused"] {
        assert_eq!(attempted(&payload, summon), ["resolved"], "{summon}");
    }
    assert!(payload.visits.iter().all(|visit| visit.attempted));
    let decisions = recorded(project.path(), RecordKind::ReuseDecision, |bytes| {
        ReuseDecision::decode(bytes).unwrap()
    });
    assert_eq!(decisions.len(), 2, "one decision per exact Activation");
    assert!(decisions.iter().all(|decision| decision.answer()
        == ReuseAnswer::Miss {
            reason: MissReason::WeakRuntimeIdentity
        }));
    let (resumed, _) = resume(project.path()).expect("the missed branch is settled");
    assert_eq!(leaves(&resumed), leaves(&payload));
}

/// [`REUSED`] with value-selected gates: each writes a `fail` verdict and
/// exits 0.
fn value_reused() -> String {
    let verdict = r#"printf '{\"pass\":false}' > out/verdict.json"#;
    REUSED
        .replace(
            "printf found > out/report; exit 1",
            &format!("printf found > out/report; {verdict}"),
        )
        .replace(
            "slots.report = { path = \"/out/report\", kind = \"file\" }\noutcomes.fail = { exit = 1 }\noutcomes.pass = { exit = 0 }",
            "slots.report = { path = \"/out/report\", kind = \"file\" }\nslots.verdict = { path = \"/out/verdict.json\", kind = \"json\", shape = { type = \"object\", fields = { pass = { type = \"boolean\" } } } }\noutcomes.fail = { value = \"verdict.pass\", eq = false }\noutcomes.pass = { value = \"verdict.pass\", eq = true }",
        )
}

/// A value-gate hit lends its label set with value evidence, admits its
/// consumers as a fresh result would, and resumes settled.
#[test]
fn a_value_gate_hit_admits_its_consumers_as_a_fresh_result_would_and_resumes_settled() {
    let text = value_reused();
    assert_eq!(
        text.matches("value = \"verdict.pass\"").count(),
        4,
        "{text}"
    );
    let project = project();
    let (payload, sound) = {
        let _hooked = Hooked::with(Box::new(|plan, content, registry| {
            substitute_second_from_first(plan, content, registry, OutcomeSelectionEvidence::Value)
        }));
        awaken(project.path(), &text).expect("the reused run executes")
    };
    assert!(sound, "{payload:?}");
    for summon in ["first", "second", "fresh", "reused"] {
        assert_eq!(attempted(&payload, summon), ["resolved"], "{summon}");
    }
    let second = payload
        .visits
        .iter()
        .find(|visit| visit.summon == "second")
        .unwrap();
    assert!(!second.attempted, "a substitution runs no process");
    let substituted = recorded(project.path(), RecordKind::ActivationResolution, |bytes| {
        ActivationResolutionFacts::decode(bytes).unwrap()
    });
    assert_eq!(
        substituted
            .iter()
            .filter(|facts| facts.outcome_selection() == Some(OutcomeSelectionEvidence::Value))
            .count(),
        2,
        "first's own resolution and second's substitution: {substituted:?}"
    );

    let (resumed, _) = resume(project.path()).expect("the substituted branch is settled");
    assert!(resumed.resume.as_ref().unwrap().no_work);
    assert_eq!(leaves(&resumed), leaves(&payload));
}
