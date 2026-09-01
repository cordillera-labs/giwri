//! The M2.1 least-authority conformance specimen.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §12 asks Milestone 2.1 to
//! preserve one concrete end-to-end graph demonstrating why multiple named
//! Runtimes exist at all:
//!
//! ```text
//! candidate state
//!       |
//!       v
//! repair Summon            Runtime: agent
//!                              agent API credential
//!                              network
//!                              NO forge credential
//!       |
//!       v
//! offline test Summon      Runtime: offline-test
//!                              no credential
//!                              no network
//!       |
//!       v
//! publish Summon           Runtime: publish
//!                              forge credential
//!                              network
//!                              NO agent credential
//! ```
//!
//! The specimen runs that graph for real — three shell payloads, three pinned
//! Runtime definitions, one engine holding *both* credentials the whole time —
//! and asserts the five claims M2.1 is allowed to make:
//!
//! 1. each Summon resolves to the exact pinned Runtime definition its author
//!    selected, by identity digest rather than by authored name;
//! 2. each Waking records the `RuntimeResolutionResult` that actually supplied
//!    its realization, and no two of them are confused for one another;
//! 3. each payload's process environment and secret delivery carry exactly the
//!    credentials its own Runtime declares, and never another Runtime's;
//! 4. no credential plaintext becomes a graph value — not in a record body, not
//!    in a preserved object, not anywhere in the project on disk;
//! 5. every one of those facts survives a restart, because a fresh engine over
//!    the same store reads the whole provenance chain back out of the records.
//!
//! # What this specimen deliberately does not claim
//!
//! Every Waking here runs under the **bootstrap** Runtime realization: ambient
//! host userspace, weakly identified, with no kernel isolation
//! (`SandboxKind::Unsandboxed`). Under that realization the separation proved
//! above is a *delivery* separation and nothing more:
//!
//! - GIWRI delivers to each payload only the secrets its selected Runtime
//!   declares, and the specimen asserts that;
//! - GIWRI does **not** thereby prevent an unsandboxed payload from discovering
//!   equivalent ambient host credentials by its own means — a file in the
//!   invoking user's home directory, an agent socket, an instance metadata
//!   service. Nothing in this file may be read as a claim that it cannot.
//!
//! §8.4 draws the same line from the other side: a process that legitimately
//! receives a credential may still copy it into its own output, and GIWRI does
//! not stop it. The specimen's payloads therefore write *witnesses* — "the
//! credential my Runtime declares was delivered", "the one it does not was
//! not" — rather than the values themselves, so claim 4 above is a claim about
//! GIWRI's own records rather than an accident of what the payloads chose to
//! print.
//!
//! The stronger claim — that a Waking's process *cannot reach* ambient host
//! authority at all — belongs to M2.2, which earns it under real sandboxing.
//! One half of it is already observable here, and asserted below: the exact
//! secret sets a kernel-isolated launch would carry into the private facility.

use crate::activation::{ActivationPlan, AttemptCoordinates, DEFAULT_CEILING, ReuseOutcome};
use crate::exec_records::{
    ActivationFate, ActivationResolution, EnvelopeSummary, ObtainedRuntimeReference, Waking,
    record_waking,
};
use crate::instance_recovery::recorded_family;
use crate::materialization_cache::{CopyMechanism, MaterializationCache};
use crate::process_environment::EffectiveEnvironment;
use crate::runtime_fixture::{QueuedProvider, WholeTreeRuntime, refusal};
use crate::runtime_realization::RealizationIdentity;
use crate::runtime_resolution::{
    HeldRuntimes, ProviderOperation, ProviderOperationState, ResolutionRequest,
    provider_operations, record_runtime_resolution,
};
use crate::scheduler::{ActivationDecider, traverse};
use crate::secret_resolution::{SecretAuthority, SecretSource, SecretUnresolved, SecretValue};
use crate::terminal::AttemptAuthority;
use crate::view_assembly::{BoundScope, ViewSpec};
use crate::waking::{Attempt, Executor};
use giwri_core::{
    ActivationId, ClockQuality, ContentDigest, ExecutionContinuationId, ExecutorInstanceId,
    ObservationTimestamp, RecordId, RecordKind,
};
use giwri_definition::{
    Disposition, Name, RitualDocument, ValidatedRitual, effective_runtime,
    runtime_definition_identity,
};
use giwri_sandbox::{
    NetworkAuthority, Sandbox, SandboxError, SandboxHandle, SandboxKind, SandboxSpec, Unsandboxed,
};
use giwri_store::{CrashProject, OpenProject, RecordRegistry};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The credential only the `agent` Runtime declares.
///
/// The infix is what the payload's witness matches on, so the payload can state
/// *which* credential it saw without writing the credential anywhere.
const AGENT_CREDENTIAL: &str = "specimen-AGENTMARKER-c0ffee31";

/// The credential only the `publish` Runtime declares.
const FORGE_CREDENTIAL: &str = "specimen-FORGEMARKER-decaf902";

