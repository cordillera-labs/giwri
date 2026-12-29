# Storage and execution-view semantic commitments

**Status:** normative architecture freeze for storage abstraction and process-visible filesystem views  
**Scope:** logical CAS identity, physical storage adapters, authoritative record admission, materialization, execution views, binding/path scope, terminal harvesting, and V1 portability guarantees  
**Non-goals:** choosing a permanent physical CAS backend, choosing a permanent RecordRegistry backend, choosing a permanent chunking/delta scheme, defining hosted synchronization, or duplicating the graph dataflow / mutable-project transition model frozen in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md)

This document freezes the storage and execution-view boundaries required before GIWRI records to durable persistence implementation details.

The architecture law is:

> **GIWRI owns logical content identity and execution-view semantics. Storage backends own physical durability and retrieval. Materializers own how logical state becomes ordinary process-visible files.**

> **GIWRI-controlled views are projections over authoritative immutable history; the view is not the history.**

A process-visible tree, operator-facing history/inspection view, rebuildable index, local materialization cache, or physical whole/chunked representation may all be regenerated or changed without rewriting the logical state or authoritative facts they project. A mutable external project root is different: it may diverge independently and becomes GIWRI history only when Capture records that observation.

A workflow must not change meaning because the same content is stored in SQLite, loose files, chunks, LAN storage, or a later remote object store, nor because an execution view is implemented with ordinary copies, reflinks, or read-only mounts.

State-transition terminology is deliberately strict:

- **Preserve** makes immutable semantic values durably available under their content identities.
- **Record** establishes authoritative immutable historical facts/references.
- **Capture** imports mutable filesystem state by preserving its content and recording the observation.
- **Materialize** projects immutable state into a private Waking execution view.
- **Publish** applies selected immutable state to an external mutable filesystem and is an explicit effect.

This document previously used *publication* for establishing authoritative CAS/history references. That vocabulary is retired. **Publish now means only immutable-to-external-mutable filesystem transition.**

---

## 1. Logical content identity is independent of physical representation

GIWRI distinguishes semantic content identity from physical storage representation.

- `ContentDigest` identifies the logical bytes or logical Merkle state used by workflow, provenance, and reuse semantics.
- `StorageObjectId` identifies an immutable physical representation used by a storage backend.
- A logical file may initially be represented as one whole blob and later as chunks, compressed objects, packed objects, or another immutable encoding without changing its `ContentDigest`.
- Directory/project state uses Merkle-style structure so unchanged files and subtrees may be shared across descendants.

> **No backend-specific storage representation may become part of workflow semantic identity.**

This remains true when large values become chunked. Reusing most chunks while replacing a small region changes physical storage economically; it does not make chunk identity the semantic identity of the file or of the containing tree. Materialized whole-tree views continue to project the logical file/tree identities regardless of how many physical chunks were reused.

The logical history may branch heavily while physical storage grows primarily with novel content.

GIWRI does not freeze content-defined chunking, delta packing, whole-file-only storage, or a size threshold at this stage. Those are physical representation choices to be benchmarked against real workloads.

---

## 2. Storage roles are separate without creating a second immutable-content model

GIWRI has one logical universe of immutable content: the logical CAS. Files, trees, normalized definitions, retained evidence, population values, and canonical serialized authority-record bodies are all immutable CAS content addressed by `ContentDigest`.

The separate `RecordRegistry` role establishes which CAS-resident record bodies have authoritative historical standing under stable record identities:

```text
                     logical CAS
                all immutable content
                       |
                       v
              PhysicalObjectStore
         filesystem / SQLite / LAN / remote

RecordId
   |
   v
RecordRegistry
   |
   +----> ContentDigest<canonical-record-body>
                 |
                 +----> same logical CAS
```

The distinction is semantic:

- the **CAS** answers which immutable value a `ContentDigest` names and how that value can be retrieved and verified;
- the **RecordRegistry** answers which immutable record body is authoritatively admitted under a stable historical `RecordId`, including atomic visibility where several records form one semantic authority boundary.

The RecordRegistry is not a second canonical byte store. A physical implementation may use one database or several mechanisms underneath these roles, but canonical immutable record bodies remain CAS values.

