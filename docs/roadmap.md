# GIWRI Implementation Roadmap

This repository document is the current implementation roadmap for GIWRI. Historical Draft 0.9 roadmap material is no longer authoritative when it differs from the current repository architecture and semantic documents.

## 21. Implementation roadmap and release boundaries

The roadmap distinguishes **semantic commitments that must be reserved early** from **features that must actually exist in minimal V1**. A later feature should not force a redesign of persisted identity, authority, storage, or lifecycle boundaries, but V1 should not become a miniature distributed agent platform merely to reserve those concepts.

### Minimal V1 release boundary

A minimal useful V1 proves the core thesis: **generic shell actions connected by a declared graph can execute incrementally against immutable/private state with inspectable causality and safe storage boundaries.**

V1 must include:

- declared acyclic artifact causality and stable identities, with finite runtime mapped activation multiplicity only at declared expansion sites;
- generic local shell actions and a small set of deterministic convenience actions;
- `read` / `edit` / `create` / `scratch` private-filesystem semantics plus explicit Waking external-effect authority;
- per-activation private execution views;
- immutable local CAS/Merkle directory representation with logical identity separated from physical representation;
- authoritative CAS/admin namespaces inaccessible and ungrantable to workflow actions;
- transactional authoritative result record and safe interruption recovery, including explicit ambiguous-Waking replay policy;
- exact-reuse semantics for controlled actions plus explicit `reuse=never`;
- immutable snapshots or references sufficient to identify the exact normalized workflow definition, its exact definition text, and the effective execution configuration used by each graph instance;
- exact preserved definition revisions even when lineage is unbound or imported provenance is apocryphal;
- globally portable stable identities for mergeable definition and execution history so copied evidence can reconverge without double-counting;
- opaque UUIDv7 identities for independently created durable historical observations, while keeping explicit timestamps, causal relationships, and semantic order separate from identifier ordering;
- deterministic versioned content-derived identities for canonical immutable semantic values, distinct from observation identity;
- basic history-aware CLI operations for registering tracked Rituals, detecting raw-text divergence, reconciling lineage, and explicitly executing unreconciled definitions without losing exact revision identity;
- detailed typed activation/attempt history with stable identities, timestamps, outcomes, retry/reuse decisions, control provenance, and declared runtime/resource context sufficient for later analysis without log scraping;
- secret-safe provenance rules: credentials and sensitive process state are referenced/redacted rather than indiscriminately captured;
- deterministic plan/provenance/event records and `--why` explanations;
- finite `EffectiveResourceCeilings` as a sub-component of each effective Waking execution envelope; execution-machine concurrent-admission limits are a later, separate scheduler/admission design and are not specified by the per-Waking model;
- preserved finite collection results, declared mapped expansion, authoritative expansion membership, per-item mapped Activations, and gather/completion semantics;
- mapped occurrence identity that remains distinct from content equality and survives duplicate values, ordering changes, interruption, and reuse;
- basic dedicated reclamation commands (`plan`, cache eviction, unreachable collection) separated from workflows;
- storage/materialization interfaces that address logical content rather than assuming permanent binding to one local physical path/store;
- schema/record fields that can later describe cleanup residue, richer resources, gates, attention, treatments, longitudinal definition lineage, decentralized replication, retention claims, physical placement, and storage representations without redefining core identities.

