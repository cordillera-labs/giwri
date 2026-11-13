use giwri_domain::{DetailCode, Disposition};
use giwri_grammar::{ConsumerSummon, Name};
use giwri_ritual::{
    ExitResultAlphabetError, ExitResultPredicateRequirements, ExitResultRequirementScanError,
    ResolvedExitOutcome, SummonResultContext, compile_exit_alphabet_independent_results,
    compile_exit_disposition_results, compile_resolved_exit_outcomes,
    derive_exit_result_predicate_requirements,
};
use std::collections::BTreeSet;

fn name(value: &str) -> Name {
    Name::new(value).unwrap()
}

fn summon(text: &str) -> ConsumerSummon {
    let value: toml::Value = toml::from_str(text).unwrap();
    ConsumerSummon::from_authored(&value, "ritual.summon.worker").unwrap()
}

fn ritual(text: &str) -> giwri_grammar::ConsumerRitual {
    let value: toml::Value = toml::from_str(text).unwrap();
    giwri_grammar::ConsumerRitual::from_authored(&value, "ritual").unwrap()
}

fn no_unsupported_predicates() -> ExitResultPredicateRequirements {
    ExitResultPredicateRequirements {
        detail_specific: false,
        physical_attempt: false,
        retained_evidence: false,
        value_specific: false,
    }
}

#[test]
fn exit_gate_compiles_claimed_nonzero_and_outcome_specific_slots() {
    let with_slot = summon(
        "command=['worker']\nslots.shared={kind='file',path='/out/shared'}\nslots.approval={kind='file',path='/out/approval'}\nslots.audit={kind='file',path='/out/audit'}\noutcomes.approved={exit=7,slots=['approval']}\noutcomes.denied={exit=0,slots=['audit']}",
    );
    let alphabet = compile_exit_alphabet_independent_results(
        &with_slot,
        SummonResultContext::Ordinary,
        &BTreeSet::new(),
    )
    .unwrap();
    let claimed_nonzero = alphabet
        .iter()
        .find(|result| result.outcome.as_ref() == Some(&name("approved")))
        .unwrap();
    assert_eq!(claimed_nonzero.disposition, Disposition::Resolved);
    assert_eq!(
        claimed_nonzero.slots,
        BTreeSet::from([name("approval"), name("shared")])
    );
    let denied = alphabet
        .iter()
        .find(|result| result.outcome.as_ref() == Some(&name("denied")))
        .unwrap();
    assert_eq!(denied.disposition, Disposition::Resolved);
    assert_eq!(
        denied.slots,
        BTreeSet::from([name("audit"), name("shared")])
    );
    let unclaimed = alphabet
        .iter()
        .find(|result| result.detail == Some(DetailCode::UnclaimedExit))
        .unwrap();
    assert_eq!(unclaimed.disposition, Disposition::ExecutionFailed);
    assert_eq!(unclaimed.outcome, None);
    assert!(unclaimed.slots.is_empty());
}

#[test]
fn exact_resolved_exit_subset_preserves_claimed_codes_and_slot_sets() {
    let summon = summon(
        "command=['worker']\nslots.shared={kind='file',path='/out/shared'}\nslots.approval={kind='file',path='/out/approval'}\nslots.audit={kind='file',path='/out/audit'}\noutcomes.approved={exit=7,slots=['approval']}\noutcomes.denied={exit=[0,3],slots=['audit']}",
    );
    assert_eq!(
        compile_resolved_exit_outcomes(&summon, SummonResultContext::Ordinary).unwrap(),
        vec![
            ResolvedExitOutcome {
                name: name("approved"),
                exit_codes: BTreeSet::from([7]),
                slots: BTreeSet::from([name("approval"), name("shared")]),
            },
            ResolvedExitOutcome {
                name: name("denied"),
                exit_codes: BTreeSet::from([0, 3]),
                slots: BTreeSet::from([name("audit"), name("shared")]),
            },
        ]
    );
}

