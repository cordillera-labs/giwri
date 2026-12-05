//! The M2.3 N2 laws, measured through the adapter's own command surface.
//!
//! Every test here drives the real Nix adapter — the real argument vectors,
//! the real parsing, the real refusal vocabulary, and the real
//! `RuntimeResolution`/`RuntimeResolutionResult` lifecycle around it — against
//! [`crate::hermetic_store_fixture`], a Nix that answers from a script. What
//! the fixture stands in for is Nix itself, which the quality gate's host does
//! not have; what it does not stand in for is any part of GIWRI, so a
//! regression in this adapter is caught here rather than by a Waking behaving
//! oddly on the one machine that has a store.
//!
//! The two measurements this file cannot make are the ones the first Nix host
//! made by hand, and they are recorded in
//! `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`, "Measured evidence":
//! that a cold substitution and a warm store realize one locked installable to
//! a byte-identical output path, and that an ordinary replay after a `SIGKILL`
//! mid-substitution converges on that same path with no reconciliation step.
//! Those are Nix's properties. What is measured here is that GIWRI asks for
//! them correctly and records truthfully what it is told.

use crate::activation::ActivationPlan;
use crate::engine_private_location::EnginePrivateLocation;
use crate::execution_view::{ExecutionView, HarvestRoot, ResolvedScope};
use crate::hermetic_provider::tests::{authority, authority_for, nix_sourced_graph};
use crate::hermetic_provider::{
    NixRuntimeProvider, SelectedProvider, SelectedRealization, select_provider,
};
use crate::hermetic_store_fixture::{
    FIXTURE_SAID_CEILING, FIXTURE_SYSTEM, FIXTURE_VERSION, ScriptedNix, authorized_waking,
};
use crate::hermetic_store_resolution::{
    AMBIGUOUS_OUTPUT, CLOSURE_UNSTATED, INTERRUPTED, OVERDUE, OVERSAID, PROVENANCE_UNSTATED,
    TOOLING_UNAVAILABLE, UNREALIZED,
};
use crate::hermetic_store_tooling::{
    HostNix, NixInvocation, NixOrigin, NixSearch, NixTool, NixTooling,
};
use crate::process_environment::{EffectiveEnvironment, EnvironmentVariableSource};
use crate::runtime_fixture::{name, provider_default, spec_delivering, spec_for};
use crate::runtime_realization::{
    ProviderRefusal, RealizationFacts, RealizationIdentity, RealizationStrength, RuntimeProvider,
    RuntimeRealization, UserspaceProjection,
};
use crate::runtime_resolution::{
    HeldRuntimes, ProviderOperationState, ResolutionRequest, RuntimeAcquisition,
    provider_operations, record_runtime_resolution, resolve_runtime,
};
use crate::secret_resolution::{
    SecretAuthority, SecretSource, SecretUnresolved, SecretValue, deliver_secrets_into_sandbox,
    resolve_runtime_secrets,
};
use crate::view_assembly::ViewSpec;
use crate::waking::{runtime_projections, sandbox_spec};
use giwri_domain::{
    ActivationId, ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    RecordId, RecordKind,
};
use giwri_grammar::Name;
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_sandbox::{NetworkAuthority, SecretDelivery as SandboxSecretDelivery, Writability};
use giwri_store::{
    AssumedDurable, ContentStore, LocalObjectStore, MemoryObjectStore, MemoryRecordRegistry,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The authored installable every test here declares. It is carried, never
/// interpreted: settled decision 1 keeps GIWRI out of Nix's own grammar.
const INSTALLABLE: &str = "./runtime#offline";

/// A provider composing `nix`, over the store that fixture realizes into,
/// holding its roots in the fixture's own engine-private storage.
fn provider(nix: &Arc<ScriptedNix>) -> NixRuntimeProvider<'static> {
    NixRuntimeProvider::composing(
        Box::new(Arc::clone(nix)),
        nix.store().to_path_buf(),
        EnginePrivateLocation::named(nix.roots()),
        nix.configuration().to_path_buf(),
        nix.project().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    )
}

/// A Ritual pinning a Nix-sourced Runtime.
fn graph() -> ValidatedConsumerRitual {
    nix_sourced_graph(INSTALLABLE)
}

fn request(graph: &ValidatedConsumerRitual) -> ResolutionRequest<'_> {
    ResolutionRequest::new(
        effective_runtime(graph.ritual(), &name("only")).expect("declared Summon"),
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    )
}

fn stores() -> (
    ContentStore<AssumedDurable<MemoryObjectStore>>,
    MemoryRecordRegistry,
) {
    (
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
        MemoryRecordRegistry::new(),
    )
}

/// What a recorded operation refused with, if it refused at all.
fn refusal_of(state: &ProviderOperationState) -> Option<&ProviderRefusal> {
    match state {
        ProviderOperationState::Failed { refusal, .. } => Some(refusal),
        ProviderOperationState::Resolved { .. } | ProviderOperationState::Ambiguous => None,
    }
}

/// Every value a durable result would carry, as one searchable string.
fn recorded(facts: &RealizationFacts) -> String {
    format!("{facts:?}")
}

/// Not one evaluation, substitution, or build precedes the durable
/// `RuntimeResolution` that authorizes it.
///
/// R2 already makes this structural — `RuntimeProvider::realize` takes a
/// `ProviderAuthority`, which cannot be built without the `Finalized` of the
/// transaction that admitted the resolution — so it cannot be violated by
/// rearranging code. What this adds is the Nix-shaped measurement: a tooling
/// seam that counts every invocation, observed on both sides of the admission.
/// Nix is the provider where this matters most, because realization can run
/// builders and reach binary caches, and "externally observable" stops being
/// an abstraction the moment a process starts.
#[test]
fn no_nix_invocation_precedes_the_durable_resolution() {
    let nix = Arc::new(ScriptedNix::start());
    nix.realizing("aaa-env", 3);
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);
    assert_eq!(nix.invoked(), 0, "constructing a provider runs nothing");

    let (_, authority) = record_runtime_resolution(
        &content,
        &records,
        &provider,
        &request(&graph),
        ObservationTimestamp::observe(ClockQuality::Synchronized),
    )
    .expect("the resolution is authorized");
    assert_eq!(
        nix.invoked(),
        0,
        "durable authority precedes every Nix invocation, without exception"
    );

    provider
        .realize(&authority)
        .expect("and the provider work follows it");
    assert!(
        nix.invoked() > 0,
        "the provider did run Nix, once it was permitted to"
    );
}

/// A successful resolution records the exact realized output and the closure
/// Nix stated for it, before any Waking — and it does so through exactly the
/// command surface N0 froze, with none of the provider modes N0 refused.
#[test]
fn an_exact_output_and_stated_closure_are_recorded_before_any_waking() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 11);
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);

    let obtained = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect("the installable realizes");

    // Settled decision 4: the realized output store path is the whole of the
    // strong identity, and no closure fingerprint is invented beside it.
    let realization = obtained.realization();
    assert_eq!(
        realization.identity(),
        &RealizationIdentity::Strong(
            crate::runtime_realization::ProviderText::new(&output.display().to_string())
                .expect("a store path is statable")
        )
    );
    assert_eq!(
        realization.identity().strength(),
        RealizationStrength::Strong
    );
    assert_eq!(realization.class(), &name("nix-environment"));

    // Settled decision 3: the platform is Nix's own statement, verbatim.
    assert_eq!(
        realization
            .platform()
            .get(&name("system"))
            .map(ToString::to_string),
        Some(FIXTURE_SYSTEM.to_owned()),
        "a realization whose platform nothing states is one nothing can explain"
    );

    let provenance = realization.provenance();
    assert_eq!(
        provenance.get(&name("source")).map(ToString::to_string),
        Some(INSTALLABLE.to_owned())
    );
    assert_eq!(
        provenance
            .get(&name("closure-count"))
            .map(ToString::to_string),
        Some("12".to_owned()),
        "the size of the stated closure is explanatory provenance"
    );
    assert_eq!(
        provenance
            .get(&name("realization-tool-version"))
            .map(ToString::to_string),
        Some(FIXTURE_VERSION.to_owned())
    );
    assert_eq!(
        provenance
            .get(&name("realization-tool-origin"))
            .map(ToString::to_string),
        Some("stated".to_owned()),
        "which layer located the tooling is recorded, so no result is silent \
         about which Nix answered"
    );

    // The closure Nix stated is what N3 will project, and it is not GIWRI's
    // traversal: the members are exactly the ones the tool named.
    assert_eq!(realization.closure().len(), 12);
    assert!(realization.closure().contains(&output));

    // Settled decision 2: every one of those members is projected, at its own
    // native store path, and nothing else is.
    assert_eq!(
        realization
            .userspace()
            .iter()
            .map(UserspaceProjection::target)
            .collect::<Vec<_>>(),
        realization.closure().iter().collect::<Vec<_>>()
    );
    assert_eq!(
        realization.environment().len(),
        1,
        "and the environment it states is N4's one contribution, `PATH`"
    );

    // And the durable side: one resolved operation, which authorizes a Waking.
    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), 1);
    assert!(operations[0].state().authorizes_waking());
    assert!(
        matches!(
            operations[0].state(),
            ProviderOperationState::Resolved { result, .. } if *result == obtained.result()
        ),
        "the recorded result is the one the executor holds"
    );
    assert!(
        refusal_of(operations[0].state()).is_none(),
        "a resolved operation refused nothing"
    );
}

