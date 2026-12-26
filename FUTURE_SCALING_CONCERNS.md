# Future Scaling Concerns

Architectural decisions made for GIWRI's current local/V1 scale that have known migration paths if growth makes the present choice materially costly or unsafe. Each entry describes the current approach, why it is appropriate now, concrete trigger conditions, and a migration path that preserves the accepted semantic model.

Consult this file before proposing architecture changes motivated primarily by scale. The current design may already reserve the seam needed for a later implementation change. Add a new entry whenever GIWRI deliberately chooses a "good enough at current scale" physical representation, topology, cache policy, or indexing strategy.

This file is **not** a second `DEFERRED.md`:

- `DEFERRED.md` tracks accepted implementation/surface work that remains to be done.
- `FUTURE_SCALING_CONCERNS.md` tracks current implementations that are intentionally adequate now but may need replacement when measurable scale conditions appear.
- Normative semantic commitments remain in `docs/`; a scaling migration must preserve them unless a separate architecture decision explicitly changes them.

---

## RecordRegistry Topology: Per-Project Embedded redb → Shared/Service-Backed Registry

**Current approach:**
The portable durable `RecordRegistry` is one embedded redb database at `.giwri/store/registry.giwri`. One open registry serves concurrent threads, but redb holds an exclusive lock on the file, so two independent processes do not simultaneously open authoritative writable views of the same project registry. Readers (`why`, `status`, `list runs`) do not open a handle at all: every writer holds an advisory lock on `.giwri/store/registry.lock` around each single write and length change, and a reader copies the whole file into memory under that lock and reads the copy as a read-only snapshot, so a run blocks no inspection. Each read therefore costs one full copy of the registry file. Transactions stage independently in memory and serialize only at finalization. `admissions` (`RecordId -> ContentDigest`) is authoritative; discovery indexes such as `by-kind` are explicitly rebuildable.

**Why this was chosen:**
GIWRI is currently a local CLI-first engine. One embedded transactional file makes the durability boundary small and testable, moves with the project, requires no daemon or database service, and directly provides the small atomic admission groups the record model needs. The backend-neutral `RecordRegistry` contract already prevents the rest of the engine from depending on redb.

**Trigger conditions:**
- Multiple independent GIWRI processes need to execute one project concurrently and the exclusive file lock becomes an operational bottleneck.
- Copying the whole registry file for every read becomes a measurable share of `why`, `status` or `list runs` latency, or the copy no longer fits comfortably in memory.
- A persistent daemon and separate CLI clients become the normal topology.
- Remote executors need to finalize authoritative records without funneling through one local process.
- Registry size or write concurrency makes one embedded file measurably dominate admission/recovery latency.

**Migration path:**
Implement a shared-machine or networked `RecordRegistry` adapter behind the existing contract. Preserve the same authority law (`RecordId -> ContentDigest`), Preserve-before-Record ordering, idempotent re-admission, integrity rejection, and atomic small record groups. Keep secondary discovery structures rebuildable rather than turning them into independent authority. A local daemon may be the first step; a later transactional service/database is a physical topology change, not a record-identity change.

---

## Local CAS Representation: One File per Storage Object → Packed/Indexed Physical Store

**Current approach:**
`LocalObjectStore` stores immutable physical objects as ordinary files beneath `.giwri/store/objects/<storage identity>`, with staged writes under `.giwri/store/incoming`. Publication uses durable staging plus create-if-absent installation; the logical content layer verifies content identity independently of the filesystem adapter.

**Why this was chosen:**
Loose objects are simple, inspectable, portable, crash-testable, and make no permanent commitment about physical representation. At current project sizes the filesystem is an adequate index and the implementation keeps the content-addressed semantics obvious.

**Trigger conditions:**
- Object counts create material inode pressure or directory/filesystem metadata overhead.
- Enumeration, backup, filesystem traversal, or startup/reclamation time is dominated by millions of small loose files.
- Per-object filesystem operations become a measurable share of Preserve/read latency.
- A storage appliance or remote object service becomes the preferred physical home for most content.

