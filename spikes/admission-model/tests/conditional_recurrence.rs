//! Adversarial reference graphs for outcome-set driven pull admission.
//! Every test checks occurrence-qualified dataflow, not scheduler wall-clock
//! order. The source definitions are in src/specimens.rs and
//! CONDITIONAL-EDGE-CASES.md; no TOML parser or CAS bytes exist in the spike.
mod common;

use admission_model::checker::check;
use admission_model::config::Config;
use admission_model::engine::{Engine, Ev, GuardProof, St, Val, FS, SITE_FAILED};
use admission_model::model::Model;
use admission_model::ritual::Disp;
use admission_model::specimens as s;

fn model(r: &admission_model::ritual::Ritual) -> Model {
    Model::compile(r, &Config::rev8_3_refined())
}

/// A fact is identified by the logical node and exact loop visit. No
/// timestamp, completion order or "nearest CAS digest" participates.
fn facts(e: &Engine<'_>, s: &St, node: &str, visit: &str) -> Vec<u32> {
    s.facts
        .keys()
        .copied()
        .filter(|&f| {
            e.m.nodes[e.it.key(f).node].name == node
                && (visit.is_empty() || e.render_scope(e.it.key(f).scope) == visit)
        })
        .collect()
}

fn one(e: &Engine<'_>, s: &St, node: &str, visit: &str) -> u32 {
    let v = facts(e, s, node, visit);
    assert_eq!(v.len(), 1, "{node} in {visit}: expected one, found {v:?}");
    v[0]
}

fn settle(e: &mut Engine<'_>, s: &mut St, node: &str, visit: &str, result: u8) -> u32 {
    let f = one(e, s, node, visit);
    assert!(
        matches!(s.facts[&f], FS::Pending(_)),
        "{node} already settled"
    );
    s.facts.insert(f, FS::Pending(result));
    *s = e.apply_raw(s, Ev::Settle(f));
    f
}

fn boot<'a>(model: &'a Model) -> (Engine<'a>, St) {
    let mut e = Engine::new(model, &[]);
    let mut s = St::default();
    e.step(&mut s);
    (e, s)
}

#[test]
fn disposition_is_single_and_simultaneous_labels_do_not_imply_extra_activations() {
    let m = model(&s::conditional_three_way_fanin(1));
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    // All three authored labels in one successful classifier result.
    let classify = settle(&mut e, &mut state, "classify", "round#1", 7);
    let chosen = e.spec(classify, &state.facts[&classify]).unwrap();
    assert_eq!(chosen.disp, Disp::Resolved);
    for name in ["auth_changed", "api_changed", "docs_changed"] {
        assert!(chosen.has_outcome(name));
    }
    for branch in ["security", "api_review", "docs_review"] {
        assert_eq!(facts(&e, &state, branch, "round#1").len(), 1);
    }
    assert!(facts(&e, &state, "join", "round#1").is_empty());
}

