use super::*;

#[test]
fn a_resolved_activation_reports_its_row_its_attempts_and_its_resolution() {
    let (root, ritual) = project(LINEAR);
    assert!(
        awaken(root.path(), &ritual, &[]),
        "a linear Ritual resolves"
    );
    let recorded = reopen(root.path());
    let activation = activation_on(&recorded, "resolved");

    let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
    assert_eq!(answer.state, "resolved");
    assert!(answer.terminal);
    assert!(!answer.authorizes_attempt);
    assert_eq!(answer.attempts.len(), 1);
    assert_eq!(answer.attempts[0].ordinal, 0);
    assert_eq!(answer.attempts[0].disposition, Some("resolved".to_owned()));
    let resolution = answer.resolution.as_ref().expect("a settled Activation");
    assert_eq!(resolution.basis, answer.attempts[0].waking);
    assert_eq!(
        resolution.basis_kind, "waking",
        "a reader routing on which kind of basis this is reads a field that says so"
    );
    assert!(answer.conflict.is_none());
    assert!(
        answer.reuse.is_none(),
        "a `never` Summon records no decision, and that absence is the explanation"
    );

    let rendered = render_activation(&answer);
    assert!(
        rendered.contains("frontier state 'resolved': terminal"),
        "{rendered}"
    );
    assert!(rendered.contains("  attempts:"), "{rendered}");
    assert!(rendered.contains("ended 'resolved'"), "{rendered}");
    assert!(rendered.contains("resolved by waking "), "{rendered}");

    let json = serde_json::to_string(&answer).unwrap();
    assert_eq!(
        serde_json::from_str::<WhyActivation>(&json).unwrap(),
        answer
    );
}

/// An Activation resolved by exact substitution reports the row, the
/// decision, and where its values came from — and reports no attempt,
/// because there was none.
#[test]
fn a_substituted_activation_reports_its_decision_and_its_source() {
    let (root, ritual) = project(LINEAR);
    assert!(
        awaken(root.path(), &ritual, &[]),
        "a linear Ritual resolves"
    );
    let recorded = reopen(root.path());
    let source = recorded
        .resolutions
        .iter()
        .find(|resolution| resolution.basis().waking().is_some())
        .expect("the run resolved something")
        .id();

    let activation = ActivationId::generate();
    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let key = giwri_engine::ReuseKey::of_recorded(
        &giwri_domain::ContentDigest::compute(giwri_domain::DigestDomain::ReuseKey, b"a contract")
            .to_string(),
    )
    .expect("a contract digest is a key");
    let decision = ReuseDecision::new(
        RecordId::generate(RecordKind::ReuseDecision),
        activation,
        Some(key),
        giwri_engine::ReuseAnswer::Hit {
            source,
            witnesses: 2,
        },
    );
    let resolution = giwri_engine::ActivationResolution::of_substitution(
        RecordId::generate(RecordKind::ActivationResolution),
        activation,
        source,
        Vec::new(),
    );
    giwri_engine::record_substitution(content.as_ref(), &registry, &decision, &resolution)
        .expect("the substitution group records");
    drop(registry);

    let recorded = reopen(root.path());
    let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
    assert_eq!(answer.state, "substitution_resolved");
    assert!(answer.terminal);
    assert!(!answer.authorizes_attempt);
    assert!(
        answer.attempts.is_empty(),
        "no process ran, so no attempt was authorized"
    );
    let settled = answer.resolution.as_ref().expect("a settled Activation");
    assert_eq!(settled.basis_kind, "substitution");
    assert_eq!(settled.basis, source.to_string());

    let reuse = answer.reuse.as_ref().expect("a recorded decision");
    assert_eq!(reuse.outcome, "hit");
    assert_eq!(reuse.source, Some(source.to_string()));
    assert_eq!(reuse.witnesses, Some(2));
    assert_eq!(reuse.reason, None);
    assert_eq!(reuse.key, Some(key.to_string()));
    assert!(reuse.statement.contains("2 distinct witnesses"));

    let rendered = render_activation(&answer);
    assert!(
        rendered.contains("frontier state 'substitution_resolved': terminal"),
        "{rendered}"
    );
    assert!(
        rendered.contains("resolved by exact substitution from"),
        "{rendered}"
    );
    assert!(
        rendered.contains("exact reuse: substituted from"),
        "{rendered}"
    );
    assert!(
        rendered.contains("no Waking was ever authorized for it"),
        "{rendered}"
    );

    let json = serde_json::to_string(&answer).unwrap();
    assert_eq!(
        serde_json::from_str::<WhyActivation>(&json).unwrap(),
        answer
    );
}

