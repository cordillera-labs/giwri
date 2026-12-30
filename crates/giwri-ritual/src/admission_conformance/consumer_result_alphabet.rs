use giwri_domain::{DetailCode, Disposition};
use giwri_grammar::{ConsumerRitual, Name};
use giwri_ritual::{
    AdmissionCondition, ConsumerRefusalCode, NodeResult, ResultAlphabetError, ResultAlphabets,
    ValidatedConsumerRitual, derive_result_alphabets, result_tests,
};
use std::collections::{BTreeMap, BTreeSet};

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn names(values: &[&str]) -> BTreeSet<Name> {
    values.iter().map(|value| name(value)).collect()
}

fn ritual(text: &str) -> ConsumerRitual {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

/// A Ritual of one command Summon `worker`, and readers naming what they test.
fn worker(body: &str, tests: &[&str]) -> ConsumerRitual {
    use std::fmt::Write as _;
    let mut text = format!(
        "name='t'\nentries=['worker']\ndefault-runtime='r'\n[runtime.r]\n[summon.worker]\ncommand=['worker']\n{body}\n"
    );
    for (index, test) in tests.iter().enumerate() {
        writeln!(
            text,
            "[summon.reader{index}]\ncommand=['reader']\nwhen={{{test}}}"
        )
        .unwrap();
    }
    ritual(&text)
}

fn alphabets(ritual: &ConsumerRitual) -> ResultAlphabets {
    derive_result_alphabets(ritual).unwrap()
}

fn derived(ritual: &ConsumerRitual, node: &str) -> Vec<NodeResult> {
    alphabets(ritual).derived[&name(node)].clone()
}

fn labelled<'a>(results: &'a [NodeResult], label: &str) -> &'a NodeResult {
    results
        .iter()
        .find(|result| result.labels.contains(&name(label)))
        .unwrap()
}

/// Dispositions of every result carrying no authored label.
fn failures(results: &[NodeResult]) -> BTreeSet<Disposition> {
    results
        .iter()
        .map(|result| result.disposition)
        .filter(|disposition| *disposition != Disposition::Resolved)
        .collect()
}

const GATED: &str = "slots.shared={kind='file',path='/out/shared'}\nslots.approval={kind='file',path='/out/approval'}\nslots.audit={kind='file',path='/out/audit'}\n";

#[test]
fn exit_gate_compiles_claimed_nonzero_and_outcome_specific_slots() {
    let with_slot = worker(
        &format!(
            "{GATED}outcomes.approved={{exit=7,slots=['approval']}}\noutcomes.denied={{exit=0,slots=['audit']}}"
        ),
        &["producer='worker',disposition='execution_failed',detail={code='unclaimed_exit'}"],
    );
    let alphabet = derived(&with_slot, "worker");
    let claimed_nonzero = labelled(&alphabet, "approved");
    assert_eq!(claimed_nonzero.disposition, Disposition::Resolved);
    assert_eq!(claimed_nonzero.slots, names(&["approval", "shared"]));
    let denied = labelled(&alphabet, "denied");
    assert_eq!(denied.disposition, Disposition::Resolved);
    assert_eq!(denied.slots, names(&["audit", "shared"]));
    // The one declared test is the unclaimed exit's detail.
    let unclaimed = alphabet
        .iter()
        .find(|result| result.tests == BTreeSet::from([0]))
        .unwrap();
    assert_eq!(unclaimed.disposition, Disposition::ExecutionFailed);
    assert!(unclaimed.labels.is_empty());
    assert!(unclaimed.slots.is_empty());
}

#[test]
fn exact_resolved_exit_subset_preserves_claimed_codes_and_slot_sets() {
    let codes = [0, 3, 7];
    let tests = codes.map(|code| {
        format!(
            "producer='worker',disposition='resolved',attempt={{kind='exited',exit_code={code}}}"
        )
    });
    let ritual = worker(
        &format!(
            "{GATED}outcomes.approved={{exit=7,slots=['approval']}}\noutcomes.denied={{exit=[0,3],slots=['audit']}}"
        ),
        &tests.each_ref().map(String::as_str),
    );
    let alphabets = alphabets(&ritual);
    let declared = &alphabets.tests[&name("worker")];
    let code_of = |test: usize| {
        codes.into_iter().find(|code| {
            matches!(&declared[test], AdmissionCondition::Disposition { attempt, .. }
                if attempt == &Some(giwri_grammar::AttemptTest::Exited(*code)))
        })
    };
    let mut resolved: BTreeMap<_, BTreeSet<i32>> = BTreeMap::new();
    for result in &alphabets.derived[&name("worker")] {
        if result.disposition == Disposition::Resolved {
            resolved
                .entry((result.labels.clone(), result.slots.clone()))
                .or_default()
                .extend(result.tests.iter().map(|test| code_of(*test).unwrap()));
        }
    }
    assert_eq!(
        resolved,
        BTreeMap::from([
            (
                (names(&["approved"]), names(&["approval", "shared"])),
                BTreeSet::from([7])
            ),
            (
                (names(&["denied"]), names(&["audit", "shared"])),
                BTreeSet::from([0, 3])
            ),
        ])
    );
}