#[test]
fn three_visits_selected_excluded_selected_failure_never_reuses_stale_current_report() {
    let ritual = s::conditional_recurrence_security();
    let m = model(&ritual);
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    let class1 = settle(&mut e, &mut state, "classify", "round#1", 0);
    let sec1 = settle(&mut e, &mut state, "security", "round#1", 0);
    let join1 = one(&e, &state, "join", "round#1");
    assert_eq!(state.acts[&join1].inputs[1], Val::Fact(sec1));
    assert_eq!(
        state.acts[&join1].guards[1],
        Some(GuardProof {
            classifier: class1,
            selected: true
        })
    );
    settle(&mut e, &mut state, "join", "round#1", 0);
    let history1 = one(&e, &state, "history", "round#1");
    assert_eq!(state.acts[&history1].inputs[1], Val::Fact(sec1));
    settle(&mut e, &mut state, "decide", "round#1", 0); // again

    settle(&mut e, &mut state, "round", "round#2", 0);
    let class2 = settle(&mut e, &mut state, "classify", "round#2", 1); // none
    assert!(facts(&e, &state, "security", "round#2").is_empty());
    let join2 = one(&e, &state, "join", "round#2");
    assert_eq!(state.acts[&join2].inputs[1], Val::Absent);
    assert_eq!(
        state.acts[&join2].guards[1],
        Some(GuardProof {
            classifier: class2,
            selected: false
        })
    );
    // This is authoritative negative eligibility, not a skipped Activation.
    assert!(facts(&e, &state, "security", "round#2").is_empty());
    settle(&mut e, &mut state, "join", "round#2", 0);
    let historical = one(&e, &state, "history", "round#2");
    assert_eq!(
        state.acts[&historical].inputs[1],
        Val::Fact(sec1),
        "a separately declared historical causal-latest read may look back"
    );
    settle(&mut e, &mut state, "decide", "round#2", 0); // again

    settle(&mut e, &mut state, "round", "round#3", 0);
    let class3 = settle(&mut e, &mut state, "classify", "round#3", 0);
    let sec3 = one(&e, &state, "security", "round#3");
    assert!(
        facts(&e, &state, "join", "round#3").is_empty(),
        "selected branch still running, not decided absent"
    );
    settle(&mut e, &mut state, "security", "round#3", 1); // execution_failed
    assert!(matches!(state.facts[&sec3], FS::Settled(1)));
    assert_eq!(
        e.spec(sec3, &state.facts[&sec3]).unwrap().disp,
        Disp::ExecutionFailed
    );
    assert!(
        facts(&e, &state, "join", "round#3").is_empty(),
        "the current selected failure must never fall back to sec1"
    );
    assert!(facts(&e, &state, "decide", "round#3").is_empty());
    assert!(state.acts[&join2].guards[1].as_ref().unwrap().classifier != class3);
    // A scheduler fixpoint after recovery must not create spurious work.
    let mut resumed = state.clone();
    e.step(&mut resumed);
    assert_eq!(resumed, state);
}

#[test]
fn all_eight_subsets_have_exact_selected_mandatory_inputs() {
    let m = model(&s::conditional_three_way_fanin(1));
    for mask in 0u8..8 {
        let (mut e, mut state) = boot(&m);
        settle(&mut e, &mut state, "round", "round#1", 0);
        let classifier = settle(&mut e, &mut state, "classify", "round#1", mask);
        let nodes = ["security", "api_review", "docs_review"];
        for (i, &node) in nodes.iter().enumerate() {
            let selected = mask & (1 << i) != 0;
            assert_eq!(
                facts(&e, &state, node, "round#1").len(),
                usize::from(selected)
            );
            if selected {
                assert!(facts(&e, &state, "join", "round#1").is_empty());
                settle(&mut e, &mut state, node, "round#1", 0);
            }
        }
        let join = one(&e, &state, "join", "round#1");
        assert_eq!(state.acts[&join].inputs.len(), 4);
        for (i, &node) in nodes.iter().enumerate() {
            let selected = mask & (1 << i) != 0;
            let guard = state.acts[&join].guards[i + 1]
                .as_ref()
                .expect("pinned eligibility proof");
            assert_eq!(guard.classifier, classifier);
            assert_eq!(guard.selected, selected);
            match &state.acts[&join].inputs[i + 1] {
                Val::Fact(f) if selected => assert_eq!(*f, one(&e, &state, node, "round#1")),
                Val::Absent if !selected => {}
                other => panic!("mask {mask}, {node}: incorrect value {other:?}"),
            }
        }
        assert!(state.viol.is_empty(), "mask {mask}: {:?}", state.viol);
    }
}

