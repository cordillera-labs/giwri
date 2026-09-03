# Plan: Operator-invoked reclamation of provider cache residency

**Date:** 2026-09-02
**Status:** In Progress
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

**OCI (per materialized root).** `roots/<flattened M>` is held while any recorded realization whose `RealizationFacts::class()` is the OCI class and whose identity flattens to M is fresh or possibly live (identity is compared flattened; the dirname is never un-flattened); eligible when all holders are. Release leaves `blobs/` untouched.

### 1.3 Locking and the sweep

redb offers no read-only open, so **both** forms take the exclusive registry handle (Phase 2 records the busy-registry behaviour: a stable error code, a message naming the holder class, no retry loop; neither form creates `.giwri` in an uninitialized project — presence is checked first). `plan` computes and prints; it must NOT construct the blob cache through its opening sweep (the destructive `.partial.` residue pass) — enumeration reads the directory through the new API without side effects. `apply` recomputes eligibility entirely under the handle (any prior plan output is advisory), then — still under the handle — **renames** each releasable entry to an engine-private `releasing.<pid>.<seq>` name (O(1) per entry), drops the handle, and deletes outside it, so multi-GB deletions never sit under a project-wide lock. Removal failures (`EACCES`, `EBUSY`) leave convergent state: the next apply re-encounters and retries; partial release of an output's link group frees nothing until complete, and the report says so per group. Each sweep is fenced to its own subdirectory; double-apply is idempotent.

### 1.4 What release does

- **Nix:** all links for the releasable output go; the host's GC reclaims bytes on its own schedule (no JSON field claims bytes "freed" — the verb releases holds). The next Waking re-realizes from the authored reference via the ordinary production path.
- **OCI:** `roots/<M>` goes; the next Waking re-materializes from cached blobs or re-pulls from the authored reference; a registry that no longer serves M refuses truthfully.

### 1.5 API shape (all in `giwri-exec` as new public surface; the CLI is a thin caller)

Every name the sweep needs is currently crate-private, so Phase 5 adds deliberate public API rather than letting the CLI re-spell cache layout: the enumeration/eligibility/release functions; `Waking::authorized_at()` and `RuntimeResolution::authorized_at()`; a **tolerant per-operation enumeration** beside `provider_operations` that yields per-operation states (all claimant results, unauthorized and undecodable marked as such) instead of failing the scan — the canonical machinery extended, not forked, and the mode M3's wider reclamation will need; the incomplete-Waking primitive exported from `instance_recovery` and used by both callers. Scan cost is O(all history) per invocation — correct at present scale, recorded in `FUTURE_SCALING_CONCERNS.md` beside the rewritten roots entry, along with the invariant that the scan's completeness depends on the per-project cache root sitting beside the one per-project registry (the shared-cache migration must preserve or replace it).

## 2. Implementation checklist

Stop-points in Phases 1–2 return to the owner; they are never ticked past.

### Phase 1 — premise verification (stop-points)
- [ ] Confirm on the stack tip: resolution durable before realization; Waking durable before payload start; the root filename is the resolution id; `readlink` yields O for healthy, failed-after-build, and dangling links alike.
- [ ] Confirm identity queryability for both providers via `RealizationFacts` (class + identity), and the flattening relation for OCI.
- [ ] Confirm a CLI verb can take the exclusive handle via the existing open path without disturbing recovery semantics, and what a busy registry looks like to it.

### Phase 2 — design settlement
- [ ] CLI grammar (`reclaim runtime-cache plan|apply`, `--idle-days` default 7 / `0` refused, global `--project`/`--json`), stable error codes incl. busy-registry and uninitialized-project, `MachineEnvelope` payloads, Reliquarian voice per `docs/lore.md`.
- [ ] The durable-annotation question against `docs/payload-release-and-cremation-semantics.md` (state the cache-vs-record `Reclaim` distinction in that document, or stop).

### Phase 3 — tests first (red), Nix
- [ ] Output pinned by several links held while any is fresh/possibly live; releasable when all eligible; apply removes the group together; durable results untouched; next Waking re-realizes and re-roots via the production path.
- [ ] Rival results for one operation: union semantics — either rival's fresh Waking holds the link; with all rivals' evidence idle it releases. Unauthorized-result Wakings hold but never age toward release.
- [ ] Waking-without-result ⇒ `held: possibly live` regardless of age; the resolve→admit window protected by the resolution's fresh timestamp (its own test); zero-Waking resolutions age by their own timestamp; dangling links release once idle; readlink/record disagreement, non-symlink entries, undecodable evidence, absurd timestamps, recordless links ⇒ held and reported.
- [ ] Apply recomputes under the exclusive handle (a Waking admitted between plan and apply keeps its content); rename-then-delete leaves convergent state under an injected removal failure; double-apply idempotent; sweep fenced to `nix-held-roots/`; `--idle-days 0` refused; two GraphInstances in one project pinning one output are both seen.

### Phase 4 — tests first (red), OCI
- [ ] `roots/<M>` shared by several results held while any holder is fresh/possibly live; eligible when all are; `blobs/` untouched; re-materialization and the blobs-absent re-pull work after release; registry-gone refuses truthfully; class-gate keeps Nix identities out of the comparison.
- [ ] `.partial.` entries live via the reused residue predicate; plan form performs no destructive open sweep (test observes residue untouched); reconstruction-class annotation for both spellings; sweep fenced to `roots/`.

### Phase 5 — implementation
- [ ] The public `giwri-exec` API of §1.5, the two sweeps, the verb, envelopes and error codes — to green, exactly as the tests state.

### Phase 6 — documentation and bookkeeping
- [ ] Rewrite `FUTURE_SCALING_CONCERNS.md`'s roots entry per §1.1 (attributed), adding the scan-cost note and the per-project-cache-root completeness invariant.
- [ ] Retention §7.3 revised (idle + structural safety supersedes reference-held for class `cache`, by owner decision); the cache-vs-record `Reclaim` distinction added to `docs/payload-release-and-cremation-semantics.md`; `docs/runtime-environment-and-secret-semantics.md` §3.1 and §4.1/§4.2 updated (the "never released in V1" sentences and the local-reuse law); `docs/oci-runtime-cache-integrity.md` reconciled.
- [ ] Code prose updated where it states "never released": `hermetic_store_resolution.rs`'s module header and `NixRuntimeProvider`'s doc.
- [ ] `DEFERRED.md`: roots entry narrowed to record retention; OCI cache entry updated; new entries for blob reclamation (needs durable layer digests) and orphan residue — naming the *producible* multi-output leak (`--out-link` writes `<root>-<outputname>` siblings before `sole_output` refuses; they never parse as record ids and are held forever until residue handling exists).
- [ ] Operator docs incl. per-host threshold guidance.

### Phase 7 — validation
- [ ] `bash scripts/dylint.sh`; `bash scripts/check.sh` (architecture checks, duplication ≤ baseline+0.05, fmt, pedantic clippy `-D warnings`, full workspace tests, coverage 100% line/function, ≥99% region). Fix all failures.
- [ ] Nix half on the Nix host against a **disposable store** (never a host GC): several Wakings pinning one output, apply, `--gc --print-roots` shows the links gone, collect the disposable store, next Waking re-realizes to the identical output path. Record the measurement here.
- [ ] OCI half against the hermetic fixture registry: release, re-materialize, blobs-absent re-pull, registry-gone refusal. Record it here.