#[test]
fn derived_disposition_abstraction_adds_only_applicable_static_failures() {
    let slotless = summon("command=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}");
    let slotless_results = compile_exit_disposition_results(
        &slotless,
        SummonResultContext::Ordinary,
        no_unsupported_predicates(),
    )
    .unwrap();
    assert_eq!(
        slotless_results
            .iter()
            .filter(|result| result.outcome.is_none())
            .map(|result| result.disposition)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([Disposition::ExecutionFailed])
    );

    let slot_and_overlap = summon(
        "command=['worker']\ninput=[{from='up.a',target='/in/tree',access='read'},{from='up.b',target='/in/tree/file',access='read'}]\nslots.output={kind='file',path='/out/output'}\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}",
    );
    let results = compile_exit_disposition_results(
        &slot_and_overlap,
        SummonResultContext::Ordinary,
        no_unsupported_predicates(),
    )
    .unwrap();
    assert_eq!(
        results
            .iter()
            .filter(|result| result.outcome.is_none())
            .map(|result| result.disposition)
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([
            Disposition::ExecutionFailed,
            Disposition::ContractFailed,
            Disposition::InputConflicted,
        ])
    );
    let ok = results
        .iter()
        .find(|result| result.outcome.as_ref() == Some(&name("ok")))
        .unwrap();
    assert_eq!(ok.slots, BTreeSet::from([name("output")]));

    assert_eq!(
        compile_exit_disposition_results(
            &slotless,
            SummonResultContext::Ordinary,
            ExitResultPredicateRequirements {
                detail_specific: true,
                physical_attempt: false,
                retained_evidence: false,
                value_specific: false,
            },
        ),
        Err(ExitResultAlphabetError::DetailPredicatesUnsupported)
    );
    assert_eq!(
        compile_exit_disposition_results(
            &slotless,
            SummonResultContext::Ordinary,
            ExitResultPredicateRequirements {
                detail_specific: false,
                physical_attempt: true,
                retained_evidence: false,
                value_specific: false,
            },
        ),
        Err(ExitResultAlphabetError::AttemptPredicatesUnsupported)
    );
    assert_eq!(
        compile_exit_disposition_results(
            &slotless,
            SummonResultContext::Ordinary,
            ExitResultPredicateRequirements {
                detail_specific: false,
                physical_attempt: false,
                retained_evidence: true,
                value_specific: false,
            },
        ),
        Err(ExitResultAlphabetError::RetainedEvidenceUnsupported)
    );
    assert_eq!(
        compile_exit_disposition_results(
            &slotless,
            SummonResultContext::Ordinary,
            ExitResultPredicateRequirements {
                detail_specific: false,
                physical_attempt: false,
                retained_evidence: false,
                value_specific: true,
            },
        ),
        Err(ExitResultAlphabetError::ValuePredicatesUnsupported)
    );
}

#[test]
fn requirement_scan_finds_nested_detail_again_attempt_and_evidence_reads() {
    let value_ritual = ritual(
        "name='scan'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\nslots.output={kind='json',path='/out/output',shape={type='object',fields={ready={type='boolean'}}}}\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\nwhen={any=[{all=[{producer='worker',disposition='contract_failed',detail={code='slot_missing',slot='output'}},{producer='other',disposition='execution_failed',attempt={kind='timed_out'}}]},{producer='other',outcome='ok'}]}\nagain={any=[{producer='worker',disposition='execution_failed',attempt={kind='exited',exit_code=7}},{value='worker.output.ready',eq=true},{value='worker.disposition',eq='resolved'},{value='worker.state.plan',eq='x'},{value='worker.iteration.number',gt=1}]}\n[summon.reader]\ncommand=['reader']\ninput=[{evidence-from='worker.output',target='/in/evidence',access='read'}]",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&value_ritual, &name("worker")),
        Ok(ExitResultPredicateRequirements {
            detail_specific: true,
            physical_attempt: true,
            retained_evidence: true,
            value_specific: true,
        })
    );
}

#[test]
fn requirement_scan_ignores_other_producers_and_refuses_unsupported_sources() {
    let value_ritual = ritual(
        "name='scan'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[summon.reader]\ncommand=['reader']\nwhen={all=[{producer='other',disposition='contract_failed',detail={code='slot_missing',slot='x'}},{producer='other',disposition='execution_failed',attempt={kind='timed_out'}},{value='other.output.ready',eq=true},{value='other.disposition',eq='resolved'},{value='other.state.plan',eq='x'},{value='other.iteration.number',gt=1}]}\ninput=[{evidence-from='other.output',target='/in/evidence',access='read'}]",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&value_ritual, &name("worker")),
        Ok(no_unsupported_predicates())
    );

    let boundary = ritual(
        "name='boundary'\nentries=['observe']\n[summon.observe]\ncapture={source='external/'}\nslots.snapshot={kind='tree'}",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&boundary, &name("observe")),
        Err(ExitResultRequirementScanError::UnsupportedProducer(name(
            "observe"
        )))
    );
}

#[test]
fn requirement_scan_derives_ordinary_context_from_the_complete_ritual() {
    let ordinary = ritual(
        "name='ordinary'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&ordinary, &name("worker")),
        Ok(no_unsupported_predicates())
    );

    let grouped = ritual(
        "name='grouped'\nentries=['worker']\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[group.cohort]\nmembers=['worker']\noutcomes.ok={all='ok'}",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&grouped, &name("worker")),
        Err(ExitResultRequirementScanError::UnsupportedProducer(name(
            "worker"
        )))
    );

    let template = ritual(
        "name='template'\nentries=['source']\n[summon.source]\ncommand=['source']\nslots.items={kind='collection',path='/out/items'}\n[summon.worker]\ncommand=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}\n[expansion.site]\ntemplate='worker'\ncollection='source.items'\nkey='id'",
    );
    assert_eq!(
        derive_exit_result_predicate_requirements(&template, &name("worker")),
        Err(ExitResultRequirementScanError::UnsupportedProducer(name(
            "worker"
        )))
    );
}