#[test]
fn changing_subsets_per_round_requires_this_rounds_reports() {
    let m = model(&s::conditional_three_way_fanin(2));
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    settle(&mut e, &mut state, "classify", "round#1", 5); // auth + docs
    let sec1 = settle(&mut e, &mut state, "security", "round#1", 0);
    settle(&mut e, &mut state, "docs_review", "round#1", 0);
    let join1 = settle(&mut e, &mut state, "join", "round#1", 0);
    assert_eq!(state.acts[&join1].inputs[1], Val::Fact(sec1));
    settle(&mut e, &mut state, "decide", "round#1", 0);
    settle(&mut e, &mut state, "round", "round#2", 0);
    settle(&mut e, &mut state, "classify", "round#2", 2); // api alone
    assert!(facts(&e, &state, "join", "round#2").is_empty());
    assert!(facts(&e, &state, "security", "round#2").is_empty());
    let api2 = settle(&mut e, &mut state, "api_review", "round#2", 0);
    let join2 = one(&e, &state, "join", "round#2");
    assert_eq!(state.acts[&join2].inputs[1], Val::Absent);
    assert_eq!(state.acts[&join2].inputs[2], Val::Fact(api2));
    assert_eq!(state.acts[&join2].inputs[3], Val::Absent);
}

#[test]
fn failure_of_classifier_is_not_authoritative_empty_selection() {
    let m = model(&s::conditional_failed_classifier());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    settle(&mut e, &mut state, "classify", "round#1", 8); // eighth index is execution_failed
    assert!(facts(&e, &state, "join", "round#1").is_empty());
    for node in ["security", "api_review", "docs_review"] {
        assert!(facts(&e, &state, node, "round#1").is_empty());
    }
    assert!(state.viol.is_empty(), "{:?}", state.viol);
}

#[test]
fn inner_loop_eligibility_resets_when_outer_visit_changes() {
    let m = model(&s::conditional_nested_recurrence());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "outer", "outer#1", 0);
    settle(&mut e, &mut state, "inner", "outer#1/inner#1", 0);
    settle(&mut e, &mut state, "classify", "outer#1/inner#1", 0);
    let sec1 = settle(&mut e, &mut state, "security", "outer#1/inner#1", 0);
    let join1 = one(&e, &state, "join", "outer#1/inner#1");
    assert_eq!(state.acts[&join1].inputs[1], Val::Fact(sec1));
    settle(&mut e, &mut state, "join", "outer#1/inner#1", 0);
    settle(&mut e, &mut state, "inner_decide", "outer#1/inner#1", 0); // next

    settle(&mut e, &mut state, "inner", "outer#1/inner#2", 0);
    settle(&mut e, &mut state, "classify", "outer#1/inner#2", 1); // no auth
    let join2 = one(&e, &state, "join", "outer#1/inner#2");
    assert_eq!(state.acts[&join2].inputs[1], Val::Absent);
    settle(&mut e, &mut state, "join", "outer#1/inner#2", 0);
    settle(&mut e, &mut state, "inner_decide", "outer#1/inner#2", 1); // exit
    settle(&mut e, &mut state, "outer_decide", "outer#1", 0); // more

    settle(&mut e, &mut state, "outer", "outer#2", 0);
    settle(&mut e, &mut state, "inner", "outer#2/inner#1", 0);
    let classifier = settle(&mut e, &mut state, "classify", "outer#2/inner#1", 1);
    assert!(facts(&e, &state, "security", "outer#2/inner#1").is_empty());
    let join = one(&e, &state, "join", "outer#2/inner#1");
    assert_eq!(state.acts[&join].inputs[1], Val::Absent);
    assert_eq!(
        state.acts[&join].guards[1],
        Some(GuardProof {
            classifier,
            selected: false,
        })
    );
    assert_ne!(state.acts[&join1].guards[1], state.acts[&join].guards[1]);
}

/// Two labels from one completed classifier may both be true, but a single
/// downstream consumer with an OR is still admitted once, with one anchor.
#[test]
fn overlapping_same_classifier_outcomes_do_not_double_admit_one_consumer() {
    use admission_model::ritual::{any, outcome, Ritual};
    let mut r = Ritual::new("atomic-outcome-any");
    r.summon("classify")
        .input("project.capture")
        .out_set(&["auth_changed", "api_changed"], &["flags"]);
    r.summon("deep_review")
        .when(any(vec![
            outcome("classify", "auth_changed"),
            outcome("classify", "api_changed"),
        ]))
        .input("classify.flags")
        .ok(&["report"]);
    let m = model(&r);
    assert_eq!(
        m.alts[m.id("deep_review")].len(),
        1,
        "same-fact outcome OR must be one atomic alternative"
    );
    let (mut e, mut state) = boot(&m);
    let classifier = settle(&mut e, &mut state, "classify", "", 0);
    assert_eq!(facts(&e, &state, "deep_review", "").len(), 1);
    let review = one(&e, &state, "deep_review", "");
    assert_eq!(state.acts[&review].inputs[0], Val::Fact(classifier));
    assert!(state.viol.is_empty(), "{:?}", state.viol);
}

