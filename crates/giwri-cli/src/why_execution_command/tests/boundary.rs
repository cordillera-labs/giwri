use super::super::boundary::{AMBIGUITY_GUIDANCE, boundary_cause, boundary_failure_disposition};
use super::*;
use crate::publish_transition::PublishTransition;

/// `why boundary` explains one engine-side crossing from the crossing's own
/// recorded fact — the observation for a Capture, the attempt for a
/// Publish — with the boundary Activation as the cause and no Waking
/// anywhere, because none exists.
#[test]
fn why_boundary_explains_both_directions_from_their_own_records() {
    let (root, ritual) = project(CROSSINGS);
    fs::create_dir(root.path().join("incoming")).unwrap();
    fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
    assert!(awaken(root.path(), &ritual, &[]), "both crossings resolve");

    let recorded = reopen(root.path());
    let observed = activation_on(&recorded, "boundary_resolved");
    let capture = explain_boundary(&recorded, &observed.to_string()).unwrap();
    assert_eq!(capture.kind, "capture");
    assert_eq!(capture.state, "boundary_resolved");
    assert_eq!(capture.outcome, "observed");
    assert!(!capture.ambiguous);
    assert_eq!(capture.guidance, None);
    assert!(capture.transition.created.is_empty());
    assert!(capture.authority.executor.is_some());
    assert_eq!(capture.authority.principal, "unknown");
    let rendered = render_boundary(&capture);
    assert!(
        rendered.contains("no Waking: the engine performed this crossing itself"),
        "{rendered}"
    );
    assert!(!rendered.contains("ambiguous:"), "{rendered}");

    let published = recorded
        .attempts
        .iter()
        .find_map(|attempt| boundary_cause(attempt.authority()))
        .expect("the Publish recorded its cause")
        .1;
    let publish = explain_boundary(&recorded, &published.to_string()).unwrap();
    assert_eq!(publish.kind, "publish");
    assert_eq!(publish.outcome, "created");
    assert!(!publish.transition.created.is_empty());
    assert!(!publish.ambiguous);
    assert_eq!(publish.guidance, None);
    assert_eq!(
        publish.state, "terminal_without_value",
        "a Publish produces no value slot, so its resolved row carries none"
    );
    let rendered = render_boundary(&publish);
    assert!(rendered.contains("created"), "{rendered}");
    assert!(rendered.contains("performed by executor"), "{rendered}");

    // The whole answer serializes, and the run() surface renders it.
    let json = serde_json::to_string(&publish).unwrap();
    assert!(json.contains("\"kind\":\"publish\""), "{json}");
    assert!(
        crate::why_execution_command::run(
            true,
            root.path(),
            RecordedQuestion::Boundary,
            &published.to_string(),
        )
        .unwrap()
        .contains("publish")
    );
}

/// A failed Capture records no `CaptureRecord`, so everything an operator
/// can be told about it after a restart comes from the `BoundaryFailure`
/// beside its disposition: which crossing, aimed at which authored source,
/// refused how, under whose authority.
#[test]
fn why_boundary_explains_a_restarted_failed_capture_from_its_recorded_detail() {
    let (root, ritual) = project(CROSSINGS);
    assert!(
        !awaken(root.path(), &ritual, &[]),
        "the absent Capture source fails"
    );

    let recorded = reopen(root.path());
    let activation = activation_on(&recorded, "terminal_without_value");
    let answer = explain_boundary(&recorded, &activation.to_string())
        .expect("the recorded failure detail answers");
    assert_eq!(answer.kind, "capture");
    assert_eq!(answer.outcome, "execution_failed");
    assert_eq!(answer.state, "terminal_without_value");
    assert_eq!(answer.location, "incoming/");
    assert_eq!(answer.value, "none");
    assert!(answer.transition.created.is_empty());
    assert!(!answer.ambiguous);
    assert_eq!(answer.guidance, None);
    assert_eq!(answer.authority.principal, "unknown");
    assert!(
        answer.authority.executor.is_some(),
        "an engine-executed crossing names the executor that performed it"
    );
    assert_ne!(answer.authority.continuation, "not recorded");
    let statement = &answer.statement;
    assert!(
        statement.starts_with("the boundary capture of incoming/ did not complete:"),
        "{statement}"
    );
    let rendered = render_boundary(&answer);
    assert!(rendered.contains("at incoming/"), "{rendered}");
    assert!(rendered.contains("performed by executor"), "{rendered}");
    assert!(
        !rendered.contains("durable failure detail is not recorded"),
        "{rendered}"
    );

    // The identity the answer names is the failure record itself, and it
    // decodes back to exactly the facts the answer stated.
    let detail = recorded
        .boundary_failures
        .iter()
        .find(|failure| failure.activation() == activation)
        .expect("the dispatcher recorded the detail");
    assert_eq!(detail.id().to_string(), answer.record);
    assert_eq!(detail.crossing(), giwri_engine::BoundaryCrossing::Capture);
    assert!(detail.established().is_empty());
    assert!(!detail.refusal().is_empty());
}