const SLOTLESS: &str = "outcomes.ok={exit=0}\noutcomes.retry={exit=75}";

#[test]
fn derived_disposition_abstraction_adds_only_applicable_static_failures() {
    let slotless = worker(SLOTLESS, &[]);
    assert_eq!(
        failures(&derived(&slotless, "worker")),
        BTreeSet::from([Disposition::ExecutionFailed])
    );

    let with_slot = worker(
        &format!(
            "input=[{{from='up.a',target='/in/tree',access='read'}},{{from='up.b',target='/in/file',access='read'}}]\nslots.output={{kind='file',path='/out/output'}}\n{SLOTLESS}"
        ),
        &[],
    );
    let results = derived(&with_slot, "worker");
    assert_eq!(
        failures(&results),
        BTreeSet::from([Disposition::ExecutionFailed, Disposition::ContractFailed])
    );
    assert_eq!(labelled(&results, "ok").slots, names(&["output"]));

    // Each test the staged compiler could not classify now has its own class,
    // beside one that fails it.
    for (body, test) in [
        (
            SLOTLESS,
            "producer='worker',disposition='execution_failed',detail={code='nonzero_exit'}",
        ),
        (
            SLOTLESS,
            "producer='worker',disposition='execution_failed',attempt={kind='timed_out'}",
        ),
        (
            "slots.verdict={kind='json',path='/out/v',shape={type='boolean'}}",
            "value='worker.verdict',eq=true",
        ),
    ] {
        let results = derived(&worker(body, &[test]), "worker");
        let told_apart = |satisfied: BTreeSet<usize>| {
            results
                .iter()
                .filter(|result| result.tests == satisfied)
                .map(|result| result.disposition)
                .collect::<BTreeSet<_>>()
        };
        let passing = told_apart(BTreeSet::from([0]));
        assert_eq!(passing.len(), 1, "{test}");
        assert!(told_apart(BTreeSet::new()).is_superset(&passing), "{test}");
    }
}

#[test]
fn requirement_scan_finds_nested_detail_again_attempt_and_evidence_reads() {
    let value_ritual = ritual(
        "name='scan'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\nslots.output={kind='json',path='/out/output',shape={type='object',fields={ready={type='boolean'}}}}\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\nwhen={any=[{all=[{producer='worker',disposition='contract_failed',detail={code='slot_missing',slot='output'}},{producer='other',disposition='execution_failed',attempt={kind='timed_out'}}]},{producer='other',outcome='ok'}]}\nagain={any=[{producer='worker',disposition='execution_failed',attempt={kind='exited',exit_code=7}},{value='worker.output.ready',eq=true},{value='worker.disposition',eq='resolved'},{value='worker.state.plan',eq='x'},{value='worker.iteration.number',gt=1}]}\n[summon.reader]\ncommand=['reader']\ninput=[{evidence-from='worker.output',target='/in/evidence',access='read'}]",
    );
    let found = result_tests(&value_ritual);
    let tests = &found[&name("worker")];
    assert_eq!(tests.len(), 3, "{tests:?}");
    assert!(matches!(
        &tests[0],
        AdmissionCondition::Disposition { detail: Some(detail), attempt: None, .. }
            if detail.code == DetailCode::SlotMissing
    ));
    assert!(matches!(
        &tests[1],
        AdmissionCondition::Disposition {
            detail: None,
            attempt: Some(giwri_grammar::AttemptTest::Exited(7)),
            ..
        }
    ));
    assert!(matches!(&tests[2], AdmissionCondition::Value { .. }));
    // Values that are not slots have no class; the Ritual is refused instead.
    assert_eq!(
        ValidatedConsumerRitual::validate(worker(
            SLOTLESS,
            &["value='worker.disposition',eq='resolved'"]
        ))
        .unwrap_err()
        .code(),
        ConsumerRefusalCode::UnsupportedValueTest
    );
}