/// One payload, in one line of shell: state which Runtime's authored
/// environment reached it, and which of the two credentials the engine holds
/// were delivered to it.
///
/// Both checks are written the same way for all three Summons, so a Summon that
/// received something it should not have would say so rather than simply not
/// mentioning it. Neither branch can print a credential: the value is matched
/// against its marker infix and only the verdict is written out.
fn payload(slot: &str) -> String {
    format!(
        "a=absent; f=absent; \
         case \\\"$AGENT_API_KEY\\\" in *AGENTMARKER*) a=delivered ;; esac; \
         case \\\"$(cat ${{GIWRI_SECRET_FILE_FORGE_TOKEN:-/dev/null}})\\\" in *FORGEMARKER*) f=delivered ;; esac; \
         printf 'runtime=%s agent=%s forge=%s' \\\"$SPECIMEN_RUNTIME\\\" $a $f > {slot}"
    )
}

/// The §12 graph itself.
fn specimen_graph() -> ValidatedRitual {
    graph_with_repair(&payload("dist/patch"))
}

/// The same graph, with the `repair` payload replaced by `repair`.
///
/// Every Runtime table is byte-identical across both spellings, so the pinned
/// Runtime definitions — and therefore their identity digests — are the same
/// ones. That is what lets the resumed-run specimen change what a Summon *does*
/// between two attempts without changing the environment contract it does it
/// under.
fn graph_with_repair(repair: &str) -> ValidatedRitual {
    let document = format!(
        r#"giwri_schema = "0.2.3"

[ritual]
name = "least-authority"
default-runtime = "offline-test"
entries = ["repair"]

[ritual.runtime.agent]
capabilities = ["network"]
env = {{ SPECIMEN_RUNTIME = "agent" }}
secrets = [{{ ref = "agent-api", env = "AGENT_API_KEY" }}]

[ritual.runtime.offline-test]
capabilities = []
env = {{ SPECIMEN_RUNTIME = "offline-test" }}

[ritual.runtime.publish]
capabilities = ["network"]
env = {{ SPECIMEN_RUNTIME = "publish" }}
secrets = [{{ ref = "forge-token", file = "forge-token" }}]

[ritual.summon.repair]
runtime = "agent"
command = ["/bin/sh", "-c", "{repair}"]
binding = [{{ kind = "create", path = "/dist" }}]
slots.patch = {{ path = "/dist/patch", kind = "file" }}

[ritual.summon.test]
runtime = "offline-test"
command = ["/bin/sh", "-c", "{test}"]
binding = [{{ kind = "create", path = "/out" }}]
slots.report = {{ path = "/out/report", kind = "file" }}
input = [{{ from = "repair.patch", target = "/in", access = "read" }}]

[ritual.summon.publish]
runtime = "publish"
command = ["/bin/sh", "-c", "{publish}"]
binding = [{{ kind = "create", path = "/published" }}]
slots.receipt = {{ path = "/published/receipt", kind = "file" }}
input = [{{ from = "test.report", target = "/in", access = "read" }}]
"#,
        repair = repair,
        test = payload("out/report"),
        publish = payload("published/receipt"),
    );
    let ritual = RitualDocument::parse(&document)
        .expect("the specimen document parses")
        .ritual;
    ValidatedRitual::validate(ritual).expect("the specimen is a valid graph")
}

fn name(value: &str) -> Name {
    Name::new(value).expect("a canonical specimen name")
}

/// The engine-private credential store, holding **both** credentials for every
/// Waking in the specimen.
///
/// That it holds both is the whole point. A payload that does not receive the
/// other Runtime's credential did not miss it because the engine had nothing to
/// give — it missed it because the Runtime it executes under does not declare
/// it, which is the only separation §8.1 claims to enforce.
#[derive(Debug)]
struct Vault {
    held: BTreeMap<Name, String>,
}

impl Vault {
    fn holding_everything() -> Self {
        Self {
            held: BTreeMap::from([
                (name("agent-api"), AGENT_CREDENTIAL.to_owned()),
                (name("forge-token"), FORGE_CREDENTIAL.to_owned()),
            ]),
        }
    }
}

impl SecretSource for Vault {
    fn class(&self) -> &'static str {
        "specimen-vault"
    }

    fn resolve(
        &self,
        authority: &SecretAuthority,
        reference: &Name,
    ) -> Result<SecretValue, SecretUnresolved> {
        // Holding the authority is what makes the read permissible; restating
        // it is how this fixture says so without using it as a lookup key.
        let _ = authority.waking();
        self.held
            .get(reference)
            .map_or(Err(SecretUnresolved::Unconfigured), |value| {
                Ok(SecretValue::new(value.clone()))
            })
    }
}

/// The sandbox every specimen attempt launches through, keeping every
/// specification it was asked to realize.
///
/// The kept specifications are what makes the separation assertion complete
/// rather than anecdotal: a payload can only report the variables it thought to
/// look at, while the specification *is* the whole environment and the whole
/// secret delivery the launch would carry.
#[derive(Debug)]
struct ObservedSpec {
    environment: BTreeMap<String, String>,
    secrets: giwri_sandbox::SecretDelivery,
}

