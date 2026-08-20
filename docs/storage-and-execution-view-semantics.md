# Storage and execution-view semantic commitments

**Status:** normative architecture freeze for storage abstraction and process-visible filesystem views  
**Scope:** logical CAS identity, physical storage adapters, materialization, execution views, binding/path scope, and V1 portability guarantees  
**Non-goals:** choosing a permanent physical CAS backend, choosing a permanent chunking/delta scheme, defining hosted synchronization, or requiring one operating-system-specific sandbox implementation

This document freezes the semantic boundaries required before GIWRI commits to durable persistence and execution-view implementation details.

The architecture law is:

> **GIWRI owns logical content identity and execution-view semantics. Storage backends own physical durability and retrieval. Materializers own how logical state becomes ordinary process-visible files.**

A workflow must not change meaning because the same content is stored in SQLite, loose files, chunks, LAN storage, or a later remote object store, nor because an execution view is implemented with ordinary copies, reflinks, or read-only mounts.

---

## 1. Logical content identity is independent of physical representation

GIWRI distinguishes semantic content identity from physical storage representation.

- `ContentDigest` identifies the logical bytes or logical Merkle state used by workflow, provenance, and reuse semantics.
- `StorageObjectId` identifies an immutable physical representation used by a storage backend.
- A logical file may initially be represented as one whole blob and later be represented as chunks, compressed objects, packed objects, or another immutable encoding without changing its `ContentDigest`.
- Directory/project state is represented by Merkle-style structure so unchanged files and subtrees may be shared across descendants.

> **No backend-specific storage representation may become part of workflow semantic identity.**

The logical history may branch heavily while physical storage grows primarily with novel content.

GIWRI does not freeze content-defined chunking, delta packing, whole-file-only storage, or a size threshold at this stage. Those are physical representation choices to be benchmarked against real workloads.

---

## 2. Storage system architecture

GIWRI should separate three responsibilities:

```text
logical artifact / ContentDigest
            |
            v
      logical CAS layer
            |
            v
     PhysicalObjectStore
            |
  SQLite / filesystem / LAN / remote

and separately:

authoritative execution records
            |
            v
       AuthorityStore
```

The object store and authoritative execution-record store are separate roles even if one implementation, such as SQLite, initially provides both.

### 2.1 Logical CAS layer

The GIWRI-owned logical CAS layer is responsible for:

- `ContentDigest` semantics;
- Merkle tree structure;
- logical file manifests where required;
- integrity verification;
- reachability and retention references;
- mapping logical content to one or more physical representations;
- any future chunking or packing policy.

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

### 2.3 Authority store

Authoritative execution facts such as Waking results, activation resolutions, continuation records, retained-artifact references, and provenance roots require a separate persistence contract.

Physical object presence alone does not establish workflow publication.

> **An object existing in physical storage does not mean a Waking published it. Publication requires an authoritative immutable reference from execution history.**

This permits interrupted object writes or pre-materialization to leave unreachable objects without producing a half-published semantic result. Unreferenced immutable objects may later be reclaimed by administrative storage maintenance.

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
- reclamation/delete support.

A backend suitable for immutable artifact bytes is not automatically suitable for authoritative transactional execution records.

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
- high-contention authoritative result commits;
- reclamation of unreachable physical objects.

Metrics should distinguish at least logical bytes submitted, novel logical bytes, physical bytes written, deduplication ratio, hashing cost, objects/second, bytes/second, commit latency, materialization latency, and storage amplification.

The purpose of this benchmark boundary is not to make the execution kernel storage-aware. It is to allow boring implementations to compete empirically while semantic identity remains stable.

---

## 4. Materialization is separate from storage

Ordinary workflow processes expect normal filesystem paths. They do not consume CAS objects directly.

GIWRI therefore inserts a materialization layer between logical storage and process execution:

```text
logical content
      |
physical object store
      |
disposable local materialization cache
      |
ExecutionView materializer
      |
ordinary files/directories in sandbox
      |
Waking process
```

The local materialization cache is acceleration state, not authoritative state. It may contain fully expanded ordinary files even when the physical object store uses chunks, compression, remote transport, or another representation. Deleting the materialization cache must not delete historical evidence.