**Migration path:**
Add a packed, embedded-database, or remote `PhysicalObjectStore` adapter while preserving logical `ContentDigest` identity. Pack indexes and compaction metadata remain physical mechanism. Existing loose objects can be migrated incrementally by reading through the logical content layer and writing the same storage identities into the new adapter; no Waking, history, tree, or semantic-value identity changes merely because the bytes are packed differently.

**Seam built ahead of trigger (2026-08-30):** `agent-plans/2026-08-30-content-index-and-file-publish-plan.md` adds a rebuildable content index (`giwri.content-by-id`: bare 64-hex → versioned representation descriptor carrying the self-describing canonical digest) before any of the triggers above, for two present reasons — bare-hex ergonomics on every operator surface, and a versioned descriptor the chunked representation below can extend additively. The triggers above still govern *when* a second physical representation is added; the descriptor is where it lands. Preserve acknowledgement does not depend on the index, and it is rebuildable from the objects, so the current loose-object approach remains the deliberate present-scale choice.

---

## Content-Index Reopening Recovery: Full Placement Enumeration per Open → Persisted Watermark / Lazy Validation

**Current approach:**
Every open of a project's store substrate (`LoreStore::initialize`, beneath every ritual/execution CLI command) runs `recover_local_content_index`, which validates the rebuildable content index against a full enumeration of the deterministic local whole-object placements — O(stored objects) per open. Validation reads placement identities only, not object bytes; a rebuild (only when the index is merely behind) additionally reads and verifies the objects it re-indexes.

**Why this was chosen:**
At current project scale, object counts are small and the enumeration is one readdir walk over a shallow deterministic layout, so validating on every open is cheap and makes the recovery law simple and always-exercised: crash residue between object install and index install is repaired before the first lookup, and a contradicted index is detected immediately rather than on some later unlucky lookup. No watermark state means no second piece of mutable metadata whose own staleness would need reasoning about.

**Trigger conditions:**
- Store-open latency from placement enumeration becomes operator-noticeable on ordinary CLI commands.
- Object counts grow to where the enumeration walk measurably dominates command startup (e.g. hundreds of thousands of loose objects, or the packed-store migration above lands and enumeration is no longer one cheap walk).
- Profiling shows reopening recovery as a material share of short-command wall time.

**Migration path:**
Persist a recovery watermark (e.g. an index generation acknowledged against the layout) so an unchanged store validates in O(1), or validate lazily — on the first bare-hex lookup, or over the probed placement only — instead of eagerly at open. Either variant must preserve the recovery split exactly: an index that is merely behind is rebuilt (or repaired entry-by-entry through the existing miss-repair law), while an index that contradicts the layout is left untouched, Diverged, for `verify` to report as a metadata defect. The index remains non-authoritative throughout — deferring or skipping validation may never change what Preserve acknowledges, what admissions contain, or what `verify` reports; it only moves when divergence is noticed.

---

## Payload Residency: Local Project Store → Tiered/Remote Archive and Hydration

**Current approach:**
Minimal V1 keeps the authoritative content it needs in the local physical object store. The architecture already distinguishes logical liveness, retention obligation, local residency policy, and observed physical placement, but remote CAS, Archive/Hydrate, and Embalm/Exhume are not required for the current local execution path.

**Why this was chosen:**
A local project store is enough to prove GIWRI's execution, provenance, recovery, and reuse semantics without also building a distributed storage product. The accepted retention/residency model deliberately reserved remote placement without requiring it in minimal V1.

**Trigger conditions:**
- Retained evidence and artifacts materially consume workstation disk.
- Projects routinely exceed the practical size of one developer machine.
- Teams need a laboratory NAS/S3-compatible store to hold shared durable payloads.
- Long-running experiments require stronger retention guarantees than one local copy.
- Executor machines should hydrate inputs on demand rather than carry complete project payload history.

**Migration path:**
Implement additional `PhysicalObjectStore` adapters plus the already-reserved placement, retention-claim, Archive/Hydrate, and Evict/Reclaim semantics. Prove preservation on qualifying storage before evicting a required local copy. Remote payload storage must not be conflated with `AuthorityReplica`: an S3-like store may hold bytes without participating in project-history convergence. Hydration restores the same `ContentDigest`; it creates no new semantic artifact or Waking observation.

---

## Large Immutable Values: Whole-Object Storage → Chunked Physical Representation