impl ObservedSpec {
    fn of(spec: &SandboxSpec) -> Self {
        let files = spec
            .secrets()
            .files()
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    giwri_sandbox::DeliveredSecret::new(value.expose_for_delivery()),
                )
            })
            .collect();
        let environment = spec
            .secrets()
            .environment()
            .iter()
            .map(|(name, value)| {
                (
                    name.clone(),
                    giwri_sandbox::DeliveredSecret::new(value.expose_for_delivery()),
                )
            })
            .collect();
        let secrets = match spec.secrets().facility() {
            Some(facility) => giwri_sandbox::SecretDelivery::none()
                .into_facility(facility.clone(), files)
                .telling(environment),
            None => giwri_sandbox::SecretDelivery::none().telling(environment),
        };
        Self {
            environment: spec.environment().clone(),
            secrets,
        }
    }

    fn environment(&self) -> &BTreeMap<String, String> {
        &self.environment
    }

    fn secrets(&self) -> &giwri_sandbox::SecretDelivery {
        &self.secrets
    }
}

#[derive(Debug)]
struct Recording {
    kind: SandboxKind,
    launches: bool,
    inner: Unsandboxed,
    specs: Mutex<Vec<ObservedSpec>>,
}

impl Recording {
    /// Runs the payload for real, under the bootstrap realization.
    fn running() -> Self {
        Self {
            kind: SandboxKind::Unsandboxed,
            launches: true,
            inner: Unsandboxed::new(),
            specs: Mutex::new(Vec::new()),
        }
    }

    /// Claims kernel-enforced isolation and refuses the launch, which is what
    /// lets the sandboxed secret facility be asserted on a host that cannot
    /// sandbox.
    fn claiming_isolation() -> Self {
        Self {
            kind: SandboxKind::LinuxNamespaces,
            launches: false,
            ..Self::running()
        }
    }

    /// Every specification this sandbox was asked to realize, in order.
    fn specs(&self) -> std::sync::MutexGuard<'_, Vec<ObservedSpec>> {
        self.specs.lock().expect("the capture is not poisoned")
    }
}

impl Sandbox for Recording {
    fn kind(&self) -> SandboxKind {
        self.kind
    }

    fn launch(&self, spec: &SandboxSpec) -> Result<SandboxHandle, SandboxError> {
        self.specs
            .lock()
            .expect("the capture is not poisoned")
            .push(ObservedSpec::of(spec));
        if self.launches {
            self.inner.launch(spec)
        } else {
            Err(SandboxError::Refused(
                "this sandbox exists to record the delivery it was asked for".to_owned(),
            ))
        }
    }
}

/// One specimen project: a real object layout and a real registry file, so
/// "survives a restart" means the records were reopened rather than remembered.
struct Specimen {
    scratch: tempfile::TempDir,
    crash: CrashProject,
    cache: MaterializationCache,
}

impl Specimen {
    fn new() -> Self {
        let scratch = tempfile::tempdir().expect("a scratch directory");
        let root = scratch.path().join("project");
        std::fs::create_dir_all(&root).expect("the project root is created");
        let cache = MaterializationCache::with_mechanism(scratch.path(), CopyMechanism::Copying);
        Self {
            crash: CrashProject::at(&root),
            cache,
            scratch,
        }
    }

    fn workspace(&self) -> PathBuf {
        self.scratch.path().join("work")
    }

    fn root(&self) -> PathBuf {
        self.scratch.path().join("project")
    }

    /// Opens the project. The registry takes an exclusive lock, so every phase
    /// below holds one of these for exactly as long as it is running.
    fn opened(&self) -> OpenProject {
        self.crash.opened().expect("the project opens")
    }

    /// Runs the whole graph once, in dependency order, through one continuation.
    fn run_graph(
        &self,
        sandbox: &Recording,
        graph: &ValidatedRitual,
        continuation: ExecutionContinuationId,
    ) -> Run {
        let open = self.opened();
        let vault = Vault::holding_everything();
        let executor = Executor::new(
            open.content(),
            open.registry(),
            sandbox,
            &self.cache,
            self.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&vault)
        .clocked(ClockQuality::Synchronized);

        let mut running = Running {
            executor: &executor,
            graph,
            continuation,
            attempts: Vec::new(),
            skipped: Vec::new(),
        };
        let traversal = traverse(graph, &BTreeSet::new(), &mut running)
            .expect("the specimen graph runs to completion");
        Run {
            visited: traversal
                .visits()
                .iter()
                .map(|visit| (visit.summon().to_string(), visit.disposition()))
                .collect(),
            attempts: running.attempts,
            skipped: running.skipped,
        }
    }

    /// Runs exactly the one attempt `plan` describes, alone.
    fn run_attempt(
        &self,
        sandbox: &Recording,
        graph: &ValidatedRitual,
        plan: &ActivationPlan,
    ) -> Attempt {
        let open = self.opened();
        let vault = Vault::holding_everything();
        let executor = Executor::new(
            open.content(),
            open.registry(),
            sandbox,
            &self.cache,
            self.workspace(),
            ExecutorInstanceId::generate(),
        )
        .resolving_secrets(&vault)
        .clocked(ClockQuality::Synchronized);
        executor
            .execute(
                plan,
                effective_runtime(graph, plan.summon()).expect("the Summon selects one Runtime"),
            )
            .expect("the attempt reached a known outcome")
    }
}

