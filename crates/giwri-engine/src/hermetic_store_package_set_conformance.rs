//! The package-set laws of `agent-plans/2026-12-04-nix-runtime-definitions.md`,
//! measured through the Nix adapter's own command surface.
//!
//! Every test here drives the real adapter — the real pin lookup over a real
//! recorded history, the real rendering, the real preserve-then-write order,
//! the real argument vectors and refusal pieces — against
//! [`crate::hermetic_store_fixture`]'s scripted Nix, exactly as
//! `crate::hermetic_store_conformance` does for an authored installable. What
//! a real Nix does with the rendered expression was measured by hand in the
//! plan's Step 0, and is measured again by
//! `crates/giwri-engine/tests/real_nix_package_set.rs` on a host that has one.

use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_provider::tests::{NIXPKGS_REVISION, package_set_graph};
use crate::hermetic_provider::{HELD_ROOTS, NIX_INPUTS, NixRuntimeProvider};
use crate::hermetic_store_expression::{NixpkgsPin, render};
use crate::hermetic_store_fixture::ScriptedNix;
use crate::hermetic_store_resolution::{
    INPUT_UNWRITABLE, PIN_DIVERGENT, PIN_MALFORMED, UNFETCHABLE, UNREALIZED, UNRECORDABLE,
    shell_word,
};
use crate::hermetic_store_tooling::NixTool;
use crate::provider_history::ProviderHistory;
use crate::runtime_fixture::{WholeTreeRuntime, name};
use crate::runtime_realization::{
    PROVIDER_TEXT_LIMIT, ProviderRefusal, ProviderText, RealizationFacts, RuntimeProvider,
};
use crate::runtime_resolution::{
    ResolutionRequest, RuntimeResolutionResult, record_runtime_resolution,
    record_runtime_resolution_result, resolve_runtime,
};
use giwri_domain::{
    ClockQuality, ContentDigest, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp,
    RecordId, RecordKind, render_bare_hex,
};
use giwri_grammar::{NixAttributePath, NixPackageSet, NixpkgsRevision};
use giwri_ritual::{ValidatedConsumerRitual, effective_runtime};
use giwri_store::{
    AssumedDurable, ContentStore, LocalObjectStore, MemoryObjectStore, MemoryRecordRegistry,
    PhysicalObjectStore, RecordRegistry,
};
use std::path::Path;
use std::sync::Arc;

/// The pin Step 0 measured `nix-prefetch-url` printing for [`NIXPKGS_REVISION`].
const PIN: &str = "0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6";

/// A second, different pin, as an independently pinned history would carry.
const OTHER_PIN: &str = "1zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz";

/// The packages most specimens declare.
const PACKAGES: [&str; 3] = ["coreutils", "bashInteractive", "python3Packages.numpy"];

type MemoryStore = ContentStore<AssumedDurable<MemoryObjectStore>>;

fn stores() -> (MemoryStore, MemoryRecordRegistry) {
    (
        ContentStore::new(AssumedDurable::new(MemoryObjectStore::new())),
        MemoryRecordRegistry::new(),
    )
}

/// A provider composing `nix`, laid out as `Executor` lays one out — roots and
/// rendered inputs beneath `<project>/.giwri/runtime` — and recording into
/// `history`.
fn provider<'h>(nix: &Arc<ScriptedNix>, history: ProviderHistory<'h>) -> NixRuntimeProvider<'h> {
    NixRuntimeProvider::composing(
        Box::new(Arc::clone(nix)),
        nix.store().to_path_buf(),
        runtime_storage(nix).join(HELD_ROOTS),
        nix.configuration().to_path_buf(),
        nix.project().to_path_buf(),
        history,
    )
}

fn runtime_storage(nix: &ScriptedNix) -> EnginePrivateLocation {
    EnginePrivateLocation::beneath(nix.project(), ".giwri/runtime")
}

fn request(graph: &ValidatedConsumerRitual) -> ResolutionRequest<'_> {
    ResolutionRequest::new(
        effective_runtime(graph.ritual(), &name("only")).expect("declared Summon"),
        ExecutionContinuationId::generate(),
        ExecutorInstanceId::generate(),
    )
}