**Current approach:**
V1 preserves immutable values through the logical CAS without requiring large-object content-defined chunking. Merkle-style tree identity already separates directory/state structure from the physical representation of leaf content, and the roadmap explicitly requires logical identity not to depend on whether a physical backend stores a value whole or chunked.

**Why this was chosen:**
Whole-object storage keeps the first CAS implementation small and makes durability/recovery behavior straightforward. Most early workflow metadata, source files, logs, and ordinary outputs do not justify a chunking subsystem before real large-artifact workloads exist.

**Trigger conditions:**
- Multi-gigabyte individual artifacts become common.
- Repeated near-identical large files cause material duplicate storage or transfer cost.
- Small edits to large values repeatedly rewrite/replicate most of the bytes.
- Remote hydration or archival makes partial transfer/range reuse materially valuable.

**Migration path:**
Introduce a versioned chunked physical representation behind the logical content layer, potentially using content-defined chunks for large payloads. The semantic value's `ContentDigest` must continue to identify the same logical bytes/value independent of the representation selected by a physical store. Chunk manifests, pack files, compression, and transfer resumability are storage mechanics and must not leak into graph value identity or Waking provenance.

**Seam built ahead of trigger (2026-08-30):** the representation descriptor introduced by `agent-plans/2026-08-30-content-index-and-file-publish-plan.md` (`whole-v1` today) is the union a `chunked-v1` member joins, naming an immutable manifest object so the index stays rebuildable from objects alone. That plan explicitly implements no chunking; these triggers still decide when `chunked-v1` is worth building.

---

## Execution Topology: Local CLI Executor → Multi-Executor / Remote Worker Pool

**Current approach:**
GIWRI V1 is intentionally a local CLI-first execution engine. Runtime realization, sandbox construction, Waking launch, output observation, and local cache reuse happen on the current executor. Strong and weak runtime provenance is recorded per Waking through its `RuntimeResolutionResult`, so execution does not assume one graph instance has one permanent machine or one permanent runtime realization.

**Why this was chosen:**
The core thesis can be proved without a scheduler service, worker protocol, distributed leases, or cluster operations. Local execution keeps the authority and crash boundaries observable while the persisted semantics are still being hardened. The per-Waking Runtime provenance model already avoids baking one-host assumptions into execution identity.

**Trigger conditions:**
- One machine's CPU, memory, disk, or network becomes the limiting resource for realistic graphs.
- Workflows need heterogeneous hardware such as GPUs, high-memory hosts, or platform-specific executors.
- Fan-out parallelism regularly exceeds useful local concurrency.
- Teams need long-lived workers or shared execution capacity independent of a developer's CLI process.

**Migration path:**
Introduce an executor/worker transport around the existing durable boundaries rather than redefining them. A remote executor must receive immutable inputs plus the pinned Runtime/Summon execution contract, obtain and record the Runtime realization it actually used, launch only under a durable Waking authority, and return/preserve outputs and attempt evidence under the same record model. Payload movement should use CAS hydration/replication rather than ad-hoc file copying. If workers require direct authoritative admission, pair this migration with a shared `RecordRegistry`; otherwise a coordinator may retain the authority boundary while workers remain execution mechanisms.

Do **not** introduce a graph-instance-wide runtime pin merely to support distributed workers. Executor changes and mutable Runtime sources may legitimately produce different recorded realizations between Wakings; comparability is recovered from retained provenance.

Remote execution must also preserve the concurrency boundary: hard simultaneous-execution limits are owned and enforced by the **execution machine/host**. A Servitor/coordinator may schedule against advertised capacity, but neither a workflow nor a Servitor identity owns the hard ceiling, and a remote coordinator cannot override a host's admission decision. If multiple coordinators can target one host, host-local admission remains the safety boundary. A Waking is not a capacity reservation; any future remote lease/reservation protocol is a separate scheduling/admission fact.

---

## History Discovery: Minimal Rebuildable Indexes → Rich Derived Indexes / Materialized Views

**Current approach:**
The authoritative registry stores `RecordId -> ContentDigest` and currently maintains a small rebuildable `by-kind` index. Higher-level history and execution queries reconstruct meaning from immutable record bodies and domain validation rather than making a large mutable query database authoritative.