/// What one traversal of the specimen graph came to.
struct Run {
    visited: Vec<(String, Disposition)>,
    attempts: Vec<Attempt>,
    skipped: Vec<String>,
}

impl Run {
    /// The three attempts of a run in which every Summon resolved, in the order
    /// §12 declares them.
    fn all_resolved(self) -> Vec<Attempt> {
        assert_eq!(
            self.visited,
            [
                ("repair".to_owned(), Disposition::Resolved),
                ("test".to_owned(), Disposition::Resolved),
                ("publish".to_owned(), Disposition::Resolved),
            ],
            "the least-authority graph runs agent, then offline test, then publish"
        );
        assert!(self.skipped.is_empty());
        self.attempts
    }
}

/// The plan one declared Summon produces, with its declared bindings as the
/// scopes of its private view.
fn plan_for(
    graph: &ValidatedRitual,
    summon: &Name,
    activation: ActivationId,
    continuation: ExecutionContinuationId,
) -> ActivationPlan {
    let declared = &graph.ritual().summons[summon];
    ActivationPlan::of_summon(
        activation,
        continuation,
        summon.clone(),
        declared,
        graph.runtime(summon).expect("one pinned Runtime"),
        RecordId::generate(RecordKind::ResolvedInputSet),
        ViewSpec::new(
            declared
                .bindings
                .iter()
                .map(|binding| BoundScope::fresh(binding.kind, binding.path.clone()))
                .collect::<Vec<_>>(),
        ),
    )
}

/// Runs each visited Activation through the real lifecycle, so the traversal
/// and the Runtime path are exercised as one.
struct Running<'engine, S: Sandbox> {
    executor: &'engine Executor<
        'engine,
        giwri_store::LocalObjectStore,
        giwri_store::DurableRecordRegistry,
        S,
    >,
    graph: &'engine ValidatedRitual,
    continuation: ExecutionContinuationId,
    attempts: Vec<Attempt>,
    skipped: Vec<String>,
}

impl<S: Sandbox> ActivationDecider for Running<'_, S> {
    type Error = String;

    fn decide(
        &mut self,
        summon: &Name,
        activation: ActivationId,
    ) -> Result<Disposition, Self::Error> {
        let plan = plan_for(self.graph, summon, activation, self.continuation);
        let runtime = effective_runtime(self.graph, summon)
            .expect("every declared Summon selects one Runtime");
        let attempt = self
            .executor
            .execute(&plan, runtime)
            .expect("every specimen attempt reaches a known outcome");
        let disposition = attempt.disposition();
        self.attempts.push(attempt);
        Ok(disposition)
    }

    fn skip(&mut self, summon: &Name, _activation: ActivationId) -> Result<(), Self::Error> {
        self.skipped.push(summon.to_string());
        Ok(())
    }
}

/// What one payload wrote about the environment it actually ran in.
fn witness(open: &OpenProject, attempt: &Attempt) -> String {
    let digest = attempt
        .fate()
        .and_then(ActivationFate::resolution)
        .map(ActivationResolution::slots)
        .and_then(|slots| {
            slots
                .first()
                .map(crate::slot_observation::SlotCandidate::value)
        })
        .expect("a resolved attempt names the value its one slot observed");
    String::from_utf8(open.content().load(&digest).expect("a preserved value"))
        .expect("the witness is text")
}

/// Whether `bytes` carries either credential the engine held.
fn carries_credential(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.contains(AGENT_CREDENTIAL) || text.contains(FORGE_CREDENTIAL)
}

/// Every ordinary file beneath `root`, read as bytes.
fn every_file(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("the project directory is readable") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                // justification: a conformance harness reading a file it just
                // enumerated; an unreadable one contributes empty bytes to the
                // comparison rather than aborting the whole walk.
                #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
                found.push((path.clone(), std::fs::read(&path).unwrap_or_default()));
            }
        }
    }
    found
}

/// The recorded Waking of each specimen Summon, read back out of the store by
/// the ordinary trusted family read.
fn recovered_wakings(open: &OpenProject) -> BTreeMap<String, Waking> {
    recorded_family(
        open.content(),
        open.registry(),
        RecordKind::Waking,
        Waking::decode,
    )
    .expect("every recorded Waking reads back")
    .into_iter()
    .map(|waking| (waking.summon().to_string(), waking))
    .collect()
}

/// The recorded provider operation that produced `result`.
fn operation_of(operations: &[ProviderOperation], result: RecordId) -> &ProviderOperation {
    operations
        .iter()
        .find(|operation| {
            matches!(operation.state(), ProviderOperationState::Resolved { result: id, .. } if *id == result)
        })
        .expect("every Waking names an operation the records still hold")
}

/// What one recorded provider operation says it obtained, rendered so that a
/// specimen can assert on it rather than branch on it.
///
/// A realization the provider could not identify renders as its strength alone,
/// because §9 forbids inventing a comparable identity for one; an operation that
/// obtained nothing renders as the reason it obtained nothing.
fn obtained(operation: &ProviderOperation) -> String {
    match operation.state() {
        ProviderOperationState::Resolved { realization, .. } => match realization.identity() {
            RealizationIdentity::Strong(text) => text.as_str().to_owned(),
            RealizationIdentity::Weak => "weak".to_owned(),
        },
        ProviderOperationState::Failed { refusal, .. } => format!("refused:{}", refusal.code()),
        ProviderOperationState::Ambiguous => "ambiguous".to_owned(),
    }
}