/// Runs one whole authoritative operation over `content`/`registry`.
fn resolve<P: PhysicalObjectStore, R: RecordRegistry>(
    nix: &Arc<ScriptedNix>,
    content: &ContentStore<P>,
    registry: &R,
    graph: &ValidatedConsumerRitual,
) -> Result<RealizationFacts, ProviderRefusal> {
    let provider = provider(nix, ProviderHistory::of(content, registry));
    resolve_runtime(
        content,
        registry,
        &provider,
        &request(graph),
        ClockQuality::Synchronized,
    )
    .map(|obtained| RealizationFacts::of(obtained.realization()))
    .map_err(|error| error.refusal().expect("a provider refusal").clone())
}

fn stated(facts: &crate::runtime_realization::ProviderFacts, fact: &str) -> Option<String> {
    facts.get(&name(fact)).map(ToString::to_string)
}

/// The exact bytes a set renders to under `pin`.
fn rendered(packages: &[&str], pin: &str) -> String {
    render(
        &NixPackageSet::new(
            NixpkgsRevision::parse(NIXPKGS_REVISION).expect("a revision"),
            packages
                .iter()
                .map(|package| NixAttributePath::parse(package).expect("a path"))
                .collect(),
        )
        .expect("a bounded set"),
        &NixpkgsPin::parse(pin).expect("a pin"),
    )
}

/// The first resolution of a revision asks for its pin — after the durable
/// authority, of the located installation, with the frozen argv — and records
/// that it fetched it. The build that follows evaluates a file GIWRI wrote,
/// named by `--file`, and the result names those exact bytes.
#[test]
fn a_first_resolution_prefetches_after_authority_and_records_fetched() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let output = nix.realizing("aaa-env", 2);
    let (content, registry) = stores();
    let graph = package_set_graph(&PACKAGES);

    let facts = resolve(&nix, &content, &registry, &graph).expect("the package set realizes");

    let asked: Vec<String> = nix.invocations().iter().map(ToString::to_string).collect();
    assert_eq!(asked.len(), 5, "{asked:?}");
    assert_eq!(
        asked[0],
        format!(
            "nix-prefetch-url --unpack --name source --type sha256 \
             https://github.com/NixOS/nixpkgs/archive/{NIXPKGS_REVISION}.tar.gz"
        ),
        "the pin is asked for first, and only once the operation is authorized"
    );
    let build = &nix.invocations()[1];
    assert_eq!(build.tool(), NixTool::Nix);
    let arguments: Vec<&str> = build.arguments().iter().map(String::as_str).collect();
    assert_eq!(
        arguments[..3],
        ["--extra-experimental-features", "nix-command", "build"]
    );
    assert_eq!(arguments[3], "--out-link");
    assert_eq!(
        arguments[5..10].join(" "),
        "--print-out-paths --option sandbox true --file",
        "the one forced setting, and the file GIWRI wrote"
    );
    assert_eq!(arguments.len(), 11, "{arguments:?}");
    for forbidden in ["--", "--impure", "--expr", "--no-write-lock-file"] {
        assert!(!arguments.contains(&forbidden), "{forbidden}");
    }
    assert_eq!(
        asked[2],
        format!("nix-store --query --requisites {}", output.display())
    );

    let provenance = facts.provenance();
    assert_eq!(
        stated(provenance, "nixpkgs-rev").as_deref(),
        Some(NIXPKGS_REVISION)
    );
    assert_eq!(stated(provenance, "nixpkgs-sha256").as_deref(), Some(PIN));
    assert_eq!(
        stated(provenance, "nixpkgs-sha256-origin").as_deref(),
        Some("fetched")
    );
    assert_eq!(stated(provenance, "package-count").as_deref(), Some("3"));
    assert_eq!(
        stated(provenance, "expression-layout").as_deref(),
        Some("1")
    );
    assert_eq!(
        stated(provenance, "source"),
        None,
        "a set is not an installable"
    );

    let given = facts.provider_input().expect("the result names its input");
    let preserved = content.load(&given).expect("the input is preserved");
    assert_eq!(preserved, rendered(&PACKAGES, PIN).as_bytes());
    assert_eq!(
        nix.evaluated(),
        vec![preserved],
        "what Nix was handed is exactly what the result names"
    );
    assert_eq!(
        arguments[10],
        runtime_storage(&nix)
            .join(NIX_INPUTS)
            .path()
            .join(format!("{}.nix", render_bare_hex(given.bytes())))
            .display()
            .to_string()
    );
}