#[test]
fn static_guardrails_accept_conditional_current_visit_graphs() {
    for ritual in [
        s::conditional_recurrence_security(),
        s::conditional_three_way_fanin(1),
        s::conditional_three_way_fanin(2),
        s::conditional_nested_recurrence(),
        s::conditional_independent_classifiers(),
    ] {
        let m = model(&ritual);
        let report = check(&m);
        assert!(
            report.accepted(),
            "{} rejected by reference checker: {:?}",
            ritual.name,
            report.refusals,
        );
    }
}

fn independent_join(reverse: bool) -> Vec<(bool, String, String)> {
    let m = model(&s::conditional_independent_classifiers());
    let (mut e, mut state) = boot(&m);
    let order = if reverse {
        ["docs_classify", "auth_classify"]
    } else {
        ["auth_classify", "docs_classify"]
    };
    settle(&mut e, &mut state, order[0], "", 0); // selected
    assert!(
        facts(&e, &state, "join", "").is_empty(),
        "join must not run after only the first classifier has settled"
    );
    settle(&mut e, &mut state, order[1], "", 0);
    let branch_order = if reverse {
        ["docs", "security"]
    } else {
        ["security", "docs"]
    };
    settle(&mut e, &mut state, branch_order[0], "", 0);
    assert!(
        facts(&e, &state, "join", "").is_empty(),
        "join must not run after only one selected branch completes"
    );
    settle(&mut e, &mut state, branch_order[1], "", 0);
    let join = one(&e, &state, "join", "");
    assert_eq!(state.acts[&join].inputs.len(), 2);
    assert!(state.viol.is_empty(), "{:?}", state.viol);
    state.acts[&join]
        .guards
        .iter()
        .zip(&state.acts[&join].inputs)
        .map(|(guard, value)| {
            let proof = guard.as_ref().expect("completed classifier proof");
            let selected = proof.selected;
            let classifier = e.describe(proof.classifier);
            let source = match value {
                Val::Fact(f) => e.describe(*f),
                v => format!("{v:?}"),
            };
            (selected, classifier, source)
        })
        .collect()
}

#[test]
fn independent_classifier_and_branch_completion_orders_commute() {
    let first = independent_join(false);
    let second = independent_join(true);
    assert_eq!(
        first, second,
        "the same immutable classifier facts and selected outputs must produce the same join"
    );
    assert!(first.iter().all(|(selected, _, _)| *selected));
}

#[test]
fn independent_classifier_can_prove_one_branch_excluded() {
    let m = model(&s::conditional_independent_classifiers());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "auth_classify", "", 1); // auth absent
    settle(&mut e, &mut state, "docs_classify", "", 0); // docs selected
    assert!(facts(&e, &state, "security", "").is_empty());
    assert!(facts(&e, &state, "join", "").is_empty());
    let docs = settle(&mut e, &mut state, "docs", "", 0);
    let join = one(&e, &state, "join", "");
    assert_eq!(state.acts[&join].inputs, vec![Val::Absent, Val::Fact(docs)]);
    assert!(!state.acts[&join].guards[0].as_ref().unwrap().selected);
    assert!(state.acts[&join].guards[1].as_ref().unwrap().selected);
}