/// §12's three Runtimes are three *definitions*, not three names for one: each
/// Summon's authorized provider operation names the exact environment contract
/// its author selected, by identity.
#[test]
fn each_summon_resolves_to_the_exact_runtime_definition_its_author_selected() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let sandbox = Recording::running();
    let attempts = specimen
        .run_graph(&sandbox, &graph, ExecutionContinuationId::generate())
        .all_resolved();
    assert_eq!(attempts.len(), 3);

    let intended: BTreeMap<&str, ContentDigest> = ["repair", "test", "publish"]
        .into_iter()
        .map(|summon| {
            (
                summon,
                runtime_definition_identity(
                    graph.runtime(&name(summon)).expect("one pinned Runtime"),
                ),
            )
        })
        .collect();
    assert_eq!(
        intended.values().collect::<BTreeSet<_>>().len(),
        3,
        "three declared Runtimes with different capabilities, environments, and \
         secret requirements are three different environment contracts"
    );

    let open = specimen.opened();
    let resolutions = recorded_family(
        open.content(),
        open.registry(),
        RecordKind::RuntimeResolution,
        crate::runtime_resolution::RuntimeResolution::decode,
    )
    .expect("every authorized provider operation reads back");
    assert_eq!(resolutions.len(), 3, "one provider operation per Waking");

    let wakings = recovered_wakings(&open);
    for (summon, digest) in intended {
        let resolution = resolutions
            .iter()
            .find(|resolution| resolution.runtime_definition() == digest)
            .expect("the Summon authorized an operation for its own definition");
        assert_eq!(
            resolution.runtime().as_str(),
            match summon {
                "repair" => "agent",
                "test" => "offline-test",
                _ => "publish",
            },
            "the authored name is retained as provenance beside the pinned identity"
        );
        // And the Waking that followed it is the one for that Summon.
        let operations = provider_operations(open.content(), open.registry())
            .expect("every provider operation is authoritative");
        let waking = &wakings[summon];
        assert_eq!(
            operation_of(&operations, waking.runtime_resolution_result()).runtime_definition(),
            digest,
            "{summon} ran under the definition it selected, not merely under the name"
        );
    }
}

/// §9.1: every Waking names the successful `RuntimeResolutionResult` whose
/// realization it actually used, and three Wakings of one `GraphInstance` name
/// three different ones because the bootstrap provider honestly re-observes the
/// host for each.
#[test]
fn each_waking_records_the_resolution_result_it_actually_used() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let sandbox = Recording::running();
    let continuation = ExecutionContinuationId::generate();
    let attempts = specimen
        .run_graph(&sandbox, &graph, continuation)
        .all_resolved();

    let named: HashSet<RecordId> = attempts
        .iter()
        .map(|attempt| attempt.waking().runtime_resolution_result())
        .collect();
    assert_eq!(
        named.len(),
        3,
        "no Waking borrows another's realization provenance"
    );

    let open = specimen.opened();
    let operations =
        provider_operations(open.content(), open.registry()).expect("the operations are readable");
    for attempt in &attempts {
        let operation = operation_of(&operations, attempt.waking().runtime_resolution_result());
        assert_eq!(
            obtained(operation),
            "weak",
            "the bootstrap realization is honestly weak, and is never upgraded"
        );
        assert_eq!(
            attempt.waking().continuation(),
            continuation,
            "all three belong to one `GraphInstance`"
        );
        assert_eq!(attempt.waking().sandbox(), SandboxKind::Unsandboxed);
    }
}