#[test]
fn requirement_scan_ignores_other_producers_and_refuses_unsupported_sources() {
    let value_ritual = ritual(
        "name='scan'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[summon.reader]\ncommand=['reader']\nwhen={all=[{producer='other',disposition='contract_failed',detail={code='slot_missing',slot='x'}},{producer='other',disposition='execution_failed',attempt={kind='timed_out'}},{value='other.output.ready',eq=true},{value='other.disposition',eq='resolved'},{value='other.state.plan',eq='x'},{value='other.iteration.number',gt=1}]}\ninput=[{evidence-from='other.output',target='/in/evidence',access='read'}]",
    );
    assert_eq!(result_tests(&value_ritual).get(&name("worker")), None);

    // A boundary Summon, which the staged compiler refused, has its own table.
    let boundary = ritual(
        "name='boundary'\nentries=['observe']\n[summon.observe]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}\n[summon.deliver]\npublish={from='observe.snapshot',destination='out'}",
    );
    let observed = derived(&boundary, "observe");
    assert_eq!(observed.len(), 2);
    assert_eq!(
        failures(&observed),
        BTreeSet::from([Disposition::ExecutionFailed])
    );
    assert!(
        observed
            .iter()
            .any(|result| result.slots == names(&["snapshot"]))
    );
    assert_eq!(
        failures(&derived(&boundary, "deliver")),
        BTreeSet::from([Disposition::ExecutionFailed, Disposition::PublishAmbiguous])
    );
    let merging = ritual(
        "name='boundary'\nentries=['observe']\n[summon.observe]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}\n[summon.deliver]\npublish={from='observe.snapshot',destination='.',mode='merge',base='project.capture'}",
    );
    assert_eq!(
        failures(&derived(&merging, "deliver")),
        BTreeSet::from([
            Disposition::ExecutionFailed,
            Disposition::PublishAmbiguous,
            Disposition::PublishConflict
        ]),
        "only a merge can conflict"
    );
}

#[test]
fn requirement_scan_derives_ordinary_context_from_the_complete_ritual() {
    let ordinary = ritual(
        "name='ordinary'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}",
    );
    assert!(result_tests(&ordinary).is_empty());
    let expected = derived(&ordinary, "worker");

    // Grouped members and templates, which the staged compiler refused, settle
    // in the same ways; their group or Gather is a separate node.
    let grouped = ritual(
        "name='grouped'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[group.cohort]\nmembers=['worker']\noutcomes.ok={all='ok'}",
    );
    assert_eq!(derived(&grouped, "worker"), expected);
    let cohort = derived(&grouped, "cohort");
    assert_eq!(labelled(&cohort, "ok").disposition, Disposition::Resolved);
    // A cohort always resolves: with no label when its one outcome fails.
    assert_eq!(failures(&cohort), BTreeSet::new());
    assert!(
        cohort
            .iter()
            .any(|result| result.disposition == Disposition::Resolved && result.labels.is_empty())
    );

    let template = ritual(
        "name='template'\nentries=['source']\n[summon.source]\ncommand=['source']\nslots.items={kind='collection',path='/out/items'}\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'",
    );
    assert_eq!(derived(&template, "worker"), expected);
    let site = derived(&template, "site");
    assert_eq!(site.len(), 2, "a membership, or none");
    assert_eq!(
        failures(&site),
        BTreeSet::from([Disposition::ContractFailed])
    );
}

#[test]
fn alphabet_independent_overapprox_includes_reference_model_failures() {
    let missing = "producer='worker',disposition='contract_failed',detail={code='slot_missing'}";
    let unclaimed =
        "producer='worker',disposition='execution_failed',detail={code='unclaimed_exit'}";
    let with_slot = worker(
        &format!("slots.output={{kind='file',path='/out/output'}}\n{SLOTLESS}"),
        &[missing, unclaimed],
    );
    let found = alphabets(&with_slot);
    let alphabet = &found.all_failures[&name("worker")];
    assert_eq!(
        failures(alphabet),
        BTreeSet::from([Disposition::ExecutionFailed, Disposition::ContractFailed,])
    );
    for (disposition, test) in [
        (Disposition::ContractFailed, 0),
        (Disposition::ExecutionFailed, 1),
    ] {
        for satisfied in [BTreeSet::from([test]), BTreeSet::new()] {
            assert!(
                alphabet.iter().any(|result| {
                    result.disposition == disposition && result.tests == satisfied
                })
            );
        }
    }
    // A detail this Summon cannot report is refused where it is tested.
    let refused = |body: &str, test: &str| {
        ValidatedConsumerRitual::validate(worker(body, &[test]))
            .unwrap_err()
            .code()
    };
    let slotted = format!("slots.output={{kind='file',path='/out/output'}}\n{SLOTLESS}");
    for test in [
        "producer='worker',disposition='cancelled',detail={code='group_stop'}",
        "producer='worker',disposition='contract_failed',detail={code='outcome_unmatched'}",
    ] {
        assert_eq!(
            refused(&slotted, test),
            ConsumerRefusalCode::UnsatisfiableAdmission,
            "{test}"
        );
    }
    assert_eq!(
        refused(SLOTLESS, missing),
        ConsumerRefusalCode::UnsatisfiableAdmission
    );
    // Lifting still sees the failure the derived table excludes.
    let slotless = alphabets(&worker(SLOTLESS, &[]));
    assert!(
        slotless.all_failures[&name("worker")]
            .iter()
            .any(|result| result.disposition == Disposition::ContractFailed
                && result.labels.is_empty()
                && result.tests.is_empty())
    );
}