/// A pin any authorized, successful result of this provider recorded for the
/// revision — under another definition entirely — is reused without asking, and
/// the result says so. Reproducing from the merged history renders identical
/// bytes and yields the same output path.
#[test]
fn a_pin_recorded_under_another_definition_is_reused_and_records_recorded() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.realizing("aaa-env", 1);
    let (content, registry) = stores();
    resolve(&nix, &content, &registry, &package_set_graph(&["git"])).expect("realizes");
    let asked_first = nix.invoked();

    let other = package_set_graph(&PACKAGES);
    let facts = resolve(&nix, &content, &registry, &other).expect("realizes again");
    let asked: Vec<_> = nix.invocations()[asked_first..].to_vec();
    assert!(
        asked
            .iter()
            .all(|invocation| invocation.tool() != NixTool::NixPrefetchUrl),
        "a recorded pin is not asked for again: {asked:?}"
    );
    assert_eq!(
        stated(facts.provenance(), "nixpkgs-sha256-origin").as_deref(),
        Some("recorded")
    );
    assert_eq!(
        stated(facts.provenance(), "nixpkgs-sha256").as_deref(),
        Some(PIN)
    );
    assert_eq!(
        content
            .load(&facts.provider_input().expect("named"))
            .expect("preserved"),
        rendered(&PACKAGES, PIN).as_bytes()
    );
}

/// Records one result the pin lookup must pass over or must read, as named.
fn record_result<P: PhysicalObjectStore, R: RecordRegistry>(
    content: &ContentStore<P>,
    registry: &R,
    provider: &str,
    authorized: bool,
    facts: &[(&str, &str)],
) -> RecordId {
    let resolution = if authorized {
        let queued = crate::runtime_fixture::QueuedProvider::<WholeTreeRuntime>::answering(
            provider,
            Vec::new(),
        );
        let graph = package_set_graph(&["git"]);
        let (resolution, _) = record_runtime_resolution(
            content,
            registry,
            &queued,
            &request(&graph),
            ObservationTimestamp::observe(ClockQuality::Unknown),
        )
        .expect("durable");
        resolution.id()
    } else {
        RecordId::generate(RecordKind::RuntimeResolution)
    };
    let result = RuntimeResolutionResult::resolved(
        RecordId::generate(RecordKind::RuntimeResolutionResult),
        resolution,
        RealizationFacts::of(&WholeTreeRuntime::exactly("sha256:aaa", "/held").stating(facts)),
        ObservationTimestamp::observe(ClockQuality::Unknown),
    );
    record_runtime_resolution_result(content, registry, &result).expect("durable");
    result.id()
}

/// Pins only count from authorized, successful results of this provider: a
/// failed result states none, another provider's is another provider's
/// business, and one whose authorization this history does not hold
/// authorized nothing. Each would otherwise have refused this resolution as
/// malformed or divergent.
#[test]
fn pins_from_failed_unauthorized_or_foreign_results_are_ignored() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let (content, registry) = stores();
    record_result(
        &content,
        &registry,
        "oci",
        true,
        &[
            ("nixpkgs-rev", NIXPKGS_REVISION),
            ("nixpkgs-sha256", "garbage"),
        ],
    );
    record_result(
        &content,
        &registry,
        "nix",
        false,
        &[
            ("nixpkgs-rev", NIXPKGS_REVISION),
            ("nixpkgs-sha256", OTHER_PIN),
        ],
    );
    let failed_resolution = {
        nix.failing();
        let refused = resolve(&nix, &content, &registry, &package_set_graph(&["git"]))
            .expect_err("the first build fails");
        assert_eq!(refused.code(), &name(UNREALIZED));
        refused
    };
    assert_eq!(
        stated(failed_resolution.provenance(), "nixpkgs-sha256-origin").as_deref(),
        Some("fetched"),
        "nothing recorded was a pin this resolution could use"
    );

    nix.realizing("aaa-env", 1);
    let facts = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect("the set realizes");
    assert_eq!(
        stated(facts.provenance(), "nixpkgs-sha256-origin").as_deref(),
        Some("fetched"),
        "a failed result recorded no pin to reuse either"
    );
}

