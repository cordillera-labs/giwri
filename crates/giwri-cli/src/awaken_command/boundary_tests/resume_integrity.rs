use super::*;

#[test]
fn resume_refuses_duplicate_selected_waking_results_at_one_attempt() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let build = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the settled producer Activation is recorded")
    .activation_id();
    let result = recorded(
        source.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    )
    .into_iter()
    .find(|result| result.activation() == build)
    .expect("the settled producer has a WakingResult");
    let copied = copied_history_with_duplicate_record(source.path(), result.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses ambiguous same-attempt terminal facts");
    assert!(
        error
            .to_string()
            .contains("multiple selected WakingResults at attempt"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_orders_multiple_selected_waking_results_by_attempt_ordinal() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let build = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the settled producer Activation is recorded")
    .activation_id();
    let result = recorded(
        source.path(),
        RecordKind::WakingResult,
        giwri_engine::WakingResultFacts::decode,
    )
    .into_iter()
    .find(|result| result.activation() == build)
    .expect("the settled producer has a WakingResult");
    let copied = copied_history_with_later_attempt_result(source.path(), result.id());

    let (resumed, sound) =
        run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
            .expect("resume retains the highest ordinal among known attempts");
    assert!(sound, "the pending consumer completes: {resumed:?}");
    assert!(
        resumed
            .resume
            .as_ref()
            .is_some_and(|report| !report.no_work)
    );
}

#[test]
fn resume_refuses_a_waking_linked_to_another_activations_input_set() {
    let (source, root, report_activation, _, _) = interrupted_linear_before_report_waking();
    let build_waking = recorded(
        source.path(),
        RecordKind::Waking,
        giwri_engine::Waking::decode,
    )
    .into_iter()
    .find(|waking| waking.summon().as_str() == "build")
    .expect("the settled producer has a Waking");
    let copied =
        copied_history_with_duplicate_record_edit(source.path(), build_waking.id(), |record| {
            record["waking"] =
                serde_json::Value::String(giwri_domain::WakingId::generate().to_string());
            record["activation"] = serde_json::Value::String(report_activation.to_string());
            record["summon"] = serde_json::Value::String("report".to_owned());
        });
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses an attempt whose immutable input set belongs elsewhere");
    assert!(
        error
            .to_string()
            .contains("disagrees with its resolved-input set"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_duplicate_selected_activations_for_one_summon() {
    let (source, root, _, _, _) = interrupted_linear_before_report_waking();
    let activation = recorded(
        source.path(),
        RecordKind::Activation,
        ActivationRecord::decode,
    )
    .into_iter()
    .find(|activation| activation.summon().as_str() == "build")
    .expect("the producer Activation is recorded");
    let copied = copied_history_with_duplicate_record(source.path(), activation.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses two Activations for one Summon");
    assert!(
        error
            .to_string()
            .contains("multiple Activations for Summon 'build'"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_duplicate_selected_resolutions_for_one_activation() {
    let (source, root, list_activation, _, _) = interrupted_collection_with_pending_report();
    let resolution = recorded(
        source.path(),
        RecordKind::ActivationResolution,
        giwri_engine::ActivationResolutionFacts::decode,
    )
    .into_iter()
    .find(|resolution| resolution.activation() == list_activation)
    .expect("the settled collection Activation has a resolution");
    let copied = copied_history_with_duplicate_record(source.path(), resolution.id());
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), root, &[], None, &mut Vec::new())
        .expect_err("resume refuses duplicate selected resolution facts");
    assert!(
        error
            .to_string()
            .contains("has multiple selected resolutions"),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}

#[test]
fn resume_refuses_contradictory_pre_waking_input_sets_for_one_activation() {
    let (source, root, report_activation, input_set, _) = interrupted_linear_before_report_waking();
    let child_record = RecordId::generate(RecordKind::ExecutionContinuation);
    let child_id = ExecutionContinuationId::from_uuid(child_record.as_uuid())
        .expect("the child identity is a typed continuation");
    let copied = copied_history_with_duplicate_record_edit(source.path(), input_set, |record| {
        record["inputs"] = serde_json::json!([]);
        record["continuation"] = serde_json::Value::String(child_id.to_string());
    });
    let child_id = admit_test_child_continuation(&copied, root, child_record);
    let before = resume_registry_snapshot(copied.path());

    let error = run_resume_anchored(&held(copied.path()), child_id, &[], None, &mut Vec::new())
        .expect_err("resume refuses contradictory input snapshots before retry");
    assert!(
        error.to_string().contains(&format!(
            "Activation {report_activation} has contradictory pre-Waking"
        )),
        "{error}"
    );
    assert_eq!(resume_registry_snapshot(copied.path()), before);
}
