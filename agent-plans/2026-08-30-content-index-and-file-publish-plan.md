# Plan: content index and file-or-tree Publish — bare-hex `ContentRef` lookup and the representation seam

**Date:** 2026-08-30
**Status:** In Progress
**Scope:** Make the logical-to-physical content mapping explicit in the existing embedded `redb` metadata file as a **rebuildable content index** (bare 64-hex content id → versioned representation descriptor carrying the full self-describing canonical `ContentDigest`, logical kind, and physical representation), and generalize standalone safe Publish from tree-only to **file-or-tree** addressed by a concise `ContentRef`. The index is storage metadata with a crash-recovery rebuild path, never historical authority; Preserve does not wait on it. The descriptor is the seam a later chunked/packed representation plugs into without changing any logical identity. This plan deliberately pre-empts the trigger conditions of two `FUTURE_SCALING_CONCERNS.md` entries because two present needs justify the seam now: bare-hex ergonomics on every operator surface, and a foundation for the large-value chunking the roadmap already commits to.
**Consumes:** `docs/storage-and-execution-view-semantics.md` §1–§2 (logical `ContentDigest` independent of physical representation; chunking deliberately unfrozen), `docs/record-registry-semantics.md` (one logical CAS; the registry establishes authority and keeps rebuildable secondary indexes), `docs/crash-and-power-loss-durability-contract.md` (Preserve acknowledgement law; recovery inspects durable identities), `docs/boundary-summon-semantics.md` (Publish consumes one immutable file or tree), `FUTURE_SCALING_CONCERNS.md` entries "Local CAS Representation" and "Large Immutable Values", the landed `LocalObjectStore` (`placement`, `get`, `stored_identities`), `ContentStore`, `publish_safe`, and the durable `redb` registry.
**Unblocks:** `agent-plans/2026-08-29-plan-review-process-plan.md` R2 (finalization retrieves the exact harvested review round by its recorded identity through Publish, with no shell-side digest reimplementation); bare-hex identities in `why`, `--events`, and every operator surface; a versioned representation descriptor that chunked, packed, compressed, or remote physical storage can extend without touching graph identity or Waking provenance.
**Does not implement:** any chunking algorithm, chunk size, content-defined chunking policy, pack format, compression, or remote placement (the seam only, `whole-v1` only); merge/force Publish; a change to the persisted canonical `ContentDigest` representation in records (bare hex is a lookup spelling, not a replacement); a second immutable object store; any change to RecordRegistry admission semantics; any authored-surface change.

## 1. Why now

Two present needs, not a scale trigger, justify building this seam before the conditions in `FUTURE_SCALING_CONCERNS.md` appear:

1. **Ergonomics.** Every operator surface — `why waking`, `--events`, `publish`, the examples' READMEs — spells content as `file-content:b3:<64 hex>` or `tree:b3:<64 hex>`. The 64 hex characters are globally unique on their own; the domain and algorithm are self-description a human never needs to type. A bare-hex `ContentRef` that the local store resolves is strictly better to read, copy, and pass, and costs nothing in identity strength because the persisted digests remain fully self-describing.
2. **Foundation.** The roadmap commits to a chunked physical representation for large values eventually, and the storage document already says logical identity must survive that. Today the digest→object mapping is an implicit deterministic function (`LocalObjectStore::placement`); the first chunked representation would have to invent the lookup layer under time pressure. Building the versioned descriptor now, while the only representation is `whole-v1`, makes the later change additive.

The plan-review workflow surfaced the gap concretely: `why waking` records the harvested `round` slot's content identity, but no CLI surface can retrieve a *file* by identity — `giwri publish` takes only a tree digest — so a review finalizer would have to reimplement GIWRI's hash in shell to prove a candidate matches. File-or-tree Publish closes that.

## 2. Semantic decisions

### 2.1 The index is rebuildable metadata, and Preserve does not wait on it

The canonical `ContentDigest` stays self-describing (`domain:algorithm:hex`) everywhere it is persisted, and the physical object layout stays enumerable (`stored_identities`). Therefore the content index can always be reconstructed by walking the store, and it is treated exactly as `record-registry-semantics.md` treats secondary indexes: *rebuildable wherever the information is already present in immutable state*.

Consequences, stated as laws:

- **Preserve acknowledgement is unchanged.** The crash contract's law — after Preserve acknowledges a `ContentDigest`, the value must remain retrievable and verify — is satisfied by the object install, as today. The index write is a best-effort follow-on inside the same local operation; a crash between object install and index install leaves a value that is durable, retrievable by canonical digest, and merely *not yet indexed by bare hex*.
- **A miss is repaired, never trusted.** A bare-hex lookup that misses consults the deterministic placement for every known domain of that hex; if an object exists, the index entry is installed on the spot. Only when no object exists is the reference reported absent. So a stale or empty index degrades to a slower path, not a wrong answer.
- **Recovery rebuilds.** Startup recovery (the existing recovery path) may rebuild or validate the index from the object enumeration. `giwri verify` checks it against the store and reports divergence as an index defect, never as a content defect.
- **The index is not authority.** It lives in the same `redb` file as the RecordRegistry for operational convenience, in its own table (`giwri.content-by-id`), and nothing about record admission, authoritative history, or `RecordId → ContentDigest` reads it.

### 2.2 The descriptor

One bare 64-lowercase-hex key resolves to exactly one descriptor:

```text
content-by-id[<64 hex>] = {
  descriptor_version : 1,
  digest             : "<domain>:<algorithm>:<hex>",   # full canonical, self-describing
  kind               : file | tree | record | other,   # the logical kind the domain implies
  representation     : { whole-v1 : { object: "<StorageObjectId>" } }
}
```

- `digest` is the canonical identity; `kind` is derived from its domain and stored for dispatch without re-parsing; `representation` is a tagged union whose only V1 member is `whole-v1`. A later `chunked-v1` adds a member naming an immutable manifest object; the key, the digest, and every consumer of the logical value are unchanged.
- **Same hex, different canonical digest is an integrity failure**, not an ambiguity. Domain separation lives in the digest computation, so two distinct canonical digests sharing 256 identical bits is a collision the system must surface, never resolve by picking one.
- Insertion is idempotent for an identical descriptor.
- Any future representation must keep enough immutable self-description (a manifest object under its own digest) that the index can be rebuilt from objects alone. A mutable table is never the only surviving explanation of stored bytes.

### 2.3 `ContentRef`: the concise spelling

A `ContentRef` is either a bare 64-hex string or a full canonical `ContentDigest`. Operator surfaces **print** bare hex by default and **accept** either. Machine plumbing may keep passing canonical digests. Records persist canonical digests; the bare form never enters a canonical record body under this plan. Where a bare hex could name objects in more than one domain (theoretically possible only under a collision, which §2.2 already refuses), the canonical form disambiguates.

### 2.4 File-or-tree safe Publish

`giwri publish <content-ref> --to <destination>` resolves the descriptor and dispatches on `kind`:

```text
file  -> create exactly one destination file, create-only, mode from the tree-less
         file's intent flags (executable is not knowable for a bare file-content
         value: publish 0644; an executable single file is published from its tree)
tree  -> the existing safe tree Publish, unchanged
other -> refuse before any external mutation, naming the kind
```

Safe/create-only semantics, collision refusal before mutation, and `publish_ambiguous` for a partial outcome are unchanged (`state-transition-and-dataflow-semantics.md` §13.1, §18). This is alignment with `boundary-summon-semantics.md`, where Publish already consumes one immutable file or tree; it is not a new mode. `PublishAttempt.source` is already a `ContentDigest` and needs no shape change; if implementation finds the attempt record or its `why` rendering assumes a tree, that is corrected as an explicit same-build record change under the pre-1.0 policy, not an incidental rename.

## 3. Documentation reconciliation (before code)

- `docs/storage-and-execution-view-semantics.md` §2.1/§2.2: state the content index as the explicit logical→physical seam, rebuildable, never authority; the descriptor's versioned representation union; `ContentRef` spelling.
- `docs/record-registry-semantics.md`: one `redb` file may hold several semantic tables; `giwri.content-by-id` is a storage-metadata table beside the registry's own rebuildable indexes, and admissions never depend on it.
- `docs/crash-and-power-loss-durability-contract.md`: Preserve acknowledgement is unchanged; the index is outside the acknowledgement barrier; recovery rebuilds it; `verify` classifies index divergence as an index defect.
- `docs/state-transition-and-dataflow-semantics.md` §13.1 and `boundary-summon-semantics.md`: standalone Publish consumes a file-or-tree `ContentRef`.
- `FUTURE_SCALING_CONCERNS.md`: annotate "Local CAS Representation" and "Large Immutable Values" — the lookup seam is built ahead of their triggers for the two reasons in §1; the triggers still govern *when to add a second representation*, and the migration paths now name the descriptor as where it lands.
- `CLAUDE.md`: no new document; the storage index entries already cover the affected docs.

## 4. Implementation sequence