### 2.1 Logical CAS layer

The GIWRI-owned logical CAS layer is responsible for:

- `ContentDigest` semantics;
- immutable canonical record bodies as well as ordinary artifacts and semantic values;
- Merkle tree structure;
- logical file manifests where required;
- integrity verification;
- reachability and retention references;
- mapping logical content to one or more physical representations;
- any future chunking or packing policy.

Preserve is complete only when the backend-specific durability contract for the named immutable value has been satisfied.

Preserve has no generic semantic post-processing hook. A language-aware source indexer, source-span correspondence system, media analyzer, metadata extractor, or other tool that derives new meaning from an artifact is ordinary computation over an immutable value and should produce its own immutable outputs through ordinary workflow nodes. Storage may transparently change physical representation, verification, compression, chunking, or indexing only where those operations do not change the logical value or manufacture domain semantics. This keeps preservation reliable for arbitrary files and keeps tool-specific interpretation outside the storage boundary.

### 2.2 Physical object-store adapter

A physical object-store adapter stores and retrieves immutable physical objects. Its conceptual contract is deliberately small:

```text
put_if_absent(id, bytes/stream)
get(id)
contains(id)
stat(id)
remove(id)       # administrative/reclamation authority only
```

The critical invariant is:

> **`put_if_absent` may converge with an identical concurrent write; it must never replace different existing bytes under the same identity.**

Concurrent execution may race to add identical immutable information. It must never race to clobber existing authoritative information.

### 2.3 RecordRegistry

Authoritative facts such as Waking results, Activation resolutions, resolved-input records, continuation records, Capture records, Publish attempts and Waking-effect-authority observations, retained-artifact references, history observations, and provenance roots are represented by immutable canonical record bodies in the CAS and authoritative registry admissions.

The irreducible durable relation is conceptually:

```text
RecordId -> ContentDigest<canonical-record-body>
```

A registry may maintain rebuildable secondary indexes for efficient queries, but those indexes do not become canonical record identity.

The stable identity law is:

```text
same RecordId + same record-body digest
    -> idempotent convergence

same RecordId + different record-body digest
    -> integrity failure
```

Physical CAS object presence alone does not establish authoritative history.

> **Object presence alone proves neither preservation nor an authoritative result. Preserve requires the durability contract; Record requires RecordRegistry admission.**

This permits interrupted object insertion or pre-materialization to leave unreachable objects without producing a half-recorded semantic result. Unreferenced immutable objects may later be reclaimed by administrative storage maintenance.

Every immutable CAS value directly referenced by newly authoritative records must complete durable Preserve before the RecordRegistry transaction that admits those records may succeed. CAS residue without registry admission is therefore valid; registered authority whose required CAS content is unavailable is an integrity/durability failure.

The normative registry and durability details are in [`record-registry-semantics.md`](record-registry-semantics.md) and [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md).

### 2.4 Backend guarantees are explicit

The storage abstraction must not pretend every backend has identical guarantees. An adapter should expose or be validated against the properties required for the role in which it is used, including where applicable:

- atomic create-if-absent behavior;
- no-overwrite semantics;
- read-after-successful-write behavior;
- durability after acknowledgement;
- concurrent-writer safety;
- integrity verification behavior;
- streaming support;
- practical object-size limits;
- locality and transport constraints;
- consistency model;
- reclamation/delete support;
- atomic RecordRegistry transactions for semantic authority groups;
- idempotent registry admission by stable record identity.

A backend suitable for immutable physical objects is not automatically suitable for transactional RecordRegistry admission.

The V1 local store derives these properties from POSIX primitives on a local filesystem: `O_EXCL` creation, atomic `rename`, honoured `fsync`, and `openat2` scope resolution. A network filesystem mounted at the store's path (NFS, SMB, sshfs, a FUSE client) presents the same calls with a different — and per-implementation — subset of those guarantees: exclusive creation and rename atomicity are not universal, `fsync` may acknowledge nothing, and a disconnect can turn an in-flight write into `EIO` after the bytes left. Such a mount is an **unvalidated backend**, not a local one that happens to be slow: until the store probes and qualifies the filesystem it sits on, running the authority store there is outside the durability contract. The probe, and the refusal or qualification it should yield, is deferred (see `DEFERRED.md`, "Network filesystems beneath the local store"). Payload *replication* to such storage is a different role and is governed by [`decentralized-project-state.md`](decentralized-project-state.md), "Transport is not authority".