#[test]
fn conditional_static_and_mapped_gather_form_exact_selected_population() {
    let m = model(&s::conditional_mixed_gather());
    for (labels, mapped_count) in [(0u8, 0u8), (1, 0), (1, 2), (2, 0), (3, 0), (3, 2)] {
        let (mut e, mut state) = boot(&m);
        let classifier = settle(&mut e, &mut state, "classify", "", labels);
        let map_selected = labels & 1 != 0;
        let static_selected = labels & 2 != 0;
        let mut gathered = None;
        if map_selected {
            settle(&mut e, &mut state, "prepare_collection", "", 0);
            settle(&mut e, &mut state, "tasks", "", mapped_count);
            assert_eq!(
                facts(&e, &state, "task", "").len(),
                usize::from(mapped_count)
            );
            for f in facts(&e, &state, "task", "") {
                assert!(matches!(state.facts[&f], FS::Pending(_)));
                state.facts.insert(f, FS::Pending(0));
                state = e.apply_raw(&state, Ev::Settle(f));
            }
            gathered = Some(one(&e, &state, "collected", ""));
        } else {
            assert!(facts(&e, &state, "tasks", "").is_empty());
            assert!(facts(&e, &state, "collected", "").is_empty());
        }
        let static_result =
            static_selected.then(|| settle(&mut e, &mut state, "static_review", "", 0));
        let join = one(&e, &state, "join", "");
        let act = &state.acts[&join];
        assert_eq!(act.inputs.len(), 3);
        assert_eq!(
            act.guards[1],
            Some(GuardProof {
                classifier,
                selected: map_selected
            })
        );
        assert_eq!(
            act.guards[2],
            Some(GuardProof {
                classifier,
                selected: static_selected
            })
        );
        assert_eq!(
            act.inputs[1],
            gathered.map_or(Val::Absent, Val::Fact),
            "mapping population must be closed before join, including zero-cardinality"
        );
        assert_eq!(act.inputs[2], static_result.map_or(Val::Absent, Val::Fact));
        assert!(
            state.viol.is_empty(),
            "labels {labels}, n {mapped_count}: {:?}",
            state.viol
        );
    }
}

#[test]
fn selected_gather_cannot_be_replaced_while_members_are_pending() {
    let m = model(&s::conditional_mixed_gather());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "classify", "", 1); // map only
    settle(&mut e, &mut state, "prepare_collection", "", 0);
    settle(&mut e, &mut state, "tasks", "", 2);
    assert_eq!(facts(&e, &state, "task", "").len(), 2);
    assert!(facts(&e, &state, "collected", "").is_empty());
    assert!(facts(&e, &state, "join", "").is_empty());
}

#[test]
fn mixed_conditional_population_is_statically_valid() {
    let m = model(&s::conditional_mixed_gather());
    let r = check(&m);
    assert!(
        r.accepted(),
        "conditional mixed Gather graph rejected: {:?}",
        r.refusals
    );
}

#[test]
fn negative_eligibility_proof_survives_restart_and_rejects_forgery() {
    let m = model(&s::conditional_recurrence_security());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    let class1 = settle(&mut e, &mut state, "classify", "round#1", 0);
    let sec1 = settle(&mut e, &mut state, "security", "round#1", 0);
    settle(&mut e, &mut state, "join", "round#1", 0);
    settle(&mut e, &mut state, "decide", "round#1", 0);
    settle(&mut e, &mut state, "round", "round#2", 0);
    let class2 = settle(&mut e, &mut state, "classify", "round#2", 1); // excluded
    let join2 = one(&e, &state, "join", "round#2");
    assert_eq!(state.acts[&join2].inputs[1], Val::Absent);
    assert!(e.verify_guard_proofs(&state).is_empty());

    // An idempotent replay preserves the proof without a skipped Activation.
    let mut recovered = state.clone();
    e.step(&mut recovered);
    assert_eq!(recovered, state);
    assert!(e.verify_guard_proofs(&recovered).is_empty());

    let mut wrong_label = recovered.clone();
    wrong_label.acts.get_mut(&join2).unwrap().guards[1]
        .as_mut()
        .unwrap()
        .selected = true;
    assert!(
        !e.verify_guard_proofs(&wrong_label).is_empty(),
        "forged positive membership must be refused"
    );

    let mut wrong_visit = recovered.clone();
    wrong_visit.acts.get_mut(&join2).unwrap().guards[1]
        .as_mut()
        .unwrap()
        .classifier = class1;
    assert!(
        !e.verify_guard_proofs(&wrong_visit).is_empty(),
        "previous-visit classifier proof cannot authorize current absence"
    );

    let mut stale_value = recovered.clone();
    stale_value.acts.get_mut(&join2).unwrap().inputs[1] = Val::Fact(sec1);
    assert!(
        !e.verify_guard_proofs(&stale_value).is_empty(),
        "previous successful security report is not a current selected value"
    );

    let mut absent_basis = recovered.clone();
    absent_basis.facts.remove(&class2);
    assert!(
        !e.verify_guard_proofs(&absent_basis).is_empty(),
        "absence of classifier record is not a negative classification"
    );

    let mut changed_basis = recovered.clone();
    changed_basis.facts.insert(class2, FS::Settled(0)); // now selected
    assert!(
        !e.verify_guard_proofs(&changed_basis).is_empty(),
        "altering authoritative classifier meaning invalidates the pinned proof"
    );
}