/// The realization asks exactly the command surface N0 froze, in order, and
/// none of the provider modes N0 enumerated and refused until characterized.
///
/// Stated as text rather than trusted to review: this is the one place the
/// authored installable meets a command line, and the difference between one
/// argument after `--` and an option the author chose is the whole of the
/// V1 source restriction.
#[test]
fn the_realization_asks_exactly_the_frozen_command_surface() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 2);
    let graph = graph();
    let provider = provider(&nix);
    let granted = authority(&provider, &graph);
    provider
        .realize(&granted)
        .expect("the installable realizes");

    // The frozen V1 command surface, as text, in order — and nothing else.
    // The realization is built into an engine-held link named by the durable
    // operation that authorized it: that link is the garbage-collection root
    // keeping the output and its closure from being collected while GIWRI is
    // still recording them, and it is engine-private storage rather than
    // anything in the author's checkout.
    let held_root = nix.roots().join(granted.resolution().to_string());
    let asked: Vec<String> = nix.invocations().iter().map(ToString::to_string).collect();
    assert_eq!(
        asked,
        vec![
            format!(
                "nix --extra-experimental-features nix-command flakes build --out-link {} \
                 --print-out-paths --no-write-lock-file --option sandbox true -- {INSTALLABLE}",
                held_root.display()
            ),
            format!("nix-store --query --requisites {}", output.display()),
            "nix --extra-experimental-features nix-command config show system".to_owned(),
            "nix --extra-experimental-features nix-command --version".to_owned(),
        ]
    );
    // The provider modes N0 enumerated and refused until characterized cannot
    // appear, because no code path can spell them.
    for refused in [
        "--impure",
        "--expr",
        "--file",
        "--update-input",
        "--refresh",
        "--substituters",
    ] {
        assert!(
            !asked.iter().any(|line| line.contains(refused)),
            "{refused} reached a Nix invocation"
        );
    }
    // `--option` is a general settings channel: it spells a credential
    // channel, a substituter, or a store location as readily as it spells the
    // build isolation this engine forces. So the surface admits exactly one
    // use of it, and this says which — a second override anywhere fails here.
    assert_eq!(
        asked
            .iter()
            .map(|line| line.matches("--option").count())
            .sum::<usize>(),
        1,
        "the frozen surface states exactly one option override"
    );
    assert!(
        asked
            .iter()
            .any(|line| line.contains("--option sandbox true")),
        "and it is the build isolation the account configuration must not decide"
    );
}

/// A relative installable is relative to the project root, the same rule as
/// a Capture source, a Publish destination or an alias path — never to the
/// directory `giwri` happened to be invoked from.
///
/// Measured where the rule lives: every invocation of a realization runs in
/// the project root the provider was composed for, so one Ritual text names
/// one Runtime from every shell, and two realizations of it ask Nix the same
/// question in the same place. The process's own working directory is not
/// the project root here, so a provider that let the tool inherit it would
/// be seen doing so.
#[test]
fn a_relative_installable_is_realized_from_the_project_root_wherever_giwri_was_invoked() {
    let nix = Arc::new(ScriptedNix::start());
    nix.realizing("aaa-env", 1);
    let graph = graph();
    let provider = provider(&nix);

    let first = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");
    let second = provider
        .realize(&authority(&provider, &graph))
        .expect("and realizes again");

    assert_ne!(
        std::env::current_dir().ok().as_deref(),
        Some(nix.project()),
        "the measurement needs a process working directory other than the project root"
    );
    assert_eq!(
        nix.located_in(),
        vec![nix.project().to_path_buf(), nix.project().to_path_buf()],
        "every realization asks Nix from the project root"
    );
    assert_eq!(first.identity(), second.identity());
}

/// The forced option is one half of the isolation contract; the attestation is
/// the other, and the conformance surface states both.
///
/// The option is applied last in the provider's own configuration ordering, so
/// it outranks every file — wherever the client is the builder. Where a daemon
/// is, the client cannot reach the setting at all, and nothing this engine is
/// characterized to ask distinguishes the two. So the system-wide configuration
/// is read on every realization and a stated disablement refuses, which is what
/// makes the recorded claim of isolation true in both cases.
#[test]
fn a_realization_is_refused_when_the_installations_configuration_disables_isolation() {
    let nix = Arc::new(ScriptedNix::start());
    nix.stating("nix.conf", "sandbox = false\n");
    let graph = graph();
    let provider = provider(&nix);
    let granted = authority(&provider, &graph);

    let refused = provider
        .realize(&granted)
        .expect_err("an installation that states the boundary off realizes nothing here");

    assert!(
        format!("{refused:?}").contains("nix_build_isolation_disabled"),
        "the refusal names the isolation attestation: {refused:?}"
    );
    assert_eq!(
        nix.invoked(),
        0,
        "and nothing was asked of Nix, so nothing was built unisolated"
    );
}

/// Every way a provider operation can fail records a failed result and
/// authorizes zero Wakings.
///
/// The vocabulary tells apart what an operator can act on: no Nix at all, Nix
/// refusing the installable, an answer that is not one executable environment,
/// a closure Nix would not state, and a platform it would not state.
/// Evaluation, substitution, and build failures deliberately share one code,
/// because Nix reports them through one exit status.
#[test]
fn every_provider_failure_records_a_failed_result_and_no_waking() {
    let nix = Arc::new(ScriptedNix::start());
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);

    let mut expected = Vec::new();

    nix.failing();
    expected.push(UNREALIZED);

    nix.realizing_exactly("/nix/store/a-env\n/nix/store/b-env\n");
    expected.push(AMBIGUOUS_OUTPUT);

    nix.realizing("ccc-env", 1);
    nix.withholding_closure();
    expected.push(CLOSURE_UNSTATED);

    for code in &expected {
        let failure = resolve_runtime(
            &content,
            &records,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect_err("the provider refused");
        assert!(
            failure.to_string().contains(code),
            "expected {code}: {failure}"
        );
    }

    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), expected.len());
    for operation in &operations {
        assert!(matches!(
            operation.state(),
            ProviderOperationState::Failed { .. }
        ));
        assert!(!operation.state().authorizes_waking());
        assert!(
            !operation.state().proves_payload_ran(),
            "provider ambiguity is never Waking ambiguity"
        );
    }

    // A refusal explains itself in the provider's own vocabulary: which
    // provider, which authored source, and the invocation GIWRI built with the
    // status it read. Nix's own words are deliberately not among them —
    // `crate::hermetic_store_least_authority_conformance` measures why, and
    // measures that a credential Nix echoes reaches nothing durable.
    let refusal = refusal_of(operations[0].state()).expect("the first operation refused");
    assert_eq!(
        refusal
            .provenance()
            .get(&name("provider"))
            .map(ToString::to_string),
        Some("nix".to_owned())
    );
    assert_eq!(
        refusal
            .provenance()
            .get(&name("source"))
            .map(ToString::to_string),
        Some(INSTALLABLE.to_owned())
    );
    let stated = |piece: &str| {
        refusal
            .provenance()
            .get(&name(piece))
            .map(ToString::to_string)
    };
    assert_eq!(stated("status").as_deref(), Some("exited 1"));
    assert_eq!(stated("installable").as_deref(), Some(INSTALLABLE));
    assert_eq!(
        stated("invocation").as_deref(),
        Some(
            "nix --extra-experimental-features 'nix-command flakes' build --no-link \
             --print-out-paths --no-write-lock-file --option sandbox true --"
        ),
        "the durable failed result carries GIWRI's own rendering of what it asked and what it \
         was told, with no held-root path in it"
    );
    assert_eq!(stated("detail"), None, "the pieces replace the sentence");
}