### 2.5 The rebuildable content index and the representation descriptor

The mapping from logical identity to physical representation is explicit metadata: a **content index** from the bare 64-hex spelling of a `ContentDigest` to one versioned **representation descriptor**:

```text
content-by-id[<64 hex>] = {
  descriptor_version : 1,
  digest             : "<domain>:<algorithm>:<hex>",  # full canonical, self-describing
  kind               : file | tree | record | other,  # the logical kind the domain implies
  representation     : { whole-v1 : { object: "<StorageObjectId>" } }
}
```

The index is lookup metadata, never authority:

> **The content index accelerates bare-hex lookup. Nothing about Preserve acknowledgement, record admission, authoritative history, or `RecordId -> ContentDigest` reads it, and losing it loses lookup speed only.**

- Persisted identities remain the full self-describing canonical `ContentDigest`. The bare 64-hex `ContentRef` spelling is an operator-surface convenience that resolves through the index; it never enters a canonical record body.
- A miss or stale entry degrades to the deterministic whole-object placement probe and is repaired in place. Only when no object exists is the reference reported absent, so a stale or empty index is a slower path, never a wrong answer.
- The same 64 hex bits resolving to two distinct canonical digests is an integrity failure the system surfaces, never an ambiguity it resolves by picking one. Domain separation lives in the digest computation, so this state cannot arise from honest hashing.
- The index is rebuildable from the enumerable object layout because every representation must keep enough immutable self-description to reconstruct it. A mutable table is never the only surviving explanation of stored bytes.

The descriptor's `representation` union is the seam a later physical representation plugs into. Its only V1 member is `whole-v1`, naming the one whole object the deterministic placement stores. A later chunked, packed, compressed, or remote representation adds a member naming an immutable manifest object under its own digest; the key, the canonical digest, and every consumer of the logical value are unchanged. This makes §1's law mechanical rather than aspirational: the descriptor is where a new representation lands without touching semantic identity.

The index physically lives beside the RecordRegistry's tables in the one embedded metadata file, under the co-residence rules of [`record-registry-semantics.md`](record-registry-semantics.md). Its durability and recovery placement — outside the Preserve acknowledgement barrier, rebuilt or left as evidence on reopen — are normative in [`crash-and-power-loss-durability-contract.md`](crash-and-power-loss-durability-contract.md); its `verify` classification is in [`storage-validation-and-verification.md`](storage-validation-and-verification.md).

---

## 3. Backend-neutral benchmarking is an architecture goal

The adapter boundary should make alternative physical implementations directly comparable without changing execution semantics.

Representative conformance and benchmark workloads should eventually include:

- many writers racing to store the same object;
- many writers storing independent objects;
- thousands of small files;
- mostly-similar source-tree descendants;
- large immutable files;
- interrupted writes;
- corruption detection;
- cold materialization;
- high-contention authoritative result records;
- reclamation of unreachable physical objects.

Metrics should distinguish logical bytes submitted, novel logical bytes, physical bytes written, deduplication ratio, hashing cost, objects/second, bytes/second, record latency, materialization latency, and storage amplification. The first Preserve-level observer reports submitted logical bytes and **newly retained payload bytes** from the adapter's `Stored` / `AlreadyPresent` result, along with hashing, adapter-call, and total Preserve durations. Newly retained payload bytes describe logical CAS growth; they are not physical bytes written or allocated space. In particular, a local adapter may write staging data even when the object is already present. Actual physical-I/O and allocation metrics require separate backend instrumentation.

These Preserve observations are optional, in-memory measurements for short benchmarks and experiments. They are not authoritative records and do not enter CAS identity, registries, or provenance. Store-wide inventory/statistics are a separate follow-on slice because the physical-store contract has no complete enumeration operation.

The purpose is to let boring implementations compete empirically while semantic identity remains stable.

---

## 4. Materialization is separate from storage and Publish

Ordinary workflow processes expect normal filesystem paths. They do not consume CAS objects directly.