/// A recorded pin is merged-in history about to become code, so it is held to
/// the check a fresh one is — and a malformed one refuses before anything is
/// asked of Nix.
#[test]
fn a_malformed_recorded_pin_refuses_before_nix_is_asked_anything() {
    let hostile = "\"; builtins.getEnv \"HOME";
    for malformed in [
        vec![
            ("nixpkgs-rev", NIXPKGS_REVISION),
            ("nixpkgs-sha256", hostile),
        ],
        vec![("nixpkgs-rev", NIXPKGS_REVISION)],
    ] {
        let nix = Arc::new(ScriptedNix::start());
        nix.prefetching(PIN);
        let (content, registry) = stores();
        let recorded = record_result(&content, &registry, "nix", true, &malformed);
        let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
            .expect_err("a malformed pin is refused");
        assert_eq!(refusal.code(), &name(PIN_MALFORMED));
        assert!(
            stated(refusal.provenance(), "detail")
                .is_some_and(|detail| detail.contains(&recorded.to_string())),
            "{refusal:?}"
        );
        assert!(
            !format!("{refusal:?}").contains("getEnv"),
            "the value is not echoed"
        );
        assert_eq!(refusal.provider_input(), None, "nothing was rendered");
        assert_eq!(nix.invoked(), 0, "not one invocation");
    }
}

/// Two histories that pinned one revision independently and disagree are
/// refused, naming every pin and the result that recorded it — never resolved
/// by recency — and no build runs.
#[test]
fn divergent_recorded_pins_refuse_naming_both_and_build_nothing() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let (content, registry) = stores();
    let first = record_result(
        &content,
        &registry,
        "nix",
        true,
        &[("nixpkgs-rev", NIXPKGS_REVISION), ("nixpkgs-sha256", PIN)],
    );
    let second = record_result(
        &content,
        &registry,
        "nix",
        true,
        &[
            ("nixpkgs-rev", NIXPKGS_REVISION),
            ("nixpkgs-sha256", OTHER_PIN),
        ],
    );
    // A third result agreeing with the first is counted, not listed.
    record_result(
        &content,
        &registry,
        "nix",
        true,
        &[("nixpkgs-rev", NIXPKGS_REVISION), ("nixpkgs-sha256", PIN)],
    );
    let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect_err("divergent pins are refused");
    assert_eq!(refusal.code(), &name(PIN_DIVERGENT));
    assert!(
        stated(refusal.provenance(), "divergent-pin-1")
            .is_some_and(|pin| pin.starts_with(PIN) && pin.ends_with(" and 1 more")),
        "{refusal:?}"
    );
    assert!(
        stated(refusal.provenance(), "divergent-pin-2")
            .is_some_and(|pin| pin == format!("{OTHER_PIN} recorded by {second}")),
        "{refusal:?}"
    );
    let rendered = format!("{refusal:?}");
    for named in [PIN, OTHER_PIN, &first.to_string(), &second.to_string()] {
        assert!(rendered.contains(named), "{named} in {rendered}");
    }
    assert!(
        stated(refusal.provenance(), "detail")
            .is_some_and(|detail| detail.contains("change 'nixpkgs' to another revision")),
        "the refusal states the recovery: {rendered}"
    );
    assert_eq!(nix.invoked(), 0, "no build runs");
}

/// A prefetch that refuses, or that prints anything but one valid pin, is
/// refused rather than parsed — and nothing is built on it.
#[test]
fn a_prefetch_that_fails_or_says_something_else_is_unfetchable() {
    for printed in [None, Some("not-a-hash"), Some(&*format!("{PIN}\n{PIN}"))] {
        let nix = Arc::new(ScriptedNix::start());
        if let Some(printed) = printed {
            nix.prefetching(printed);
        }
        let (content, registry) = stores();
        let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
            .expect_err("no pin, no build");
        assert_eq!(refusal.code(), &name(UNFETCHABLE), "{printed:?}");
        assert_eq!(refusal.provider_input(), None);
        assert!(
            nix.invocations()
                .iter()
                .all(|invocation| invocation.tool() == NixTool::NixPrefetchUrl),
            "nothing is built on a pin that was not obtained"
        );
        assert!(
            !format!("{refusal:?}").contains("not-a-hash"),
            "what the tool printed is refused, not echoed"
        );
    }
}

/// A prefetch tool that will not run at all is the installation being
/// unusable, which is refused as such — and nothing is built.
#[test]
fn a_prefetch_tool_that_will_not_run_refuses_as_unavailable() {
    let nix = Arc::new(ScriptedNix::start());
    nix.breaking();
    let (content, registry) = stores();
    let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect_err("no pin, no build");
    assert_eq!(
        refusal.code(),
        &name(crate::hermetic_store_resolution::TOOLING_UNAVAILABLE)
    );
    assert_eq!(refusal.provider_input(), None);
    assert!(nix.evaluated().is_empty());
}