/// A platform Nix will not state is a refusal, not a realization recorded
/// without one. Settled decision 3 admits no host inference to fall back on,
/// and a result that dropped the platform would be one nothing could explain.
#[test]
fn a_realization_whose_platform_nix_will_not_state_is_refused() {
    let nix = Arc::new(ScriptedNix::start());
    nix.realizing("aaa-env", 2);
    nix.withholding_system();
    let (content, records) = stores();
    let graph = graph();

    let failure = resolve_runtime(
        &content,
        &records,
        &provider(&nix),
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect_err("Nix would not state its system");
    assert!(
        failure.to_string().contains(PROVENANCE_UNSTATED),
        "{failure}"
    );
}

/// A host with no Nix refuses in the adapter's own vocabulary, naming what it
/// probed — and never falls back to `PATH`, an ambient tool, or the bootstrap
/// provider.
#[test]
fn a_host_with_no_nix_refuses_and_names_what_it_probed() {
    let nowhere = tempfile::tempdir().expect("a temporary directory");
    let absent = NixRuntimeProvider::composing(
        Box::new(HostNix::searching(NixSearch::new(
            None,
            vec![(NixOrigin::Daemon, nowhere.path().join("absent/nix"))],
        ))),
        PathBuf::from("/nix/store"),
        EnginePrivateLocation::named(nowhere.path().join("held-roots")),
        nowhere.path().to_path_buf(),
        nowhere.path().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    );
    let graph = graph();

    let refusal = absent
        .realize(&authority(&absent, &graph))
        .expect_err("this host has no Nix");
    assert_eq!(refusal.code(), &name(TOOLING_UNAVAILABLE));
    assert!(
        refusal
            .provenance()
            .get(&name("detail"))
            .is_some_and(|detail| detail.as_str().contains("probed")),
        "an operator who cannot see what was probed has to guess"
    );

    // The other half of unavailability: a tool that is there and will not
    // run. It is not a refusal about the installable, and the refusal names
    // the invocation that could not be made.
    let nix = Arc::new(ScriptedNix::start());
    nix.breaking();
    let broken = provider(&nix);
    let refusal = broken
        .realize(&authority(&broken, &graph))
        .expect_err("the tool would not run");
    assert_eq!(refusal.code(), &name(TOOLING_UNAVAILABLE));
    assert!(
        refusal
            .provenance()
            .get(&name("detail"))
            .is_some_and(|detail| detail.as_str().contains("build --out-link")),
        "the refusal names the invocation that could not be made"
    );

    // And the fixture answers only the V1 command surface, so a fifth command
    // added to this adapter would fail loudly here rather than pass silently.
    let working = Arc::new(ScriptedNix::start());
    assert!(
        working
            .locate(working.project())
            .expect("the fixture is installed")
            .invoke(&NixInvocation::of(NixTool::Nix, &["flake", "update"]))
            .is_err()
    );
}

/// An interrupted realization is provider-resolution ambiguity with its own
/// recovery, and Summon `ambiguous_retry` never has jurisdiction over it.
///
/// Two shapes, both measured. A tool terminated by a signal decided nothing,
/// so it reaches its own code rather than being collapsed into an ordinary
/// refusal — and its durable failed result still authorizes zero Wakings. An
/// engine that stopped between the authority and the result leaves a
/// resolution with no result at all, which recovery reports as ambiguous
/// provider work that proves no payload ran; there is no Waking for a Summon
/// policy to govern, because no Waking was ever authorized.
///
/// Then the recovery N0 measured: an ordinary replay of the identical locked
/// installable converges on the identical output path, with no reconciliation
/// step and no operator decision.
#[test]
fn an_interrupted_resolution_is_provider_ambiguity_and_never_summon_retry() {
    let nix = Arc::new(ScriptedNix::start());
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);

    nix.interrupted();
    let failure = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect_err("the tool was killed");
    assert!(
        failure.to_string().contains(INTERRUPTED),
        "an interrupted tool is not a tool that refused: {failure}"
    );

    // The other shape: authority with no result. Nothing fabricates one.
    let (_, _authority) = record_runtime_resolution(
        &content,
        &records,
        &provider,
        &request(&graph),
        ObservationTimestamp::observe(ClockQuality::Synchronized),
    )
    .expect("the resolution is authorized");
    // The authority is never used: this is the executor that stopped between
    // the admission and the result.

    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), 2);
    let ambiguous = operations
        .iter()
        .find(|operation| matches!(operation.state(), ProviderOperationState::Ambiguous))
        .expect("the second operation has no result");
    assert!(!ambiguous.state().authorizes_waking());
    assert!(
        !ambiguous.state().proves_payload_ran(),
        "a resolution with no result proves no workflow payload ran, so no \
         Summon's ambiguous_retry policy is consulted at all"
    );
    assert!(
        ambiguous
            .state()
            .to_string()
            .contains("no workflow payload")
    );
    assert!(
        refusal_of(ambiguous.state()).is_none(),
        "an ambiguous operation recorded no refusal, because it recorded nothing"
    );

    // And the replay N0 measured: the same installable, realized again,
    // converges on the same output with no reconciliation.
    let output = nix.realizing("aaa-env", 4);
    let first = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect("the interrupted work replays");
    let second = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect("and replays again");
    assert_eq!(
        first.realization().identity(),
        second.realization().identity(),
        "an ordinary replay of one locked installable converges"
    );
    assert!(
        recorded(&RealizationFacts::of(first.realization()))
            .contains(&output.display().to_string())
    );
}

/// A realization the transport ended at its ceiling is provider-resolution
/// trouble in its own vocabulary, and replays like any other unfinished
/// provider work.
///
/// The distinction the code carries is the one an operator acts on: a signal
/// is somebody else's decision about this executor, while an overdue
/// invocation is GIWRI declining to wait past
/// `crate::hermetic_store_tooling`'s stated ceiling — a stalled substituter, a
/// fetch that never completes. Neither decided anything about the installable,
/// so neither is an ordinary refusal; both record a failed result, authorize
/// no Waking, and prove no payload ran. The ceiling mechanism itself is
/// measured against a real hung child in
/// `crate::hermetic_store_tooling::tests`; what is measured here is what the
/// engine makes of one.
#[test]
fn an_overdue_realization_is_provider_trouble_and_replays_ordinarily() {
    let nix = Arc::new(ScriptedNix::start());
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);

    nix.overdue();
    let failure = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect_err("the tool never finished");
    let rendered = failure.to_string();
    assert!(
        rendered.contains(OVERDUE) && !rendered.contains(INTERRUPTED),
        "a tool GIWRI ended is not a tool somebody signalled: {rendered}"
    );

    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), 1);
    assert!(matches!(
        operations[0].state(),
        ProviderOperationState::Failed { .. }
    ));
    assert!(!operations[0].state().authorizes_waking());
    assert!(
        !operations[0].state().proves_payload_ran(),
        "an invocation that decided nothing proves no workflow payload ran, so no Summon's \
         ambiguous_retry policy is consulted at all"
    );

    // The durable detail is GIWRI's own words: the invocation it built, and
    // the ceiling that invocation outlasted.
    let refusal = refusal_of(operations[0].state()).expect("the operation refused");
    assert_eq!(refusal.code(), &name(OVERDUE));
    let stated = |piece: &str| {
        refusal
            .provenance()
            .get(&name(piece))
            .expect("a stated piece")
            .to_string()
    };
    assert!(
        stated("invocation").contains("build --no-link")
            && stated("installable") == INSTALLABLE
            && stated("status").contains("still running after 3600 seconds"),
        "a refusal names the invocation and the ceiling it outlasted: {refusal:?}"
    );

    // And the recovery: nothing about an overdue invocation needs
    // reconciling, so the same installable realizes by the ordinary path.
    let output = nix.realizing("aaa-env", 2);
    let replayed = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect("the unfinished work replays");
    assert!(
        recorded(&RealizationFacts::of(replayed.realization()))
            .contains(&output.display().to_string()),
        "the replay realizes the ordinary way, with nothing to reconcile"
    );
}