GIWRI therefore inserts a materialization layer between logical storage and private process execution:

```text
logical content
      |
physical object store
      |
disposable local materialization cache
      |
ExecutionView materializer
      |
ordinary files/directories in private sandbox
      |
Waking process
```

The local materialization cache is acceleration state, not authoritative state. It may contain fully expanded ordinary files even when the physical object store uses chunks, compression, remote transport, or another representation. Deleting the cache must not delete historical evidence.

> **Workflow processes receive ordinary filesystem views, not aliases into engine-authoritative CAS storage.**

A direct symlink, hardlink, writable mount, or other mutable alias from a process-visible path into authoritative storage is forbidden.

All immutable inputs required by a Waking must be successfully materialized before user execution begins. A storage retrieval/materialization failure is an infrastructure/staging failure; it must not appear to the process as an accidentally missing declared input.

Materialize is not Publish. Materialize creates a private execution view; Publish mutates an explicitly selected external mutable filesystem destination.

---

## 5. Portable V1 materialization

The correctness baseline is intentionally simple:

> **Attempt a native copy-on-write clone/reflink when available; otherwise perform an ordinary copy.**

Correctness and observable sandbox contents must not depend on whether the fast path succeeds.

For a portable implementation:

- `read` content is materialized as ordinary content and made non-writable where the backend can enforce that reliably;
- `edit` content is materialized as a private writable descendant of immutable input;
- `create` begins as a fresh private writable namespace;
- `scratch` begins as a fresh private writable disposable namespace;
- `effect` is not ordinary CAS materialization and is governed by explicit effect semantics.

Reflink support is an optimization only. Filesystem support, same-volume restrictions, or lack of support must not alter Ritual semantics.

---

## 6. Early Linux execution-view backend

A Linux-native execution-view backend is an early optimization target.

The intended optimization uses read-only filesystem projections so broad immutable trees can be shared while narrow writable regions remain private:

```text
shared immutable expanded tree
            |
       read-only view
            v
         /workspace
            |
   +--------+---------+
   |                  |
private edit       fresh create/scratch
projection         projections
```

A declaration such as:

```text
read    /app/
edit    /app/src/foo.rs
create  /app/out/
scratch /app/.tmp/
```

should produce an ordinary process-visible tree in which `/app/` is immutable except for the explicitly writable projections.

Mounts, namespaces, overlays, reflinks, ordinary copies, or later platform-specific mechanisms are implementation choices. They do not participate in workflow semantic identity.

> **Materialization strategy is not semantic; the effective filesystem view is.**

---

## 7. Binding modes are defined by origin and lifecycle

The binding algebra is not merely a permission table.

| Binding | Initial state | Process authority | Persistence eligibility | Meaning |
|---|---|---|---|---|
| `read` | existing immutable content | read-only | none | input only |
| `edit` | existing immutable content | private writable descendant | eligible by terminal persistence policy | mutate existing logical state |
| `create` | fresh namespace | private writable | eligible by terminal persistence policy | create new logical state |
| `scratch` | fresh namespace | private writable | never | disposable execution state |
| `cache` | the cache's current generation, outside the CAS | private copy-on-write | never (republished to the cache, not history) | tool-owned reusable state; §10a |

`create` is not “edit plus permission to create.” Both are writable. `edit` begins from existing immutable state; `create` begins from a fresh namespace.

The filesystem algebra ends here. External-effect authority is not a fifth origin/lifecycle mode: it grants access to non-dataflow external interfaces and is modeled under [`effect-authority-semantics.md`](effect-authority-semantics.md). Persistent external filesystem mutation is an engine-side Publish transition, never an ordinary Waking binding.

`create` describes execution-view origin and persistence eligibility; it does **not** mean “this path is a semantic output.” Named semantic outputs are declared by the Summon result contract/slots. An `edit` scope can therefore be exposed as an output without also declaring `create` at that scope.

Scratch is also fresh and writable, but its content is never harvested into authoritative artifact/failure-evidence state.

---

## 8. `edit` semantics

An `edit` path names one node in the execution view and grants private writable authority over that node together with everything beneath it. A trailing slash is authoring punctuation only: `/app/src` and `/app/src/` declare the same scope.