/// The claim §12 exists for: each process receives the credentials of its own
/// Runtime and of no other, while the engine holds every credential throughout.
#[test]
fn each_payload_receives_only_the_credentials_its_own_runtime_declares() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let sandbox = Recording::running();
    let attempts = specimen
        .run_graph(&sandbox, &graph, ExecutionContinuationId::generate())
        .all_resolved();
    let open = specimen.opened();

    let witnesses: BTreeMap<&str, String> = ["repair", "test", "publish"]
        .into_iter()
        .zip(attempts.iter().map(|attempt| witness(&open, attempt)))
        .collect();

    // What each payload actually observed of itself, at run time.
    assert_eq!(
        witnesses["repair"],
        "runtime=agent agent=delivered forge=absent"
    );
    assert_eq!(
        witnesses["test"],
        "runtime=offline-test agent=absent forge=absent"
    );
    assert_eq!(
        witnesses["publish"],
        "runtime=publish agent=absent forge=delivered"
    );

    // And what the launches carried in full, which is more than a payload can
    // see of itself: the complete process environment and the complete secret
    // delivery of each attempt.
    let specs = sandbox.specs();
    assert_eq!(specs.len(), 3);
    for (spec, summon) in specs.iter().zip(["repair", "test", "publish"]) {
        let delivered: Vec<&str> = spec
            .secrets()
            .environment()
            .values()
            .map(giwri_sandbox::DeliveredSecret::expose_for_delivery)
            .collect();
        let told: Vec<&str> = spec.environment().values().map(String::as_str).collect();
        let forbidden = if summon == "repair" {
            FORGE_CREDENTIAL
        } else {
            AGENT_CREDENTIAL
        };
        assert!(
            !delivered.iter().any(|value| value.contains(forbidden)),
            "{summon} was delivered a credential its Runtime does not declare"
        );
        assert!(
            !told.iter().any(|value| value.contains(forbidden)),
            "{summon} was told a credential its Runtime does not declare"
        );
        assert_eq!(
            spec.environment()["SPECIMEN_RUNTIME"],
            match summon {
                "repair" => "agent",
                "test" => "offline-test",
                _ => "publish",
            },
            "the authored environment of the selected Runtime, and only it"
        );
    }
    assert_eq!(
        specs[0].secrets().environment()["AGENT_API_KEY"].expose_for_delivery(),
        AGENT_CREDENTIAL,
        "the agent Runtime's own credential reached the agent payload exactly"
    );
    assert!(
        specs[1].secrets().is_empty(),
        "the offline test Runtime declares no credential and receives none"
    );
    assert!(
        !specs[2]
            .secrets()
            .environment()
            .contains_key("AGENT_API_KEY"),
        "the publishing payload never needs model credentials"
    );

    // The Waking bodies explain where each variable came from without carrying
    // any of their values (§8.3).
    for attempt in &attempts {
        assert!(
            attempt
                .waking()
                .environment()
                .contains_key("SPECIMEN_RUNTIME")
        );
        assert!(
            !attempt.waking().environment().contains_key("AGENT_API_KEY"),
            "a delivered secret is not a member of the retained effective environment"
        );
    }
}

/// A kernel-isolated launch of the same three Summons carries the same
/// separation into the private secret facility, which is the half of M2.2's
/// claim that is already observable in M2.1.
#[test]
fn a_sandboxed_launch_would_carry_the_same_separation_into_its_private_facility() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let sandbox = Recording::claiming_isolation();
    let continuation = ExecutionContinuationId::generate();
    for summon in ["repair", "test", "publish"] {
        let attempt = specimen.run_attempt(
            &sandbox,
            &graph,
            &plan_for(
                &graph,
                &name(summon),
                ActivationId::generate(),
                continuation,
            ),
        );
        assert_eq!(
            attempt.disposition(),
            Disposition::ExecutionFailed,
            "the sandbox refused the launch it recorded"
        );
    }

    let specs = sandbox.specs();
    assert_eq!(
        specs[0].secrets().environment().keys().collect::<Vec<_>>(),
        ["AGENT_API_KEY"]
    );
    assert!(specs[0].secrets().files().is_empty());
    assert!(specs[1].secrets().is_empty());
    assert!(specs[2].secrets().environment().is_empty());
    assert_eq!(
        specs[2].secrets().files()["forge-token"].expose_for_delivery(),
        FORGE_CREDENTIAL,
        "the publishing credential is written into the facility GIWRI names"
    );
    assert_eq!(
        specs[2]
            .secrets()
            .facility()
            .map(giwri_definition::ViewPath::as_node),
        Some("/run/giwri-secrets")
    );
}

/// §8.3 and §8.4's structural half: GIWRI does not make a credential a graph
/// value. Nothing the engine preserved, recorded, or left on disk carries
/// either plaintext — and the payloads, which did receive theirs, wrote
/// verdicts rather than values.
#[test]
fn no_credential_becomes_a_graph_value() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let sandbox = Recording::running();
    specimen
        .run_graph(&sandbox, &graph, ExecutionContinuationId::generate())
        .all_resolved();

    {
        let open = specimen.opened();
        for admitted in open
            .registry()
            .enumerate(None)
            .expect("the registry enumerates")
        {
            let body = open
                .content()
                .load(&admitted.digest())
                .expect("a preserved record body");
            let record = admitted.id();
            assert!(!carries_credential(&body), "{record} carries a credential");
        }
    }

    // Wider than the records: nothing anywhere in the project on disk.
    for (path, bytes) in every_file(&specimen.root()) {
        assert!(
            !carries_credential(&bytes),
            "a credential survived in {path:?}"
        );
    }
}

/// The least-authority claim §12 makes about what *does not* run: when the
/// agent Summon fails, nothing downstream of it is attempted, so the publishing
/// credential is never resolved, no publishing Waking exists, and the publishing
/// Runtime's provider operation was never even authorized.
#[test]
fn a_failed_repair_never_reaches_the_publishing_runtime() {
    let specimen = Specimen::new();
    let graph = graph_with_repair("exit 3");
    let sandbox = Recording::running();
    let run = specimen.run_graph(&sandbox, &graph, ExecutionContinuationId::generate());

    assert_eq!(
        run.visited,
        [
            ("repair".to_owned(), Disposition::ExecutionFailed),
            ("test".to_owned(), Disposition::Skipped),
            ("publish".to_owned(), Disposition::Skipped),
        ]
    );
    assert_eq!(run.skipped, ["test".to_owned(), "publish".to_owned()]);
    assert_eq!(run.attempts.len(), 1);
    assert_eq!(
        sandbox.specs().len(),
        1,
        "one launch happened, and it was the agent's"
    );

    let open = specimen.opened();
    let wakings = recovered_wakings(&open);
    assert_eq!(
        wakings.keys().collect::<Vec<_>>(),
        ["repair"],
        "a skipped Summon never had a Waking to skip"
    );
    assert_eq!(
        provider_operations(open.content(), open.registry())
            .expect("the operations are readable")
            .len(),
        1,
        "and never authorized provider work for a Runtime it did not use"
    );
}

