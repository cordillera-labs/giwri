# Plan: pinned execution resource policy — layer 2 of the ceiling model

**Date:** 2026-09-06 (shrunk 2026-09-06 after its first review: the design is blocked on records that do not exist yet, and its residual obligation is one member of a snapshot resume must build anyway)
**Status:** Not Started
**Scope:** Supply `docs/waking-resource-ceiling-semantics.md` §4's layer 2 — the non-secret execution resource policy from which an omitted authored ceiling resolves — as a fact pinned at GraphInstance admission and reconstructed on resume by any executor, so that no executor substitutes its own build constants for an unfinished instance's defaults. This plan holds the design constraints and the sequencing; it does not start until the durable instance-level record family and the resume path it depends on exist. Split out of `agent-plans/2026-09-03-waking-resource-ceiling-plan.md` R2 on 2026-09-06.
**Consumes:** `docs/execution-identity-and-environment.md` — which **already states the law** (`:139`: the graph instance pins the effective non-secret resource policy; a resume on another executor does not adopt that executor's defaults) and already lists resource policy as a run-fingerprint member (`:121`) and as immutable run metadata (`:148-152`); semantics §4, §10, §11 item 3; `docs/causal-history-and-convergence-semantics.md`; `docs/decentralized-project-state.md` (`:244-252`, sibling continuations); `docs/control-execution-semantics.md:587` and `docs/definition-bundling-and-continuation-semantics.md` (resume runs under the pinned instance definition/configuration); the ceilings plan's landed R1 and R4.
**Unblocks:** semantics §11 conformance item 3; operator-visible defaults without a rebuild.
**Does not implement:** the `GraphInstance`/`ExecutionContinuation` record bodies or the resume path (both are prerequisites, not deliverables); the operator hard maximum (§1 law 6 — a separate concern, see §3); any new dimension or authored key; enforcement; per-Waking ceilings on Runtimes; execution-machine admission.

## 1. Why this plan is blocked, and what it is not

The first review (2026-09-06) verified two facts the original draft got wrong:

- **There is nothing to pin to.** `RecordKind::GraphInstance` and `RecordKind::ExecutionContinuation` are reserved families with no body, encoder, or writer (`crates/giwri-domain/src/record.rs:79`, `:317`); `principal.rs:289` says a `GraphInstanceId` is something "nothing in the engine ever generates". A `Waking` body carries only `continuation`, so no path leads from a Waking to an instance-level fact. "One more member on an existing admission record" is not an available move; the real work is minting the first instance-level record family, which is a persistence milestone with its own freeze questions and its own review line.
- **The only consumer is resume, which does not exist.** No resume command; `awaken_command.rs:1774` mints a fresh continuation per invocation and records none. The plan's first test — a byte-identical round-trip through a second executor — is not writable under red-green TDD.

Meanwhile the threat the draft addressed is already closed for every *historical* Waking: each effective value is on `EnvelopeSummary` and digested into the reuse key, so a later binary's constants can neither re-explain history nor let two contracts substitute (semantics §4's `[Stated 2026-09-05]` paragraph says so). The one residual case is a **resume of an unfinished instance by a binary whose constants differ**, and resume must already reconstruct "the pinned GraphInstance definition/configuration" (`control-execution-semantics.md:587`). Resolved defaults are configuration; they belong in that snapshot. So the minimum that discharges §11 item 3 is:

> **The pinned-configuration snapshot resume reconstructs carries the resolved resource defaults.** One member on a record resume needs anyway — not a policy file, not a per-instance pin ceremony, not a new family minted for this feature.

That is the same reasoning that split this plan out of R2, applied once more: do not make a persistence design the prerequisite for content that does not need it, and do not let a defaults feature be the forcing function for the repository's most-deferred identity record.

## 2. Design constraints the eventual implementation must honour

Recorded here so the resume/instance-record work inherits them rather than rediscovering them.