> **Workflow processes receive ordinary filesystem views, not aliases into engine-authoritative CAS storage.**

A direct symlink or writable alias from a process-visible path into authoritative storage is forbidden.

All immutable inputs required by a Waking must be successfully materialized before user execution begins. A storage retrieval/materialization failure is an infrastructure/staging failure; it must not appear to the process as an accidentally missing declared input.

---

## 5. Portable V1 materialization

The correctness baseline is intentionally simple:

> **Attempt a native copy-on-write clone/reflink when available; otherwise perform an ordinary copy.**

Correctness and observable sandbox contents must not depend on whether the fast path succeeds.

For a portable implementation:

- `read` content is materialized as ordinary content and made non-writable where the backend can enforce that reliably;
- `edit` content is materialized as a private writable descendant of immutable input;
- `output` begins as a fresh private writable namespace;
- `scratch` begins as a fresh private writable disposable namespace;
- `effect` is not ordinary CAS materialization and is governed by explicit effect semantics.

Reflink support is an optimization only. Filesystem support, same-volume restrictions, or lack of support must not alter Ritual semantics.

---

## 6. Early Linux execution-view backend

A Linux-native execution-view backend is an early optimization target because GIWRI is expected to run substantial agent infrastructure on Linux.

The intended Linux optimization is to use mount namespaces and read-only projections so broad immutable trees can be shared while narrow writable regions remain private.

Conceptually:

```text
shared immutable expanded tree
            |
       read-only view
            v
         /workspace
            |
   +--------+---------+
   |                  |
private edit       fresh output/scratch
projection         projections
```

A declaration such as:

```text
read   /app/
edit   /app/src/foo.rs
output /app/out/
scratch /app/.tmp/
```

should produce an ordinary process-visible tree in which `/app/` is immutable except for the explicitly writable projections.

Mounts, namespaces, overlays, reflinks, ordinary copies, or later platform-specific mechanisms are implementation choices. They do not participate in workflow semantic identity.

> **Materialization strategy is not semantic; the effective filesystem view is.**

---

## 7. Binding modes are defined by origin and lifecycle

The binding algebra is not merely a permission table. The modes differ in both initial state and post-execution lifecycle.

| Binding | Initial state | Process authority | Persistence eligibility | Meaning |
|---|---|---|---|---|
| `read` | existing immutable content | read-only | none | input only |
| `edit` | existing immutable content | private writable descendant | eligible by terminal persistence policy | mutate existing logical state |
| `output` | fresh namespace | private writable | eligible by terminal persistence policy | create new logical state |
| `scratch` | fresh namespace | private writable | never | disposable execution state |
| `effect` | external mutable reality | explicitly declared | not harvested as ordinary CAS output | external side effect |

This can be understood as two orthogonal dimensions:

```text
origin:
    existing immutable content
    fresh private namespace
    external state

lifecycle:
    read-only
    private writable + persistence-eligible
    private writable + disposable
    external effect
```

The named modes are the supported combinations of those dimensions.

---

## 8. `edit` semantics

`edit` begins from existing immutable content and grants private writable authority over that content's declared scope.

For an exact file:

```text
edit /app/src/foo.rs
```

GIWRI materializes a private writable file initially equal to the declared immutable input. If retained, the resulting content is a new immutable descendant; the parent content is never overwritten.

For a directory:

```text
edit /app/src/
```

`edit` grants authority over the directory contents recursively. The Waking may:

- read existing descendants;
- modify existing descendants;
- create new files and directories beneath the scope;
- delete descendants;
- rename descendants within the scope.

Editing a directory's contents does not automatically grant authority to delete or rename the directory entry itself in its parent. That requires writable authority over the parent namespace.

This means the common coding-agent declaration:

```text
read /app/
edit /app/src/
```

allows the agent to both modify existing source files and create new source files anywhere under `/app/src/`, while the rest of `/app/` remains immutable.

---

## 9. `output` semantics

`output` is not "edit plus permission to create." Both `edit` and `output` are writable.