#[test]
fn mixed_conditional_gather_cannot_leak_from_previous_round() {
    let m = model(&s::conditional_mixed_gather_recurrence());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    settle(&mut e, &mut state, "classify", "round#1", 3); // map + static
    settle(&mut e, &mut state, "prepare_collection", "round#1", 0);
    settle(&mut e, &mut state, "tasks", "round#1", 0); // empty but closed
    let gather1 = one(&e, &state, "collected", "round#1");
    let static1 = settle(&mut e, &mut state, "static_review", "round#1", 0);
    let join1 = one(&e, &state, "join", "round#1");
    assert_eq!(state.acts[&join1].inputs[1], Val::Fact(gather1));
    assert_eq!(state.acts[&join1].inputs[2], Val::Fact(static1));
    settle(&mut e, &mut state, "join", "round#1", 0);
    settle(&mut e, &mut state, "decide", "round#1", 0); // again

    settle(&mut e, &mut state, "round", "round#2", 0);
    let classifier2 = settle(&mut e, &mut state, "classify", "round#2", 0); // none
    assert!(facts(&e, &state, "tasks", "round#2").is_empty());
    assert!(facts(&e, &state, "collected", "round#2").is_empty());
    assert!(facts(&e, &state, "static_review", "round#2").is_empty());
    let join2 = one(&e, &state, "join", "round#2");
    assert_eq!(state.acts[&join2].inputs[1], Val::Absent);
    assert_eq!(state.acts[&join2].inputs[2], Val::Absent);
    assert_eq!(
        state.acts[&join2].guards[1],
        Some(GuardProof {
            classifier: classifier2,
            selected: false,
        })
    );
    assert!(e.verify_guard_proofs(&state).is_empty());
}

#[test]
fn mixed_gather_recurrence_is_statically_admissible() {
    let m = model(&s::conditional_mixed_gather_recurrence());
    let r = check(&m);
    assert!(
        r.accepted(),
        "mixed Gather recurrence rejected: {:?}",
        r.refusals
    );
}

#[test]
fn mapped_failure_remains_a_member_of_selected_gather_population() {
    let m = model(&s::conditional_mixed_gather());
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "classify", "", 1); // selected map
    settle(&mut e, &mut state, "prepare_collection", "", 0);
    settle(&mut e, &mut state, "tasks", "", 2);
    let members = facts(&e, &state, "task", "");
    assert_eq!(members.len(), 2);
    state.facts.insert(members[0], FS::Pending(1)); // execution failure
    state = e.apply_raw(&state, Ev::Settle(members[0]));
    assert!(facts(&e, &state, "collected", "").is_empty());
    state.facts.insert(members[1], FS::Pending(0));
    state = e.apply_raw(&state, Ev::Settle(members[1]));
    let population = one(&e, &state, "collected", "");
    let join = one(&e, &state, "join", "");
    assert_eq!(state.acts[&join].inputs[1], Val::Fact(population));
    assert_eq!(
        e.spec(members[0], &state.facts[&members[0]]).unwrap().disp,
        Disp::ExecutionFailed
    );
    // A Gather that declares *no count outcome predicate* records the
    // terminal population, including failures. The consuming Summon can
    // inspect it; it is not a claim that all mapped members succeeded.
    assert!(state.viol.is_empty(), "{:?}", state.viol);
}