If the named node is a file, it has no descendants. For example:

```text
edit /app/src/foo.rs
```

GIWRI materializes a private writable file initially equal to the declared immutable input. If retained, resulting content is a new immutable descendant; the parent is never overwritten.

If the named node is a directory/tree, the same node-and-descendants rule recursively grants authority over its contents. For example:

```text
edit /app/src
```

permits the Waking to:

- read existing descendants;
- modify existing descendants;
- create new files/directories beneath the scope;
- delete descendants;
- rename descendants within the scope.

Editing a directory's contents does not automatically grant authority to delete or rename the directory entry itself in its parent.

Thus:

```text
read /app
edit /app/src
```

allows a coding agent to modify existing source and create new source anywhere under `/app/src`, while the rest of `/app` remains immutable.

The exact-whole-input form is equally valid:

```text
read /app
edit /app
```

Here the immutable `read` projection supplies the initial tree and the equal-scope `edit` declaration grants private writable authority over that same tree. Their effective execution-view scope is one editable `/app`: `read + edit = edit`. This is intentionally useful for coding agents and other adaptive programs whose touched files, newly created files, or refactoring boundary cannot be known before execution. Narrow edit scopes are a least-authority and envelope-shaping authoring convention, not a correctness requirement.

At the algebra level, the read authority is dominated by the edit authority once both refer to the same inherited state. Future linting or an algebraic Ritual simplifier may report that reducibility as an authoring hint, but such a diagnostic must not treat the breadth of the edit grant itself as redundant or erroneous.

Whether a named node is a file or directory/tree is a fact about the resolved execution-view content and applicable semantic contract, not a fact encoded by a trailing slash.

---

## 9. `create` semantics

> **`edit` begins from existing immutable state. `create` begins from a fresh namespace.**

For example:

```text
create /app/build/
```

presents `/app/build/` as fresh private writable state. Existing content at that logical path from a broader read binding is not inherited into the create scope.

A `create` scope may be populated and rewritten during the Waking. At terminal harvest, retained state becomes new immutable logical content according to persistence policy.

---

## 10. `scratch` semantics

Scratch is fresh private writable state that is never harvested into authoritative CAS history.

> **Scratch content is never retained as artifact or failure evidence, regardless of Waking outcome or failure-retention policy.**

GIWRI may retain non-content accounting metadata about scratch use, such as size or cleanup status, but not scratch bytes themselves.

If a temporary-looking path may need to survive as success output or failure evidence, it is not scratch and must be declared with a persistence-eligible binding.

---

## 10a. `cache` semantics

**[Settled 2026-12-10]** A `cache` binding names a persistent, project-local cache, `.giwri/cache/<name>`, that lives outside the CAS, outside Capture, and outside the result graph. The consuming tool — Cargo, a package manager, `sccache` — owns whether anything in it is valid; GIWRI owns only isolation while a Waking runs, a clean hand-off when it ends, and safe deletion at any time.

- **Generations.** A cache is a sequence of immutable generations, `gen-<uuidv7>/`, and a symlink `current` naming one. A generation's files are shared with its predecessor by hardlink; nothing is ever written through a generation's inode once it is published.
- **Mount.** The sandbox mounts the claimed generation as the lower layer of an overlay at the binding's path, with this Waking's private `upper/` and `work/` beside it: `userxattr,redirect_dir=nofollow,metacopy=off,index=off`, read back before use. The read-back must list `userxattr`, beside which the kernel admits no redirect mode but `nofollow`; a listed `redirect_dir` must be `nofollow`, and an omitted one is accepted, because overlayfs omits a mode equal to its module's default. A concurrent Waking's writes are invisible.
- **Publish.** A Waking that exits — whatever its status, because the status is the tool's own verdict — replays its upper layer onto a hardlinked copy of the *newest* current generation, syncs the filesystem, and swaps `current` to it by exchange. Concurrent publishers both build complete generations; the last swap wins. An upper layer holding a redirect, a metacopy stub, or anything but files, directories, links, and whiteouts is not published (a miss). A Waking that timed out, was signalled, or never ran its payload publishes nothing.
- **Fallback.** Where the kernel refuses the overlay, or it reads back other options, the payload runs against an empty private directory at the binding's path, and its writes are never published. The unsandboxed backend always runs this way. Either is a diagnostic, never a failure. Every cache a Waking bound and did not publish — a fallback, a discard, or a miss — is stated with its reason in the `WakingResult`'s optional `unpublished_caches`; `invoke` prints each as a `warning:` line and `report` shows it beneath its Activation. It says how the attempt ran and decides nothing: contents and generation identities still never enter history.
- **Claims and deletion.** A generation a Waking mounts or a publisher builds from, and a live Waking's layers, are held by `flock` on their own directory inodes. `giwri cache prune` removes what nobody holds and `current` does not name; `giwri cache clear` removes `current` and deletes every generation nobody holds; a held one stays where it is until prune finds it released, so a publisher that swaps after a clear installs a live generation — a newer write, never a dangling `current`. The cache root's own mode and ordinary attributes are part of a generation like any entry's. Deletion always goes through the cache's `trash/`.
- **Reuse.** The declared contract — the cache's name and path — is process-visible, so it is in the execution envelope and the exact-reuse key (an envelope `cache` member, absent when no cache is declared, so every earlier key is unchanged). Contents and generation identities are not: an exactly reused Summon never runs, and publishes nothing.