V1 explicitly does **not** require general cyclic workflow control, arbitrary runtime topology construction, dynamic dependency discovery, graph composition beyond the minimal Alcove slice of [`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md) §11, human gates, Bell Tower external delivery, a daemon, core-dump capture, sophisticated residue enforcement, large-object content-defined chunking, remote CAS, Archive/Hydrate, Embalm/Exhume, network synchronization, lineage-aware statistical analysis, graph simulation, Woundkeeping decay scheduling, a GUI workflow editor, autonomous code modification, autonomous workflow search, candidate-selection policy, automated promotion of descendants, or Necropolis-specific workflow roles.

The kernel should preserve durable raw observations even when V1 has no analysis layer that consumes them yet. Derived metrics should be recomputable from retained evidence rather than becoming execution-kernel state.

Mapped expansion has a deliberate two-stage sequencing rule:

> **Freeze mapped collection / occurrence / gather identity before the first durable schema is declared stable; implement mapped expansion runtime support late in V1, after static execution, transactional record, CAS, exact reuse, provenance, and basic reclamation are working.**

This prevents a static-only persistence model from hardening into the implementation while keeping the most demanding V1 control feature from blocking the simpler execution skeleton.

### Milestone 0: skeleton, identities, and reserved authority boundaries

- Create workspace and crates.
- Implement canonical ID/path types and serialization.
- Reserve workflow-lineage, graph-definition revision, elaborated-graph revision, graph-instance, activation, attempt/Waking, gate/attention, and storage identity namespaces where needed without implementing all later features.
- Use opaque UUIDv7 identities for every independently created durable historical observation, including GraphInstances, continuations, Activations, Wakings, and other mergeable observation families. UUID ordering is chronological/index locality only, never causal or semantic order.
- Keep canonical immutable semantic values on deterministic versioned content-derived identities rather than UUID observation identity.
- Ensure durable mergeable identities are globally portable and do not depend solely on machine-local database row numbers, insertion order, process IDs, or scheduler sequence numbers.
- Reserve definition-history state capable of representing bound, unbound, and provenance-incomplete/apocryphal revisions without conflating lineage confidence with execution validity.
- Reserve declared expansion-site, runtime expansion-instance, collection-result, mapped-occurrence, and gather/completion identity/record families according to the schema-freeze work, without requiring the mapped runtime to exist yet.
- Define engine-private versus delegable authority classes.
- Reject workflow bindings into CAS/admin/provenance/definition-history/retention/reclamation namespaces.
- Keep Interment/Resurrection administration, retention claims, physical Archive/Hydrate/Evict/Reclaim administration, and raw object-store authority outside Waking capabilities.
- Add structured errors and deterministic machine envelopes.
- Establish versioned typed record envelopes so later analytics and replication can evolve independently of kernel execution code.

### Milestone 1: static graph, canonical identity, and definition history

- Implement artifact/task model and validation with one directed dependency kind carrying an optional value binding. *(Delivered with producer-side terminal-disposition output policy; superseded on 2026-11-27 by consumer-declared admission, in which each consumer declares its inputs and `when` condition and a Summon never names its consumers — [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §8.)*
- Implement multi-predecessor fan-in using ordinary declared input bindings: a consumer is admitted once its required inputs resolve; conflicting overlaps fail before Waking, and divergent immutable values require explicit workflow reconciliation rather than implicit fan-in merging.
- Implement canonical graph/config hashing and deterministic planning.
- Parse and validate declared expansion sites and their legal connectivity even though runtime expansion is deferred until the late-V1 mapped-expansion milestone.
- Persist or reference the normalized authored definition and the exact definition text selected for a graph instance. *(The 0.6 surface defines no separate elaborated graph; a consumer-declared `GraphInstance` records `definition_text`.)*
- Record effective non-secret configuration/policy snapshots or stable references sufficient to explain the instance later.
- Add the minimal authoritative workflow-definition revision store, separate from workflow-visible artifact state.
- Add CLI-first tracked-Ritual registration/status and structured revision creation sufficient to capture basic lineage intent.
- Create workflow revisions against exact expected parent identities so concurrent authors naturally produce branches rather than last-writer-wins updates.
- Detect parsed/normalized working definitions that diverge from the registered tracked revision and report unregistered workflow changes rather than silently inventing lineage.
- Allow explicit execution of unreconciled definitions by preserving an exact immutable revision with unbound lineage; allow provenance-incomplete imports to become explicit new roots or remain marked apocryphal until origin is established.
- Keep copy/paste transport independent from provenance status: exact content identity may recover a known recorded/imported origin.
- Add output/input-binding conflict and chant-circle diagnostics.
- Implement `validate`, `inspect`, and `scheme --why`. *(`inspect` was later removed: `giwri graph` and `giwri check` show the computed structure of a 0.6 Ritual.)*

### Milestone 2: V1 transactional shell execution and private state

**Effect-model correction (2026-08-29).** The pre-alpha path-shaped `effect` binding is retired. Filesystem bindings are the closed four-kind private-view algebra `read` / `edit` / `create` / `scratch`; Waking external-effect authority is modeled separately, with Runtime `network` as the first implemented member. Persistent filesystem mutation is an engine-side Publish transition. The breaking Ritual surface implementing this correction is `giwri_schema = "0.3.0"`, which has landed for the authored surface, normalization, elaboration, and GraphInstance admission; engine-side execution of a boundary Activation is tracked in `DEFERRED.md`. See [`effect-authority-semantics.md`](effect-authority-semantics.md).

**Sequencing correction (2026-08-27).** The original split between Milestones 2 and 3 was impossible as written. M2 required immutable source trees, a private execution view, and a transactional authoritative result record, and every one of those needs the content-addressed substrate — the logical CAS, Merkle-style trees, and a durable authority store — that M3 was to provide. Storage therefore moved down into M2, where the things built on it already were. M3 keeps the work that genuinely sits *above* a working substrate: reuse, provenance analytics, telemetry, and reclamation.

The following moved into M2 from M3 and are **implemented on this branch**:

- local CAS and Merkle-style directory/state trees, with logical content identity independent of whole-file/chunk physical representation and of physical location;
- the first `PhysicalObjectStore` adapter behind an explicit machine-checkable capability declaration, alongside an in-memory adapter proving the contract is backend-neutral;
- the backend-neutral `RecordRegistry` and its first portable/local adapter, providing transactional admission from stable record identity to canonical record-body digest;
- Preserve-before-Record durability ordering and registry transaction conformance, made structural rather than conventional: admission consumes a token no caller can construct without a completed durable preserve. Device-level power-loss validation of the write barrier itself remains open in `DEFERRED.md`;
- migration of the definition-history store onto that substrate, retiring the transitional M1 file layout to a one-way importer;
- standalone Capture of mutable project state as preserved immutable trees;
- safe, create-only Publish as the preservation-first egress boundary.

The rest of the original M2 list is **implemented in code** on this branch, including the Waking lifecycle, sandboxed execution, immutable Activation dataflow, recovery, and the `invoke` / `capture` / `publish` / `why` command surface. See `docs/storage-and-execution-view-semantics.md` §16 for the per-step implementation claim.

Implemented code is not the same as a validated guarantee, and three M2/V1 commitments are landed in code but not yet established, each tracked as an open item rather than presented as complete:

- **Per-Waking resource ceilings.** **[Substantially landed 2026-09-06.]** The bounded-work law is explicit in [`waking-resource-ceiling-semantics.md`](waking-resource-ceiling-semantics.md), and its first V1 vocabulary is closed on measurement rather than on the `setrlimit` enum: wall clock, the two stream capture ceilings, core-file bytes fixed at zero, and the engine-provided writable-scratch footprint. Five mechanisms were measured and refused, because each bounds one process rather than one Waking. Every Waking now resolves that whole set before authorization and records it as one `EffectiveResourceCeilings` value on its existing execution envelope; the sandboxed backend enforces each dimension or refuses before the payload, and the explicitly unsandboxed developer path records its two engine-policy dimensions as not established rather than claiming them. No authored key was added. Two things stay open and are named rather than counted as done: the defaults come from build constants until `agent-plans/2026-09-06-pinned-execution-resource-policy.md` lands, and two writable surfaces — host-backed writable scopes and engine-owned capture spill — have no bound at all. Tracked in `agent-plans/2026-09-03-waking-resource-ceiling-plan.md` and `DEFERRED.md`.
- **Execution-machine admission limits and Servitor scheduling.** Deliberately later and not yet designed. Hard simultaneous-execution ceilings attach to the machine/host where payloads run, not to a workflow or Servitor identity. The later architecture pass must design those machine-owned limits together with Servitor scheduling so remotely managed execution and multiple schedulers cannot bypass host admission. It begins only after the single-Waking `EffectiveResourceCeilings` model is fully defined, implemented, and conformance-tested — a precondition met on 2026-09-06.
- **Native unprivileged sandbox operation.** Kernel isolation is validated in a privileged container; on a stock Ubuntu host `apparmor_restrict_unprivileged_userns` denies the user-namespace creation the composition rests on, and the shipped-AppArmor-profile remedy remains an unvalidated design hypothesis (`docs/packaging-and-host-integration.md`, PR #24).

These gaps are recorded in `DEFERRED.md`; treat M2 as implemented-and-unit-covered rather than fully validated until they are closed or explicitly removed from scope.

**Scope correction (2026-09-05).** Device-level power-loss validation of the Preserve-before-Record write barrier is removed from the M2/V1 gate and rescheduled into Milestone 9. The barrier itself is structural and process-crash conformance is established; what remains is validation of the host storage stack's flush behavior, which needs a root-capable host with a spare block device and is not a correctness risk for the workloads V1 targets. Until it runs, process-death evidence must still not be cited as power-loss evidence (`DEFERRED.md`, "Device-level power-loss durability validation").

- Freeze/import source state as immutable trees rather than mutating the live checkout by default.
- Implement the first execution-view backend and `read` / `edit` / `create` / `scratch` bindings. Waking effects are a separate authority dimension; persistent filesystem mutation leaves through Capture/Publish.
- Ensure sibling edits from one parent use isolated descendants.
- Implement generic shell actions with `reuse=never` safe default.
- ~~Implement process STDIO strictly as immutable-value adapters: declared immutable value -> stdin; captured stdout/stderr -> immutable declared output on known success or retained immutable evidence on known failure.~~ **[Landed 2026-09-05, `giwri_schema = "0.3.1"`.]** A Summon-level `stdin = { from = "<producer>.<slot>" }` and a `stream` slot adapter beside `path`, both crossing the boundary only as immutable values; a stream no slot claims is drained into a bounded head-and-tail fragment kept as failure evidence under a `diagnostic_capture` policy derived from declared secret authority. One engine-owned FIFO transport enforces every ceiling rather than observing it. Live inter-Waking stream edges and mid-Waking process resume remain non-goals.
- ~~Flip the project Capture default from preservation-first to an explicit allowlist.~~ **[Landed 2026-09-18, `giwri_schema = "0.5.0"`.]** `[capture] include` becomes the grant and is required, so a manifest that states no boundary is a located refusal rather than a whole-root default; `include = []` stays the spelling for "capture nothing". The fixed manifest is the only project-reserved path and travels with the observation as a recorded `reserved` set a replay re-derives its boundary from. Every `[ritual.<alias>].path` must be covered by the effective grant and never widens it. Under `unmapped = "refuse"`, observed payloads are staged in an unlinked temporary spool and preserved to CAS only after the complete walk finds no unmapped node; a refusal writes no source bytes to CAS. `giwri status` prunes unrelated unmapped trees and probes only authored exclusion paths beneath them. Plain `giwri init` writes an empty grant (`include = []`); `giwri init --grant-existing` explicitly opts into a broad top-level mapping, which must be reviewed before capture. Preservation-first remains the **Publish** law and is untouched.
- Implement Waking authorization, scratch cleanup, transactional result record, and interruption recovery using the minimal presence/absence lifecycle: Waking existence authorizes launch, `WakingResult` records terminal attempt facts, and semantic Activation terminality remains separate.
- Implement `ambiguous_retry = safe | unsafe` for the Waking-without-`WakingResult` recovery case: default `safe` with no external-effect authority and `unsafe` when any external-effect authority is declared, with explicit workflow override. Known Waking outcomes remain governed by ordinary retry policy. The authored override is a `giwri_schema` change and arrived with the bump to `0.1.0`, and it forced the runtime capability vocabulary closed at exactly `{ network }`: the derived default is read off how declared capabilities are *classified*, and an open string list cannot be classified without guessing what the process would do.
- Record typed attempt lifecycle timestamps, execution/contract outcomes, requested resource/runtime context, and retry/control relationships at authoritative record boundaries without requiring a fine-grained transition log.
- Preserve UUIDv7 graph-instance/continuation/Activation/Waking observation identities suitable for later idempotent state merge.
- Keep secret values and indiscriminate host/process-environment dumps out of retained provenance by default.
- Record basic cleanup outcome fields even before rich residue enforcement exists.
- Add JSON/NDJSON output and `invoke`.

### Milestone 2.1: Runtime semantics, environment, and secrets — **delivered**

M2 executed payloads against whatever userspace the host happened to have, and carried capabilities on a per-Summon `runtime` block. M2.1 separated the reusable *execution environment* from the per-call-site *contract*, and is complete. Its full semantics are frozen in [`runtime-environment-and-secret-semantics.md`](runtime-environment-and-secret-semantics.md); its place in the provider sequence is [`runtime-provider-milestone-sequencing.md`](runtime-provider-milestone-sequencing.md).

As landed:

- **Named Runtime definitions** declared once at Ritual scope (`[ritual.runtime.<name>]`), selected by Ritual `default-runtime` or per-Summon `runtime`, with the per-Summon `runtime` table retired and `timeout` staying a Summon-level key. A Summon selects a Runtime; it never narrows or extends one. `giwri_schema` reached `0.2.0`.
- **Exact Runtime-definition identity** under its own digest domain, so a pinned Ritual definition fixes the definitions themselves rather than names whose meaning may since have changed.
- **`RuntimeResolution` / `RuntimeResolutionResult` as authoritative retained records.** Obtaining executable userspace is externally observable work, so it gets durable authority before it happens and a durable result afterwards. Provider work is forbidden before resolution authority, and a Waking is forbidden without a successful result it names — so a provider refusal stops before any Waking exists while still leaving evidence that the work was attempted. Locally available successful results are reused opportunistically; cache loss or an executor change resolves afresh.
- **A provider-neutral realization boundary**, with no provider integration behind it yet.
- **The bootstrap provider**: the M2 unsandboxed path moved *underneath* Runtime selection rather than staying beside it. Its realization is always **weak** and fresh per Waking, it is fail-closed, and it serves sandboxed Wakings too until a hermetic provider exists — a truthful weakness rather than a hermeticity claim.
- **Explicit non-secret process environment.** Runtime-authored `env` (`0.2.1`) composed with the provider's own contribution under a frozen conflict rule, and a payload environment constructed rather than inherited.
- **Secret requirements** (`secrets = [{ ref, env|file }]`, `0.2.2`) with engine-private resolution, both V1 delivery adapters, and the placement law that keeps an ephemeral secret file outside every declared scope, unreachable by the alias walk, and never a harvest candidate.
- **The full Waking lifecycle around both.** The Waking body gained its `runtime_resolution_result` link and `environment` provenance; `WakingResult` gained `secret_delivery`; and the two ways the engine can *watch* a payload fail to start — a sandbox refusal and an unresolved secret — became known non-launch outcomes with ordinary results, not the ambiguous state. The sandbox gained its ephemeral secret facility, and the helper protocol moved to version 2 so a delivered credential never travels in `argv`.
- **Inspection**: `giwri why waking` explains the Runtime and secret sides of a Waking without values, `giwri why runtime-resolution` explains a resolution, `giwri invoke --secret <ref>=<VAR>` configures the engine-private source, and `--unsandboxed` carries deprecation wording pointing at Runtime selection.
- **Conformance specimens** proving the least-authority idiom the layer exists for: separate Runtimes, separate credentials, and no Summon able to acquire authority its Runtime does not declare.

M2.1 deliberately did **not** supply a hermetic provider, and claims no hermeticity, no filesystem/process least authority beyond what the kernel sandbox itself enforces, and no cross-Waking userspace equivalence for its bootstrap realization.

### Milestone 2.2: OCI hermetic Runtime provider — **delivered**

The first strongly identified sandboxable userspace provider, inside the M2.1 resolution authority/result lifecycle, and the first milestone that may claim hermeticity and full sandboxed least-authority separation. Scope and constraints are in [`runtime-provider-milestone-sequencing.md`](runtime-provider-milestone-sequencing.md); the implementation sequence and its evidence are in `agent-plans/2026-08-27-m2.2-oci-runtime-provider-plan.md` and the tooling spike `agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md`.

As landed:

- **An authored provider source.** A named Runtime may declare `source = { oci = "<reference>" }` (`giwri_schema` `0.2.3`), following the ordinary `registry/repository[:tag][@sha256:<digest>]` grammar, with a malformed reference refused as a located validation error. `source` joins Runtime-definition identity exactly as `capabilities`, `env`, and `secrets` do. A Runtime with no `source` still means the weak bootstrap/host realization, so nothing authored before this milestone changed meaning. Milestone 2.3 N1 adds the second tag, `source = { nix = "<installable>" }` (`giwri_schema` `0.2.4`), and N2 builds the realization adapter behind it: a Runtime declaring it validates and is routed to a provider that composes ordinary Nix tooling — never to the host.
- **A real provider**, composed rather than reimplemented: `oci-client` for distribution (rustls only), `ocirender` for layer application, and a GIWRI-owned digest-named blob cache with temp-file-plus-atomic-rename publication, re-hashing on read, and opportunistic `.partial` reclamation at provider startup. No registry request, acquisition, cache write, or unpack begins before its `RuntimeResolution` is durable, and no Waking exists without a successful `RuntimeResolutionResult`.
- **Strong realization identity.** The realization identity is always the **platform manifest** digest, never an index digest — two hosts that resolved one index did not obtain the same userspace — and the resolved index digest is retained as provenance when the authored reference went through one. An authored digest is honoured at whichever level the author pinned it. A platform that does not match the executing host is refused at resolution rather than adopted.
- **Replay-defensible resolution.** Every write on the provider path is content-addressed and verified or a local tree destroyed and rebuilt, so an interrupted resolution is retried by re-running the identical operation. It never consults Summon `ambiguous_retry`, which governs Wakings alone. Replay safety is not digest stability: re-resolving a mutable tag may truthfully return a different manifest, and both historical results are retained.
- **Rootfs projection into the sandbox.** The realization's userspace is projected read-only as the tree's own top-level entries before anything else in the private root, with GIWRI's own facilities excluded rather than overmounted and three unbuildable arrangements refused before launch. It travels as a version-2 `runtime` request field rather than a version-3 protocol; a helper that predates the field refuses at `protocol-decode`. `Unsandboxed` refuses a projection rather than approximating it against the host's own `/usr`.
- **A narrow image-metadata policy.** The image config's `Env` becomes the realization's provider-default environment contribution, beneath the Runtime's authored `env`. `Entrypoint`, `Cmd`, `Volumes`, `WorkingDir`, and `User` are read by nothing.
- **Conformance under real isolation.** DNS, TLS, and the two network states are measured against a hermetic loopback specimen whose trust store and name databases come from projected userspace alone; the least-authority specimen proves credential separation between Runtimes, that registry credentials never reach a payload surface or a durable record, and that no ambient host credential file is visible.
- **Inspection**: `giwri why` renders the resolution, the source, the exact realization and platform, the provider class, and the Waking linkage, explains why a failed resolution produced no Waking, and shows two Wakings of one graph instance truthfully reporting different digests under a mutable source.

M2.2 proves hermetic Runtime execution. It does **not** prove provider representation neutrality; M2.3 does that.

### Milestone 2.3: Nix Runtime provider and provider-neutrality proof — **delivered**

Nix through the same `RuntimeRealization`→Waking contract. Its natural physical shape differs from OCI's, which is exactly why it is the conformance test that the abstraction is genuinely provider-neutral rather than "container image" under a generic name. Scope and constraints are in [`runtime-provider-milestone-sequencing.md`](runtime-provider-milestone-sequencing.md); the implementation sequence and its evidence are in `agent-plans/2026-08-27-m2.3-nix-runtime-provider-plan.md` and the tooling spike `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`.

As landed:

- **A second authored provider tag.** `source = { nix = "<installable>" }` (`giwri_schema` `0.2.4`) joined the `oci` tag beneath the same `source` key without displacing it or changing what a Runtime declaring neither records — the tagged-table shape doing what it promised. GIWRI parses no installable grammar, because that is Nix's own evolving question and a second implementation of it would be a second, disagreeing answer; what is validated is only what GIWRI is answerable for — non-empty, one argument rather than a way to reach the provider's mode switches, no control characters, and short enough to retain verbatim beside the realization it produced.
- **A real provider composed from four ordinary invocations.** `nix build --out-link <engine-held root> --print-out-paths --no-write-lock-file` realizes into a garbage-collection root the engine holds, so the host's next collection cannot take the output back while GIWRI is still recording it, `nix-store --query --requisites` is Nix's own answer to what the runtime closure is, and `nix config show system` plus `nix --version` are provenance asked only once a realization exists. No evaluator, no closure computation, no lock semantics, no store-graph traversal. The impure modes V1 refuses stay refused by absence rather than by a check: no code path can spell them. Nothing begins before the `RuntimeResolution` is durable, and no Waking exists without a successful result.
- **Strong realization identity of a different shape.** The identity is the realized output store path — provider-native, immutable, and the only store path anywhere in a durable record. The closure is executor-local physical input, so the result records its *size* and never its members, which is how the executor-local-paths law holds for a provider whose userspace is nothing but paths. Nix's own `system`, the tool's version, and which layer of the tooling search answered are retained beside it.
- **Tooling located rather than found.** An operator override, then the installed profiles in order, then nothing; `nix-store` comes from the directory the located `nix` came from. The path is host-local and not durable; which layer answered is. A host with no Nix refuses and names every path it probed.
- **A composed child environment with a measured boundary.** The `nix` child starts from nothing and receives `HOME` and `NIX_SSL_CERT_FILE` alone, because an inherited environment is a second, unfrozen command surface — `NIX_CONFIG` by itself can replace substituters and disable Nix's own sandbox. Scrubbing `PATH` bounds the V1 contract to the inputs Nix fetches in process; an external-fetcher input fails loudly in evaluation, before any realization exists.
- **Per-closure-member store projection, with no new sandbox mechanism.** A Nix realization states one read-only projection per distinct closure member at the member's own native absolute path; the store directory itself is never a target, since binding it would carry every unrelated package on the executor into every Waking. `giwri-sandbox` gained tests and not one line of projection logic — the M2.2 surface already accepted a *set* of projections rather than one root filesystem, which is the milestone's thesis arriving as a result. A real kernel proves it: a dynamically linked payload starts with its loader in one member and its executable in another, edits and additions are refused, and an unrelated package on the same store is unreachable.
- **Environment, network, and secret conformance.** The realization contributes `PATH` into the realized output's `bin` and nothing else, beneath the authored `env` (**[Revised 2026-12-04]** plus `SSL_CERT_FILE`/`NIX_SSL_CERT_FILE` when the output carries `etc/ssl/certs/ca-bundle.crt`); no ambient engine variable reaches a payload. Granted network validates TLS against an anchor in a projected closure member, denied network sees `lo` alone, and name resolution has no ambient answer at all because a closure carries no `/etc` — correct behaviour under the rule that resolver facilities are the provider's, and recorded in `DEFERRED.md`. Provider acquisition network is independent of a payload's network authority, argument for argument. A cache credential the engine's Nix really read reaches no payload surface and no durable record, including down the diagnostic channel: the transport reads the tool's standard error at no point, so a refusal detail is composed of GIWRI's own words.
- **The neutrality proof itself.** One authored workload said twice, differing only in `source`, driven through admission, resolution, realization, executor-local reuse, the sandbox specification, and the durable read-back by a single function generic over the provider — containing no `match`, no provider name, and no realization-shape test. What legitimately differs is a closed, asserted enumeration; four layers that could each have inferred that an image and a closure are one environment are each measured not to; and the identifier scan holding the executor to a provider-neutral vocabulary now covers the sandbox crate too.
- **Least authority and inspection.** The agent/test/publish separation repeated under Nix-sourced Runtimes realized into a real store, with no ambient host or unrelated store visibility. `giwri why` needed no Nix vocabulary at all: it renders the resolution, the authored installable character for character, the realized output as the strong identity, the closure's size, the platform, the tool version and which search layer found it, and the Waking linkage — and renders a troubled provider resolution in a vocabulary that borrows not one word from an attempt of unknown outcome.
- **[Added 2026-12-04] Package-set sources.** A Nix Runtime may name a nixpkgs revision and a set of attribute paths instead of an installable; GIWRI renders, pins, preserves and builds it, so a project needs no flake of its own (`agent-plans/2026-12-04-nix-runtime-definitions.md`, slice A).

Three residuals are recorded rather than closed, and each is in `DEFERRED.md`: interrupting a genuinely long *local* build and characterizing its replay, which is a claim about Nix that no GIWRI-side test can make; a provider-supplied resolver facility for a realization with no root filesystem, if a workload ever needs one; and a non-durable operator channel that would show what the tool actually said while keeping it out of retained history.

### Milestone 3: V1 content-addressed reuse, provenance, and basic reclamation

The storage substrate this milestone was to introduce moved into Milestone 2, because M2 could not be built without it. What remains here is the work that sits above a working substrate rather than beside it: reuse, richer provenance, telemetry, reclamation, and cross-replica convergence.

- ~~Add local CAS and Merkle-style directory/state trees.~~ **Done in Milestone 2.**
- ~~Keep logical content identity independent of whole-file/chunk physical representation and physical location.~~ **Done in Milestone 2.**
- ~~Implement exact reuse for controlled contracts and recorded task records.~~ **Done:** `reuse = "exact"` substitutes an eligible prior resolved result without a Waking, keyed on the process-visible execution contract, recorded as its own `ReuseDecision` family and explained by `why`. Evidence-based substitution stays out of the first durable schema by decision.
- **Implemented and validated on this branch — first execution-provenance slice:** give each successful fresh `invoke` a pinned `GraphInstance`, root `ExecutionContinuation`, and causal `Activation` records; preserve the exact loaded definition and effective non-secret invocation snapshot after admission Capture; explain the root with `why graph-instance`; and associate a uniquely matching bound RitualRevision automatically without treating it as source origin or ancestry. This closes the run-root join for static traversal, not M3 as a whole.
- **Implemented on this branch — pinned static-traversal resume:** `giwri resume <execution_continuation:UUID>` selects an exact leaf, reconstructs only its frozen lineage cuts, and continues the same GraphInstance from CAS-pinned definition/configuration. A child is durable before resumed work; settled effects are not repeated; retries keep Activation/input identity and coordinates; an empty composed branch reports no-work without a child. Exact-reuse candidates remain the existing project-global projection, but each new decision is frozen under the child and source attempts are paired to their own basis-matched resolutions. `why graph-instance` validates and renders every continuation and separate leaf projection. Capture replay is anchored at the current verified project root but governed by the admission Capture grant. An unresolved Publish is refused pre-child because its prior crossing may have partially changed the destination and explicit reconciliation is not implemented.
- **Implemented on this branch — timing coverage for every implemented execution observation:** `ExecutionContinuation`, `Activation`, resolved-input facts (and the input-conflict facts, removed 2026-11-27), `ActivationResolution`, terminal dispositions, reuse decisions, and `StdioFragment` now carry explicit advisory timestamps. Legacy bodies that predate the field still decode and re-encode without byte changes or fabricated UUID-derived time; new bodies use the existing `ObservationTimestamp` representation and report clock quality as `unknown` when the executor has no stronger signal. Timestamps do not create causal order. M4 landed the expansion, mapped-occurrence, and Gather families (2026-12-28).
- **Implemented in this M3 follow-up — inspectable observation chronology:** existing `why` reports expose the timestamp for a resolved input set, Activation resolution, reuse decision, diagnostic stdio fragment, and recorded terminal disposition (including boundary failures). JSON leaves legacy timestamps absent; human output labels each value advisory and never changes causal, branch, or attempt ordering. A state explained directly by a Waking result or substitution does not invent a separate terminal-disposition timestamp when no such record exists.
- **Implemented on this branch — complete timestamp visibility across current recorded `why` targets:** `why waking` exposes Waking authorization, WakingResult, and its linked RuntimeResolution/RuntimeResolutionResult times; `why activation` exposes each Waking and optional result time in attempt order; `why runtime-resolution` exposes authorization and optional result time; `why boundary` exposes the crossing/failure authority time; and `why graph-instance` exposes admission Capture time. All new JSON time members are optional for old report decoding, but current records emit their stored values. Missing facts remain absent, human labels are advisory, and timestamps never sort or order the causal projection.
- **Implemented on this branch — local workflow-history inspection:** `why grimoire`, `why ritual-revision`, and `why bloodline` project admitted local history through a non-creating, non-recovering read path. They expose revision ancestry and placement, explicit source/authorship/derivation evidence, and complete Bloodline advance frontiers, retaining unselected and rival-claimant states. Exact content equality and identity ordering are not treated as provenance or chronology. This makes the current definition-history facts inspectable; it does not close the broader typed causal-history/provenance surface below.
- Complete the deterministic typed **causal history/provenance** surface with enough raw detail for later timing, traversal, retry, reuse, failure, and resource analysis; do not introduce one authoritative global event order where the causal fact graph is only partially ordered. This remains open for the full surface; current observation families and timing/`why` projections are recorded above, and the M4 expansion/mapped observations landed on 2026-12-28.
- **Invariant (established):** Derived analytics stay outside authoritative execution state; future analytical views must be deterministic, rebuildable projections over immutable facts (`docs/causal-history-and-convergence-semantics.md` §§7, 12.3). Concrete cohort and longitudinal analysis remains later milestone work.
- ~~Ensure retained execution observations root enough workflow-definition history to reconstruct the exact graph and configuration that produced them.~~ **Done for the implemented static traversal:** `GraphInstance` preserves the exact definition and effective configuration in CAS, links the admission Capture/tree, and the local typed-reference collector keeps those values reachable; `why graph-instance` reads the pinned values back by digest.
- ~~Ensure repeated import/merge of the same immutable observation is idempotent by stable identity even before network synchronization exists.~~ **Done at the history/storage substrate:** `RecordRegistry` admits the same identity/body digest idempotently and rejects same-identity/different-body input; the three-replica history and LoreStore tests exercise duplicate union and repeated copied admissions. This does not add a transport or network-sync API.
- **Implemented in PR #138 — per-Preserve storage telemetry:** an optional ephemeral observer reports submitted logical bytes, newly retained payload bytes, hashing time, adapter `put_if_absent` time, and total Preserve time per acknowledged operation. Newly retained payload bytes are a portable logical-growth measure, not physical I/O; observations are not persisted.
- **Implemented in PR #139 — local store statistics:** `giwri store stats` reports the current local CAS object count and retained payload-byte total, read-only and on demand. It does not create an absent store, persist measurements, claim filesystem allocation or physical I/O, or promise an atomic snapshot during concurrent changes. Actual backend I/O measurements and remote/backend-wide inventory remain separate future work.
- **Implemented on this branch — unreachable local CAS collection:** `giwri reclaim objects plan|apply` uses per-run hash indexes and exhaustive typed roots from every admitted record. Apply recomputes under the exclusive local registry handle, discards rebuildable index entries before removing candidates, and reports stored payload bytes rather than physical I/O or allocated space. Unsupported record families refuse the whole operation; no record or admission is deleted.
- **Boundary:** local CAS reclamation is residency maintenance, separate from Interment history, and cannot erase authoritative historical identity. Provider runtime-cache reclamation remains a separate explicit operation.
- ~~Ensure local Stash inventory inspection cannot mutate history or retention.~~ **Done in PR #139 (`giwri store stats`):** the current inspection path enumerates only the existing local CAS, creates no store for an absent inventory, persists no measurements, and does not open the record registry. This does not implement future retention administration.
- **Differential clean/incremental CAS capture fixture:** confirm that clean and
  incremental captures of the same final filesystem state converge on the same
  canonical tree while the incremental store retains superseded immutable
  values. Implemented in `giwri-engine::capture_walk`.
- ~~Add reclamation-root safety fixtures.~~ **Done on this branch:** typed-family reference fixtures, nested/shared-tree reachability, unsupported/malformed/missing/corrupt/symlink refusal, non-creating planning, and actual-binary apply coverage.
- ~~Add standalone merge and force Publish modes.~~ **Done:** `giwri publish` supports safe, merge, and force modes; merge requires an explicit common base, and displacing modes preserve the destination pre-state before mutation.
- ~~Add the safe-only built-in Publish node.~~ **Done:** a boundary Publish Summon executes engine-side as a safe/create-only sink, records its attempt and terminal outcome, and refuses collisions before mutation. `publish_ambiguous` is never automatically replayed.
- Define any broader automatic Publish retry policy separately; retries must not be inferred from the existence of the safe-only node. See the corresponding entries in `DEFERRED.md` for retry policy and authored merge/force modes.
- Authored merge/force modes for boundary Publish remain a separate future schema and disposition design; standalone `giwri publish --mode merge|force` does not imply authored graph support.

The run-root plus static-resume slices do not implement branch-selection/reconciliation after divergence, semantic migration into a new GraphInstance, analysis/telemetry, repeated cross-replica merge validation, or broader provenance consumers. Those remain open M3 work rather than implied by `why graph-instance` or ordinary leaf resume.

### Milestone 4: V1 declared mapped expansion and gather

**Status (2026-12-28): implemented**, by `agent-plans/2026-12-28-runtime-expansion-and-gather.md`; [mapped expansion runtime semantics](mapped-expansion-runtime-semantics.md) is the runtime contract. Nested mapped structure is not permitted by the definition model in V1, so its conformance fixture does not apply.

This is the final major V1 capability. It is intentionally implemented after the static execution/CAS/reuse foundation so mapped execution exercises already-established record, recovery, provenance, and reuse semantics instead of inventing parallel versions of them.

- Implement runtime expansion only at expansion sites declared by the pinned definition, using already-declared executable templates and connectivity.
- Consume preserved finite collection values and record an authoritative expansion membership before any mapped child becomes eligible.
- Give every expansion visit an `ExpansionInstance` identity distinct from the authored expansion site and from the collection value that drove it.
- Represent every mapped item as an occurrence identity distinct from content equality, retaining content digest, optional stable key, and ordering/display metadata as appropriate.
- Preserve duplicate values and ordering changes without collapsing distinct mapped occurrences or making ordinal position the sole durable identity.
- Create current-run mapped Activations from recorded membership; retries remain additional Wakings of the same mapped Activation, while a later recurrence through the expansion site creates a new expansion instance.
- Keep mapped cardinality independent from both per-Waking `EffectiveResourceCeilings` and the later execution-machine admission / Servitor scheduling design.
- Allow mapped children to execute or exact-substitute independently according to the ordinary reuse rules.
- Implement gather/completion against the authoritative expected membership set rather than inferring completeness from whichever outputs happen to exist.
- Represent zero-cardinality expansion as a valid recorded empty membership rather than as an absence or a failure.
- Preserve explicit per-member resolution so gather can distinguish pending, resolved, failed, and cancelled members, and validly empty membership.
- Resume from recorded collection and expansion membership without rerunning a producer merely to reconstruct cardinality.
- Make `--why` trace any mapped Activation through its expansion instance, recorded collection occurrence, declared expansion site, bindings, and eventual gather relationship.
- Add conformance fixtures for duplicate content, stable-key reorder, zero-member maps, interruption around collection/membership record, partial child completion, mixed per-item reuse, collection-producer reuse, and nested mapped structure where permitted by the definition model. Concurrency fixtures belong to the later execution-machine admission / Servitor scheduling design, not mapped-expansion semantics.
- Reject attempts to use mapping as a back door for undeclared executable definitions, undeclared connectivity, or dynamic dependency discovery.

**A release after Milestone 4 is the minimal V1 target.** The late placement is intentional: mapped expansion is required for a practically useful V1, but the simpler execution substrate should exist before the capstone feature is wired through it.

## Post-V1 research sequence and EAGE publication boundary

> **[Revised 2026-12-30]** No paper is being written, so "publication" below is no longer a goal and sets no deadline or order. The features themselves (experiments over retained history, fault campaigns, static verification) are still wanted; their order after Milestone 4 is open.

Milestone 4 remains the **minimal V1 release boundary**. The immediate milestones after it are deliberately ordered around the next research objective rather than around infrastructure completeness: GIWRI must first represent a large fraction of realistic agentic control structures, then support longitudinal controlled comparison over retained evidence, then add reusable fault campaigns. Static Ritual verification follows immediately after that publication-oriented sequence so the same declared graph can be checked formally before execution as well as characterized empirically after execution. Large-object scaling, tiered storage, lifecycle hardening, human gates, notification infrastructure, and self-hosting remain valuable, but they are not prerequisites for the first Empirical Agentic Graph Engineering results paper.

The research sequence therefore has three explicit gates:

- **After Milestone 6, GIWRI is research-capable for longitudinal EAGE pilot studies.** It can represent the required bounded control motifs and derive repeated-cohort/treatment analyses from immutable execution history.
- **After Milestone 7, GIWRI reaches the intended EAGE publication-readiness target.** The fault engine adds the explicit controlled-fault campaign already required by the paper's minimum evidentiary bar. Publication still depends on obtaining the actual multi-workflow, multi-intervention evidence corpus; the milestone is a tooling boundary, not a claim that results exist automatically.
- **After Milestone 8, GIWRI gains first-class pre-execution structural/workflow verification over the exact Ritual representation.** This is intentionally complementary to, not a prerequisite for, the first EAGE paper.

### Milestone 5: research-capable control flow and bounded recurrence

This milestone pulls forward the subset of the former general-control milestone required to represent the EAGE paper's reference workflows. It does **not** pull forward all graph composition, human-gate, or daemon machinery.

*(Restated 2026-11-27. This milestone was first delivered on producer-side disposition routing; that model is superseded and removed. The bullets below describe the consumer-declared model of the [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md).)*

- Add the declarative workflow-control layer above the artifact DAG as consumer-declared admission: each Summon declares its inputs and, where needed, a `when` condition; whether it runs is a deterministic function of recorded facts.
- Let consumers declare deterministic predicates over producers' declared outcome sets, dispositions and their detail, typed JSON values, and loop exhaustion.
- Support explicit conditional and recovery paths, each declared by its consumer, without encoding domain-specific meanings such as evaluator, reviewer, planner, or fixer into GIWRI.
- Add bounded revenance/corrective recurrence, explicit stop predicates, and hard iteration/budget ceilings.
- Preserve the semantic distinction between retry and recurrence: retry is another Waking of one Activation under the same exact contract; revenance creates a new semantic Activation that resolves current inputs anew.
- Keep control decisions and recurrence ancestry reconstructable from authoritative history and explainable through `--why`.
- Add conformance specimens for an evaluator-driven bounded revision loop, a conditional recovery path, recurrence exhaustion, and a branch whose stop predicate terminates without another Waking.
- Leave reusable graph components, richer general reduce/composition policy, durable manual Vigils, capability attenuation, and broader human-in-the-loop control to Milestone 11 unless a reference workflow proves one of them is required earlier.

### Milestone 6: EAGE longitudinal experiment and analysis layer

This milestone is intentionally **analysis-side rather than execution-kernel ontology**. It consumes GIWRI's retained immutable evidence and produces recomputable experimental datasets, statistics, and reports. Exact packaging may be a companion crate/CLI or ordinary analysis workflows; the architecture law remains **preserve observations; recompute interpretations**.

- Define versioned experiment/treatment descriptions that reference exact workflow-definition revisions, workload/cohort membership, treatment configuration, Runtime/resource context, and predeclared outcome metrics without turning cohort or treatment into Waking semantics.
- Derive machine-readable cohort tables from the authoritative causal fact history, including relevant Activations, Wakings, mapped populations, control traversal, retries/revenance, outcomes, timing, resource observations, reuse/substitution, and exact definition/treatment identity.
- Support longitudinal comparison across explicit workflow/project descendants so an intervention can be compared against its control/baseline without relying on mutable "current" state.
- Support randomized, keyed, or explicitly matched treatment assignment where practical, retaining enough provenance to reconstruct cohort construction.
- Provide basic repeated-cohort descriptive statistics and uncertainty estimates with the statistical method and assumptions recorded alongside the derived result.
- Make **multiplicity is not independence** operational: preserve/consume the execution hierarchy needed to group correlated observations and avoid treating mapped siblings, retries, or repeated observations sharing upstream context as automatically IID.
- Separate directly observed facts, statistical estimates, causal claims under controlled intervention, and simulated/counterfactual quantities in analysis output.
- Version metric/analysis definitions so published tables and figures can be recomputed from retained evidence rather than becoming authoritative kernel state.
- Produce standard machine-readable result artifacts plus publication-oriented tables/plots for timing, quality/success, failure/recovery, traversal, recurrence, reuse, and resource/cost measures where those measures are actually available.
- Implement the initial reference-workflow harnesses and run pilot cohorts across at least the deterministic baseline, a stochastic mapped workflow, and a bounded agent/evaluator recurrence workflow.

**Research-capable boundary:** after Milestone 6, non-fault graph interventions such as ablation, component replacement, evaluator relocation, retry/recovery changes, recurrence-budget changes, and repartitioning can already be represented as explicit definition/treatment revisions and evaluated longitudinally. M7 is not required to begin accumulating useful evidence.

### Milestone 7: fault engine, intervention campaigns, and EAGE publication target

- Implement the fault registry/manifests and fixture-safe fault families already reserved by the `fault_overlay` authored domain.
- Add inject/revert/campaign commands with deterministic derivation, reproducible treatment identity, and explicit blast-radius controls.
- Test reversion, reproducibility, containment, and the separation between fault authority, invalidation, reclamation, and destructive storage authority.
- Integrate fault campaigns with the Milestone-6 experiment/cohort layer so fault presence, family, target, derivation, and probability are retained as explicit treatment provenance rather than inferred from outcomes.
- Exercise normally rare recovery paths under controlled faults and compare them against matched/control cohorts using the same longitudinal analysis path as ordinary graph revisions.
- Treat graph-structure interventions that do not require runtime fault injection — ablation, repartitioning, component replacement, evaluator movement, retry/recovery changes, recurrence-budget changes, and similar edits — as explicit versioned workflow/treatment revisions rather than inventing privileged mutation semantics for each intervention family.
- Run the EAGE 3 x N evidence campaign: at least three structurally distinct workflow specimens, several intervention families on the primary workflow, repeated cohorts with basic uncertainty, at least one controlled fault campaign, and at least one useful null/negative intervention result.
- Demonstrate that reported metrics and cohort membership can be recomputed from retained raw evidence and exact workflow/treatment revisions.

**Publication-readiness target:** completion of Milestone 7 plus a satisfactory empirical corpus is the intended boundary for serious drafting/submission of the first EAGE results paper. Milestones 8 and later should not block that paper unless the experiments themselves expose a concrete dependency.

### Milestone 8: static Ritual analysis and workflow verification

This milestone makes static verification a first-class consumer of the same exact validated Ritual representation that GIWRI executes. It should not introduce a second manually maintained formal model merely to answer graph-level questions. Detailed design and prior-art notes live in [`static-analysis-and-workflow-verification.md`](static-analysis-and-workflow-verification.md).

- Implement a versioned analyzer over the exact validated Ritual and its static topology document, with no framework extraction layer.
- Implement reachability, reverse reachability, dead-end, strongly-connected-component/cycle, dominance/post-dominance, and witness-path infrastructure.
- Implement GIWRI-aware control-shape checks for conditional admission, recurrence, mapped expansion/gather, and terminal dispositions.
- Implement bounded-recurrence checks that distinguish retry from semantic recurrence and verify finite recurrence/exhaustion structure where statically decidable.
- Implement mapped expansion/gather template checks plus membership-aware validation for concrete recorded expansion instances where static template analysis alone is insufficient.
- Implement Vigil path/dominance analysis, including whether a selected target or external-effect boundary is reachable without crossing a Vigil.
- Implement generic authority/effect reachability selectors over Runtime capabilities, Waking external-effect authority, Capture/Publish boundaries, exact node identities, and author-defined tags without introducing domain-specific node roles.
- Implement contract-completeness checks instead of special-purpose `tool` declarations.
- Generate machine-readable and human-readable witness paths/counterexamples for every failed path property.
- Define a small generic path/temporal-policy representation and prototype graph × automaton verification for high-value safety forms before considering full LTL.
- Version analyzer and policy definitions so verification results name the exact Ritual revision and normalized-definition identity and can be recomputed.
- Add conformance fixtures for bypassed Vigils, trapped recurrence regions, impossible termination, malformed gather/expansion structures, effect-authority bypass paths, and conservative/unknown outcomes.
- Explicitly classify analyses as complete, conservative, membership-dependent, or unsupported rather than converting inability to prove into a defect claim.
- Investigate classical workflow/model-checking prior art — workflow-net soundness, BPM temporal compliance, SPIN/Promela, NuSMV, YAWL verification, and related decidability results — before freezing native analysis claims.
- Treat static complexity/risk metrics as hypotheses that can later be validated against Milestone-6/7 empirical evidence rather than as inherently meaningful scores.

### Milestone 9: large-object/storage hardening and substantial workloads

- Execute device-level power-loss validation of the Preserve-before-Record write barrier (`dm-log-writes` replay, `dm-flakey` barrier dropping, VM hard reset) against the landed CAS and RecordRegistry adapters on ext4 and btrfs, and close the two fsync weak points the M2 durability report names. Rescheduled here from Milestone 2 on 2026-09-05.
- Add whole-file/chunk storage descriptors if not already active.
- Implement and benchmark content-defined large-object chunking before high-volume 3D/simulation adoption.
- Add compression/storage-tier experiments and provider-neutral remote `PhysicalObjectStore` interface work as justified.
- Reserve the Archive/Hydrate abstraction: archived payload keeps the same logical identity while physical placement changes.
- Prototype policy-checked Archive/Hydrate behavior without making a remote provider part of execution semantics.
- Add portable project-history bundle/export/import experiments before introducing hosted synchronization, preserving immutable identities across copies.
- Exercise the system on substantial deterministic, scientific-data, and 3D/asset-generation workloads, feeding their retained evidence through the Milestone-6 analysis layer where useful.
- Verify that evidence histories collected independently on multiple authority replicas can be unioned without double-counting copied observations and analyzed as one provenance-preserving corpus.

### Milestone 10: lifecycle and tiered-storage hardening

- Add activation resource/residue ledgers and stronger quiescence checks.
- Add process-group/cgroup/Job-Object cleanup where practical.
- Add configurable crash-evidence capture with core dumps disabled by default.
- Add explicit Interment/Resurrection/tombstone semantics where operational evidence justifies them.
- Add distributed retention-claim/release records with convergence semantics distinct from Interment.
- Add verified physical-placement observations and provider durability/integrity checks.
- Implement **Archive/Hydrate** and GIWRI-facing **Embalm/Exhume** porcelain where remote storage support is mature enough.
- Make Embalm preservation-first: qualifying remote copies must be established and verified before local Evict becomes legal.
- Add explicit `Evict` versus `Reclaim` policy: Evict removes a local copy while preservation remains satisfied elsewhere; Reclaim removes physical data no active obligation requires that copy to satisfy.
- Support authority-complete but payload-sparse replicas without treating physical absence as deletion intent.
- Add richer reclamation/eviction policy using observed recomputation/storage economics.

### Milestone 11: general graph composition and human gates

This milestone broadens Milestone 5's deliberately narrow research-capable control subset into richer reusable workflow-control facilities.

- Add richer reduce policies and reusable graph components while retaining global scheduler/provenance visibility; V1 map/gather remains the primitive population foundation.
- Add durable manual gates/Vigils, `pending`, `review`, and `resume`.
- Add capability attenuation across nested scopes.
- Broaden control/composition features beyond the bounded recurrence and conditional admission required for the initial EAGE specimens, while preserving declared connectivity and explicit authority.
- Model requests for additional authority, budget, review, clarification, or other judgment through ordinary typed result values, declared outcomes, and Vigils. Do not add a generic escalation node/operation; a Vigil records a declared outcome, which its declared consumers act on, and never mutates an existing Waking's authority.

### Milestone 12: Bell Tower attention and optional daemon infrastructure

- Add durable attention-event/outbox model distinct from event history and gate state.
- Add deduplication/correlation/severity policy and terminal inspection first.
- Define a tiny pluggable delivery-sink interface with idempotent retries.
- Add external adapters only when maintainable; no adapter is required for correctness.
- Experiment with an optional daemon for outbox delivery/waiting/scheduled work without moving semantic ownership out of the core library.

### Milestone 13: Necropolis workflows and self-hosting integration

- Implement the generic capabilities needed by Necropolis workflows; do not add Necropolis-specific node roles to GIWRI.
- Let the Necropolis repository define reconstruction, scoring/evaluation, Woundkeeping, selection, review, and treatment/control graph definitions from ordinary primitives.
- Run GIWRI control and treatment histories through those external workflow definitions.
- Preserve generic lineage/provenance sufficient for Necropolis to perform lineage-aware statistics and decay-aware Woundkeeping analysis, using the longitudinal analysis boundary established in Milestone 6 rather than moving those interpretations into the GIWRI kernel.
- Treat closed-loop self-development as an integration specimen: candidate source/workflow descendants may be generated and evaluated automatically, but evaluation does not itself grant authority to change the selected project/workflow head.
- Keep promotion policy explicit and outside the execution kernel; it may be automated under a declared policy or require a Vigil/human decision, but the promoted descendant becomes a new explicit historical state rather than silently rewriting the system that evaluated it.
- Use self-hosting to test composition across source/project history, workflow history, execution evidence, evaluation, and promotion boundaries rather than as a prerequisite for GIWRI's core usefulness.

### Potential future: observable inter-activation communication

Direct communication between simultaneously executing Activations is intentionally outside the current roadmap and is not required for V1 or the initial research program. A future extension may investigate explicitly declared, GIWRI-brokered communication between co-executing Activations while preserving isolation as the default execution model.

Any such extension should keep communication connectivity declared and observable rather than permitting arbitrary hidden inter-Activation networking. It would require a distinct communication primitive and must not reinterpret stdin/stdout/stderr as live graph edges or weaken the immutable STDIO boundary. Supporting it may require coordinated scheduling and explicit resource admission, including for dynamically mapped cardinalities. Its semantics, failure model, provenance requirements, and security boundaries require separate design work before commitment.