/// The full answer for an ambiguous crossing with no `PublishAttempt`
/// behind it: the established paths and the do-not-replay guidance both
/// come out of the recorded detail.
#[test]
fn a_recorded_ambiguous_detail_renders_its_established_paths_and_guidance() {
    let (root, _) = project(CROSSINGS);
    let activation = ActivationId::generate();
    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let terminal = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        activation,
        giwri_grammar::Disposition::PublishAmbiguous,
    );
    let detail = giwri_engine::BoundaryFailure::new(
        RecordId::generate(RecordKind::BoundaryFailure),
        activation,
        giwri_engine::BoundaryCrossing::Publish,
        "released/",
        "partial after 1 path(s): the parent refused the entry",
        vec![std::path::PathBuf::from("/p/released")],
        crate::provenance::boundary_authority(
            giwri_domain::ExecutionContinuationId::generate(),
            activation,
            giwri_domain::ExecutorInstanceId::generate(),
            giwri_domain::ProjectId::generate(),
        ),
    );
    giwri_engine::record_boundary_terminal(content.as_ref(), &registry, Some(&detail), &terminal)
        .expect("the pair becomes durable");
    drop(registry);
    drop(content);

    let recorded = reopen(root.path());
    let answer = explain_boundary(&recorded, &activation.to_string())
        .expect("the recorded failure detail answers");
    assert_eq!(answer.kind, "publish");
    assert_eq!(answer.outcome, "publish_ambiguous");
    assert_eq!(answer.transition.created, vec!["/p/released".to_owned()]);
    assert!(answer.ambiguous);
    let guidance = answer.guidance.as_ref().expect("an ambiguous crossing");
    assert!(guidance.contains("no automatic replay"), "{guidance}");
    let rendered = render_boundary(&answer);
    assert!(rendered.contains("created 1 path(s):"), "{rendered}");
    assert!(rendered.contains("/p/released"), "{rendered}");
    assert!(rendered.contains("ambiguous:"), "{rendered}");
}

/// A history recorded before the `BoundaryFailure` family existed holds
/// only the terminal disposition. It must still answer — truthfully, and
/// without confusing that Waking-free failure with an Activation that was
/// never a boundary crossing — rather than claiming detail it does not have.
#[test]
fn why_boundary_truthfully_explains_a_failed_publish_recorded_without_detail() {
    let (root, _) = project(CROSSINGS);
    let activation = ActivationId::generate();
    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let terminal = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        activation,
        giwri_grammar::Disposition::ExecutionFailed,
    );
    giwri_engine::record_boundary_terminal(content.as_ref(), &registry, None, &terminal)
        .expect("a failed Publish records its terminal-only boundary fact");
    drop(registry);
    drop(content);

    let recorded = reopen(root.path());
    assert!(recorded.attempts_at(activation).is_empty());
    assert!(recorded.attempts.is_empty());
    let answer = explain_boundary(&recorded, &activation.to_string())
        .expect("the terminal-only boundary failure answers truthfully");
    assert_eq!(answer.kind, "boundary");
    assert_eq!(answer.outcome, "execution_failed");
    assert_eq!(answer.state, "terminal_without_value");
    assert!(
        answer
            .statement
            .contains("failed boundary capture/publish Activation")
    );
    assert!(
        answer
            .statement
            .contains("durable failure detail is not recorded")
    );
    assert!(render_boundary(&answer).contains("execution_failed"));
}