#[test]
fn alphabet_independent_overapprox_includes_reference_model_failures() {
    let with_slot = summon(
        "command=['worker']\nslots.output={kind='file',path='/out/output'}\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}",
    );
    let alphabet = compile_exit_alphabet_independent_results(
        &with_slot,
        SummonResultContext::Ordinary,
        &BTreeSet::from([DetailCode::SlotMissing]),
    )
    .unwrap();
    for disposition in [
        Disposition::ExecutionFailed,
        Disposition::InputConflicted,
        Disposition::ContractFailed,
    ] {
        assert!(
            alphabet
                .iter()
                .any(|result| { result.disposition == disposition && result.outcome.is_none() })
        );
    }
    assert!(alphabet.iter().any(|result| {
        result.disposition == Disposition::ContractFailed
            && result.detail == Some(DetailCode::SlotMissing)
    }));
    assert!(alphabet.iter().any(|result| {
        result.disposition == Disposition::ExecutionFailed
            && result.detail == Some(DetailCode::UnclaimedExit)
    }));
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &with_slot,
            SummonResultContext::Ordinary,
            &BTreeSet::from([DetailCode::GroupStop]),
        ),
        Err(ExitResultAlphabetError::UnsupportedDetailCode(
            DetailCode::GroupStop
        ))
    );
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &with_slot,
            SummonResultContext::Ordinary,
            &BTreeSet::from([DetailCode::OutcomeUnmatched]),
        ),
        Err(ExitResultAlphabetError::UnsupportedDetailCode(
            DetailCode::OutcomeUnmatched
        ))
    );
    let slotless = summon("command=['worker']\noutcomes.ok={exit=0}\noutcomes.retry={exit=75}");
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &slotless,
            SummonResultContext::Ordinary,
            &BTreeSet::from([DetailCode::SlotMissing]),
        ),
        Err(ExitResultAlphabetError::UnsupportedDetailCode(
            DetailCode::SlotMissing
        ))
    );
    let slotless_overapprox = compile_exit_alphabet_independent_results(
        &slotless,
        SummonResultContext::Ordinary,
        &BTreeSet::new(),
    )
    .unwrap();
    assert!(slotless_overapprox.iter().any(|result| {
        result.disposition == Disposition::ContractFailed
            && result.outcome.is_none()
            && result.detail.is_none()
    }));
}

#[test]
fn value_gates_and_boundary_summons_are_explicitly_unsupported() {
    let value_gate = summon(
        "command=['worker']\nslots.verdict={kind='json',path='/out/verdict',shape={type='boolean'}}\noutcomes.yes={value='verdict',eq=true}\noutcomes.no={value='verdict',eq=false}",
    );
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &value_gate,
            SummonResultContext::Ordinary,
            &BTreeSet::new()
        ),
        Err(ExitResultAlphabetError::ValueSelectorsUnsupported)
    );
    assert_eq!(
        compile_resolved_exit_outcomes(&value_gate, SummonResultContext::Ordinary),
        Err(ExitResultAlphabetError::ValueSelectorsUnsupported)
    );
    let capture: toml::Value =
        toml::from_str("capture={source='external/'}\nslots.snapshot={kind='tree'}").unwrap();
    let boundary = ConsumerSummon::from_authored(&capture, "ritual.summon.capture").unwrap();
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &boundary,
            SummonResultContext::Ordinary,
            &BTreeSet::new()
        ),
        Err(ExitResultAlphabetError::BoundarySummonUnsupported)
    );
    assert_eq!(
        compile_resolved_exit_outcomes(&boundary, SummonResultContext::Ordinary),
        Err(ExitResultAlphabetError::BoundarySummonUnsupported)
    );
    let command = summon("command=['worker']\noutcomes.yes={exit=0}\noutcomes.no={exit=1}");
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &command,
            SummonResultContext::CohortMember,
            &BTreeSet::new()
        ),
        Err(ExitResultAlphabetError::CohortMemberUnsupported)
    );
    assert_eq!(
        compile_exit_alphabet_independent_results(
            &command,
            SummonResultContext::ExpansionTemplate,
            &BTreeSet::new()
        ),
        Err(ExitResultAlphabetError::ExpansionTemplateUnsupported)
    );
    assert_eq!(
        compile_resolved_exit_outcomes(&command, SummonResultContext::CohortMember),
        Err(ExitResultAlphabetError::CohortMemberUnsupported)
    );
    assert_eq!(
        compile_resolved_exit_outcomes(&command, SummonResultContext::ExpansionTemplate),
        Err(ExitResultAlphabetError::ExpansionTemplateUnsupported)
    );
}