Every slice is red-first. The gate is `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace suite, and `scripts/coverage.sh`. Run `cargo clean` after the final gate in a disposable worktree.

### C0 — normative reconciliation

- [x] Land §3's document changes; run the architecture checks.

### C1 — content index in `giwri-store`

- [x] Write failing tests first: index insert on Preserve of a file and of a tree; idempotent re-insert; same-hex/different-digest refused as integrity failure; lookup hit; lookup miss repaired from placement when the object exists; lookup absent when no object exists; a simulated crash between object install and index install leaves the value retrievable by canonical digest and repairable by bare hex; full rebuild from `stored_identities` equals the incrementally built index; `verify` reports a deliberately corrupted index entry as an index defect while the content still verifies; RecordRegistry admission and its indexes are byte-for-byte unaffected (registry conformance suite unchanged).
- [x] Implement the `giwri.content-by-id` table and descriptor (`descriptor_version`, `digest`, `kind`, `representation = whole-v1`) in the durable registry backend as a separate role with its own API, and the in-memory backend equivalently, so the conformance suites cover both.
- [x] Thread index installation into Preserve as a post-acknowledgement step; implement miss-repair; extend recovery with rebuild/validate; extend `verify`.
- [ ] Run the slice gate.

### C2 — `ContentRef` on the CLI

- [ ] Write failing tests first: bare hex and canonical digest both parse to the same reference; malformed hex, wrong length, uppercase, and a canonical digest with an unknown domain are located errors; `why waking`, `why runtime-resolution`, `capture --json`, and `--events` render bare hex by default with the canonical form available under an explicit flag; the examples' READMEs are updated to the bare form. _(deferred: the explicit canonical-rendering flag only — see `DEFERRED.md`. Everything else landed with two recorded decisions: machine payloads stay canonical rather than going bare — `capture --json`'s tree field and the `--events` envelopes keep the self-describing digest while the operator summary lines and `why` value renderings print bare — and the examples' READMEs contain no content-reference spellings, so no README change was needed.)_
- [x] Implement `ContentRef` parsing and rendering once in `giwri-core`, used by every surface.
- [ ] Run the slice gate.

### C3 — file-or-tree Publish

- [x] Write failing tests first: `giwri publish <bare-hex-of-a-file> --to <dest>` creates exactly one file with byte equality and mode `0644`; the same by canonical digest; tree Publish unchanged against existing fixtures; collision refusal before mutation for a file destination that exists; `record`/`other` kinds refuse before mutation naming the kind; a file Publish whose destination the pre-flight found absent but whose creation the kernel then refuses (an unwritable parent, or a lost race) records `Partial` with a truthfully empty created list, exactly as a one-node tree attempt would, while an unobstructed file Publish records `Created`; `why` renders a file-source attempt; a `publish_ambiguous` tree outcome is unchanged. _(As implemented, the original "a partial file Publish cannot occur (one node)" wording was wrong: `Partial` is reachable for a single file, and recording it truthfully is the semantics the canonical `PublishAttempt` machinery already carries.)_
- [x] Generalize `publish_safe` to dispatch on the resolved descriptor's kind; generalize the CLI argument from `tree_digest` to `content_ref`; reconcile `PublishAttempt`/`why` only if they assume a tree.
- [ ] Run the slice gate.

### C4 — reconciliation and hand-off

- [x] Re-read the §3 documents against landed behaviour; update `FUTURE_SCALING_CONCERNS.md` migration paths to name the descriptor; update the plan-review plan's R2 prerequisite 3 to "landed."
- [ ] Run the full validation gate; `cargo clean`.

## 5. Non-goals and future boundary

- **No chunking, packing, compression, or remote placement.** The descriptor union has one member. Adding `chunked-v1` is its own plan with the immutable-manifest requirement of §2.2 as its entry condition, and the scaling entries' triggers still say when.
- **No canonical-digest change in records.** Bare hex is lookup sugar; a later decision to make it the protocol identity is its own migration review.
- **No authority in the index.** Nothing about admissions, history, or recovery correctness depends on it being present.
- **No merge/force Publish.** Safe mode only.
- **No executable bit for a bare file value.** A file-content value carries no intent flags (`portable-tree-and-effect-semantics.md`); an executable single file is published from the tree that names it.

## 6. Completion boundary

Complete when all of the following are true:

- `giwri.content-by-id` exists as a separate table/role in the existing `redb` file, populated on Preserve, repaired on miss, rebuilt by recovery, and checked by `verify` as metadata rather than content;
- Preserve acknowledgement semantics and the crash-conformance suite are unchanged, and a crash between object and index install is demonstrated recoverable;
- RecordRegistry admissions and indexes are byte-for-byte unaffected;
- a same-hex/different-digest insertion is refused as an integrity failure;
- every operator surface prints bare hex and accepts bare hex or canonical digests through one `ContentRef` implementation;
- `giwri publish <content-ref>` publishes one file or one tree with the existing safe/create-only and ambiguity laws, refusing other kinds before mutation;
- the descriptor is versioned with `whole-v1` only, and the storage documents name it as where a later representation lands;
- the full validation gate passes.