/// The scope a node is placed in, by its loop entry's name.
fn scope_of(m: &Model, node: &str) -> Option<String> {
    m.scope[m.id(node)].map(|l| m.nodes[m.loops[l].entry].name.clone())
}

#[test]
fn a_guarded_slot_does_not_lift_its_reader_out_of_the_loop() {
    let m = model(&s::guarded_gate_slot());
    assert!(check(&m).accepted(), "{:?}", check(&m).refusals);
    assert_eq!(scope_of(&m, "report"), Some("round".to_owned()));
    // The reader runs in every visit: absent on `again`, selected on `done`.
    let (mut e, mut state) = boot(&m);
    settle(&mut e, &mut state, "round", "round#1", 0);
    let again = settle(&mut e, &mut state, "decide", "round#1", 0);
    let first = one(&e, &state, "report", "round#1");
    assert_eq!(state.acts[&first].inputs[1], Val::Absent);
    assert_eq!(
        state.acts[&first].guards[1],
        Some(GuardProof {
            classifier: again,
            selected: false
        })
    );
    settle(&mut e, &mut state, "round", "round#2", 0);
    let done = settle(&mut e, &mut state, "decide", "round#2", 1);
    let second = one(&e, &state, "report", "round#2");
    assert_eq!(state.acts[&second].inputs[1], Val::Fact(done));
    assert!(state.viol.is_empty(), "{:?}", state.viol);
}

#[test]
fn a_guarded_source_outside_the_readers_scope_is_refused() {
    let report = check(&model(&s::guarded_source_outside_scope()));
    assert!(
        report.has("UnsupportedGuardedInput"),
        "{:?}",
        report.refusals
    );
}

#[test]
fn a_guard_classified_by_a_group_member_is_refused() {
    let report = check(&model(&s::guarded_by_member()));
    assert!(
        report.has("PredicateNamesCohortMember"),
        "{:?}",
        report.refusals
    );
}

#[test]
fn a_guarded_read_of_the_readers_own_slot_is_refused() {
    let report = check(&model(&s::guarded_self_read()));
    assert!(report.has("GuardedSelfRead"), "{:?}", report.refusals);
    assert!(
        !report.has("NonOptionalBackEdgeInput"),
        "{:?}",
        report.refusals
    );
}

#[test]
fn a_site_that_fails_admits_its_handlers_and_nothing_behind_its_population() {
    let m = model(&s::failed_expansion_handled());
    let report = check(&m);
    assert!(report.refusals.is_empty(), "{:?}", report.refusals);

    let ran = |site: u8| {
        let (mut e, mut state) = boot(&m);
        settle(&mut e, &mut state, "split", "", 0);
        let parts = one(&e, &state, "parts", "");
        state.facts.insert(parts, FS::Settled(site));
        e.step(&mut state);
        while let Some(member) = facts(&e, &state, "part", "")
            .into_iter()
            .find(|f| matches!(state.facts[f], FS::Pending(_)))
        {
            state.facts.insert(member, FS::Pending(0));
            state = e.apply_raw(&state, Ev::Settle(member));
        }
        ["part", "collected", "fold", "give_up", "repair", "report"]
            .map(|node| facts(&e, &state, node, "").len())
    };
    assert_eq!(ran(0), [0, 1, 1, 0, 0, 1], "an empty population");
    assert_eq!(ran(2), [2, 1, 1, 0, 0, 1], "two members");
    assert_eq!(ran(SITE_FAILED), [0, 0, 0, 1, 0, 1], "another detail");
    assert_eq!(ran(SITE_FAILED + 1), [0, 0, 0, 1, 1, 1], "the named detail");
}