/// The whole chain — authored name, pinned definition, authorized operation,
/// known result, and the Waking that used it — is reconstructed by a fresh
/// engine over the same store, because it was recorded rather than remembered.
#[test]
fn the_runtime_provenance_chain_survives_a_restart() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let live: BTreeMap<String, RecordId> = {
        let sandbox = Recording::running();
        specimen
            .run_graph(&sandbox, &graph, ExecutionContinuationId::generate())
            .all_resolved()
            .iter()
            .map(|attempt| {
                (
                    attempt.waking().summon().to_string(),
                    attempt.waking().runtime_resolution_result(),
                )
            })
            .collect()
    };

    // A second engine, over the same directory, holding nothing from the first.
    let open = specimen.opened();
    let operations =
        provider_operations(open.content(), open.registry()).expect("the operations are readable");
    let wakings = recovered_wakings(&open);
    assert_eq!(wakings.len(), 3);

    for (summon, result) in live {
        let waking = &wakings[&summon];
        assert_eq!(
            waking.runtime_resolution_result(),
            result,
            "the recovered Waking names the same result the live one did"
        );
        let operation = operation_of(&operations, result);
        assert_eq!(
            operation.runtime_definition(),
            runtime_definition_identity(graph.runtime(&name(&summon)).expect("one Runtime")),
            "and that operation is still the one for this Summon's own contract"
        );
        assert!(
            !waking.environment().is_empty(),
            "the per-variable environment provenance is durable too"
        );
    }
}

/// The resumed-run provenance specimen: an Activation interrupted by a failing
/// attempt and resumed after a restart names a **later**
/// `RuntimeResolutionResult` for the **same** pinned Runtime definition.
///
/// This is §9.1's refusal to collapse environmental variation. The two attempts
/// belong to one `GraphInstance` and one environment contract, and GIWRI records
/// that they nevertheless ran in two separately-obtained realizations rather
/// than manufacturing an equivalence claim over them.
#[test]
fn a_resumed_activation_names_a_later_result_for_the_same_pinned_definition() {
    let specimen = Specimen::new();
    let failing = graph_with_repair("exit 3");
    let succeeding = specimen_graph();
    let activation = ActivationId::generate();
    let continuation = ExecutionContinuationId::generate();
    let repair = name("repair");

    let first = {
        let sandbox = Recording::running();
        specimen.run_attempt(
            &sandbox,
            &failing,
            &plan_for(&failing, &repair, activation, continuation)
                .at(AttemptCoordinates::first())
                .authorizing(AttemptAuthority::AnotherPermitted),
        )
    };
    assert_eq!(first.disposition(), Disposition::ExecutionFailed);
    assert!(first.left_activation_unresolved());

    // The restart is real: the project was closed, and this engine holds no
    // realization from the first attempt.
    let second = {
        let sandbox = Recording::running();
        specimen.run_attempt(
            &sandbox,
            &succeeding,
            &plan_for(&succeeding, &repair, activation, continuation)
                .at(AttemptCoordinates::after(2, first.waking().waking()))
                .authorizing(AttemptAuthority::Final),
        )
    };
    assert_eq!(second.disposition(), Disposition::Resolved);

    assert_eq!(
        runtime_definition_identity(failing.runtime(&repair).expect("one Runtime")),
        runtime_definition_identity(succeeding.runtime(&repair).expect("one Runtime")),
        "both attempts ran under one environment contract"
    );
    assert_ne!(
        first.waking().runtime_resolution_result(),
        second.waking().runtime_resolution_result(),
        "and each names the realization it was actually given"
    );

    // And the difference is what the record readers report, after the restart
    // rather than from anything either executor still held.
    let open = specimen.opened();
    let operations =
        provider_operations(open.content(), open.registry()).expect("the operations are readable");
    let wakings = recorded_family(
        open.content(),
        open.registry(),
        RecordKind::Waking,
        Waking::decode,
    )
    .expect("both Wakings read back");
    assert_eq!(wakings.len(), 2);
    let contract = runtime_definition_identity(succeeding.runtime(&repair).expect("one Runtime"));
    let reported: HashSet<RecordId> = wakings
        .iter()
        .map(|waking| {
            assert_eq!(waking.activation(), activation);
            assert_eq!(waking.continuation(), continuation);
            let operation = operation_of(&operations, waking.runtime_resolution_result());
            assert_eq!(operation.runtime_definition(), contract);
            operation.resolution()
        })
        .collect();
    assert_eq!(
        reported.len(),
        2,
        "two attempts of one Activation, two authoritative provider operations, \
         and no graph-wide binding claiming they were one environment"
    );
}