**Why this was chosen:**
At current scale, deriving history from retained evidence keeps the authority model simple and prevents convenient indexes from becoming hidden state that must participate in synchronization or durability semantics. It also forces the record bodies to remain sufficient for reconstruction.

**[Added 2026-09-05]** Exact-reuse source lookup is the newest reader on these terms, and it is deliberately a scan rather than a persisted key→source index. Each planned `exact` Activation costs one CAS read and one canonical decode per `Waking` in the histories the store holds, and — only once some attempt has survived the eligibility filters — one more per admitted `ActivationResolution`, taken in a single pass into the by-Activation projection every candidate then reads. The cost is the sum of the two families and never their product: a second candidate re-reads nothing. That number is what the triggers below are measured against for this reader. The projection is never written, never merged, and never authority: rebuilding it from any identity-compatible history yields the same answer, so losing it costs a scan and never an answer.

A second, unrelated refinement is worth recording here rather than building. The reuse key names the provider's **strong realization identity**, so it cannot exist before the provider has answered — which means a substitution still pays for Runtime realization and cannot happen at all while the provider is unreachable. If that cost ever dominates, the migration path is a provider-asserted *this definition pins its realization* strength that would let the key name the pinned definition instead. It is unsound for providers whose definition does not determine the realization (a mutable OCI tag), so it is a per-provider strength claim and not a global switch.

**Trigger conditions:**
- Project startup or recovery requires scanning enough records to become user-visible.
- `why`, lineage, continuation, GraphInstance, Activation, or Runtime provenance queries become dominated by repeated full-family scans.
- Exact-reuse planning becomes dominated by the per-Activation `Waking`-family scan above.
- Projects accumulate millions of durable observations and interactive history exploration needs bounded-latency queries.
- Analytics workloads repeatedly derive the same joins/aggregations from immutable history.

**Migration path:**
Add rebuildable secondary indexes/materialized projections keyed by fields already present in authoritative record bodies: principal, time, continuation, GraphInstance, Activation, Runtime, lineage subject, etc. They may live in the registry backend or a separate local analytical store, but corruption/loss of an index must remain recoverable from the authoritative admissions + CAS record bodies. If a future analytical database becomes valuable, treat it as a derived read model unless an explicit architecture decision gives it authority.

---

## OCI Materialized Runtime Cache: Trusted Engine-Private Tree → Verified/Immutable Shared Cache

**Current approach:**
The OCI provider re-hashes cached OCI blobs against their provider digests. A root filesystem materialized from verified inputs is completely built in staging and atomically published into the engine-private Runtime cache; after publication GIWRI treats that tree as immutable and does not recursively re-hash it before every Waking. Workflow processes receive read-only projections and no mutable alias into the cache. Arbitrary out-of-band mutation of that engine-private cache is explicitly outside the V1 integrity model.

**Why this was chosen:**
The platform-manifest digest is not a byte-for-byte digest of an extracted root filesystem, so pretending it can verify the tree would be false. Recursive verification before every Waking would also impose substantial filesystem cost to defend against a threat that the current single-user engine-private topology does not claim to cover.

**Trigger conditions:**
- Runtime cache state becomes shared between users, projects, containers, or machines.
- The cache moves onto storage where other processes or administrators routinely mutate its contents.
- A security model requires detection of arbitrary local cache tampering rather than only preventing GIWRI/Waking-created mutable aliases.
- Field evidence shows unexplained materialized-tree corruption is a meaningful reliability source.

**Migration path:**
Add an executor-local derived tree-integrity digest/manifest, verified immutable-filesystem mechanism, or a provider/cache implementation whose published realization is mechanically immutable. A shared cache may use copy-on-write snapshots or a content-addressed extracted-tree representation. This hardening verifies physical materialization only: it must **not** replace the provider-native OCI platform-manifest identity recorded in `RuntimeResolutionResult`, and it must not change the per-Waking provenance model.

## Nix Held Roots: One Root per Authoritative Realization → Shared or Indexed Residency Accounting

**Current approach:**
The Nix provider builds every realization with `--out-link` into engine-private storage, at a path keyed by the durable operation that authorized it. Nix registers that link as an indirect garbage-collection root, so the realized output and its whole runtime closure survive `nix-collect-garbage` for as long as the engine keeps the link.