/// A tool that says more than the transport accepts is provider trouble in its
/// own vocabulary, and the refusal names the ceiling it exceeded.
///
/// The engine's side of the byte ceiling is what is measured here: an
/// invocation ended for saying too much decided nothing about the installable,
/// so it records a failed result and authorizes no Waking — and its durable
/// detail is GIWRI's own words, naming the invocation it built and the number
/// of bytes past which it stopped listening. Whether the transport really
/// stops such a tool, and stops it at once, is measured against a real child
/// in `crate::hermetic_store_tooling::tests`.
#[test]
fn an_oversaid_realization_is_provider_trouble_and_names_its_ceiling() {
    let nix = Arc::new(ScriptedNix::start());
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);

    nix.oversaid();
    let failure = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect_err("the tool said more than the transport accepts");
    assert!(
        failure.to_string().contains(OVERSAID),
        "a tool GIWRI stopped listening to has its own code: {failure}"
    );

    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(operations.len(), 1);
    assert!(matches!(
        operations[0].state(),
        ProviderOperationState::Failed { .. }
    ));
    assert!(!operations[0].state().authorizes_waking());
    assert!(
        !operations[0].state().proves_payload_ran(),
        "an invocation nothing read to its end proves no workflow payload ran"
    );

    let refusal = refusal_of(operations[0].state()).expect("the operation refused");
    assert_eq!(refusal.code(), &name(OVERSAID));
    let stated = |piece: &str| {
        refusal
            .provenance()
            .get(&name(piece))
            .expect("a stated piece")
            .to_string()
    };
    assert!(
        stated("invocation").contains("build --no-link")
            && stated("installable") == INSTALLABLE
            && stated("status").contains(&FIXTURE_SAID_CEILING.to_string())
            && stated("status").contains("bytes"),
        "a refusal names the invocation and the byte ceiling it exceeded: {refusal:?}"
    );
}

/// A source that resolves consistently does, and one that does not fails
/// truthfully rather than being substituted.
///
/// Settled decision 1 leaves lockedness to the resolution attempt rather than
/// to a GIWRI-maintained approximation of Nix's grammar. Measured against Nix
/// 2.35.2, that attempt is quieter than the decision assumed — an unlocked
/// input warns under `--no-write-lock-file` rather than failing — so this
/// adapter claims no lockedness classification. What it does claim, and what
/// this measures, is the part that is true either way: a source resolving to
/// the same output records the same identity twice, and one Nix cannot
/// evaluate becomes a truthful refusal rather than some other environment.
#[test]
fn a_source_resolves_consistently_or_fails_truthfully() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 2);
    let graph = graph();
    let provider = provider(&nix);

    let first = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");
    let again = provider
        .realize(&authority(&provider, &graph))
        .expect("and realizes again");
    assert_eq!(first.identity(), again.identity());
    assert_eq!(first, again, "one locked source, one realization");

    nix.failing();
    let refusal = provider
        .realize(&authority(&provider, &graph))
        .expect_err("Nix could not evaluate it");
    assert_eq!(refusal.code(), &name(UNREALIZED));

    // A refusal is never a substitution: what was realized is still exactly
    // what was realized, and nothing else took its place.
    assert!(output.is_dir());
}

/// A historical Waking is explained by the exact result it used, even when a
/// later allowed resolution differs.
///
/// The Runtime definition is pinned; what it resolves to need not be stable,
/// and GIWRI never rewrites history by re-evaluating a source. So: realize,
/// reuse without any provider work, lose the realization, resolve again to a
/// different output, and find both results retained with their own identities.
#[test]
fn a_historical_result_survives_a_later_different_resolution() {
    let nix = Arc::new(ScriptedNix::start());
    let (content, records) = stores();
    let graph = graph();
    let provider = provider(&nix);
    let first_output = nix.realizing("aaa-env", 2);

    let mut held = HeldRuntimes::new();
    let (acquisition, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect("the installable realizes");
    assert_eq!(acquisition, RuntimeAcquisition::Resolved);
    let first_result = obtained.result();
    let invoked = nix.invoked();

    let (reused, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect("the realization is still here");
    assert_eq!(reused, RuntimeAcquisition::Reused);
    assert_eq!(obtained.result(), first_result);
    assert_eq!(
        nix.invoked(),
        invoked,
        "a second Waking under an available realization runs no Nix at all"
    );

    // The output is gone — a garbage collection, a fresh executor, a resume
    // elsewhere — and the source now resolves to another environment.
    std::fs::remove_dir_all(&first_output).expect("the store is the fixture's");
    let second_output = nix.realizing("bbb-env", 5);
    let (reacquired, obtained) = held
        .obtain(
            &content,
            &records,
            &provider,
            &request(&graph),
            ClockQuality::Synchronized,
        )
        .expect("a new authoritative operation realizes it again");
    assert_eq!(reacquired, RuntimeAcquisition::Resolved);
    assert_ne!(obtained.result(), first_result);

    let operations = provider_operations(&content, &records).expect("recorded history reads");
    assert_eq!(
        operations.len(),
        2,
        "the reused Waking did no provider work"
    );
    let retained = format!("{operations:?}");
    assert!(
        retained.contains(&first_output.display().to_string())
            && retained.contains(&second_output.display().to_string()),
        "both historical realizations are retained, neither reinterpreted by \
         the other: {retained}"
    );
}

/// Durable provenance carries no executor-local projection handle.
///
/// The realized output path is durable identity — measured host-independent,
/// byte-identical across two independent stores — but the closure members are
/// physical projection input for N3, and where this executor holds them is not
/// history. `RealizationFacts::of` cannot reach `userspace` at all, and this
/// measures the rest: not one closure member, and no store-internal path,
/// appears anywhere in what a result records.
#[test]
fn provenance_excludes_executor_local_projection_paths() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 6);
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");
    let facts = recorded(&RealizationFacts::of(&realization));

    assert!(
        facts.contains(&output.display().to_string()),
        "the realized output is the identity, and is recorded"
    );
    for member in realization
        .closure()
        .iter()
        .filter(|member| *member != &output)
    {
        assert!(
            !facts.contains(&member.display().to_string()),
            "a closure member reached a durable record"
        );
    }
    assert!(
        !facts.contains("bin"),
        "no path inside the realized output reaches a durable record"
    );
}