/// An `exact` miss is explained by the reason its decision recorded, in a
/// closed vocabulary an operator can act on.
#[test]
fn an_exact_miss_reports_which_eligibility_test_refused() {
    let (root, ritual) = project(LINEAR);
    assert!(
        awaken(root.path(), &ritual, &[]),
        "a linear Ritual resolves"
    );
    let recorded = reopen(root.path());
    let activation = activation_on(&recorded, "resolved");

    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let decision = ReuseDecision::new(
        RecordId::generate(RecordKind::ReuseDecision),
        activation,
        None,
        giwri_engine::ReuseAnswer::Miss {
            reason: giwri_engine::MissReason::SourceUnconfined,
        },
    );
    let body = content
        .preserve(ReuseDecision::DOMAIN, &decision.to_canonical_bytes())
        .unwrap();
    let mut transaction = registry.begin().unwrap();
    transaction.admit(decision.id(), body).unwrap();
    transaction.finalize().unwrap();
    drop(registry);

    let recorded = reopen(root.path());
    let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
    let reuse = answer.reuse.as_ref().expect("a recorded decision");
    assert_eq!(reuse.outcome, "miss");
    assert_eq!(reuse.reason, Some("source_unconfined".to_owned()));
    assert_eq!(reuse.source, None);
    assert_eq!(reuse.witnesses, None);
    assert!(
        render_activation(&answer).contains("source_unconfined"),
        "the reason reaches the operator"
    );
}

