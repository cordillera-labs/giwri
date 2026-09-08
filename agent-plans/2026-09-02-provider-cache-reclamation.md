# Plan: Operator-invoked reclamation of provider cache residency

**Date:** 2026-09-02
**Status:** Complete
**Scope:** Give the operator an explicit `giwri reclaim runtime-cache` surface (plan/apply split) that releases provider-held realization *content* — engine-held Nix GC root links, grouped by the store output each link names, and OCI materialized roots — for entries structurally safe to release and older than an operator-chosen idle threshold (`--idle-days`, default 7, `0` refused). Durable records are untouched. Reconstructibility is **reference-level by owner decision (2026-09-03)**: the record retains the authored reference and the provider-native identity, which under typical circumstances re-realizes the same environment; bit-identical re-realization is not required, and indefinite content retention is not default behaviour. The plan output annotates each entry's reconstruction class (`digest-pinned` for OCI `@sha256:` references; `reference` otherwise) as information, never a gate. No timer, no daemon, no configuration surface. An early, deliberately narrow slice of M3's reclamation line by owner decision; the verb is scoped (`runtime-cache`) so M3's later CAS-wide reclamation never repurposes a bare `giwri reclaim`.
**Consumes:** M2.3's out-link roots under `nix-held-roots/<resolution-id>`; M2.2's `roots/<flattened-manifest>` materializations; the production lifecycle in `waking.rs` (fresh `RuntimeResolution` and root per Waking; no cross-Waking reuse path in production); the per-project registry and its exclusive redb handle; `instance_recovery`'s incomplete-Waking computation (to be exported as a shared primitive).
**Unblocks:** Rewriting `FUTURE_SCALING_CONCERNS.md`'s roots entry; narrowing `DEFERRED.md`'s roots entry to record retention (Cremation's); a tolerant per-operation enumeration the rest of M3 reclamation will also need; recorded paths toward OCI blob reclamation and orphan-residue handling.
**Does not implement:** Cremation or release of durable records; OCI layer-blob reclamation; CAS-wide or any other M3 reclamation; background triggers or config surfaces; registry re-availability guarantees; release of undecodable-evidence or recordless entries (held and reported; handling deferred).

## 1. Design

### 1.1 Owner decisions this plan records

1. (2026-09-03) A content hold may be released ahead of its record by explicit operator action. **Reconstructibility is reference-level**; guaranteed bit-identical re-realization is not a release precondition.
2. (2026-09-03) **Operation-level result rivalry is irrelevant to reclamation.** Parallel results and Wakings carry unique ids and pin their own references; nothing about a digest or installable ever needs reconciling. Eligibility computes over the **union of all claimant results and their Wakings**; `Contradictory` remains a refusal only for readers asking "what did operation R resolve to?", which this verb never asks.
3. What survives of the original invariant: **release is never silent, never automatic, and never able to unpin content a live Waking depends on; history's records never change.**
Phase 6 rewrites `FUTURE_SCALING_CONCERNS.md` and retention §7.3 in these terms, attributed.

### 1.2 Eligibility

**Evidence counts permissively toward holding and strictly toward releasing**: any readable evidence (including a rival or unauthorized result's Wakings) protects content; only cleanly decoded evidence ages an entry toward release; undecodable evidence or a recordless cache entry holds it, loudly.

**Nix (output-centric; grouping key is `readlink`).** The authoritative grouping key for `nix-held-roots/<id>` is the link's own target (it answers for dangling links and for roots whose operation failed *after* building — states records cannot see); the recorded identity, where one exists, corroborates, and a disagreement or a non-symlink entry ⇒ held and reported. A store output O is releasable only when **every** link targeting O is individually eligible; apply removes them together. A link whose target no longer exists (host GC already collected O) is releasable residue once its operation's evidence is idle. Per-link eligibility:
1. **Not live:** no Waking naming any claimant result of the link's operation lacks a `WakingResult` — via the exported incomplete-Waking primitive. Premise, stated exactly: the `RuntimeResolution` is durable before any realization exists, and the Waking is durable before payload start; the resolve→admit window (where zero Wakings exist yet) is protected by rule 2, because the resolution's own `authorized_at` is necessarily fresh there — this gets its own test. In-flight `.partial.<pid>.<seq>` entries are live workspace (the cache's existing residue predicate, reused not re-spelled).
2. **Idle:** newest `authorized_at` across all Wakings naming any claimant result — or the resolution's own `authorized_at` when no Waking ever did. Timestamps are advisory selection input inside an explicit invocation; arithmetic saturates; absurd values ⇒ held; clock quality is reported per entry but does not gate (every production stamp today is `Unknown`; gating would make the verb a permanent no-op — stated in code).
3. **Evidence readable** per the permissive/strict rule above.

**Review amendment (2026-09-02, PR #61 finding RCR-F1).** Rule 1's premise — "the resolution's own `authorized_at` is necessarily fresh there" — is an assumption about `realize()` being fast relative to the operator's threshold, not a guarantee: `authorized_at` is stamped at admission, before the build or pull starts, so a multi-hour realization under a small `--idle-days` could be judged idle in exactly the window the rule was meant to protect. Closed by folding the held root's own filesystem stamp (`symlink_metadata`, so the link's stamp rather than its target's) into rule 2's newest-evidence computation **for as long as no result claims the operation**: the newer of the admission and the entry's own stamp dates the entry. A link a long build has just written is fresh however old its admission; an operation abandoned before it recorded anything still ages, because the stamp it left stopped moving with it — the deliberate aging of zero-Waking resolutions is preserved. Once a result is durable the durable records are the whole evidence again, so nothing a host does to a cache entry's timestamps (a restore, a copy, a backup) can revive or prolong a hold, and no entry becomes permanently unreleasable. The alternative — holding any operation with a root but no result outright — was rejected for making an abandoned realization's root unreleasable forever. Timestamps remain advisory selection input, and the filesystem stamp reports `ClockQuality::Unknown` like every other reading, gating nothing. The OCI sweep passes no such witness and needs none: a materialization no durable result explains is already held as recordless, so the window cannot be reached there.

**OCI (per materialized root).** `roots/<flattened M>` is held while any recorded realization whose `RealizationFacts::class()` is the OCI class and whose identity flattens to M is fresh or possibly live (identity is compared flattened; the dirname is never un-flattened); eligible when all holders are. Release leaves `blobs/` untouched.

### 1.3 Locking and the sweep

redb offers no read-only open, so **both** forms take the exclusive registry handle (Phase 2 records the busy-registry behaviour: a stable error code, a message naming the holder class, no retry loop; neither form creates `.giwri` in an uninitialized project — presence is checked first). `plan` computes and prints; it must NOT construct the blob cache through its opening sweep (the destructive `.partial.` residue pass) — enumeration reads the directory through the new API without side effects. `apply` recomputes eligibility entirely under the handle (any prior plan output is advisory), then — still under the handle — **renames** each releasable entry to an engine-private `releasing.<pid>.<seq>` name (O(1) per entry), drops the handle, and deletes outside it, so multi-GB deletions never sit under a project-wide lock. Removal failures (`EACCES`, `EBUSY`) leave convergent state: the next apply re-encounters and retries; partial release of an output's link group frees nothing until complete, and the report says so per group. **Review amendment (2026-09-02, PR #61 finding RCR-F2):** "frees nothing until complete" is enforced on disk, not only in the report — a sibling that did move aside is moved back to the name the host honours as a hold, and no link of an incomplete group is removed; a restoration the filesystem also refuses is reported under its own reason code (`restore_refused`) and cleared as residue by the next invocation. The staging function takes its rename operation as a parameter because a group's links share one directory, so no permission a test can set refuses one rename of a group and not its sibling. Each sweep is fenced to its own subdirectory; double-apply is idempotent.

### 1.4 What release does

- **Nix:** all links for the releasable output go; the host's GC reclaims bytes on its own schedule (no JSON field claims bytes "freed" — the verb releases holds). The next Waking re-realizes from the authored reference via the ordinary production path.
- **OCI:** `roots/<M>` goes; the next Waking re-materializes from cached blobs or re-pulls from the authored reference; a registry that no longer serves M refuses truthfully.

### 1.5 API shape (all in `giwri-engine` as new public surface; the CLI is a thin caller)

Every name the sweep needs is currently crate-private, so Phase 5 adds deliberate public API rather than letting the CLI re-spell cache layout: the enumeration/eligibility/release functions; `Waking::authorized_at()` and `RuntimeResolution::authorized_at()`; a **tolerant per-operation enumeration** beside `provider_operations` that yields per-operation states (all claimant results, unauthorized and undecodable marked as such) instead of failing the scan — the canonical machinery extended, not forked, and the mode M3's wider reclamation will need; the incomplete-Waking primitive exported from `instance_recovery` and used by both callers. Scan cost is O(all history) per invocation — correct at present scale, recorded in `FUTURE_SCALING_CONCERNS.md` beside the rewritten roots entry, along with the invariant that the scan's completeness depends on the per-project cache root sitting beside the one per-project registry (the shared-cache migration must preserve or replace it).

**Review amendment (2026-09-02, PR #61 second round, finding RCR-F1).** "O(all history) per invocation" is what the scan was accepted as, and the first implementation did not deliver it: the history was re-walked once per cache entry, so the real cost was entries × history. Closed by building the indices once where each collection is read and answering every per-entry question from them — `unreported_wakings` sets the reported attempts aside instead of re-scanning the results per Waking; `ProviderSurvey` carries `by_resolution` and `by_claim` position maps, so `operation`, `claimants`, and the `unauthorized` computation are hash lookups; `Evidence` carries the Wakings indexed by the result they name and the results indexed by the materialization name their identity flattens to; and `disagreement` is handed the claimants the assessment in front of it has already found rather than finding them again. The indices answer in read order, so which unreported attempt a hold names and which stamp dates an entry are unchanged. Behaviour-preserving throughout: no eligibility rule moved, and the whole existing suite is the contract it was checked against. The shared incomplete-Waking primitive stayed one function used by both callers — it was indexed, not forked.

## 2. Implementation checklist

Stop-points in Phases 1–2 return to the owner; they are never ticked past.

### Phase 1 — premise verification (stop-points)
- [x] Confirm on the stack tip: resolution durable before realization; Waking durable before payload start; the root filename is the resolution id; `readlink` yields O for healthy, failed-after-build, and dangling links alike.

  **Confirmed, 2026-09-02, at 40eb341.**
  - *Resolution durable before realization* is type-enforced, not conventional:
    `ProviderAuthority` (`crates/giwri-engine/src/runtime_realization.rs:601`) can only
    be built from a `Finalized` token, and `granted`
    (`crates/giwri-engine/src/runtime_realization.rs:606-629`) asserts the exact
    `RuntimeResolution` identity is among that transaction's durable admissions.
    `resolve_runtime` (`crates/giwri-engine/src/runtime_resolution.rs:578-591`) records
    the resolution first and only then calls `provider.realize(&authority)`.
  - *Waking durable before payload start* is observed by R-series test
    `crates/giwri-engine/src/waking.rs:1692-1696` — the Waking transaction's
    finalization barrier precedes the sandbox launch entry on the timeline.
    The module header states the same law at
    `crates/giwri-engine/src/waking.rs:73-80`.
  - *The root filename is the resolution id*: `NixRuntimeProvider::realize` passes
    `authority.resolution().to_string()` as `held_as`
    (`crates/giwri-engine/src/hermetic_provider.rs:611-617`), and `held`
    (`crates/giwri-engine/src/hermetic_store_resolution.rs:288-299`) returns
    `roots.join(held_as)`. `roots` is `provider_root.join("nix-held-roots")`
    (`crates/giwri-engine/src/hermetic_provider.rs:524`, `:558-563`), and
    `provider_root` is `<project>/.giwri/runtime`
    (`crates/giwri-engine/src/waking.rs:388-391`;
    `crates/giwri-engine/src/materialization_cache.rs:211-219`;
    `crates/giwri-domain/src/authority.rs:94-96`).
  - *`readlink` yields O in all three states*: the link is created by
    `nix build --out-link <root>`
    (`crates/giwri-engine/src/hermetic_store_resolution.rs:307-322`), which runs
    **before** the closure and provenance queries
    (`crates/giwri-engine/src/hermetic_store_resolution.rs:263-271`) — so a
    failed-after-build operation leaves a healthy link whose target no record
    names. A host collection of O later leaves the link dangling but its target
    text intact. The host measurement of the root's registration as an indirect
    GC root is already recorded at
    `crates/giwri-engine/src/hermetic_store_resolution.rs:44-52`.
  - *No cross-Waking reuse in production*, as `**Consumes:**` states: production
    `Executor` calls `resolve_runtime` per Waking
    (`crates/giwri-engine/src/waking.rs:392-394`), which never reuses;
    `HeldRuntimes::obtain` has no production call site (only conformance tests),
    and the only provider it could reuse for answers `available` `false`
    (`crates/giwri-engine/src/bootstrap_runtime.rs:32-45`).
- [x] Confirm identity queryability for both providers via `RealizationFacts` (class + identity), and the flattening relation for OCI.

  **Confirmed, 2026-09-02.** `RealizationFacts` carries `class` and `identity`
  and is what a `RuntimeResolutionResult` records
  (`crates/giwri-engine/src/runtime_realization.rs:481-500`;
  `crates/giwri-engine/src/runtime_resolution.rs:597-604`), decodable from a
  durable body (`crates/giwri-engine/src/runtime_realization.rs:decode`).
  - Nix: class `nix-environment`
    (`crates/giwri-engine/src/hermetic_provider.rs:368`), identity
    `RealizationIdentity::Strong(<realized output store path>)`
    (`crates/giwri-engine/src/hermetic_provider.rs:394-404`) — exactly the `O` a
    healthy link's `readlink` yields, so record and link corroborate directly.
  - OCI: class `oci-rootfs`
    (`crates/giwri-engine/src/hermetic_provider.rs:100`), identity
    `Strong(<platform manifest digest>)`
    (`crates/giwri-engine/src/hermetic_provider.rs:133-167`).
  - Flattening is one line: `digest.as_str().replace(':', "-")`
    (`crates/giwri-engine/src/hermetic_blob_cache.rs:325-327`), used by
    `root_filesystem` to name `roots/<flattened M>`
    (`crates/giwri-engine/src/hermetic_blob_cache.rs:147-149`, `ROOTS` at `:82`).
    Comparison flattens the identity, never un-flattens the dirname, as §1.2
    requires.
  - `BlobCache::open` does sweep `.partial.` residue
    (`crates/giwri-engine/src/hermetic_blob_cache.rs:107-133`), so §1.3's
    prohibition on the plan form constructing a `BlobCache` is a real
    constraint, and `is_dead_residue`
    (`crates/giwri-engine/src/hermetic_blob_cache.rs:345-355`) is the residue
    predicate to reuse rather than re-spell.
- [x] Confirm a CLI verb can take the exclusive handle via the existing open path without disturbing recovery semantics, and what a busy registry looks like to it.

  **Confirmed, 2026-09-02.** A read-only CLI verb already does this: `why execution`
  opens `DurableRecordRegistry::create`
  (`crates/giwri-cli/src/why_execution_command.rs:468-475`) and reads families
  through `recorded_family` without writing anything; `capture`, `publish` and
  `awaken` take the same handle via
  `observed_by_with_content_index`/`open_content_substrate`
  (`crates/giwri-cli/src/content_substrate.rs:28-49`;
  `crates/giwri-cli/src/awaken_command.rs:899`). Recovery semantics are
  untouched by opening: `reconstruct`/`provider_operations` are pure reads.
  - *Busy registry*: redb takes an exclusive file lock and a second `create`
    over one project reports that it could not acquire it rather than opening a
    second view (`crates/giwri-store/src/durable_registry.rs:76-85`). It
    surfaces as `StoreErrorKind::UnwritableRecordRegistry`
    (`crates/giwri-store/src/store_error.rs:68`, `:113`, `:159-161`), which the
    CLI today folds into `ExecErrorKind::Storage` → the generic
    `unwritable_engine_substrate` code
    (`crates/giwri-cli/src/error_code.rs:212`). That generic code cannot tell an
    operator "another `giwri` holds this project" — so Phase 2's stable
    busy-registry code naming the holder class is an addition, not a
    contradiction.
  - *Uninitialized project*: `resolve_project` already refuses a root without
    `giwri.toml` (`crates/giwri-cli/src/project_resolution.rs:38-52`), but
    `.giwri` itself is created by `DurableContentIndex::create` /
    `DurableRecordRegistry::observed_by`
    (`crates/giwri-store/src/durable_content_index.rs:46-50`;
    `crates/giwri-store/src/durable_registry.rs:193-199`). §1.3's "presence is
    checked first" therefore means this verb tests for `.giwri` before opening
    anything — a real, currently unimplemented check.

### Phase 2 — design settlement
- [x] CLI grammar (`reclaim runtime-cache plan|apply`, `--idle-days` default 7 / `0` refused, global `--project`/`--json`), stable error codes incl. busy-registry and uninitialized-project, `MachineEnvelope` payloads, Reliquarian voice per `docs/lore.md`.

  **Settled, 2026-09-02.**

  *Grammar.* `giwri reclaim runtime-cache plan` and `giwri reclaim runtime-cache
  apply`, both taking `--idle-days <N>` (default `7`). `--project` and `--json`
  are the existing global flags, and `--project` means the project root here as
  it does for `awaken`/`capture`/`publish`/`why <recorded>`. Nothing else: no
  `--provider` filter, no `--all`, no `--yes`, no configuration key.

  *`--idle-days 0`.* Refused as a stated command refusal with a stable code, not
  as a clap range rejection. An exit-2 usage diagnostic would be unreadable in
  `--json` (the envelope contract deliberately excludes usage errors,
  `crates/giwri-cli/src/execute.rs:6-12`), and this refusal is a semantic one:
  zero days is "release everything the moment it exists", which is the automatic
  behaviour §1.1's third invariant forbids. So it is an ordinary exit-1 error
  envelope, testable in the library.

  *Error codes* (new unless noted):
  - `reclaim_idle_threshold_refused` — `--idle-days 0`.
  - `reclaim_registry_busy` — the exclusive registry handle is held. Named
    separately from the generic `unwritable_engine_substrate` precisely because
    Phase 1 found that code cannot say *who* holds it; the message names the
    holder class ("another `giwri` invocation holds this project"), and there is
    no retry loop.
  - `project_not_initialized` / `no_enclosing_project` — **reused**, not
    duplicated. `resolve_project` already refuses a root with no `giwri.toml`
    (`crates/giwri-cli/src/project_resolution.rs:38-52`), and inventing a second
    code for the same refusal would be worse than reusing the stable one.
  - An initialized project whose `.giwri` subtree does not exist yet is **not**
    an error: it is an empty report, produced without creating `.giwri`,
    `.giwri/runtime`, or the registry file. That is §1.3's "presence is checked
    first" in its only observable form.
  - `reclaim_history_unreadable` — storage could not answer at all. Distinct
    from a *single* undecodable record, which is per-entry evidence that holds
    an entry rather than failing the scan.

  *`MachineEnvelope` payload.* One shape for both forms, so a caller parses one
  thing:

  ```json
  {
    "form": "plan",
    "idle_days": 7,
    "entries": [
      {
        "provider": "nix",
        "key": "/nix/store/<hash>-<name>",
        "holds": ["<resolution-id>"],
        "disposition": "releasable",
        "reasons": [],
        "reconstruction": "reference",
        "clock": "unknown",
        "idle_ms": 950400000
      }
    ],
    "releasable": 1,
    "held": 0
  }
  ```

  `apply` sets `"form": "apply"`, adds `"released"` and `"retained"` counts, and
  its dispositions are `released` / `retained` rather than `releasable` / `held`.
  `key` is the store output path for Nix and the flattened `roots/` dirname for
  OCI; `holds` names the entries that go together — every link targeting one
  output, or the one root directory. No field ever claims bytes were freed
  (§1.4). `idle_ms` is `null` when no timestamp could be read, and `clock` is
  reported per entry and gates nothing.

  *Stable `reasons` codes*, each carrying a human `detail`:
  `waking_unreported` (a Waking naming a claimant result has no `WakingResult` —
  possibly live), `not_idle`, `in_flight_workspace` (a live `.partial.` entry,
  via the reused residue predicate), `evidence_undecodable`, `no_record`
  (recordless cache entry), `identity_disagreement` (`readlink` and the recorded
  identity differ), `not_a_symlink`, `timestamp_unusable` (absurd or saturating),
  `group_incomplete` (apply: part of an output's link group could not go, so the
  group frees nothing), `removal_refused` (apply: `EACCES`/`EBUSY`; the next
  apply retries).

  *Voice.* `docs/lore.md` §"Reliquarians and reclamation" puts this verb's lore
  under exactly this command, and its tone rule is that a joke that obscures
  semantics is removed. So: one epigraph line in the human report, chosen from
  the approved sayings and chosen to *be* the semantics rather than decorate it
  — "Nothing disappears merely because you stopped using it." over the held
  section, which is literally what a held entry means. Machine output carries no
  lore at all. Every code, count, and path stays plain.

- [x] The durable-annotation question against `docs/payload-release-and-cremation-semantics.md` (state the cache-vs-record `Reclaim` distinction in that document, or stop).

  **Settled, 2026-09-02 — no contradiction; the distinction is statable and will
  be stated.**

  The document's `Reclaim` is defined over *payload copies*: "physically remove
  an eligible stored representation/copy"
  (`docs/payload-release-and-cremation-semantics.md:436`), gated by preservation
  roots ("Reclaim may remove copies only after all active preservation roots
  permit it", conformance case 6 at `:417`). Its central separation law —
  "Release changes preservation obligation. Reclaim changes physical storage.
  Neither implies the other." (`:25`) — is exactly the law this verb obeys: it
  performs no Release, relinquishes no preservation promise, and changes only
  physical storage. Its metadata law — "Physical Reclaim may remove the body. The
  historical graph must still remember that the body existed" (`:361`) — is
  satisfied trivially, because no durable record is touched at all.

  What the document does not yet say is that a provider cache entry is **not** a
  payload copy. It is engine-private provider residency: a GC-root link into a
  store GIWRI does not own, or a tree re-derivable from the authored reference
  the record still holds. `docs/retention-residency-and-archive-semantics.md`
  §7.3 (`:292-300`) already frames reclaiming complete provider cache entries as
  an **open** question rather than a settled prohibition — so §1.1's owner
  decision settles an open question rather than overturning a closed one, and
  Phase 6's revision of §7.3 is licensed.

  Phase 6 therefore adds a short subsection to
  `docs/payload-release-and-cremation-semantics.md` stating the distinction:
  **record Reclaim** (a payload copy, gated by preservation roots, the whole of
  what this document governs) versus **cache Reclaim** (engine-private provider
  residency, gated by structural safety and an operator-chosen idle threshold,
  reconstructible at reference level, never touching a record and never
  automatic). No existing law in the document is weakened, and no conformance
  case is invalidated.

### Phase 3 — tests first (red), Nix
- [x] Output pinned by several links held while any is fresh/possibly live; releasable when all eligible; apply removes the group together; durable results untouched; next Waking re-realizes and re-roots via the production path.
- [x] Rival results for one operation: union semantics — either rival's fresh Waking holds the link; with all rivals' evidence idle it releases. Unauthorized-result Wakings hold but never age toward release.
- [x] Waking-without-result ⇒ `held: possibly live` regardless of age; the resolve→admit window protected by the resolution's fresh timestamp (its own test); zero-Waking resolutions age by their own timestamp; dangling links release once idle; readlink/record disagreement, non-symlink entries, undecodable evidence, absurd timestamps, recordless links ⇒ held and reported.
- [x] Apply recomputes under the exclusive handle (a Waking admitted between plan and apply keeps its content); rename-then-delete leaves convergent state under an injected removal failure; double-apply idempotent; sweep fenced to `nix-held-roots/`; `--idle-days 0` refused; two GraphInstances in one project pinning one output are both seen.

### Phase 4 — tests first (red), OCI
- [x] `roots/<M>` shared by several results held while any holder is fresh/possibly live; eligible when all are; `blobs/` untouched; re-materialization and the blobs-absent re-pull work after release; registry-gone refuses truthfully; class-gate keeps Nix identities out of the comparison.
- [x] `.partial.` entries live via the reused residue predicate; plan form performs no destructive open sweep (test observes residue untouched); reconstruction-class annotation for both spellings; sweep fenced to `roots/`.

### Phase 5 — implementation
- [x] The public `giwri-engine` API of §1.5, the two sweeps, the verb, envelopes and error codes — to green, exactly as the tests state.

### Phase 6 — documentation and bookkeeping
- [x] Rewrite `FUTURE_SCALING_CONCERNS.md`'s roots entry per §1.1 (attributed), adding the scan-cost note and the per-project-cache-root completeness invariant.
- [x] Retention §7.3 revised (idle + structural safety supersedes reference-held for class `cache`, by owner decision); the cache-vs-record `Reclaim` distinction added to `docs/payload-release-and-cremation-semantics.md`; `docs/runtime-environment-and-secret-semantics.md` §3.1 and §4.1/§4.2 updated (the "never released in V1" sentences and the local-reuse law); `docs/oci-runtime-cache-integrity.md` reconciled.
- [x] Code prose updated where it states "never released": `hermetic_store_resolution.rs`'s module header and `NixRuntimeProvider`'s doc.
- [x] `DEFERRED.md`: roots entry narrowed to record retention; OCI cache entry updated; new entries for blob reclamation (needs durable layer digests) and orphan residue — naming the *producible* multi-output leak (`--out-link` writes `<root>-<outputname>` siblings before `sole_output` refuses; they never parse as record ids and are held forever until residue handling exists).
- [x] Operator docs incl. per-host threshold guidance.

### Phase 7 — validation
- [x] `bash scripts/dylint.sh`; `bash scripts/check.sh` (architecture checks, duplication ≤ baseline+0.05, fmt, pedantic clippy `-D warnings`, full workspace tests, coverage 100% line/function, ≥99% region). Fix all failures.

  **Both green, 2026-09-03.** `bash scripts/dylint.sh` finished with no lint
  diagnostic. `bash scripts/check.sh` exited 0:

  ```text
  GIWRI architecture-check tests passed.
  GIWRI architecture check passed.
  GIWRI duplication judge tests passed.
  duplication: production 0.77% (474 lines), test 1958 lines, total 1.89% (198 clones)  ceiling 1.5% of 61207 production lines
  steady against the 0.81% baseline.
  TOTAL  110193  766  99.30%   5969  0  100.00%   67107  3  100.00%   0  0  -
  Line gate passed: zero uncovered lines in the lcov export.
  ```

  Functions 100% (5969/5969), regions 99.30% against the documented 99% gate,
  and the lcov export reports zero uncovered lines. `cargo fmt --all --check`
  and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  are clean, and the whole workspace test suite passes.

  Three findings the gate produced are worth recording, because two are real
  defects rather than coverage bookkeeping:
  1. **A staged entry was removed by following its own symlink.**
     `StagedReclamation::remove` decided between `remove_dir_all` and
     `remove_file` with `Path::is_dir`, which follows links — so a Nix root,
     whose target is a store directory, took the directory branch. It now asks
     `symlink_metadata`: a link is unlinked, and only a real directory is
     descended. Releasing a hold must never be able to reach the realization.
  2. **A staged entry was renamed to one name and deleted by another.**
     `staging_beside` was called twice per entry and the sequence counter
     advanced between them, so every release renamed correctly and then failed
     to find what it had renamed. The name is minted once now.
  3. Everything else was genuinely untested behaviour, now covered: the
     removal-refused path after a successful rename, each of the four record
     families the scan can fail to read, the plural unreadable-body wording,
     an entry an earlier invocation staged, an in-flight transfer beneath the
     held roots, a non-directory beneath the materializations, a group whose
     holders are not in age order, and the entry ordering itself.
- [x] Nix half on the Nix host against a **disposable store** (never a host GC): several Wakings pinning one output, apply, `--gc --print-roots` shows the links gone, collect the disposable store, next Waking re-realizes to the identical output path. Record the measurement here.

  **Measured on `zebes`, Nix 2.35.2, 2026-09-03**, entirely against a
  disposable chroot store at `/tmp/reclaim-probe-store` with engine-held roots
  at `/tmp/reclaim-probe-roots`. Every `nix-store` invocation carried
  `--store /tmp/reclaim-probe-store`; **no unqualified collection was run**,
  and `nix-store --gc --print-roots` on the host store afterwards names nothing
  from the probe. Both temporary trees were removed at the end.

  The probe realizes `nixpkgs#hello` three times through the frozen invocation
  (`nix build --store <disposable> --out-link <root> --print-out-paths
  --no-write-lock-file -- nixpkgs#hello`), each into its own root named by a
  distinct operation id — the shape three Wakings against one installable
  produce.

  1. **Several roots, one output.** All three links `readlink` to the identical
     path, which is the grouping key §1.2 makes authoritative:

     ```text
     0199aa00-0000-7000-8000-000000000001 -> /nix/store/wzr035k31pmpn2caabq8qwv1npg571z9-hello-2.12.3
     0199aa00-0000-7000-8000-000000000002 -> /nix/store/wzr035k31pmpn2caabq8qwv1npg571z9-hello-2.12.3
     0199aa00-0000-7000-8000-000000000003 -> /nix/store/wzr035k31pmpn2caabq8qwv1npg571z9-hello-2.12.3
     ```

  2. **The store's own roots name all three.** `nix-store --store <disposable>
     --gc --print-roots` reported each engine-held link by path, mapping to that
     one output — so releasing any one of them alone would have freed nothing,
     which is exactly why the unit of release is the output rather than the
     link.

     ```text
     "/tmp/reclaim-probe-roots/0199aa00-…-0001" -> /nix/store/wzr035k…-hello-2.12.3
     "/tmp/reclaim-probe-roots/0199aa00-…-0002" -> /nix/store/wzr035k…-hello-2.12.3
     "/tmp/reclaim-probe-roots/0199aa00-…-0003" -> /nix/store/wzr035k…-hello-2.12.3
     ```

  3. **Release removes the group, and the roots go with it.** Removing the three
     links — which is what `apply` does after its renames — left
     `--gc --print-roots` naming no engine-held root at all.

  4. **The host then reclaims, on its own schedule.** Collecting the disposable
     store took it from **773 entries to 1** (the store's own `.links`
     directory). That is the measurement behind §1.4's rule that no report field
     claims bytes freed: the release unpinned 772 store entries and freed
     nothing by itself; the host's collection freed them.

  5. **The next operation re-realizes to the identical output and re-roots.**
     A fourth operation against the same installable printed
     `/nix/store/wzr035k31pmpn2caabq8qwv1npg571z9-hello-2.12.3` — byte-identical
     to the released one — and its root points there, with no reconciliation
     step anywhere. Reference-level reconstructibility, doing in practice what
     §1.1 settles in principle.
- [x] OCI half against the hermetic fixture registry: release, re-materialize, blobs-absent re-pull, registry-gone refusal. Record it here.

  **Measured, 2026-09-03**, by
  `crates/giwri-engine/src/hermetic_conformance.rs`'s
  `a_released_materialization_is_rebuilt_from_cached_blobs_and_repulled_when_they_are_not`,
  which runs in the ordinary gate rather than by hand: it is a real
  `oci-client` speaking the real distribution protocol over a loopback socket
  to `crate::hermetic_registry_fixture`, not a mock of the adapter.

  The sequence it measures, in order:
  1. A real `resolve_runtime` against the fixture registry materializes
     `roots/<flattened manifest>` and populates `blobs/`.
  2. `stage_reclamation`/`remove`, with the operation's own authorization a year
     stale and no Waking ever naming its result, releases exactly one entry.
     The materialized tree is gone and every verified layer blob is still
     there — the `blobs/` assertion is the load-bearing one, because a sweep
     that took the blobs would turn every later re-materialization into a
     network fetch.
  3. Re-materializing from the still-cached blobs yields the **identical**
     realization identity (the platform manifest digest), with no repair step.
  4. With `roots/` *and* `blobs/` both removed, the same reference re-pulls from
     the registry and again yields the identical identity.
  5. A reference whose registry is no longer listening refuses with
     `oci_registry_unreachable` rather than approximating — the same refusal
     `a_registry_that_never_answered_is_distinguished_from_one_that_refused`
     already measures, asked here after a release so that "released" and
     "never obtainable again" are told apart rather than conflated.

  Its Nix sibling,
  `hermetic_store_conformance.rs`'s
  `a_released_root_is_written_again_by_the_next_ordinary_realization`, measures
  the same shape through the production `resolve_runtime` path: the root exists
  and points at the printed output, apply releases it, no durable record moves,
  and the next ordinary authoritative operation re-realizes to the same output
  and roots it again. That one drives a scripted Nix, so what it measures is
  GIWRI's own behaviour; what Nix does under the same discipline is the host
  measurement above it.