/// An ambiguous Publish carries the one thing an operator cannot infer:
/// that the destination moved and that nothing may replay it.
#[test]
fn why_boundary_guides_an_operator_through_an_ambiguous_destination() {
    use std::os::unix::fs::PermissionsExt as _;

    let (root, ritual) = project(&CROSSINGS.replace("released/", "released/inner/"));
    fs::create_dir(root.path().join("incoming")).unwrap();
    fs::write(root.path().join("incoming/note.txt"), b"note\n").unwrap();
    let sealed = root.path().join("released");
    fs::create_dir(&sealed).unwrap();
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o555)).unwrap();
    assert!(
        !awaken(root.path(), &ritual, &[]),
        "the Publish did not resolve"
    );
    fs::set_permissions(&sealed, fs::Permissions::from_mode(0o755)).unwrap();

    let recorded = reopen(root.path());
    let published = recorded
        .attempts
        .iter()
        .find_map(|attempt| boundary_cause(attempt.authority()))
        .expect("the Publish recorded its cause")
        .1;
    let answer = explain_boundary(&recorded, &published.to_string()).unwrap();
    assert_eq!(answer.outcome, "partial");
    assert!(answer.ambiguous);
    let guidance = answer.guidance.as_ref().expect("an ambiguous crossing");
    assert!(guidance.contains("never a second"), "{guidance}");
    assert!(guidance.contains("no automatic replay"), "{guidance}");
    assert!(render_boundary(&answer).contains("ambiguous:"));
}

/// A crossing with no executor recorded says so rather than rendering an
/// empty field. An engine-executed boundary Activation always names one,
/// so this is the rendering of a record that named none — a standalone
/// operation's shape reaching a reader that asked about a crossing.
/// A destructive crossing's explanation carries the whole transition, on
/// both surfaces.
///
/// `why boundary` is what an operator reaches for when a force or a merge
/// has to be understood or undone, so an answer naming only what was
/// created — no replacement, no removal, no residue, no conflict, no
/// displaced node still standing aside, and no recoverable pre-state —
/// would omit precisely what they came for. Both the machine envelope and
/// the human rendering are asserted, because an operator meets one or the
/// other and never both.
#[test]
fn why_boundary_states_every_transition_fact_on_both_surfaces() {
    let transition = PublishTransition {
        created: vec!["/p/out/new".to_owned()],
        replaced: vec!["/p/out/old".to_owned()],
        removed: vec!["/p/out/gone".to_owned()],
        residue: vec!["/p/out/.giwri-publish.1.0.displaced.x".to_owned()],
        conflicts: vec!["/p/out/both: both moved".to_owned()],
        displaced: vec!["/p/out/held".to_owned()],
        unresolved: vec!["/p/out/other: a file is there".to_owned()],
        preserved_pre_state: Some("tree:blake3:aa".to_owned()),
        merged_result: Some("tree:blake3:bb".to_owned()),
    };
    assert!(!transition.is_silent());
    let answer = WhyBoundary {
        activation: "an-activation".to_owned(),
        kind: "publish".to_owned(),
        record: "publish:an-id".to_owned(),
        state: "boundary_resolved".to_owned(),
        outcome: "applied".to_owned(),
        location: "/p/out".to_owned(),
        value: "tree:blake3:cc".to_owned(),
        transition: transition.clone(),
        ambiguous: false,
        guidance: None,
        authority: WhyAuthority {
            continuation: "a-continuation".to_owned(),
            principal: "unknown".to_owned(),
            selection_source: "unknown".to_owned(),
            assurance: "asserted".to_owned(),
            executor: None,
        },
        statement: "the Activation published tree:blake3:cc to /p/out".to_owned(),
    };

    let rendered = render_boundary(&answer);
    for needle in [
        "created 1 path(s):",
        "/p/out/new",
        "replaced 1 path(s):",
        "/p/out/old",
        "removed 1 path(s):",
        "/p/out/gone",
        "left as residue 1 path(s):",
        "could not settle 1 path(s):",
        "/p/out/both: both moved",
        "displaced and still standing aside 1 path(s):",
        "/p/out/held",
        "could not be established beyond the first disagreement 1 path(s):",
        "/p/out/other: a file is there",
        "the prior destination state is preserved as tree:blake3:aa",
        "the three-way resolution produced tree:blake3:bb",
    ] {
        assert!(
            rendered.contains(needle),
            "{needle} is missing:\n{rendered}"
        );
    }

    let value = serde_json::to_value(&answer).expect("serializes");
    assert_eq!(value["transition"]["removed"][0], "/p/out/gone");
    assert_eq!(value["transition"]["displaced"][0], "/p/out/held");
    assert_eq!(value["transition"]["merged_result"], "tree:blake3:bb");

    // And a crossing that states none of it says nothing at all rather
    // than a page of empty members.
    let observed = WhyBoundary {
        kind: "capture".to_owned(),
        transition: PublishTransition::default(),
        ..answer
    };
    assert!(PublishTransition::default().is_silent());
    assert!(
        serde_json::to_value(&observed)
            .expect("serializes")
            .get("transition")
            .is_none()
    );
}