/// The generic executor's own routing reaches a Nix realization through the
/// provider-neutral seam, with nothing about Nix in its types — the same seam
/// that carries an OCI realization, one arm wider.
#[test]
fn the_provider_neutral_seam_carries_a_nix_realization() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 1);
    let graph = graph();
    let selected = select_provider(
        graph.runtime(&name("only")).expect("declared Summon"),
        &EnginePrivateLocation::named(nix.store()),
        nix.project(),
        crate::provider_history::ProviderHistory::detached(),
    );
    assert_eq!(selected.provider(), &name("nix"));

    // Routed construction reaches this host's Nix, which the gate's host does
    // not have; the seam itself is measured with the composed provider, wearing
    // the same provider-neutral type the executor holds.
    let seam: SelectedProvider = SelectedProvider::Nix(provider(&nix));
    let realization = seam
        .realize(&authority(&seam, &graph))
        .expect("the installable realizes");
    assert!(matches!(realization, SelectedRealization::Nix(_)));
    assert!(
        seam.available(&realization),
        "the realized output is still in the store"
    );
    assert_eq!(realization.class(), &name("nix-environment"));
    assert_eq!(
        realization.identity().strength(),
        RealizationStrength::Strong
    );
    assert_eq!(
        realization.userspace().len(),
        2,
        "the seam carries a Nix realization's closure projections, not one rootfs"
    );
    assert_eq!(
        realization.environment().len(),
        1,
        "and one non-secret environment contribution, in the provider-neutral vocabulary"
    );
    assert!(!realization.platform().is_empty());
    assert!(!realization.provenance().is_empty());
    assert_eq!(
        realization.provider_input(),
        None,
        "an authored installable is evaluated as written, with no input GIWRI rendered"
    );
    assert!(output.is_dir());
}

/// N3's projection law at the seam this crate owns: settled decision 2 says a
/// Nix realization's userspace is *its closure, member by member, at the exact
/// absolute paths Nix named* — never one bind of the store.
///
/// The two halves are separable and both matter. Each member appears once, at
/// its own native path, so a payload's loader finds `/nix/store/…/lib/ld.so`
/// where every binary in that closure was built to look for it. And the store
/// directory itself is never a target, so nothing unrelated that happens to
/// live on this executor's store rides in beside the closure.
#[test]
fn every_closure_member_projects_read_only_at_its_own_native_store_path() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 3);
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    let projected: Vec<&std::path::Path> = realization
        .userspace()
        .iter()
        .map(UserspaceProjection::target)
        .collect();
    assert_eq!(
        projected,
        realization.closure().iter().collect::<Vec<_>>(),
        "the projection is the stated closure, in Nix's own order, with nothing added or dropped"
    );
    assert!(
        projected.contains(&output.as_path()),
        "the realized output is a member of its own closure and is projected like any other"
    );
    for projection in realization.userspace() {
        assert_eq!(
            projection.source(),
            projection.target(),
            "a store path is projected where it already is, never relocated"
        );
        assert_eq!(
            projection.target().parent(),
            Some(nix.store()),
            "every projected member is a store path, and none is the store"
        );
    }
    assert!(
        !projected.contains(&nix.store()),
        "a whole-store bind would carry every unrelated package on this host into the Waking"
    );
}

/// The projection carries the closure and nothing about *where* an executor
/// keeps it into anything durable: the same realization that now projects four
/// paths still records their count and never their names.
#[test]
fn projecting_the_closure_adds_nothing_to_what_a_result_records() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 3);
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");
    let facts = recorded(&RealizationFacts::of(&realization));

    assert_eq!(realization.userspace().len(), 4);
    assert!(
        facts.contains(r#"Name("closure-count"): ProviderText("4")"#),
        "{facts}"
    );
    for projection in realization.userspace() {
        let named = projection.target().display().to_string();
        assert!(
            named == output.display().to_string() || !facts.contains(&named),
            "{named} reached a durable record merely because it is projected"
        );
    }
}

/// One realization locates its tooling once, and every command it issues is
/// asked of that one installation.
///
/// The origin a durable result records is the located installation's, so a
/// second resolution anywhere inside a realization would be a result that
/// names one Nix and was answered by another — a provenance gap this adapter's
/// own law forbids. The seam makes it unrepresentable rather than merely
/// avoided: nothing can be invoked without first holding a located
/// installation, and this counts what the frozen four-command surface costs in
/// locations.
#[test]
fn a_realization_locates_its_tooling_once_and_asks_it_everything() {
    let nix = Arc::new(ScriptedNix::start());
    nix.realizing("aaa-env", 2);
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    assert_eq!(
        nix.located(),
        1,
        "one realization, one located installation"
    );
    assert_eq!(
        nix.invoked(),
        4,
        "the frozen V1 command surface, all of it against that one installation"
    );
    assert_eq!(
        realization
            .provenance()
            .get(&name("realization-tool-origin"))
            .map(ToString::to_string),
        Some("stated".to_owned()),
        "the recorded origin is the located installation's own"
    );

    // A second realization is a second logical operation, and locates again:
    // the guarantee is one installation per operation, never one installation
    // for the life of the process.
    drop(
        provider
            .realize(&authority(&provider, &graph))
            .expect("the installable realizes again"),
    );
    assert_eq!(nix.located(), 2);
}

/// A closure Nix stated twice is projected once. Nix's own requisites query
/// does not repeat a path, so this is not a shape being accommodated: it is
/// the one misreading that would otherwise surface as a sandbox refusing to
/// launch — `SandboxSpec::validate` refuses a target projected twice — long
/// after the provider operation that produced it was recorded as a success.
#[test]
fn a_member_stated_twice_is_projected_once() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.store().join("aaa-env");
    std::fs::create_dir_all(output.join("bin")).expect("a realized executable environment");
    let member = nix.store().join("bbb-lib");
    std::fs::create_dir_all(&member).expect("a closure member");
    nix.realizing_exactly(&format!("{}\n", output.display()));
    nix.stating_closure(
        &output,
        // Adjacent and separated repetitions both, so what is projected is the
        // first mention of each member rather than whatever the last comparison
        // happened to reach.
        &[
            member.clone(),
            member.clone(),
            output.clone(),
            member.clone(),
        ],
    );
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    assert_eq!(
        realization
            .userspace()
            .iter()
            .map(UserspaceProjection::target)
            .collect::<Vec<_>>(),
        [member.as_path(), output.as_path()],
        "one projection per distinct member, in the order Nix first named it"
    );
}

/// §8's last two acceptance clauses, at the seam this crate owns: ordinary
/// workflow writable state is unchanged by a store-shaped realization, and
/// none of the Runtime's projections is harvestable.
///
/// The second is structural rather than filtered, and that is the claim worth
/// pinning. Harvest walks [`ExecutionView::harvest_roots`], which exist only
/// for persistence-eligible *scopes*; a Runtime projection is not a scope, has
/// no `HarvestRoot`, and there is no rule anywhere that removes store paths
/// from a harvest — because none is reachable to begin with. So a Waking over
/// a twelve-member closure retains exactly what a Waking over no realization
/// at all would: what it wrote into its own declared view.
#[test]
fn a_store_shaped_realization_leaves_the_workflows_writable_state_and_harvest_untouched() {
    // Beneath `/var/tmp` rather than `/tmp`: a real store is `/nix/store` and
    // sits beneath no GIWRI facility, and a fixture store that did would be
    // refused for a reason this test is not about.
    let nix = Arc::new(ScriptedNix::stored_beneath(std::path::Path::new(
        "/var/tmp",
    )));
    nix.realizing("aaa-env", 11);
    let graph = graph();
    let provider = provider(&nix);
    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    let held = tempfile::tempdir().expect("a temporary view");
    let out = ResolvedScope::new(
        giwri_grammar::ViewPath::new("/out").expect("an authored view path"),
        giwri_grammar::BindingKind::Create,
        held.path().join("out"),
    );
    let view = ExecutionView::new(
        held.path().to_path_buf(),
        vec![out.clone()],
        vec![HarvestRoot::new(out, Vec::new(), BTreeMap::new())],
    );
    let summon_name = name("only");
    let summon = graph
        .ritual()
        .summons
        .get(&summon_name)
        .expect("the summon is declared");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        summon,
        runtime.definition(),
        None,
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(Vec::new()),
    );

    let spec = sandbox_spec(
        &view,
        &plan,
        giwri_sandbox::SandboxKind::LinuxNamespaces,
        held.path().join("sandbox"),
        runtime_projections(&realization),
        &EffectiveEnvironment::compose(&BTreeMap::new(), &runtime.definition().env),
        SandboxSecretDelivery::none(),
        &crate::waking::StreamRouting::default(),
    );
    spec.validate()
        .expect("a closure of sibling store paths is a specification a sandbox will build");

    assert_eq!(
        spec.runtime().len(),
        12,
        "every closure member reaches the specification"
    );
    let projected: Vec<String> = spec
        .runtime()
        .iter()
        .map(|projection| projection.target().display().to_string())
        .collect();

    // The workflow's own writable state, unchanged: one scope, the one the
    // view declared, with the authority its binding kind carries.
    assert_eq!(spec.scopes().len(), 1);
    assert_eq!(spec.scopes()[0].view_path().as_node(), "/out");
    assert_eq!(spec.scopes()[0].writability(), Writability::Writable);
    assert!(
        !projected.contains(&"/out".to_owned()),
        "no projection covers the declared view"
    );

    // And the harvestable surface: the declared scope, and not one store path.
    assert_eq!(view.harvest_roots().len(), 1);
    for root in view.harvest_roots() {
        assert!(
            !projected.contains(&root.scope().view_path().as_node().to_owned()),
            "a Runtime projection became harvestable state"
        );
    }
}