/// A package set whose realization cannot be rooted is refused before a pin
/// is asked for, exactly as an installable is: nothing is fetched for a
/// realization this engine could not keep.
#[test]
fn a_package_set_that_cannot_be_rooted_asks_for_nothing() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let runtime = runtime_storage(&nix).path();
    std::fs::create_dir_all(&runtime).expect("a writable project");
    std::fs::write(runtime.join(HELD_ROOTS), "not a directory").expect("a blocking file");
    let (content, registry) = stores();
    let refusal =
        resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES)).expect_err("refused");
    assert_eq!(
        refusal.code(),
        &name(crate::hermetic_store_resolution::UNROOTED)
    );
    assert_eq!(nix.invoked(), 0, "not even the prefetch");
}

/// A Nix refusal names the exact input it was handed, exactly as a success
/// does, and states itself in bounded pieces an operator can rerun: GIWRI's
/// own options with `--no-link`, and the project-relative file.
#[test]
fn a_nix_refusal_names_its_input_and_states_rerunnable_pieces() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.failing();
    let (content, registry) = stores();
    let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect_err("the build refuses");
    assert_eq!(refusal.code(), &name(UNREALIZED));

    let given = refusal.provider_input().expect("a refusal names its input");
    let preserved = content.load(&given).expect("preserved");
    assert_eq!(nix.evaluated(), vec![preserved.clone()]);
    assert_eq!(preserved, rendered(&PACKAGES, PIN).as_bytes());

    let piece = |fact: &str| stated(refusal.provenance(), fact).expect("stated");
    assert_eq!(piece("status"), "exited 1");
    assert_eq!(
        piece("invocation"),
        "nix --extra-experimental-features nix-command build --no-link --print-out-paths \
         --option sandbox true --file"
    );
    assert_eq!(
        piece("installable"),
        format!(
            ".giwri/runtime/nix-inputs/{}.nix",
            render_bare_hex(given.bytes())
        )
    );
    assert_eq!(piece("nixpkgs-sha256-origin"), "fetched");
    let held_roots = runtime_storage(&nix).join(HELD_ROOTS).path();
    assert!(
        !format!("{refusal:?}").contains(&held_roots.display().to_string()),
        "no held-root path reaches a refusal"
    );
}

/// Whatever stands at the input's name already — a stale or tampered file — is
/// replaced before Nix is handed it: the bytes evaluated are the bytes just
/// preserved, without trusting a cache entry.
#[test]
fn a_stale_input_file_is_overwritten_before_evaluation() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.realizing("aaa-env", 1);
    let expected = rendered(&PACKAGES, PIN);
    let name_of = format!(
        "{}.nix",
        render_bare_hex(
            ContentDigest::compute(giwri_domain::DigestDomain::FileContent, expected.as_bytes())
                .bytes()
        )
    );
    let inputs = runtime_storage(&nix).join(NIX_INPUTS).path();
    std::fs::create_dir_all(&inputs).expect("a writable project");
    std::fs::write(inputs.join(&name_of), "builtins.getEnv \"HOME\"").expect("a stale file");

    let (content, registry) = stores();
    resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES)).expect("realizes");
    assert_eq!(nix.evaluated(), vec![expected.as_bytes().to_vec()]);
    assert_eq!(
        std::fs::read(inputs.join(&name_of)).expect("rewritten"),
        expected.as_bytes()
    );
    assert_eq!(
        std::fs::read_dir(&inputs).expect("listable").count(),
        1,
        "no staged name is left behind"
    );
}

/// Every refusal piece, at its worst case, fits a provider fact whole: no
/// truncation, and no held-root path. The authored installable is bounded by
/// the grammar at the same limit, and everything else is GIWRI's own words.
#[test]
fn every_refusal_piece_fits_a_provider_fact_whole_at_its_worst_case() {
    let worst = format!("./{}", "x'y #".repeat(50))
        .chars()
        .take(PROVIDER_TEXT_LIMIT)
        .collect::<String>();
    let installable = crate::hermetic_provider::tests::nix_sourced_graph(&worst);

    let nix = Arc::new(ScriptedNix::start());
    nix.failing();
    let provider = provider(&nix, ProviderHistory::detached());
    let refusal = provider
        .realize(&crate::hermetic_provider::tests::authority(
            &provider,
            &installable,
        ))
        .expect_err("refused");
    let nix_set = Arc::new(ScriptedNix::start());
    nix_set.prefetching(PIN);
    nix_set.failing();
    let (content, registry) = stores();
    let many: Vec<String> = (0..256)
        .map(|index| format!("{}{index}", "p".repeat(120)))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let set_refusal =
        resolve(&nix_set, &content, &registry, &package_set_graph(&many)).expect_err("refused");

    for (refused, root) in [(&refusal, nix.project()), (&set_refusal, nix_set.project())] {
        for piece in ["status", "invocation", "installable"] {
            let text = stated(refused.provenance(), piece).expect("stated");
            assert_eq!(
                ProviderText::new(&text).map(|stated| stated.to_string()),
                Ok(text.clone()),
                "{piece} is stated whole"
            );
            assert!(!text.contains(HELD_ROOTS), "{piece}: {text}");
        }
        assert!(
            !format!("{refused:?}").contains(
                &root
                    .join(".giwri/runtime/nix-held-roots")
                    .display()
                    .to_string()
            )
        );
    }
    assert_eq!(
        stated(refusal.provenance(), "installable").as_deref(),
        Some(worst.as_str())
    );
    // And the quoting that composes a rerun keeps a hostile spelling one word.
    assert!(shell_word(&worst).starts_with('\''));
}