A root is released only by explicit operator action: `giwri reclaim runtime-cache apply`, over entries the recorded history says nothing is standing on and whose newest evidence is older than an operator-stated threshold. There is no timer, no daemon, and no configuration surface, and the same verb releases the OCI provider's materialized root filesystems.

**Why this was chosen:**
An unrooted realization is one the host may collect between the invocations that record it and the projection that uses it, which turns a successful build into a `nix_closure_unstated` refusal or hands a Waking a closure member that is no longer there. Rooting is the only mechanism Nix offers for saying "not this one".

The owner settled the release question on 2026-09-03. **Reconstructibility is reference-level**: the durable result keeps the authored reference and the provider-native identity, and under ordinary circumstances those re-realize the same environment. Bit-identical re-realization is not a release precondition, and indefinite content retention is not default behaviour. What survives of the original preservation-first stance is exact, and is what the implementation enforces:

> Release is never silent, never automatic, and never able to unpin content a live Waking depends on; history's records never change.

A root's release is therefore *decoupled* from its result's retention: a released root leaves the `RuntimeResolutionResult` exactly as it was, still explaining every Waking that used it, still naming the output path that was realized. What it stops doing is asking the host to keep those bytes.

**Trigger conditions:**
- Store growth on an executor is dominated by closures no live result still names *and* no operator is running the verb — measured as the difference between what `nix-store --gc --print-dead` would reclaim with the engine's roots present and with them absent.
- The count of engine-held links on one executor reaches a scale where enumerating or auditing them is itself awkward (order 10^5). One reclamation invocation reads all of a project's recorded provider history and both cache directories, so the scan is linear in the history plus the entries — the four record families are read once and indexed by identity, and every per-entry question is answered from those indices rather than by walking the history again, so the cost is their *sum* and not their product (PR #61 finding RCR-F1). At present scale that is correct and cheap, and at that count it stops being either — a linear scan of a history that large is still a scan of a history that large.
- An executor is shared, so one project's held roots hold store space another project's work needs.

**Migration path:**
Either an index that answers "what still stands on this output?" without a full history scan, or a shared per-executor residency accounting that several projects' histories contribute to.

The invariant that must survive either: **the scan's completeness depends on the per-project provider cache root sitting beside the one per-project record registry that explains it.** `<project>/.giwri/runtime` is read against `<project>/.giwri`'s registry and nothing else, which is exactly why a scan can be sure that an entry no record explains is unexplained rather than explained elsewhere. A shared-cache topology must preserve that pairing or replace it with something that answers the same question — otherwise one project's reclamation may release content another project's live Waking is running against, which is the one mistake this surface must never make.

Two further invariants, whatever the accounting: eligibility is computed permissively toward holding and strictly toward releasing (any readable evidence holds; only cleanly decoded evidence ages), and the destructive half of a release happens outside the project-wide lock, so a large removal never blocks the project.

## Waking Admission Index: Remembered for the Executor's Life → Forgotten at the Terminal Fact

**Current approach:**
`WakingAdmissions` in `crates/giwri-engine/src/exec_records.rs` is a `Mutex<HashMap<WakingId, RecordId>>` with two operations. `remember` is called once per successful `record_waking`, and `record_for` is consulted by `authorize_attempt` before it falls back to a full `registry.enumerate(Some(RecordKind::Waking))` scan. Nothing removes an entry. The map's owner is the `Executor`, constructed once and held for the whole of its life, so the index grows with every Waking that executor has ever admitted rather than with the attempts still outstanding.

**Why this was chosen:**
The index is a best-effort cache of a question the registry can always answer: a miss falls back to the scan, so nothing depends on an entry being present and nothing depends on one being absent. Its stated lifetime is the executor's, and today an executor *is* one CLI invocation — it admits the Wakings of one command and exits with them. A structure bounded by a process that lives for one command is bounded by the command, and eviction logic in front of that would be machinery guarding nothing, with its own chance of forgetting an entry that was still the hit that mattered.