The distinction is origin:

> **`edit` begins from existing immutable state. `output` begins from a fresh namespace.**

For example:

```text
output /app/build/
```

presents `/app/build/` as fresh private writable state. Existing content at that logical path from a broader read binding is not inherited into the output scope.

An output directory may be written, rewritten, populated with nested paths, renamed within its own writable scope, and otherwise treated as ordinary private mutable state during the Waking. At terminal harvest, its retained state becomes new immutable logical content according to persistence policy.

---

## 10. `scratch` semantics

Scratch is fresh private writable state that is never harvested into authoritative CAS history.

> **Scratch content is never retained as artifact or failure evidence, regardless of Waking outcome or failure-retention policy.**

GIWRI may retain non-content accounting metadata about scratch use, such as size or cleanup status, when useful, but not the scratch bytes themselves.

A Summon may receive a conventional scratch root, for example through a GIWRI-provided environment variable or temp-directory setting, while explicit scratch bindings remain available for tools that insist on writing transient files at fixed working-tree locations.

If a workflow may need a temporary-looking path as durable success output or retained failure evidence, that path is not scratch and must be declared with a persistence-eligible binding.

---

## 11. Directory scope is recursive by definition

Directory bindings recursively govern their descendants.

```text
edit /app/src/
```

means the entire `/app/src/` subtree. No wildcard is required to express recursive authority.

This avoids making ordinary directory declarations depend on shell-glob intuition and ensures that directory mutation semantics include membership changes such as creating or deleting descendants.

A directory binding's recursive meaning is independent of whether the physical execution backend uses a recursive copy, reflinks, a read-only mount, or another representation.

---

## 12. Globs are selectors, not the meaning of directory recursion

Globs are not required to express subtree authority.

If path-pattern bindings are introduced, they are separate selectors with explicitly defined matching rules. A future syntax may distinguish concepts such as immediate-child matching and recursive matching, but those semantics must not be inferred from directory-binding behavior.

V1 does not require writable glob scopes. Exact-file scopes and recursive-directory scopes are sufficient for the initial implementation and avoid ambiguity about whether a pattern such as `*.rs` grants authority to create a previously nonexistent matching file.

> **Writable glob semantics are deferred until a concrete workflow requirement justifies them.**

---

## 13. Path scopes compose by specificity, not arbitrary mode priority

Filesystem views are composed from path scopes. GIWRI does not define a global priority such as `scratch > output > edit > read`.

Instead:

1. a more-specific path scope may refine a less-specific scope;
2. the refinement must be semantically coherent;
3. contradictory equal scopes or incoherent ancestry are validation errors.

Useful valid refinements include:

| Broad scope | Narrow scope | Meaning |
|---|---|---|
| `read` | `edit` | private writable descendant of inherited content |
| `read` | `output` | fresh persistence-eligible namespace replacing inherited content at that scope |
| `read` | `scratch` | fresh disposable namespace replacing inherited content at that scope |
| `edit` | `read` | narrower immutable subpath |
| `edit` | `output` | fresh output namespace inside an editable tree |
| `edit` | `scratch` | disposable subspace inside an editable tree |
| `output` | `scratch` | disposable subspace excluded from output harvest |
| `scratch` | `output` | persistence-eligible product inside otherwise disposable working state |

The following are invalid because `edit` requires inherited existing state that a fresh ancestor intentionally removes:

| Broad scope | Narrow scope | Result |
|---|---|---|
| `output` | `edit` | invalid |
| `scratch` | `edit` | invalid |

Equal-scope contradictions are also invalid:

```text
edit   /app/src/
output /app/src/
```

GIWRI must reject the definition rather than guess the author's intent.

---

## 14. Required overlap examples

The following semantics are frozen.

### 14.1 Broad read, narrower edit

```text
read /app/
edit /app/src/
```

Result:

```text
/app/**       existing immutable read view
/app/src/**   private writable descendant, recursively
```

The process may create new descendants under `/app/src/`.

### 14.2 Broad read, edit, narrower output

```text
read   /app/
edit   /app/src/
output /app/src/cli/
```

Result:

```text
/app/**           read
/app/src/**       edit
/app/src/cli/**   fresh output
```

Any inherited `/app/src/cli/` content is hidden by the fresh output scope.

### 14.3 Broad read, narrow edit inside broad output

```text
read   /app/
edit   /app/src/cli/
output /app/src/
```

This is invalid. The output scope declares `/app/src/` fresh, so the narrower edit cannot simultaneously claim inherited existing content from beneath that removed namespace.

GIWRI must not invent hidden re-import behavior to make this definition work.

### 14.4 Scratch with durable product

```text
scratch /work/
output  /work/final/
```

Result:

```text
/work/**        fresh disposable state
/work/final/**  fresh persistence-eligible output
```

Intermediate state is discarded while the explicitly declared final product may be harvested.

---

## 15. Terminal harvesting

Binding type determines what state can be harvested; terminal persistence policy determines which eligible state is actually retained for a particular outcome.

The ordering is:

```text
Waking executes privately
        |
Waking becomes terminal
        |
terminal outcome is classified
        |
persistence policy is evaluated
        |
eligible edit/output state is harvested
        |
immutable content is stored
        |
authoritative immutable result record is committed
```

Scratch content never enters the harvest candidate set.

`read` content is input and is not republished merely because it appeared in the execution view.

`edit` and `output` may be retained differently for successful, declared-negative, contract-failure, or execution-failure outcomes according to explicit persistence policy.

> **Commit means durable preservation of selected terminal information, not successful execution.**

A failed Waking may therefore commit valuable immutable evidence without becoming a successful activation resolution.

---

## 16. Semantic execution envelope

The effective Waking execution envelope must describe the resolved filesystem view presented to the process, including logical content identities, mount/target paths, visibility, mutability, and fresh-versus-inherited origin where these can affect execution.

It must not include physical implementation details such as:

- SQLite versus filesystem versus remote object storage;
- whole-blob versus chunked physical representation;
- local materialization-cache location;
- reflink versus ordinary copy;
- read-only bind mount versus another equivalent enforcement mechanism.

Changing one of those physical mechanisms must not perturb reuse identity or deterministic fault assignment when the process-visible execution contract remains the same.

---

## 17. Frozen implementation sequence

The intended implementation sequence is deliberately conservative.

### V1 correctness path

1. storage-system-agnostic logical CAS abstraction;
2. simple physical object-store adapter(s);
3. ordinary local materialization cache;
4. reflink-if-available, ordinary-copy fallback;
5. exact-file and recursive-directory scopes;
6. binding overlap validation;
7. terminal harvesting based on `edit`/`output` eligibility and persistence policy.

### Early Linux optimization

Add a Linux execution-view backend using read-only filesystem projections and narrow private writable projections so large immutable trees can be shared cheaply and declared write authority can be mechanically enforced.

### Explicitly deferred

- writable globs;
- content-defined chunking;
- delta packing;
- lazy/FUSE materialization;
- generalized overlay implementations;
- remote/LAN/cloud object-store adapters;
- automatic multi-tier replication;
- backend-specific workflow semantics.

These may be introduced only behind the frozen abstraction boundaries and should be justified by measurement or a concrete workflow requirement.

---

## 18. Conformance requirements

At minimum, implementation conformance should prove:

1. identical logical content retains the same `ContentDigest` across physical representations;
2. concurrent `put_if_absent` of identical content converges without clobbering;
3. existing different bytes cannot be replaced under one immutable physical identity;
4. object presence without an authoritative result reference does not count as publication;
5. materialization failure prevents user execution from starting with an incomplete declared input view;
6. reflink and ordinary-copy materialization produce equivalent process-visible content;
7. `read /app/` plus `edit /app/src/` permits creation under `/app/src/` and rejects writes elsewhere;
8. `output` begins fresh even when a broader read contains content at the same path;
9. scratch content is never harvested, including on failure with maximal failure-evidence retention;
10. invalid overlaps are rejected deterministically;
11. physical storage or materialization backend changes do not alter semantic execution identity when the resolved filesystem view is unchanged.

These cases should become executable fixtures as implementation begins.