/// Writes the durable history one mutable provider produces for one pinned
/// Runtime definition: two Wakings, each under its own authoritative operation,
/// and then one refusal that authorizes no Waking at all.
fn mutable_provider_history(
    specimen: &Specimen,
    graph: &ValidatedRitual,
    summon: &Name,
    activation: ActivationId,
    continuation: ExecutionContinuationId,
    executor: ExecutorInstanceId,
) {
    let provider = QueuedProvider::answering(
        "mutable",
        vec![
            Ok(WholeTreeRuntime::exactly("sha256:aaaa", "/held/one")),
            Ok(WholeTreeRuntime::exactly("sha256:bbbb", "/held/two")),
            Err(refusal("source-moved")),
        ],
    );
    let open = specimen.opened();
    let runtime = effective_runtime(graph, summon).expect("one Runtime");
    let request = ResolutionRequest::new(runtime, continuation, executor);
    let mut held = HeldRuntimes::new();
    for _ in 0..2u32 {
        // The realization the executor holds stops being available, so it
        // performs a second authoritative operation rather than reusing it.
        provider.holding(false);
        let result = held
            .obtain(
                open.content(),
                open.registry(),
                &provider,
                &request,
                ClockQuality::Synchronized,
            )
            .expect("the provider realized")
            .1
            .result();
        let plan = plan_for(graph, summon, activation, continuation);
        let waking = Waking::new(
            plan.mint_record(RecordKind::Waking),
            plan.mint_waking(),
            &plan,
            ReuseOutcome::Miss,
            &ObtainedRuntimeReference::new(result, &EffectiveEnvironment::default()),
            EnvelopeSummary::new(Vec::new(), NetworkAuthority::Denied, DEFAULT_CEILING),
            SandboxKind::Unsandboxed,
            executor,
            ObservationTimestamp::observe(ClockQuality::Synchronized),
        );
        record_waking(open.content(), open.registry(), &waking).expect("the Waking is authorized");
    }
    assert_eq!(provider.asked(), 2, "the provider really re-resolved");

    // And once its source stops being realizable, the operation is authorized,
    // refused, and recorded — with no Waking after it.
    provider.holding(false);
    let refused = held
        .obtain(
            open.content(),
            open.registry(),
            &provider,
            &request,
            ClockQuality::Synchronized,
        )
        .expect_err("the provider refused");
    assert!(matches!(
        refused,
        crate::runtime_resolution::RuntimeResolutionError::Refused { .. }
    ));

    // And one last operation is authorized and never reported on, which is the
    // provider-ambiguity window `resolve_runtime` deliberately leaves open. It
    // is not Waking ambiguity: no payload ran, because no Waking followed.
    let (_ambiguous, _authority) = record_runtime_resolution(
        open.content(),
        open.registry(),
        &provider,
        &request,
        ObservationTimestamp::observe(ClockQuality::Synchronized),
    )
    .expect("the operation is authorized");
}

/// The same retained variation, when the realizations are *strong*: the
/// divergence recorded above is a property of per-Waking provenance rather than
/// an artifact of the bootstrap realization's honest weakness.
///
/// A mutable provider re-resolves between two Wakings of one `GraphInstance` and
/// hands out two genuinely different realizations. Both are strong, both are
/// durable, and after a restart the readers still report them as two.
#[test]
fn distinct_strong_realizations_of_one_definition_survive_a_restart() {
    let specimen = Specimen::new();
    let graph = specimen_graph();
    let repair = name("repair");
    let continuation = ExecutionContinuationId::generate();
    let executor = ExecutorInstanceId::generate();
    let activation = ActivationId::generate();
    mutable_provider_history(
        &specimen,
        &graph,
        &repair,
        activation,
        continuation,
        executor,
    );

    let open = specimen.opened();
    let operations =
        provider_operations(open.content(), open.registry()).expect("the operations are readable");
    let wakings = recorded_family(
        open.content(),
        open.registry(),
        RecordKind::Waking,
        Waking::decode,
    )
    .expect("both Wakings read back");
    assert_eq!(
        wakings.len(),
        2,
        "the refused operation produced no Waking, and never could have"
    );
    let mut states: Vec<String> = operations.iter().map(obtained).collect();
    states.sort();
    assert_eq!(
        states,
        [
            "ambiguous".to_owned(),
            "refused:source-moved".to_owned(),
            "sha256:aaaa".to_owned(),
            "sha256:bbbb".to_owned(),
        ],
        "every authorized provider operation is retained: two successes, one \
         refusal, and one that never reported"
    );

    let identities: BTreeSet<String> = wakings
        .iter()
        .map(|waking| {
            let operation = operation_of(&operations, waking.runtime_resolution_result());
            assert_eq!(
                operation.runtime_definition(),
                runtime_definition_identity(graph.runtime(&repair).expect("one Runtime")),
                "one pinned contract"
            );
            obtained(operation)
        })
        .collect();
    assert_eq!(
        identities,
        BTreeSet::from(["sha256:aaaa".to_owned(), "sha256:bbbb".to_owned()]),
        "the restart reports two executable userspaces, not one reconciled claim"
    );
}