/// Several attempts at one Activation are reported in recorded ordinal
/// order, each naming the attempt it follows.
#[test]
fn a_multi_attempt_activation_reports_every_attempt_with_its_ordinal() {
    let (root, ritual) = project(LINEAR);
    assert!(
        awaken(root.path(), &ritual, &[]),
        "a linear Ritual resolves"
    );
    let first = reopen(root.path());
    let activation = first
        .wakings
        .iter()
        .find(|waking| waking.summon().as_str() == "build")
        .unwrap()
        .activation();
    let previous = waking_of(&first, "build");
    let second = record_further_waking(
        root.path(),
        &ritual,
        "build",
        activation,
        AttemptCoordinates::after(1, previous),
    );

    let recorded = reopen(root.path());
    let answer = explain_activation(&recorded, &activation.to_string()).unwrap();
    assert_eq!(
        answer
            .attempts
            .iter()
            .map(|attempt| attempt.ordinal)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(answer.attempts[0].previous_waking, None);
    assert_eq!(
        answer.attempts[1].previous_waking,
        Some(previous.to_string())
    );
    assert_eq!(answer.attempts[1].disposition, None);

    let later = explain_waking(&recorded, &second.to_string()).unwrap();
    assert_eq!(later.attempt_ordinal, 1);
    assert_eq!(later.previous_waking, Some(previous.to_string()));
    let rendered = render_waking(&later);
    assert!(
        rendered.contains("attempt 1, following waking "),
        "{rendered}"
    );
}

#[test]
fn activation_provenance_explains_unselected_roots_and_skipped_and_joins() {
    let (root, ritual) = project(CONTRADICTS);
    assert!(awaken(root.path(), &ritual, &["a"]));
    let recorded = reopen(root.path());
    let unselected = recorded
        .activations
        .iter()
        .find(|activation| activation.summon().as_str() == "b")
        .expect("all declared entry roots are durably visited")
        .activation_id();

    let answer = explain_activation(&recorded, &unselected.to_string()).unwrap();
    assert_eq!(answer.state, "no_attempt_authorized");
    let provenance = answer.provenance.as_ref().expect("durable origin");
    assert_eq!(provenance.origin, "entry");
    assert_eq!(provenance.selected, Some(false));
    assert_eq!(provenance.selection.as_deref(), Some("explicit"));
    let rendered = render_activation(&answer);
    assert!(rendered.contains("entry 'b' was not selected (explicit)"));

    let join = recorded
        .activations
        .iter()
        .find(|activation| activation.summon().as_str() == "consume")
        .expect("the downstream AND-join is visited")
        .activation_id();
    let joined = explain_activation(&recorded, &join.to_string()).unwrap();
    assert_eq!(joined.state, "no_attempt_authorized");
    let edges = &joined.provenance.as_ref().unwrap().incoming_edges;
    assert_eq!(edges.len(), 4);
    assert!(
        edges
            .iter()
            .any(|edge| edge.producer == "b" && !edge.activated)
    );
    let rendered = render_activation(&joined);
    assert!(rendered.contains("incoming AND-join edges"));
    assert!(rendered.contains("b (summon) via Activation"));
    assert!(rendered.contains("did not satisfy the join"));
}

#[test]
fn activation_provenance_refuses_missing_links() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));

    let mut missing_continuation = reopen(root.path());
    let root_id = activation_for(&missing_continuation, "build");
    missing_continuation.continuations.clear();
    let error = explain_activation(&missing_continuation, &root_id.to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Activation names no continuation")
    );

    let mut missing_instance = reopen(root.path());
    let root_id = activation_for(&missing_instance, "build");
    missing_instance.graph_instances.clear();
    let error = explain_activation(&missing_instance, &root_id.to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("continuation names no GraphInstance")
    );

    let mut missing_predecessor = reopen(root.path());
    let predecessor = activation_for(&missing_predecessor, "build");
    let consumer = activation_for(&missing_predecessor, "report");
    missing_predecessor
        .activations
        .retain(|activation| activation.activation_id() != predecessor);
    let error = explain_activation(&missing_predecessor, &consumer.to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("incoming edge names no predecessor Activation")
    );
}

#[test]
fn activation_provenance_retains_gather_edges_without_summon_ancestry() {
    let (root, ritual) = project(LINEAR);
    assert!(awaken(root.path(), &ritual, &[]));
    let mut gather_origin = reopen(root.path());
    let consumer = activation_for(&gather_origin, "report");
    let row = gather_origin
        .activations
        .iter_mut()
        .find(|activation| activation.activation_id() == consumer)
        .unwrap();
    *row = activation_with_origin(
        row,
        &giwri_domain::CanonicalJson::object_of_distinct_members(vec![
            (
                "edges".to_owned(),
                giwri_domain::CanonicalJson::array([
                    giwri_domain::CanonicalJson::object_of_distinct_members(vec![
                        (
                            "activated".to_owned(),
                            giwri_domain::CanonicalJson::boolean(false),
                        ),
                        (
                            "producer".to_owned(),
                            giwri_domain::CanonicalJson::string("results"),
                        ),
                        (
                            "producer_kind".to_owned(),
                            giwri_domain::CanonicalJson::string("gather"),
                        ),
                    ]),
                ]),
            ),
            (
                "kind".to_owned(),
                giwri_domain::CanonicalJson::string("incoming_edges"),
            ),
        ]),
    );
    let answer = explain_activation(&gather_origin, &consumer.to_string()).unwrap();
    let edge = &answer.provenance.as_ref().unwrap().incoming_edges[0];
    assert_eq!(edge.producer_kind, "gather");
    assert_eq!(edge.source_activation, None);
    assert!(!edge.activated);
    let rendered = render_activation(&answer);
    assert!(rendered.contains("results (gather) via no predecessor Activation"));
    assert!(rendered.contains("did not satisfy the join"));
}