/// Both inputs — the one a success names and the one a refusal names — are
/// retained evidence: reclamation of the local content store keeps them while
/// their results stand.
#[test]
fn local_content_reclamation_keeps_both_inputs() {
    let engine = tempfile::tempdir().expect("an engine root");
    let content = ContentStore::new(LocalObjectStore::create(engine.path()).expect("a store"));
    let registry = MemoryRecordRegistry::new();

    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.realizing("aaa-env", 1);
    let succeeded = resolve(&nix, &content, &registry, &package_set_graph(&["git"]))
        .expect("realizes")
        .provider_input()
        .expect("named");
    nix.failing();
    let refused = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect_err("refused")
        .provider_input()
        .expect("named");
    assert_ne!(succeeded, refused);

    // An object nothing names, so the plan is seen to release something.
    let orphan = content
        .preserve(giwri_domain::DigestDomain::FileContent, b"named by nothing")
        .expect("an available store")
        .digest();

    let plan = crate::plan_local_cas_reclamation(&content, &registry).expect("a plan");
    assert!(
        plan.candidates()
            .iter()
            .any(|candidate| candidate.digest() == orphan),
        "an unnamed object is released"
    );
    for kept in [succeeded, refused] {
        assert!(
            plan.candidates()
                .iter()
                .all(|candidate| candidate.digest() != kept),
            "{kept} is retained evidence"
        );
    }
}

/// The project root these specimens run in holds nothing GIWRI wrote outside
/// its own engine-private storage.
#[test]
fn nothing_is_written_into_the_authors_checkout() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.realizing("aaa-env", 1);
    let (content, registry) = stores();
    resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES)).expect("realizes");
    let written: Vec<_> = std::fs::read_dir(nix.project())
        .expect("listable")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(written, [std::ffi::OsString::from(".giwri")]);
    assert!(Path::new(&nix.project().join(".giwri/runtime").join(NIX_INPUTS)).is_dir());
}

/// Aborts every Preserve, which is a content store that cannot keep anything.
#[derive(Debug)]
struct KeepsNothing;

impl giwri_store::DurabilityObserver for KeepsNothing {
    fn reach(&self, _point: giwri_store::FailPoint) -> giwri_store::Continue {
        giwri_store::Continue::Abort
    }
}