#[test]
fn value_gates_and_boundary_summons_have_complete_alphabets() {
    // The staged compiler refused these three; each now has a complete table.
    let value_gate = worker(
        "slots.verdict={kind='json',path='/out/verdict',shape={type='boolean'}}\noutcomes.yes={value='verdict',eq=true}\noutcomes.no={value='verdict',eq=false}",
        &[],
    );
    let results = derived(&value_gate, "worker");
    let resolved: Vec<_> = results
        .iter()
        .filter(|result| result.disposition == Disposition::Resolved)
        .map(|result| result.labels.clone())
        .collect();
    assert_eq!(resolved, [names(&["no"]), names(&["yes"])]);
    assert_eq!(
        failures(&results),
        BTreeSet::from([Disposition::ExecutionFailed, Disposition::ContractFailed])
    );
    let capture = ritual(
        "name='c'\nentries=['capture']\n[summon.capture]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}",
    );
    assert_eq!(
        failures(&derived(&capture, "capture")),
        BTreeSet::from([Disposition::ExecutionFailed])
    );
}

#[test]
fn a_boundary_gate_is_refused() {
    for key in [
        "outcomes.ok={exit=0}\noutcomes.no={exit=1}",
        "again={producer='capture',disposition='resolved'}",
    ] {
        let ritual = ritual(&format!(
            "name='c'\nentries=['capture']\n[argument.n]\nkind='json'\nshape={{type='integer',min=1,max=2}}\n[summon.capture]\ncapture={{source='external/'}}\nslots.snapshot={{kind='tree'}}\n{key}"
        ));
        assert_eq!(
            ValidatedConsumerRitual::validate(ritual)
                .unwrap_err()
                .code(),
            ConsumerRefusalCode::InvalidBoundary
        );
    }
}

#[test]
fn every_region_a_comparison_divides_a_field_into_has_a_class() {
    let classes = |shape: &str, tests: &[&str]| {
        let tests: Vec<String> = tests
            .iter()
            .map(|test| format!("value='worker.v',{test}"))
            .collect();
        let tests: Vec<&str> = tests.iter().map(String::as_str).collect();
        derived(
            &worker(
                &format!("slots.v={{kind='json',path='/out/v',shape={shape}}}"),
                &tests,
            ),
            "worker",
        )
        .into_iter()
        .filter(|result| result.disposition == Disposition::Resolved)
        .map(|result| result.tests)
        .collect::<BTreeSet<_>>()
    };
    let set = |sets: &[&[usize]]| -> BTreeSet<BTreeSet<usize>> {
        sets.iter()
            .map(|set| set.iter().copied().collect())
            .collect()
    };
    let integer = "{type='integer',min=0,max=9}";
    assert_eq!(classes(integer, &["lt=3", "ge=5"]), set(&[&[0], &[], &[1]]));
    assert_eq!(classes(integer, &["le=3", "gt=3"]), set(&[&[0], &[1]]));
    assert_eq!(
        classes(integer, &["eq=3", "in=[3,4]"]),
        set(&[&[0, 1], &[1], &[]])
    );
    // A comparison the shape cannot satisfy has no class.
    assert_eq!(classes(integer, &["gt=9"]), set(&[&[]]));
    assert_eq!(classes("{type='boolean'}", &["eq=true"]), set(&[&[0], &[]]));
    assert_eq!(
        classes(
            "{type='enum',values=['a','b']}",
            &["eq='a'", "in=['a','b']"]
        ),
        set(&[&[0, 1], &[1]])
    );
    assert_eq!(
        classes("{type='string',max_bytes=8}", &["eq='a'", "eq='b'"]),
        set(&[&[0], &[1], &[]])
    );
}

