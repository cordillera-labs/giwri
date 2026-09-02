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
use crate::execution_view::{ExecutionView, HarvestRoot, ResolvedScope};
use crate::hermetic_provider::tests::{authority, nix_sourced_graph};
use crate::hermetic_provider::{
    NixRuntimeProvider, SelectedProvider, SelectedRealization, select_provider,
};
use crate::hermetic_store_fixture::{FIXTURE_SYSTEM, FIXTURE_VERSION, ScriptedNix};
use crate::hermetic_store_resolution::{
    AMBIGUOUS_OUTPUT, CLOSURE_UNSTATED, INTERRUPTED, PROVENANCE_UNSTATED, TOOLING_UNAVAILABLE,
    UNREALIZED,
};
use crate::hermetic_store_tooling::{
    HostNix, NixInvocation, NixOrigin, NixSearch, NixTool, NixTooling,
};
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_fixture::name;
use crate::runtime_realization::{
    ProviderRefusal, RealizationFacts, RealizationIdentity, RealizationStrength, RuntimeProvider,
    RuntimeRealization, UserspaceProjection,
};
use crate::runtime_resolution::{
    HeldRuntimes, ProviderOperationState, ResolutionRequest, RuntimeAcquisition,
    provider_operations, record_runtime_resolution, resolve_runtime,
};
use crate::view_assembly::ViewSpec;
use crate::waking::{runtime_projections, sandbox_spec};
use giwri_core::{
    ActivationId, ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    RecordId, RecordKind,
};
use giwri_definition::{ValidatedRitual, effective_runtime};
use giwri_sandbox::{SecretDelivery as SandboxSecretDelivery, Writability};
use giwri_store::{AssumedDurable, ContentStore, MemoryObjectStore, MemoryRecordRegistry};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

/// The authored installable every test here declares. It is carried, never
/// interpreted: settled decision 1 keeps GIWRI out of Nix's own grammar.
const INSTALLABLE: &str = "./runtime#offline";

/// A provider composing `nix`, over the store that fixture realizes into.
fn provider(nix: &Arc<ScriptedNix>) -> NixRuntimeProvider {
    NixRuntimeProvider::composing(Box::new(Arc::clone(nix)), nix.store().to_path_buf())
}

/// A Ritual pinning a Nix-sourced Runtime.
fn graph() -> ValidatedRitual {
    nix_sourced_graph(INSTALLABLE)
}

fn request(graph: &ValidatedRitual) -> ResolutionRequest<'_> {
    ResolutionRequest::new(
        effective_runtime(graph, &name("only")).expect("declared Summon"),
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
            .get(&name("realization-tool"))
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
    assert!(realization.environment().is_empty());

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
    provider
        .realize(&authority(&provider, &graph))
        .expect("the installable realizes");

    // The frozen V1 command surface, as text, in order — and nothing else.
    let asked: Vec<String> = nix.invocations().iter().map(ToString::to_string).collect();
    assert_eq!(
        asked,
        vec![
            format!("nix build --no-link --print-out-paths --no-write-lock-file -- {INSTALLABLE}"),
            format!("nix-store --query --requisites {}", output.display()),
            "nix config show system".to_owned(),
            "nix --version".to_owned(),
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
        "--option",
    ] {
        assert!(
            !asked.iter().any(|line| line.contains(refused)),
            "{refused} reached a Nix invocation"
        );
    }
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

    nix.failing("error: flake 'flake:nixpkgs' does not provide attribute 'nosuch'");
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
    // provider, which authored source, and what the tool last said.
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
    assert!(
        refusal
            .provenance()
            .get(&name("detail"))
            .is_some_and(|detail| detail.as_str().contains("does not provide attribute")),
        "what Nix last said is carried into the durable failed result"
    );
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
            .is_some_and(|detail| detail.as_str().contains("nix build")),
        "the refusal names the invocation that could not be made"
    );

    // And the fixture answers only the V1 command surface, so a fifth command
    // added to this adapter would fail loudly here rather than pass silently.
    let working = Arc::new(ScriptedNix::start());
    assert!(
        working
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

    nix.failing("error: cannot evaluate this flake");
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
        nix.store(),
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
    assert!(realization.environment().is_empty());
    assert!(!realization.platform().is_empty());
    assert!(!realization.provenance().is_empty());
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
    nix.stating_closure(&output, &[member.clone(), member.clone(), output.clone()]);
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
        giwri_definition::ViewPath::new("/out").expect("an authored view path"),
        giwri_definition::BindingKind::Create,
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
    let runtime = effective_runtime(&graph, &summon_name).expect("declared Summon");
    let plan = ActivationPlan::of_summon(
        ActivationId::generate(),
        ExecutionContinuationId::generate(),
        summon_name,
        summon,
        runtime.definition(),
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(Vec::new()),
    );

    let spec = sandbox_spec(
        &view,
        &plan,
        held.path().join("sandbox"),
        runtime_projections(&realization),
        &EffectiveEnvironment::compose(&BTreeMap::new(), &runtime.definition().env),
        SandboxSecretDelivery::none(),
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