/// The history a pin is read from, and the store a rendered expression is
/// preserved into, are storage: when either cannot answer, the realization is
/// refused before anything is built, because a result that could not name its
/// input could not be reproduced.
#[test]
fn a_history_that_cannot_answer_or_keep_the_input_is_unrecordable() {
    let (content, registry) = stores();
    let graph = package_set_graph(&PACKAGES);

    // A registry naming a body its content store does not hold.
    record_result(
        &content,
        &registry,
        "nix",
        true,
        &[("nixpkgs-rev", NIXPKGS_REVISION)],
    );
    let (elsewhere, _) = stores();
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let unreadable = provider(&nix, ProviderHistory::of(&elsewhere, &registry));
    let refusal = resolve_runtime(
        &content,
        &registry,
        &unreadable,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .map(|_| ())
    .expect_err("an unreadable history refuses");
    let refusal = refusal.refusal().expect("a provider refusal");
    assert_eq!(refusal.code(), &name(UNRECORDABLE));
    assert_eq!(nix.invoked(), 0);

    // A content store that keeps nothing.
    let keeps_nothing = ContentStore::observed_by(
        AssumedDurable::new(MemoryObjectStore::new()),
        giwri_store::DurabilityObservation::by(Arc::new(KeepsNothing)),
    );
    let (fresh_content, fresh_registry) = stores();
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    // A registry of its own, so the pin lookup reads an empty history and the
    // failure is the Preserve's.
    let unread = MemoryRecordRegistry::new();
    let unkeeping = provider(&nix, ProviderHistory::of(&keeps_nothing, &unread));
    let refused = resolve_runtime(
        &fresh_content,
        &fresh_registry,
        &unkeeping,
        &request(&graph),
        ClockQuality::Synchronized,
    )
    .map(|_| ())
    .expect_err("an input that cannot be preserved refuses");
    let refusal = refused.refusal().expect("a provider refusal");
    assert_eq!(refusal.code(), &name(UNRECORDABLE));
    assert_eq!(refusal.provider_input(), None, "nothing was kept to name");
    assert!(
        nix.invocations()
            .iter()
            .all(|invocation| invocation.tool() == NixTool::NixPrefetchUrl),
        "nothing is built on an input that could not be kept"
    );
}

/// An input that cannot be written where Nix is handed it is refused naming
/// the input it would have been — which is preserved, so the refusal can be
/// reproduced once the directory is fixed.
#[test]
fn an_input_that_cannot_be_written_is_refused_naming_it() {
    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    let runtime = runtime_storage(&nix).path();
    std::fs::create_dir_all(&runtime).expect("a writable project");
    std::fs::write(runtime.join(NIX_INPUTS), "not a directory").expect("a blocking file");
    let (content, registry) = stores();
    let refusal =
        resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES)).expect_err("refused");
    assert_eq!(refusal.code(), &name(INPUT_UNWRITABLE));
    let given = refusal
        .provider_input()
        .expect("the preserved input is named");
    assert_eq!(
        content.load(&given).expect("preserved"),
        rendered(&PACKAGES, PIN).as_bytes()
    );
    assert!(nix.evaluated().is_empty(), "nothing was built");
}