1. **Recorded fact, not machine-local configuration.** The pinned policy is read into history at admission and reconstructed from history afterwards. The Capture allowlist plan's machine-local engine configuration (`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:24`, `:74`) is defined as never entering recorded history and is disqualified as its home.
2. **Default origin is provenance, not contract.** An authored value and a policy-defaulted value resolving to the same number produce the same `EffectiveResourceCeilings` and the same reuse key; `why` distinguishes authored / policy-default / effective from retained facts. Today the *authored* value is retained nowhere on an exec record (`ActivationPlan::authored_ceiling` is in-memory only), so the snapshot or the Waking body must retain it before `why` can claim it.
3. **Convergence laws.** Pinned once, at admission, on an instance-level fact — never per continuation, or two sibling continuations of one copied instance (`decentralized-project-state.md:244-252`) could resolve one omitted `timeout` to two different effective ceilings, each legitimately. A resume never re-pins. Two admissions are two instances and two legitimate concurrent facts. The same instance identity carrying two policy bodies is an integrity failure, not concurrency (`causal-history-and-convergence-semantics.md`).
4. **Run fingerprint.** `execution-identity-and-environment.md:121` lists resource policy as a fingerprint member. The implementation must decide whether the pinned value joins the fingerprint — which changes cohorting for every longitudinal comparison — and `:132` permits a later fingerprint revision to add it without rewriting history.
5. **Build constants become the admission-time fallback source only.** With no operator policy present, admission pins the constants *as the policy*; afterwards nothing reads them. The proof is the repository's existing form — a source-scan test (`record.rs:425`'s `include_str!` precedent) or a `scripts/rules-check.sh` rule — plus a behavioural test that `why` answers from a snapshot holding values *different from* the constants. "Renaming the constants in the test binary" is not a technique: they are `pub const`, re-exported (`giwri-engine/src/lib.rs:324`) and imported by `why_execution_command.rs:2217`.
6. **Schema.** A new member on the snapshot record advances that record's schema constant, refusing pre-bump bodies (`docs/persistence-schema-freeze-requirements.md` item 12); `WAKING_RECORD_SCHEMA` is not the constant affected unless the authored value lands on the Waking body.

## 3. The operator hard maximum is not this plan

A host refusing a resolved ceiling above what it permits is §1 law 6, host-scoped where everything above is instance-scoped, and it has an unsolved problem of its own: a per-Waking refusal after the Activation exists terminalizes the Waking, so it enters durable history, and `DetailCode` is a frozen registry paired with `TerminalEvidence::Absent` (`crates/giwri-engine/src/terminal.rs:170-183`, `:207-209`, `:596-618`) — it can record *that* a host refused, never *what* it permitted. Two replicas merged would show a Waking refused for a bound nobody can name. The honest shapes are: a refusal payload carrying the dimension and the host's value, or a pre-record refusal like the allowlist's CLI outcome. Never an instance fact (a laptop and a cluster node legitimately differ, and a local preference "converges nowhere", `decentralized-project-state.md:152-162`). Until then `ByteLimit`'s lack of an upper bound is the residue semantics §11 item 13 names.

## 4. Implementation checklist

### Step 1 — tests first

- [ ] Blocked: the tests below become writable when the instance-level record body and resume exist. Written now as the acceptance shape, not as runnable fixtures:
  - resuming an instance with a second `Executor` reconstructs the same resolved defaults for an omitted `timeout`, an omitted slot `limit`, and the scratch footprint;
  - a snapshot holding values different from the build constants is what `why` answers from; a source-scan or rules-check pins no production read of the constants outside admission;
  - authored and policy-defaulted values resolving to the same number give identical `EffectiveResourceCeilings` encodings and reuse keys and different `why` output;
  - an executor that cannot resolve an instance's snapshot refuses rather than defaulting;
  - the snapshot's encoder has a closed member set.

### Step 2 — read-only spike, when the resume work is scheduled

- [ ] Sketch the minimum durable instance-level fact resume needs and check that the resolved defaults are one member of it; record the answer here and in `docs/execution-identity-and-environment.md` if it touches a cohort statement. This is a half-day reading exercise, not implementation, and it belongs to the resume plan's authors.

### Step 3 — implementation (after Step 2, with the resume slice)

- [ ] Add the resolved defaults to the pinned-configuration snapshot; pin at admission from operator policy if present, else the build constants; advance the affected schema constant.
- [ ] Replace the constant source behind the ceilings plan's resolver seam with the snapshot; pin the constants' absence outside admission.
- [ ] Retain the authored value where `why` can reach it; extend `why waking` and machine JSON with the three layers.
- [ ] Rewrite semantics §4's `[Stated 2026-09-05]` paragraph and discharge §11 item 3.

### Step 4 — validation

- [ ] `scripts/check.sh` in full (architecture checks, formatting, pedantic Clippy with warnings denied, the workspace suite, the coverage gate); fix every failure; `cargo clean` in a disposable worktree.

## 5. Non-goals

- No record family minted for this feature alone; no resume path built here.
- No operator hard maximum (§3).
- No new dimension, authored key, enforcement mechanism, Runtime default, or machine-local default that never enters history.
- No absorption of the provider-acquisition constants (`INVOCATION_CEILING`, `SAID_CEILING`).