// ---------------------------------------------------------------------------
// N4 — environment composition, network, and secrets over a store-shaped
// realization
// ---------------------------------------------------------------------------

/// The two Runtimes N4's least-authority half separates, both Nix-sourced and
/// both realized from the same installable: what differs between them is the
/// authority they carry, which is the whole of what is being measured.
fn separated_graph() -> ValidatedConsumerRitual {
    crate::hermetic_provider::tests::graph(&format!(
        "giwri_schema = \"{giwri_schema_version}\"\n\
         [ritual]\nname = \"nix-authority\"\ndefault-runtime = \"offline\"\n\
         entries = [\"agent\", \"offline\"]\n\
         [ritual.runtime.agent]\n\
         source = {{ nix = \"{INSTALLABLE}\" }}\ncapabilities = [\"network\"]\n\
         env = {{ SPECIMEN_RUNTIME = \"agent\" }}\n\
         secrets = [{{ ref = \"model-service\", env = \"MODEL_API_KEY\" }}]\n\
         [ritual.runtime.offline]\n\
         source = {{ nix = \"{INSTALLABLE}\" }}\ncapabilities = []\n\
         env = {{ SPECIMEN_RUNTIME = \"offline\" }}\n\
         [ritual.summon.agent]\nruntime = \"agent\"\ncommand = [\"tool\"]\n\
         [ritual.summon.offline]\nruntime = \"offline\"\ncommand = [\"tool\"]\n",
        giwri_schema_version = giwri_grammar::SCHEMA_VERSION
    ))
}

/// §9, for a store-shaped realization: the provider states `PATH` into the
/// realized output's own `bin`, and — for an output carrying no CA bundle
/// (see the test after this one) — states nothing else at all.
///
/// This is the environment half of the N0 restriction that made the Nix
/// contract tractable. A Nix Runtime source names an *executable environment*,
/// so its `bin` is Nix's own answer to "where are this realization's
/// executables" — which is why GIWRI can state it without manufacturing an FHS
/// tree or guessing where any dependency put its libraries. Every other
/// closure member stays exactly where Nix named it and is reached by the
/// loader, not by an engine-supplied search path.
///
/// The composition itself is M2.1's and unchanged: an authored entry wins a
/// name collision, and the composed key set is closed to what the two sources
/// named.
#[test]
fn the_realized_outputs_bin_is_the_whole_provider_environment_and_authored_env_wins() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 2);
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    let executables = output.join("bin").display().to_string();
    let contributed: Vec<(&str, &str)> = realization
        .environment()
        .iter()
        .map(|contribution| (contribution.name().as_str(), contribution.value().as_str()))
        .collect();
    assert_eq!(
        contributed,
        [("PATH", executables.as_str())],
        "the realized output's own bin, and not one variable more"
    );

    // Beneath an authored contract, exactly as an image's `Env` composes.
    let default = provider_default(&realization);
    let alone = EffectiveEnvironment::compose(&default, &BTreeMap::new());
    assert_eq!(alone.as_process_environment()["PATH"], executables);
    assert_eq!(
        alone.source_of("PATH"),
        Some(EnvironmentVariableSource::ProviderDefault)
    );

    let authored = BTreeMap::from([
        ("PATH".to_owned(), "/authored/bin".to_owned()),
        ("GREETING".to_owned(), "hi".to_owned()),
    ]);
    let composed = EffectiveEnvironment::compose(&default, &authored);
    assert_eq!(
        composed.as_process_environment(),
        BTreeMap::from([
            ("PATH".to_owned(), "/authored/bin".to_owned()),
            ("GREETING".to_owned(), "hi".to_owned()),
        ]),
        "an authored entry wins, and the key set is closed to the two sources"
    );
    assert_eq!(
        composed.source_of("PATH"),
        Some(EnvironmentVariableSource::Authored)
    );

    // And the contribution is live execution data, not provider provenance:
    // `RealizationFacts::of` cannot reach it, so no durable record carries a
    // path inside the realized output.
    assert!(
        !recorded(&RealizationFacts::of(&realization)).contains(&executables),
        "the environment contribution reached a durable record"
    );
}

/// A realized output carrying nixpkgs' `cacert` bundle at
/// `etc/ssl/certs/ca-bundle.crt` exports it as both `SSL_CERT_FILE` and
/// `NIX_SSL_CERT_FILE`, beside `PATH` and beneath the authored `env`.
///
/// It reads the output's own path, as `PATH` reads its `bin`, so it names no
/// other closure member and no host trust state; an author who states either
/// variable wins, exactly as one who states `PATH` does.
#[test]
fn a_realized_ca_bundle_is_exported_beneath_the_authored_env() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 1);
    let certs = output.join("etc").join("ssl").join("certs");
    std::fs::create_dir_all(&certs).expect("a writable fixture output");
    std::fs::write(
        certs.join("ca-bundle.crt"),
        b"a realization's own trust store",
    )
    .expect("a writable fixture output");
    let graph = graph();
    let provider = provider(&nix);

    let realization = provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    let executables = output.join("bin").display().to_string();
    let bundle = certs.join("ca-bundle.crt").display().to_string();
    let contributed: Vec<(&str, &str)> = realization
        .environment()
        .iter()
        .map(|contribution| (contribution.name().as_str(), contribution.value().as_str()))
        .collect();
    assert_eq!(
        contributed,
        [
            ("PATH", executables.as_str()),
            ("NIX_SSL_CERT_FILE", bundle.as_str()),
            ("SSL_CERT_FILE", bundle.as_str()),
        ],
        "the output's own bundle, under both names nixpkgs' tools read"
    );

    let default = provider_default(&realization);
    let alone = EffectiveEnvironment::compose(&default, &BTreeMap::new());
    assert_eq!(alone.as_process_environment()["SSL_CERT_FILE"], bundle);
    assert_eq!(
        alone.source_of("NIX_SSL_CERT_FILE"),
        Some(EnvironmentVariableSource::ProviderDefault)
    );

    let authored = BTreeMap::from([("SSL_CERT_FILE".to_owned(), "/authored/ca.pem".to_owned())]);
    let composed = EffectiveEnvironment::compose(&default, &authored);
    assert_eq!(
        composed.as_process_environment()["SSL_CERT_FILE"],
        "/authored/ca.pem",
        "an author who states the variable wins"
    );
    assert_eq!(
        composed.source_of("SSL_CERT_FILE"),
        Some(EnvironmentVariableSource::Authored)
    );
    assert_eq!(
        composed.as_process_environment()["NIX_SSL_CERT_FILE"],
        bundle,
        "and the name the author did not state keeps the realization's own"
    );
}