/// The rerun an operator is shown re-materializes the input from the content
/// store when the cache file is gone, and — run against a separately executed
/// `nix` from the project root — asks exactly what GIWRI asked, minus the held
/// root: the same options, `--no-link` where the root was, and the same bytes
/// behind `--file`.
#[test]
fn the_rerun_rematerializes_the_input_and_asks_what_giwri_asked_minus_the_root() {
    use std::os::unix::fs::PermissionsExt as _;

    let nix = Arc::new(ScriptedNix::start());
    nix.prefetching(PIN);
    nix.failing();
    let (content, registry) = stores();
    let refusal = resolve(&nix, &content, &registry, &package_set_graph(&PACKAGES))
        .expect_err("the build refuses");
    let given = refusal.provider_input().expect("named");
    let giwri_asked: Vec<String> = nix.invocations()[1].arguments().to_vec();

    // The cache is cache: delete it.
    let inputs = runtime_storage(&nix).join(NIX_INPUTS).path();
    std::fs::remove_dir_all(&inputs).expect("the cache is removable");

    let anchored = crate::ProjectAnchor::open(nix.project()).expect("the project opens");
    let rerun = crate::provider_rerun(&content, &anchored, &refusal)
        .expect("the input re-materializes")
        .expect("a build refusal is rerunnable");
    let project = nix.project().display().to_string();
    assert!(
        rerun.starts_with(&format!("cd {project} && nix ")),
        "{rerun}"
    );
    assert!(!rerun.contains(HELD_ROOTS), "{rerun}");
    assert_eq!(
        std::fs::read(inputs.join(format!("{}.nix", render_bare_hex(given.bytes()))))
            .expect("re-materialized"),
        content.load(&given).expect("preserved")
    );

    // A separately executed `nix` that writes down what it was asked.
    let tools = tempfile::tempdir().expect("a tool directory");
    let witness = tools.path().join("asked");
    let script = format!(
        "#!/bin/sh\nfor argument in \"$@\"; do printf '%s\\n' \"$argument\" >> {witness}; done\n\
         printf 'cwd=%s\\n' \"$(pwd -P)\" >> {witness}\nexit 1\n",
        witness = witness.display()
    );
    std::fs::write(tools.path().join("nix"), script).expect("a tool");
    std::fs::set_permissions(
        tools.path().join("nix"),
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("an executable");
    let status = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(&rerun)
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", tools.path().display()))
        .status()
        .expect("the rerun runs");
    assert!(
        !status.success(),
        "the scripted nix refuses, as the real one did"
    );

    let said = std::fs::read_to_string(&witness).expect("the tool wrote what it was asked");
    let mut rerun_asked: Vec<String> = said.lines().map(str::to_owned).collect();
    let cwd = rerun_asked.pop().expect("the working directory");
    assert_eq!(
        cwd,
        format!(
            "cwd={}",
            nix.project()
                .canonicalize()
                .expect("a real project")
                .display()
        )
    );

    // GIWRI's argv minus the root: `--out-link <root>` became `--no-link`.
    let mut expected = giwri_asked.clone();
    let at = expected
        .iter()
        .position(|argument| argument == "--out-link")
        .expect("GIWRI roots its build");
    expected.splice(at..at + 2, ["--no-link".to_owned()]);
    let (expected_file, expected_options) = expected.split_last().expect("a file");
    let (rerun_file, rerun_options) = rerun_asked.split_last().expect("a file");
    assert_eq!(rerun_options, expected_options);
    assert_eq!(
        nix.project()
            .join(rerun_file)
            .canonicalize()
            .expect("the rerun's file exists"),
        Path::new(expected_file)
            .canonicalize()
            .expect("GIWRI's file exists"),
        "the same file, named from the project root"
    );
}

/// A refusal that never reached the build has nothing to rerun, and one whose
/// pieces and input disagree is not rerun as though they agreed. An input the
/// store cannot give back, or that cannot be re-materialized, is said so.
#[test]
fn a_rerun_is_offered_only_for_what_it_can_reproduce() {
    let project = tempfile::tempdir().expect("a project");
    let anchored = crate::ProjectAnchor::open(project.path()).expect("the project opens");
    let (content, _) = stores();
    let code = name(UNREALIZED);
    let facts = |pieces: &[(&str, &str)]| {
        crate::runtime_realization::ProviderFacts::stating(
            pieces
                .iter()
                .map(|(fact, value)| (name(fact), ProviderText::new(value).expect("statable"))),
        )
    };

    let no_pieces = ProviderRefusal::new(code.clone(), facts(&[("detail", "nothing to rerun")]));
    assert_eq!(
        crate::provider_rerun(&content, &anchored, &no_pieces),
        Ok(None)
    );

    let installable = ProviderRefusal::new(
        code.clone(),
        facts(&[
            ("invocation", "nix build --no-link --"),
            ("installable", "./runtime#offline"),
        ]),
    );
    assert_eq!(
        crate::provider_rerun(&content, &anchored, &installable),
        Ok(Some(format!(
            "cd {} && nix build --no-link -- './runtime#offline'",
            project.path().display()
        ))),
        "an authored installable needs no input re-materialized"
    );

    let absent = ContentDigest::compute(giwri_domain::DigestDomain::FileContent, b"never kept");
    let spelled = format!(
        ".giwri/runtime/nix-inputs/{}.nix",
        render_bare_hex(absent.bytes())
    );
    let elsewhere = ProviderRefusal::new(
        code.clone(),
        facts(&[
            ("invocation", "nix build --no-link --file"),
            ("installable", "other.nix"),
        ]),
    )
    .given(absent);
    assert_eq!(
        crate::provider_rerun(&content, &anchored, &elsewhere),
        Ok(None)
    );

    let unkept = ProviderRefusal::new(
        code.clone(),
        facts(&[
            ("invocation", "nix build --no-link --file"),
            ("installable", &spelled),
        ]),
    )
    .given(absent);
    assert!(
        crate::provider_rerun(&content, &anchored, &unkept)
            .expect_err("the store cannot give it back")
            .contains("could not be read back")
    );

    let kept = content
        .preserve(giwri_domain::DigestDomain::FileContent, b"rendered")
        .expect("an available store")
        .digest();
    let blocked = project.path().join(".giwri/runtime");
    std::fs::create_dir_all(&blocked).expect("a writable project");
    std::fs::write(blocked.join(NIX_INPUTS), "not a directory").expect("a blocking file");
    let unwritable = ProviderRefusal::new(
        code,
        facts(&[
            ("invocation", "nix build --no-link --file"),
            (
                "installable",
                &format!(
                    ".giwri/runtime/nix-inputs/{}.nix",
                    render_bare_hex(kept.bytes())
                ),
            ),
        ]),
    )
    .given(kept);
    assert!(
        crate::provider_rerun(&content, &anchored, &unwritable)
            .expect_err("nowhere to put it")
            .contains("could not be re-materialized")
    );
}
