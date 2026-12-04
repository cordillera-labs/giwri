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
use crate::hermetic_provider::tests::{NIXPKGS_COMMIT, package_set_graph};
use crate::hermetic_provider::{HELD_ROOTS, NIX_INPUTS, NixRuntimeProvider};
use crate::hermetic_store_expression::{NixpkgsPin, render};
use crate::hermetic_store_fixture::ScriptedNix;
use crate::hermetic_store_resolution::{
    PIN_DIVERGENT, PIN_MALFORMED, UNFETCHABLE, UNREALIZED, shell_word,
};
use crate::hermetic_store_tooling::NixTool;
use crate::provider_history::ProviderHistory;
use crate::runtime_fixture::{WholeTreeRuntime, name};
use crate::runtime_realization::{
    PROVIDER_TEXT_LIMIT, ProviderRefusal, ProviderText, RealizationFacts, RuntimeProvider,
};
use crate::runtime_resolution::{
    ResolutionRequest, RuntimeResolutionError, RuntimeResolutionResult, record_runtime_resolution,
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

/// The pin Step 0 measured `nix-prefetch-url` printing for [`NIXPKGS_COMMIT`].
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
    .map_err(|error| match error {
        RuntimeResolutionError::Refused { refusal, .. } => refusal,
        RuntimeResolutionError::Storage(error) => panic!("storage: {error}"),
    })
}

fn stated(facts: &crate::runtime_realization::ProviderFacts, fact: &str) -> Option<String> {
    facts.get(&name(fact)).map(ToString::to_string)
}

/// The exact bytes a set renders to under `pin`.
fn rendered(packages: &[&str], pin: &str) -> String {
    render(
        &NixPackageSet::new(
            NixpkgsRevision::parse(NIXPKGS_COMMIT).expect("a commit"),
            packages
                .iter()
                .map(|package| NixAttributePath::parse(package).expect("a path"))
                .collect(),
        )
        .expect("a bounded set"),
        &NixpkgsPin::parse(pin).expect("a pin"),
    )
}

/// The first resolution of a commit asks for its pin — after the durable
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
             https://github.com/NixOS/nixpkgs/archive/{NIXPKGS_COMMIT}.tar.gz"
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
        Some(NIXPKGS_COMMIT)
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
/// commit — under another definition entirely — is reused without asking, and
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
            ("nixpkgs-rev", NIXPKGS_COMMIT),
            ("nixpkgs-sha256", "garbage"),
        ],
    );
    record_result(
        &content,
        &registry,
        "nix",
        false,
        &[
            ("nixpkgs-rev", NIXPKGS_COMMIT),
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
        vec![("nixpkgs-rev", NIXPKGS_COMMIT), ("nixpkgs-sha256", hostile)],
        vec![("nixpkgs-rev", NIXPKGS_COMMIT)],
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

/// Two histories that pinned one commit independently and disagree are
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
        &[("nixpkgs-rev", NIXPKGS_COMMIT), ("nixpkgs-sha256", PIN)],
    );
    let second = record_result(
        &content,
        &registry,
        "nix",
        true,
        &[
            ("nixpkgs-rev", NIXPKGS_COMMIT),
            ("nixpkgs-sha256", OTHER_PIN),
        ],
    );
    // A third result agreeing with the first is counted, not listed.
    record_result(
        &content,
        &registry,
        "nix",
        true,
        &[("nixpkgs-rev", NIXPKGS_COMMIT), ("nixpkgs-sha256", PIN)],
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
            .is_some_and(|detail| detail.contains("change 'nixpkgs' to another commit")),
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

    let plan = crate::plan_local_cas_reclamation(&content, &registry).expect("a plan");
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