/// No ambient engine environment crosses into a Nix-backed payload.
///
/// The payload's process environment is exactly the provider's contribution
/// composed with the Runtime's authored `env`, and the sandbox specification
/// carries that map and nothing else — not this process's own variables, and
/// not the two the adapter passes to *Nix* so a subprocess can read the
/// invoking account's configuration and trust store. Those are engine-side
/// provider-acquisition state; a payload that received them would be
/// inheriting the engine's own credentials-adjacent environment through the
/// provider it was realized by.
#[test]
fn no_ambient_engine_environment_reaches_a_nix_backed_payload() {
    // Read, never set — `std::env::set_var` is `unsafe` and this workspace
    // forbids `unsafe` outright. That this process really carries the variable
    // is what makes its absence below exclusion rather than absence.
    assert!(std::env::var_os("CARGO_PKG_NAME").is_some());

    let nix = Arc::new(ScriptedNix::stored_beneath(std::path::Path::new(
        "/var/tmp",
    )));
    let output = nix.realizing("aaa-env", 1);
    let graph = separated_graph();
    let provider = provider(&nix);
    let summon_name = name("agent");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
    let realization = provider
        .realize(&authority_for(&provider, &graph, &summon_name))
        .expect("the installable realizes");

    let environment =
        EffectiveEnvironment::compose(&provider_default(&realization), &runtime.definition().env);
    let held = tempfile::tempdir().expect("a temporary view");
    let spec = spec_for(
        &graph,
        &summon_name,
        held.path(),
        &realization,
        &environment,
    );

    assert_eq!(
        spec.environment(),
        &BTreeMap::from([
            ("PATH".to_owned(), output.join("bin").display().to_string()),
            ("SPECIMEN_RUNTIME".to_owned(), "agent".to_owned()),
        ]),
        "the payload is told the composed environment, entire"
    );
    for ambient in ["CARGO_PKG_NAME", "HOME", "NIX_SSL_CERT_FILE", "PWD", "USER"] {
        assert!(
            !spec.environment().contains_key(ambient),
            "{ambient} crossed from the engine into the payload"
        );
    }
}

/// One invocation with the engine-held root elided, so two realizations can be
/// compared on everything a payload's own declaration could have changed.
fn without_the_held_root(invocation: &str) -> String {
    let mut said: Vec<&str> = invocation.split(' ').collect();
    if let Some(option) = said.iter().position(|word| *word == "--out-link") {
        said[option + 1] = "<the engine-held root>";
    }
    said.join(" ")
}

/// §12's last clause: the network the provider used to *acquire* a realization
/// is engine authority, and grants a payload nothing.
///
/// Nix substitution reaches a binary cache, and it does so at
/// `RuntimeResolution` time in engine context — before any Waking exists to
/// have authority at all. So the two facts this measures are separable and
/// both hold: a Runtime that declares no `network` still realizes, over a
/// provider operation that really did run the substituting command; and the
/// specification its payload would run under is `Denied` regardless. The
/// command surface itself is the evidence that the payload's declaration
/// changes nothing about acquisition — the invocations are identical, argument
/// for argument, under both authorities, save the engine-held root each
/// realization is built into. That one argument is keyed by the durable
/// operation that authorized the realization, so two separate authoritative
/// operations name two different links by design; it is the root doing its
/// job, not acquisition varying with what a payload declared.
#[test]
fn provider_acquisition_network_is_independent_of_the_payloads_network_authority() {
    let nix = Arc::new(ScriptedNix::stored_beneath(std::path::Path::new(
        "/var/tmp",
    )));
    nix.realizing("aaa-env", 1);
    let graph = separated_graph();
    let provider = provider(&nix);
    let held = tempfile::tempdir().expect("a temporary view");

    let mut specs = Vec::new();
    let mut surfaces = Vec::new();
    for summon_name in [name("offline"), name("agent")] {
        let before = nix.invoked();
        let realization = provider
            .realize(&authority_for(&provider, &graph, &summon_name))
            .expect("a Runtime with no network authority still realizes");
        let asked: Vec<String> = nix
            .invocations()
            .split_off(before)
            .iter()
            .map(|invocation| without_the_held_root(&invocation.to_string()))
            .collect();
        assert!(
            asked.iter().any(|invocation| invocation.contains("build")),
            "the substituting command really ran: {asked:?}"
        );
        let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");
        let environment = EffectiveEnvironment::compose(
            &provider_default(&realization),
            &runtime.definition().env,
        );
        specs.push(spec_for(
            &graph,
            &summon_name,
            &held.path().join(summon_name.as_str()),
            &realization,
            &environment,
        ));
        surfaces.push(asked);
    }

    assert_eq!(
        surfaces[0], surfaces[1],
        "the provider asked Nix for exactly the same thing under both payload authorities"
    );
    assert_eq!(specs[0].network(), NetworkAuthority::Denied);
    assert_eq!(specs[1].network(), NetworkAuthority::Granted);
    assert_eq!(
        specs[0].runtime(),
        specs[1].runtime(),
        "and both received the same realization, acquired the same way"
    );
}

/// The engine-private vault, holding the one credential the `agent` Runtime
/// declares.
#[derive(Debug)]
struct Vault {
    held: BTreeMap<Name, String>,
}

impl SecretSource for Vault {
    fn class(&self) -> &'static str {
        "specimen-nix-vault"
    }

    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved> {
        let _ = authority.waking();
        self.held
            .get(reference)
            .map_or(Err(SecretUnresolved::Unconfigured), |held| {
                Ok(SecretValue::new(held.clone()))
            })
    }
}

/// §8.4, over a store-shaped realization: a delivered secret reaches the
/// payload and nothing else at all.
///
/// The Nix-shaped path has one durable surface OCI's does not — provider
/// provenance stating an installable, a tool version, and a closure size — and
/// this measures that a credential is absent from it exactly as it is absent
/// from the resolution and result records themselves. What a payload receives
/// is unchanged: the value is in the delivery, never in the composed non-secret
/// environment that a Waking body retains the provenance of.
#[test]
fn a_delivered_secret_reaches_the_payload_and_no_durable_record_of_the_realization() {
    const CREDENTIAL: &str = "specimen-MODELMARKER-b16f00d";

    let nix = Arc::new(ScriptedNix::stored_beneath(std::path::Path::new(
        "/var/tmp",
    )));
    nix.realizing("aaa-env", 2);
    let graph = separated_graph();
    let provider = provider(&nix);
    let engine = tempfile::tempdir().expect("a temporary engine root");
    let content = ContentStore::new(
        LocalObjectStore::create(&engine.path().join("content")).expect("a writable engine root"),
    );
    let records = MemoryRecordRegistry::new();
    let summon_name = name("agent");
    let runtime = effective_runtime(graph.ritual(), &summon_name).expect("declared Summon");

    let obtained = resolve_runtime(
        &content,
        &records,
        &provider,
        &ResolutionRequest::new(
            runtime,
            ExecutionContinuationId::generate(),
            ExecutorInstanceId::generate(),
        ),
        ClockQuality::Synchronized,
    )
    .expect("the installable realizes");

    let vault = Vault {
        held: BTreeMap::from([(name("model-service"), CREDENTIAL.to_owned())]),
    };
    let delivered = deliver_secrets_into_sandbox(
        resolve_runtime_secrets(
            &authorized_waking(&content, &records),
            runtime,
            &runtime.definition().secrets,
            &vault,
        )
        .expect("the vault answers the one reference this Runtime declares"),
    )
    .expect("an environment-delivered secret needs no path at all");

    let environment = EffectiveEnvironment::compose(
        &provider_default(obtained.realization()),
        &runtime.definition().env,
    );
    let spec = spec_delivering(
        &graph,
        &summon_name,
        &engine.path().join("waking"),
        obtained.realization(),
        &environment,
        delivered.delivery().clone(),
    );

    // The payload receives it, once, through the delivery.
    assert_eq!(
        spec.secrets()
            .environment()
            .get("MODEL_API_KEY")
            .expect("the declared secret is delivered")
            .expose_for_delivery(),
        CREDENTIAL
    );

    // And nowhere else: not in the realization's own provenance, not in what a
    // result records about it, not in the composed non-secret environment or
    // the provenance a Waking body retains of it, and not in one durable byte
    // this specimen wrote.
    let realization = obtained.realization();
    for surface in [
        format!("{:?}", realization.provenance()),
        format!("{:?}", realization.platform()),
        recorded(&RealizationFacts::of(realization)),
        format!("{:?}", spec.environment()),
        format!("{:?}", environment.provenance()),
        format!("{:?}", delivered.paths()),
    ] {
        assert!(
            !surface.contains(CREDENTIAL),
            "a secret value reached an ordinary surface: {surface}"
        );
    }
    assert_no_durable_byte_holds(&engine.path().join("content"), CREDENTIAL);
}