---

## 11. Path scope is node-recursive; globs are separate selectors

A binding path names one node and recursively governs everything beneath that node:

```text
edit /app/src
```

means `/app/src` together with its entire descendant subtree. If `/app/src` is a file, there are simply no descendants. No wildcard is required, and appending a trailing slash does not widen, narrow, or otherwise change the scope.

Globs, if introduced, are separate selectors with explicitly defined matching rules. V1 does not require writable glob scopes; node-and-descendant scopes avoid ambiguity about whether a pattern such as `*.rs` permits creation of a previously nonexistent matching file.

> **Writable glob semantics are deferred until a concrete workflow requirement justifies them.**

---

## 12. Path scopes compose by specificity, not arbitrary mode priority

Filesystem views are composed from path scopes. GIWRI does not define a global priority such as `scratch > create > edit > read`.

Instead:

1. a more-specific path scope may refine a less-specific scope;
2. the refinement must be semantically coherent;
3. equal scopes compose only where the binding algebra defines a coherent join; incompatible equal scopes and incoherent ancestry are validation errors.

Path equality ignores a trailing slash. `/app/src` and `/app/src/` therefore name one equal scope for refinement and contradiction checks.

Useful valid refinements include:

| Broad | Narrow | Meaning |
|---|---|---|
| `read` | `edit` | private writable descendant of inherited content |
| `read` | `create` | fresh persistence-eligible namespace replacing inherited content |
| `read` | `scratch` | fresh disposable namespace replacing inherited content |
| `edit` | `read` | narrower immutable subpath |
| `edit` | `create` | fresh create namespace inside editable tree |
| `edit` | `scratch` | disposable subspace inside editable tree |
| `create` | `scratch` | disposable subspace excluded from the enclosing create harvest |
| `scratch` | `create` | persistence-eligible product inside disposable working state |

The following are invalid because `edit` requires inherited state that a fresh ancestor removed:

| Broad | Narrow | Result |
|---|---|---|
| `create` | `edit` | invalid |
| `scratch` | `edit` | invalid |

At equal scope, `read` and `edit` have one defined algebraic composition:

```text
read /app/src
edit /app/src
```

is valid and produces one effective editable scope initialized from the inherited immutable content. This is not a priority rule and does not discard either semantic role: the read/input side identifies the inherited base while the edit side grants private mutation authority. The same rule applies when the read is implied by an `input` target or mapped-item binding.

Other incompatible equal-scope combinations remain invalid. For example:

```text
edit   /app/src/
create /app/src/
```

is rejected rather than guessing whether the author wanted inherited state or a fresh namespace. Exact duplicate local authority declarations may likewise be diagnosed as redundant rather than treated as a precedence mechanism. Two immutable input projections of one Summon may not target one equal scope, or one scope beneath the other: validation refuses them as `overlapping_input_targets` whatever their values (amended 2026-11-27; earlier revisions accepted agreeing values and yielded `input_conflicted` otherwise).

Required examples:

```text
read   /app/
edit   /app/src/
create /app/src/cli/
```

is valid: `/app/src/cli/` is fresh create scope that hides inherited content at that narrower path.

```text
read   /app/
edit   /app/src/cli/
create /app/src/
```

is invalid: the broad fresh create scope removes the inherited base needed by the narrow edit.

```text
scratch /work/
create  /work/final/
```

is valid: `/work/final/` is a durable product inside otherwise disposable working state.

---

## 13. Terminal harvesting, preservation, and recording

Binding type determines what state can be harvested; terminal persistence policy determines which eligible state is retained for a particular outcome.

```text
Waking executes privately
        |
Waking becomes terminal
        |
terminal outcome classified
        |
persistence policy evaluated
        |
eligible edit/create state harvested
        |
immutable content stored
        |
authoritative immutable WakingResult recorded
```

Scratch never enters the harvest candidate set. `read` content is input and is not preserved again merely because it appeared in an execution view. `edit` and `create` may be retained differently for success, declared-negative, contract-failure, or execution-failure outcomes.

> **Preserve makes selected terminal values durable; Record makes the terminal facts that reference them authoritative. Neither means successful execution.**

A failed Waking may therefore preserve valuable immutable evidence and record its terminal facts without becoming a successful Activation resolution.

---

## 14. Semantic execution envelope

The effective Waking execution envelope must describe the resolved filesystem view presented to the process, including logical content identities, target paths, visibility, mutability, and fresh-versus-inherited origin where these can affect execution.

It must not include physical details such as:

- SQLite versus filesystem versus remote object storage;
- whole-blob versus chunked physical representation;
- local materialization-cache location;
- reflink versus ordinary copy;
- read-only bind mount versus another equivalent enforcement mechanism.

Changing physical mechanism must not perturb reuse identity or deterministic fault assignment when the process-visible execution contract remains unchanged.

**[Stated 2026-09-05]** That is now enforceable rather than aspirational: the envelope is a **member of the exact-reuse key**, and the key is computed from the same composed scope list view assembly derives — one implementation, called by both, so two spec orderings that compose to one envelope cannot reach two keys. Because nothing on the exclusion list above can reach the envelope, nothing on it can reach the key either. The composition is performed *before* anything is staged, which is what lets the substitution decision precede any materialization; a contract that cannot compose is a staging failure and decides nothing about reuse.

The exact immutable values selected for an Activation are governed by [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).

---

## 15. Mutable project-root transitions live above this layer

The ordinary user/project root is not a CAS materialization and not authoritative execution state.

- Capture turns mutable filesystem state into preserved immutable values plus a recorded Capture observation.
- Publish applies preserved immutable state to an external mutable filesystem.
- Publish is an effect and has preservation-first merge/force semantics.
- preserving an output or recording its result never implicitly publishes it.
- materializing an input never implicitly publishes it.

The complete rules, including standalone Capture, immutable-value graph dataflow, `--merge`, `--force`, destination preservation, and Publish effect provenance, are normative in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md). What a tree may say about an entry's access state, and how Capture and Publish translate that to and from a real filesystem without letting any operating system's vocabulary into identity, is normative in [`portable-tree-and-effect-semantics.md`](portable-tree-and-effect-semantics.md).

---

## 16. Frozen implementation sequence

### V1 correctness path

The sequence is a checkable claim rather than an aspiration, so each step names the
module that discharges it. Milestone 2 landed all twelve.