**Trigger conditions:**
- An executor process that outlives one CLI invocation: a daemon, a long-lived worker in the multi-executor topology this document's execution-topology entry describes, or a server-side engine holding one `Executor` across many commands. That is the whole of the trigger — the growth is in Wakings admitted per process, so a process that admits many is the only shape that observes it.
- Measured rather than assumed once such a process exists: the entry count against the number of attempts with no terminal fact recorded. The two are the same number today and diverge only under a long-lived executor.

**Migration path:**
A `forget(&self, attempt: WakingId)` beside `remember`, called from `record_terminal` once `authorize_attempt` has succeeded. That is the moment the entry becomes permanently unusable: the terminal-group checks refuse a second terminal fact for one attempt, so a hit on that key after this point could only serve a record the executor is already refusing to write. The map is then bounded by concurrently outstanding, unterminaled attempts.

The invariant that must survive it: **a miss is always safe and always answered by the registry.** The scan fallback in `authorize_attempt` is what makes eviction a memory decision rather than a correctness one, and it must stay — an index that became authoritative could not be evicted from at all, and an executor could no longer authorize an attempt some other process admitted.

---

## Forward use is a scan: No Consumer Index → Rebuildable Reverse-Pin Projection

**Current approach:**
`giwri why fact` and the `claimed_by` lists of `why exhaustion` and `why group-result` answer "what used this fact" by scanning what consumers recorded (`crates/giwri-cli/src/why_execution_command/pins.rs`, `BranchPins`): every admitted Activation's `AdmissionDecision` anchors and evidence and its `ResolvedInputSet` pins, every `GroupResult`'s members, and every `Exhaustion`'s decision-point anchors in one selected branch. No fact names its consumers and no reverse index is stored ([execution-understanding plan](agent-plans/2026-11-28-execution-understanding-commands.md) §4). `--trace` walks the same pins backward, visiting each fact once.

The cost of one question is that of the overlay it filters: one read and decode of the recorded families the `why` family already reads, and one recovery and frontier derivation per selected branch of the instance. On top of that the walker is linear in the branch's recorded uses (anchors + evidence + pinned positions + counted members + exhaustion anchors). Placing each use (its consumer's Summon and scope, and its pinned position's authored source) and each trace node is a linear lookup over the branch's Activations, so the answer is `O(uses × activations)` for `why fact` and `O(facts × activations)` for `--trace`, at worst quadratic in one branch's facts. Measured on a default feature-loop run (about thirty Activations, debug build): `why fact` and `--trace` take about 1.0 s, the same as `report` on that instance, so the walk itself is invisible next to the recovery both share.

**Why this was chosen:**
The pull model is the point: a consumer's admission is the only place a use is recorded, so a reverse index would be a second statement of the same facts that could disagree with them. At present branch sizes the scan is invisible next to recovery itself, and computing it on demand keeps it a projection that cannot go stale.

**Trigger conditions:**
- A single branch holds enough Activations (thousands, from long loops or wide fan-out once Expansion runs) that `why fact` or `--trace` is user-visibly slower than `report` on the same instance.
- An interactive surface (the desktop viewer, a service) asks forward-use questions repeatedly against one instance, so the same scan is paid per click.

**Migration path:**
First the cheap step: index the branch's Activations and cohorts by identity once per question (a `HashMap` beside `BranchPins`), which makes both walks linear. If repeated questions still dominate, build the whole `fact → uses` map once per opened instance and keep it as an in-memory or rebuildable on-disk projection keyed by fields already in the consumers' records. The invariants that must survive it: the projection is derived only from consumers' recorded admissions, group results and exhaustions, never from the producer's records or the current Ritual file; it is scoped to one selected branch, so sibling continuations never see each other's uses; losing it costs a rescan and never an answer; and before quiescence it is still reported as the use so far.

---

## General rule for future entries

A scaling concern belongs here when all of the following are true:

1. the current implementation is deliberate and correct for the scale GIWRI is targeting now;
2. a plausible larger scale changes the cost, topology, or threat model enough to justify another implementation;
3. the migration can be stated without hand-waving about which semantic invariants survive; and
4. there is no reason to pay the complexity cost before the trigger is observed.

Prefer measurable triggers over predictions. If the trigger arrives, re-measure the problem before implementing the migration described here: the seam should remain useful even if the eventual backend/tool differs from today's guess.