/// Every durable byte beneath `root` is read, and none of them holds `secret`.
///
/// The walk — and the guard that fails an empty tree rather than passing
/// silently — is `crate::durable_scan`'s, so this states only the claim.
fn assert_no_durable_byte_holds(root: &Path, secret: &str) {
    crate::durable_scan::scan_durable_tree(root, &|named: &str, held: &[u8]| {
        assert!(
            !String::from_utf8_lossy(held).contains(secret),
            "a secret value reached {named}"
        );
    });
}

/// The reclamation half of the root's story, measured against the production
/// realization path rather than against a hand-built directory.
///
/// `crate::hermetic_store_resolution`'s "what holds the realization still"
/// section used to end "the root is never released in V1". It is released now,
/// by explicit operator action and nothing else, and what makes that safe is
/// this: the next ordinary authoritative operation writes the root again, at
/// the same output, through the same four commands, with no reconciliation
/// step anywhere. Nothing about the released operation's durable records
/// changes, and the second operation is constrained by the pinned Runtime
/// definition rather than by the first.
#[test]
fn a_released_root_is_written_again_by_the_next_ordinary_realization() {
    let nix = Arc::new(ScriptedNix::start());
    let output = nix.realizing("aaa-env", 3);
    let cache = tempfile::tempdir().expect("a temporary provider cache");
    let roots = cache.path().join(crate::hermetic_provider::HELD_ROOTS);
    let provider = NixRuntimeProvider::composing(
        Box::new(Arc::clone(&nix)),
        nix.store().to_path_buf(),
        EnginePrivateLocation::named(roots.clone()),
        nix.configuration().to_path_buf(),
        nix.project().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    );
    let (content, records) = stores();
    let graph = graph();

    let obtained = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Unknown,
    )
    .expect("the installable realizes");
    assert_eq!(held_roots(&roots), vec![output.clone()]);
    let before = giwri_store::RecordRegistry::enumerate(&records, None)
        .expect("an open registry")
        .len();

    // No Waking ever named this operation's result, so it ages by its own
    // authorization — and a year is well past any threshold an operator
    // would state.
    let long_after = ObservationTimestamp::new(
        ObservationTimestamp::observe(ClockQuality::Unknown).utc_ms() + 365 * 86_400_000,
        ClockQuality::Unknown,
    );
    let released = crate::runtime_cache_reclamation::stage_reclamation(
        &content,
        &records,
        &EnginePrivateLocation::named(cache.path()),
        crate::runtime_cache_reclamation::IdleThreshold::of_days(7).expect("a threshold"),
        long_after,
    )
    .expect("the recorded history reads")
    .remove();

    assert_eq!(
        released.counted(crate::runtime_cache_reclamation::Disposition::Released),
        1
    );
    assert!(
        held_roots(&roots).is_empty(),
        "the engine holds nothing now"
    );
    assert_eq!(
        giwri_store::RecordRegistry::enumerate(&records, None)
            .expect("an open registry")
            .len(),
        before,
        "releasing a root records nothing and removes nothing from history"
    );

    let again = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Unknown,
    )
    .expect("the same installable realizes again");

    assert_eq!(
        again.realization().identity(),
        obtained.realization().identity(),
        "a locked installable realizes to the same output after the root is released"
    );
    assert_eq!(
        held_roots(&roots),
        vec![output],
        "and the ordinary production path roots it again, with no repair step"
    );
}

/// What each engine-held root beneath `roots` points at, sorted.
///
/// The directory is read rather than probed for: the adapter establishes it
/// before Nix is asked for anything, so a specimen that could not read it has
/// measured something other than what it meant to.
#[cfg(test)]
fn held_roots(roots: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut targets: Vec<std::path::PathBuf> = std::fs::read_dir(roots)
        .expect("the adapter established this directory before building")
        .flatten()
        .filter_map(|entry| std::fs::read_link(entry.path()).ok())
        .collect();
    targets.sort();
    targets
}

/// A Nix installation that is a real program rather than an in-process
/// script: it runs as a separately executed child, as `nix` does, and does
/// what `nix build --out-link` does with the name it is handed — writes the
/// link there itself.
///
/// [`ScriptedNix`] cannot measure this. It writes the out-link *in this
/// process*, where a `/proc/self/fd/<n>` name resolves through this process's
/// own descriptor table and so always works; the real tool resolves the same
/// name against its own table, where it names nothing.
fn separately_executed_nix(store: &Path, output: &Path) -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt as _;
    let installation = tempfile::tempdir().expect("an installation directory");
    let bin = installation.path().join("bin");
    std::fs::create_dir(&bin).expect("a tool directory");
    let output = output.display();
    let script = format!(
        "#!/bin/sh\n\
         [ \"$1\" = --extra-experimental-features ] && shift 2\n\
         case \"$1\" in\n\
         build) [ \"$2\" = --out-link ] || exit 2; ln -s '{output}' \"$3\" || exit 1; \
         echo '{output}' ;;\n\
         --query) echo \"$3\" ;;\n\
         config) echo '{FIXTURE_SYSTEM}' ;;\n\
         --version) echo '{FIXTURE_VERSION}' ;;\n\
         *) exit 2 ;;\n\
         esac\n"
    );
    for tool in ["nix", "nix-store"] {
        let path = bin.join(tool);
        std::fs::write(&path, &script).expect("a tool");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
            .expect("an executable tool");
    }
    assert!(store.is_dir(), "the store the tool realizes into exists");
    installation
}

/// The out-link a realization asks for is written by `nix`, a separately
/// executed program, so it must be named the way that program can resolve.
///
/// An anchored project's caches are rooted at the anchor's `/proc/self/fd/<n>`
/// name, and the held roots beneath it inherited that prefix: the real `nix
/// build` was handed `--out-link /proc/self/fd/3/.giwri/runtime/…`, resolved
/// it against its own descriptor table, and every Nix-sourced Waking in a held
/// project failed as `nix_installable_unrealized`. The provider is rooted here
/// exactly as `Executor` roots it, and the tool is a real child process.
#[test]
fn a_realization_beneath_a_held_project_names_an_out_link_nix_can_write() {
    let project = tempfile::tempdir().expect("a project");
    let anchored = crate::ProjectAnchor::open(project.path()).expect("the project opens");
    let store = tempfile::tempdir().expect("a store");
    let output = store.path().join("aaa-env");
    std::fs::create_dir_all(output.join("bin")).expect("a realized environment");
    let configuration = tempfile::tempdir().expect("a configuration directory");
    let installation = separately_executed_nix(store.path(), &output);

    let cache = crate::MaterializationCache::under_anchored(&anchored);
    let provider = NixRuntimeProvider::composing(
        Box::new(HostNix::searching(NixSearch::new(
            Some(installation.path().join("bin/nix")),
            Vec::new(),
        ))),
        store.path().to_path_buf(),
        crate::runtime_cache_reclamation::provider_cache_beneath(cache.engine_root())
            .join(crate::hermetic_provider::HELD_ROOTS),
        configuration.path().to_path_buf(),
        cache.project_root().to_path_buf(),
        crate::provider_history::ProviderHistory::detached(),
    );
    let (content, records) = stores();
    let graph = graph();

    let obtained = resolve_runtime(
        &content,
        &records,
        &provider,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .expect("the installable realizes beneath a held project");

    assert_eq!(
        obtained.realization().identity(),
        &RealizationIdentity::Strong(
            crate::runtime_realization::ProviderText::new(&output.display().to_string())
                .expect("a store path is statable")
        )
    );
    assert_eq!(
        held_roots(&project.path().join(".giwri/runtime/nix-held-roots")),
        vec![output],
        "the tool wrote the garbage-collection root inside the held project"
    );
}