| # | Step | State | Implemented by |
| --- | --- | --- | --- |
| 1 | storage-system-agnostic logical CAS abstraction | **DONE** | `giwri-store::content` — `ContentStore`, the `Preserved` token, verified `load` |
| 2 | simple physical object-store adapter(s) | **DONE** | `giwri-store::object_store` (the `PhysicalObjectStore` contract and its capability declaration) with `local_objects` and `memory_objects`, both passing the one `conformance` suite |
| 3 | backend-neutral `RecordRegistry` abstraction and first portable/local adapter | **DONE** | `giwri-store::record_registry` with `durable_registry` and `memory_registry`, both passing the one `registry_conformance` suite |
| 4 | Preserve-before-Record durability ordering and registry transaction conformance | **DONE** | `giwri-store::durability` (the `FailPoint` / `DurabilityObserver` seam), `crash_conformance`, and `recovery`. Structural: admission consumes a `Preserved` token constructible nowhere but a completed preserve. Device-level power-loss validation of the barrier itself remains open — see `DEFERRED.md` |
| 5 | ordinary local materialization cache | **DONE** | `giwri-engine::materialization_cache` |
| 6 | reflink-if-available, ordinary-copy fallback | **DONE** | `giwri-engine::materialization_cache`, with the canonical tree digest of the assembled view identical under both paths |
| 7 | slash-insensitive node-and-descendant path scopes | **DONE** | `giwri-domain::path` and `giwri-grammar::scope` |
| 8 | binding overlap validation | **DONE** | `giwri-grammar::path_overlap`, reached through `giwri-ritual::graph_structural` and `project`, so an invalid overlap fails at definition time rather than at view assembly |
| 9 | terminal harvesting, Preserve, and authoritative Record | **DONE** | `giwri-engine::harvest`, `slot_observation`, `terminal`, and `waking`, recording through `exec_records` as one atomic registry group |
| 10 | resolved immutable-value dataflow between Activations | **DONE** | `giwri-engine::projection` and `input_resolution`; overlapping input targets refused by `giwri-ritual` validation |
| 11 | standalone Capture | **DONE** | `giwri-engine::capture` and `capture_walk`, with optional `git_provenance` |
| 12 | preservation-first Publish boundary | **DONE** for the safe/create-only mode | `giwri-engine::publish`. `PublicationMode` names only `Safe`; the merge and force modes of §13, which displace destination state and therefore inherit §15's preservation obligation, are deferred |

The V1 storage substrate should prove the local durability contract before richer execution semantics accumulate on top of it. Backend mechanics remain replaceable as long as CAS identity, RecordRegistry authority, and acknowledgement behavior satisfy the normative contracts.

### Early Linux optimization

**Not implemented.** Add a Linux execution-view backend using read-only filesystem projections and narrow private writable projections so large immutable trees can be shared cheaply and declared write authority can be mechanically enforced. M2 materializes views by reflink-or-copy and enforces the read-only half at the sandbox boundary instead; see [`execution-sandbox-isolation.md`](execution-sandbox-isolation.md).

### Explicitly deferred

- writable globs;
- content-defined chunking;
- delta packing;
- lazy/FUSE materialization;
- generalized overlay implementations;
- remote/LAN/cloud object-store adapters;
- automatic multi-tier replication;
- backend-specific workflow semantics.

---

## 17. Conformance requirements

At minimum, implementation conformance should prove:

1. identical logical content retains the same `ContentDigest` across physical representations;
2. concurrent `put_if_absent` of identical content converges without clobbering;
3. different bytes cannot replace an existing immutable physical identity;
4. canonical authority-record bodies are ordinary CAS values and RecordRegistry admission, not physical object presence, establishes authoritative history;
5. a RecordRegistry retry with the same `RecordId` and same record-body digest converges idempotently, while the same `RecordId` with a different digest fails integrity validation;
6. every required CAS value becomes durably preserved before a new authoritative registry admission may succeed;
7. an explicitly atomic multi-record authority group is either wholly visible after recovery or wholly absent;
8. materialization failure prevents user execution from starting with incomplete declared inputs;
9. reflink and ordinary-copy materialization produce equivalent process-visible content;
10. `read /app/` plus `edit /app/src/` permits creation under `/app/src/` and rejects writes elsewhere;
11. equal-scope `read /app/` plus `edit /app/` materializes the inherited tree as one private writable scope and permits creation anywhere beneath it;
12. `create` begins fresh even when a broader read contains content at the same path;
13. scratch is never harvested, including on failure with maximal failure-evidence retention;
14. invalid overlaps are rejected deterministically, with trailing-slash variants treated as the same path scope;
15. physical storage/materialization backend changes do not alter semantic execution identity;
16. Record and Publish remain distinguishable in persisted history and `--why` output;
17. Publish cannot obtain workflow-authoritative CAS or RecordRegistry access merely through filesystem aliasing.

The broader dataflow/Capture/Publish conformance cases live in [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md).