#[test]
fn a_crossing_with_no_executor_renders_its_absence() {
    let rendered = render_boundary(&WhyBoundary {
        activation: "an-activation".to_owned(),
        kind: "capture".to_owned(),
        record: "capture:an-id".to_owned(),
        state: "boundary_resolved".to_owned(),
        outcome: "observed".to_owned(),
        location: "/p/incoming".to_owned(),
        value: "tree-1".to_owned(),
        transition: PublishTransition::default(),
        ambiguous: false,
        guidance: None,
        authority: WhyAuthority {
            continuation: "a-continuation".to_owned(),
            principal: "unknown".to_owned(),
            selection_source: "unknown".to_owned(),
            assurance: "asserted".to_owned(),
            executor: None,
        },
        statement: "the Activation observed /p/incoming".to_owned(),
    });
    assert!(
        rendered.contains("no executor was recorded for it"),
        "{rendered}"
    );
    assert!(!rendered.contains("created"), "{rendered}");
}

/// Only the two dispositions the boundary dispatcher mints without a
/// Waking may claim a terminal-only boundary answer.
#[test]
fn only_the_waking_free_dispositions_read_as_boundary_failures() {
    let mut claimed: Vec<_> = giwri_grammar::Disposition::ALL
        .into_iter()
        .filter(|disposition| boundary_failure_disposition(*disposition))
        .map(giwri_grammar::Disposition::key)
        .collect();
    claimed.sort_unstable();
    assert_eq!(claimed, ["execution_failed", "publish_ambiguous"]);
}

/// The ambiguous half of the terminal-only vocabulary reads back the same
/// way: a detail-less history from before the family existed still answers
/// as the crossing it was, and still says what it cannot prove.
#[test]
fn why_boundary_truthfully_explains_an_ambiguous_publish_recorded_without_detail() {
    let (root, _) = project(CROSSINGS);
    let activation = ActivationId::generate();
    let objects = LocalObjectStore::create(root.path()).unwrap();
    let content = Arc::new(ContentStore::new(objects));
    let registry = DurableRecordRegistry::create(root.path(), content.clone()).unwrap();
    let terminal = TerminalDisposition::new(
        RecordId::generate(RecordKind::TerminalDisposition),
        activation,
        giwri_grammar::Disposition::PublishAmbiguous,
    );
    giwri_engine::record_boundary_terminal(content.as_ref(), &registry, None, &terminal)
        .expect("an ambiguous Publish records its terminal-only boundary fact");
    drop(registry);
    drop(content);

    let recorded = reopen(root.path());
    let answer = explain_boundary(&recorded, &activation.to_string())
        .expect("the terminal-only ambiguity answers truthfully");
    assert_eq!(answer.outcome, "publish_ambiguous");
    assert!(
        answer
            .statement
            .contains("durable failure detail is not recorded")
    );
    assert!(answer.ambiguous);
    let guidance = answer
        .guidance
        .as_ref()
        .expect("an ambiguous terminal-only answer still guides the operator");
    assert_eq!(guidance, AMBIGUITY_GUIDANCE);
}

#[test]
fn why_boundary_refuses_an_activation_that_crossed_nothing() {
    let (root, ritual) = project(LINEAR);
    assert!(
        awaken(root.path(), &ritual, &[]),
        "a linear Ritual resolves"
    );
    let recorded = reopen(root.path());
    let resolved = activation_on(&recorded, "resolved");

    let refused = explain_boundary(&recorded, &resolved.to_string()).unwrap_err();
    assert_eq!(refused.location(), "why.boundary");
    assert_eq!(crate::error_code::code(&refused), "activation_not_boundary");
    assert!(
        refused.to_string().contains("no boundary crossing"),
        "{refused}"
    );

    // And a Waking's own explanation still never reads a Publish record.
    let answer = explain_waking(&recorded, &waking_of(&recorded, "report").to_string()).unwrap();
    assert!(!render_waking(&answer).to_lowercase().contains("publish"));
}