#[test]
fn detail_evidence_and_never_launched_reasons_are_told_apart() {
    let slotted = "slots.output={kind='file',path='/out/output'}";
    let results = derived(
        &worker(
            slotted,
            &[
                "producer='worker',disposition='contract_failed',detail={code='slot_missing'}",
                "producer='worker',disposition='contract_failed',detail={code='slot_missing',slot='output'}",
            ],
        ),
        "worker",
    );
    let contract: BTreeSet<_> = results
        .iter()
        .filter(|result| result.disposition == Disposition::ContractFailed)
        .map(|result| result.tests.clone())
        .collect();
    assert_eq!(
        contract,
        BTreeSet::from([BTreeSet::new(), BTreeSet::from([0]), BTreeSet::from([0, 1])])
    );
    let results = derived(
        &worker(
            "",
            &[
                "producer='worker',disposition='execution_failed',attempt={kind='never_launched',category='sandbox_unavailable'}",
                "producer='worker',disposition='execution_failed',attempt={kind='never_launched',category='sandbox_unavailable',reason='userns-denied'}",
            ],
        ),
        "worker",
    );
    let tests: BTreeSet<_> = results.iter().map(|result| result.tests.clone()).collect();
    assert_eq!(
        tests,
        BTreeSet::from([BTreeSet::new(), BTreeSet::from([0]), BTreeSet::from([0, 1])])
    );
}

#[test]
fn an_alphabet_that_cannot_be_enumerated_is_refused() {
    use std::fmt::Write as _;
    let mut fields = String::new();
    let mut tests = Vec::new();
    for index in 0..13 {
        write!(fields, "f{index}={{type='boolean'}},").unwrap();
        tests.push(format!("value='worker.v.f{index}',eq=true"));
    }
    let body = format!(
        "slots.v={{kind='json',path='/out/v',shape={{type='object',fields={{{}}}}}}}",
        fields.trim_end_matches(',')
    );
    let tests: Vec<&str> = tests.iter().map(String::as_str).collect();
    assert_eq!(
        derive_result_alphabets(&worker(&body, &tests)),
        Err(ResultAlphabetError::TooManyClasses(name("worker")))
    );
    for (shape, path) in [
        ("{type='any'}", "worker.v"),
        ("{type='object',fields={a={type='boolean'}}}", "worker.v"),
        ("{type='boolean'}", "worker.v.a"),
    ] {
        assert_eq!(
            derive_result_alphabets(&worker(
                &format!("slots.v={{kind='json',path='/out/v',shape={shape}}}"),
                &[&format!("value='{path}',eq=true")],
            )),
            Err(ResultAlphabetError::UncomparableField(name("worker"))),
            "{shape}"
        );
    }
    // Failure classes count against the same limit.
    let codes: Vec<String> = (1..=65)
        .flat_map(|code| {
            [
                format!("producer='worker',disposition='execution_failed',attempt={{kind='exited',exit_code={code}}}"),
                format!("producer='worker',disposition='execution_failed',detail={{code='nonzero_exit',exit_code={code}}}"),
            ]
        })
        .collect();
    let codes: Vec<&str> = codes.iter().map(String::as_str).collect();
    assert_eq!(
        derive_result_alphabets(&worker("", &codes)),
        Err(ResultAlphabetError::TooManyClasses(name("worker")))
    );
}

#[test]
fn a_cohort_with_too_many_reachable_outcome_sets_is_refused() {
    // Thirteen members that may each end with any of thirteen labels, and one
    // outcome per label: every subset of the labels can hold, past the cap.
    let labels: Vec<String> = (0..13).map(|i| format!("l{i}")).collect();
    let gate = labels
        .iter()
        .enumerate()
        .map(|(i, label)| format!("outcomes.{label}={{exit={i}}}"))
        .collect::<Vec<_>>()
        .join("\n");
    let members: Vec<String> = (0..13).map(|i| format!("m{i}")).collect();
    let summons = members
        .iter()
        .map(|member| format!("[summon.{member}]\ncommand=['x']\n{gate}"))
        .collect::<Vec<_>>()
        .join("\n");
    let listed = members
        .iter()
        .map(|member| format!("'{member}'"))
        .collect::<Vec<_>>()
        .join(",");
    let outcomes = labels
        .iter()
        .map(|label| format!("outcomes.{label}={{any='{label}'}}"))
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!(
        "name='wide'\nentries=['m0']\n{summons}\n[group.g]\nmembers=[{listed}]\n{outcomes}"
    );
    assert_eq!(
        giwri_ritual::derive_result_alphabets(&ritual(&text)).unwrap_err(),
        giwri_ritual::ResultAlphabetError::TooManyClasses(name("g"))
    );
}
