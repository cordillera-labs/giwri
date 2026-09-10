# Plan: a project has a durable identity, carried by the provenance envelope

**Date:** 2026-09-09
**Status:** Not Started
**Scope:** GIWRI has no project identity. Nothing in the identity vocabulary names a project, and the one signal that could have served — the project root path — is deliberately erased before a record is written. That is right for portability and wrong for provenance: an observation cannot be attributed to the project it was made for, so one project's history cannot be scoped out of a store several projects share, and one project's history cannot be amalgamated across the machines it ran on. This plan mints a `ProjectId` and carries it as a **required** member of `AuthorityContext`, the provenance envelope every authority-bearing observation already carries through one canonicalization. It is a breaking change with no migration path, by owner decision on 2026-09-09: there is no run data worth preserving yet, the few existing projects are updated in place, and records written before it are refused by the schema check that already exists rather than read as unattributed. It fixes the two laws that are expensive to revisit — a copy preserves identity while a fork is an explicit act, and attribution is not authorization — and it states plainly which observations this reaches and which it does not.
**Consumes:** `crates/giwri-domain/src/principal.rs` (`AuthorityContext`); `crates/giwri-definition/src/authority_envelope.rs` (`authority_envelope`, the one canonicalization); `crates/giwri-history/src/record_body.rs` (`BodyWriter::authority`, `read_authority`); `docs/persistence-schema-freeze-requirements.md` §3 and §5; `docs/principal-and-invocation-provenance.md`; `docs/history-identity-vocabulary.md`; `docs/execution-identity-and-environment.md`; `docs/definition-revision-store.md`; `crates/giwri-engine/src/capture.rs` `PROJECT_ROOT_TOKEN`.
**Unblocks:** shared-Grimoire residency — a store several projects reach, which cannot be designed until observations in it can be told apart; retrospective analysis across projects; scoped access to one project's history.
**Does not implement:** the shared Grimoire store, its resolution order, or any residency mechanism; access control or enforcement of any scoping; a fork command; attribution on the execution record families, which carry no provenance envelope today and are not given one here; any change to `ExecutorInstanceId` or the machine-identity work; any change to `PROJECT_ROOT_TOKEN`.

## Why the envelope, and why not a record member

The provenance envelope already exists, is already shared, and already carries the *other* half of this question. `AuthorityContext` is `timestamp`, `principal`, `invocation`, an optional `executor` and an optional `message` — so *where* an observation happened is already an optional member of this shape, and *what project it was for* is its natural neighbour. `docs/persistence-schema-freeze-requirements.md` §3 reserved the space in advance: the actor/origin dimension must be "capable of representing … experiment/cohort ownership/labels", carried by "the common `AuthorityContext` shape".

There is exactly one canonicalization of it — `giwri_definition::authority_envelope`, which `crates/giwri-history/src/record_body.rs:339` calls "the one canonicalization of this envelope in the workspace … two hand-written encoders of one provenance could disagree". One change reaches every family that carries it.

An earlier version of this plan attached attribution to the `GraphInstance` record instead. That was wrong three ways, and the corrections are the reason this version exists: there is no `GraphInstance` record body to widen; nothing durably carries a `GraphInstanceId` in production, `InvocationCause::Workflow` being the only carrier and never constructed; and the six history families, which are precisely what shared-Grimoire residency is about, could never have reached a GraphInstance at all.

## What is established, and how

Measured against `c690984`. Anything not here is a question for the work rather than a premise of it.

| Claim | Evidence |
|---|---|
| No project identity exists anywhere | `crates/giwri-domain/src/lib.rs:27-32`; independently re-attacked across every crate and document in review round 1 and not falsified |
| The project root is deliberately erased from records | `crates/giwri-engine/src/capture.rs:486` — `PROJECT_ROOT_TOKEN = "<project_root>"` |
| The envelope already carries an optional machine axis | `crates/giwri-domain/src/principal.rs:392-400` — `executor: Option<ExecutorInstanceId>` and `message: Option<OperationMessage>` |
| An absent optional member is **not emitted** | `crates/giwri-definition/src/authority_envelope.rs:275-287` — `if let Some(executor) = … { members.push(…) }`, the same for `message` |
| There is one canonicalization of the envelope | `crates/giwri-history/src/record_body.rs:339`, and `read_authority` at `:813` delegating to `read_authority_envelope` |
| Nine families carry the envelope | six history families (`grimoire`, `bloodline`, `ritual_revision`, `tether`, `derivation`, `advance`) and three engine families (`capture`, `publish`, `boundary_failure`) |
| The execution families carry **no** envelope | `grep -c AuthorityContext crates/giwri-engine/src/exec_records.rs` → `0` |
| Additive *in shape* is not the same as needing no bump | `crates/giwri-engine/src/exec_records.rs:415` — "Both are additive in *shape* and still a version bump, because the decoder claims them: a body written before them is refused rather than read as a Waking that happened to declare `never`" |
| `giwri.toml` refuses unknown keys, and `[project] id` is a pinned refusal today | verified in review round 1 against `crates/giwri-definition/src/project.rs` |
| `giwri_schema` is `0.3.1` | `crates/giwri-definition/src/project.rs:384` |
| Identity must survive copy and merge | `docs/execution-identity-and-environment.md:339` |
| Location-derived identity is already refused for the executor | `docs/execution-identity-and-environment.md:183` |
| A duplicated `ProjectId` across replicas is **not** an integrity failure | `docs/causal-history-and-convergence-semantics.md:400` scopes same-identity/different-body to record identity; verified in review round 1 |
| Nothing else a copy duplicates is supposed to be unique | `ExecutorInstanceId` is generated per invocation and never persisted; verified in review round 1 |
| The fork pattern exists one level up | `docs/history-identity-vocabulary.md:129` — a forked Grimoire receives a new `GrimoireId` plus a separate provenance fact naming what it derived from |

## Why a breaking change is the right shape here

The owner settled this on 2026-09-09: no migration path, existing projects updated in place, old records left to expire. That is available because nothing durable depends on them yet, and taking it makes the design **simpler than the optional-member version it replaces**.

An optional member would have existed for one reason: to let bodies written before the change decode as "not attributed". But there is no legitimate unattributed case going forward. Every command resolves a project before doing anything — `crates/giwri-cli/src/execute.rs` holds the anchor once and every stage receives it — so an observation with no project is not a state the system can reach, only a state old bytes are in. Encoding that as an `Option` would carry a permanent "some records are unattributable" branch through every consumer, forever, to describe data that is about to be discarded.

A required member says the true thing instead: **every authority-bearing observation names the project it was made for.** That is the guarantee the whole plan exists to provide, and an optional member never provides it.

The refusal machinery already exists and needs no invention. Each record body carries a `schema` integer — written at `crates/giwri-history/src/record_body.rs:300`, read and checked at `:442`, with `:1076` pinning that "a future layout is not this one". Bumping a family's schema is exactly how this repository has made a breaking body change before: `WAKING_RECORD_SCHEMA` advanced 4 → 5 when the ceilings absorption was non-additive, and pre-bump bodies are refused rather than migrated.

So the cost is enumerable, and smaller than a per-family sweep. There is one
workspace-wide `CANONICAL_RECORD_SCHEMA`, written through a single site —
`crates/giwri-engine/src/record_encoding.rs:65` — reached by `body()` for every
family that has not diverged, and `crates/giwri-history/src/record_body.rs:28`
states the same law for the history side: "Every body carries
`CANONICAL_RECORD_SCHEMA` as its `schema` member." Exactly one family has ever
diverged, through `body_with_schema`: the Waking, at
`crates/giwri-engine/src/exec_records.rs:704`, which carries no authority
envelope and is therefore untouched by this change.

**So the breaking cut is one constant.** Every family carrying the envelope
rides it, and the work is in the fixtures that pin canonical bytes rather than
in hunting per-family numbers.

The consequence to state plainly: bumping a *workspace-wide* constant refuses
every old body, including families whose content did not change. Under the
owner's decision that no existing data matters, that is not a cost — it is one
coherent cut line across the store instead of a ragged edge where some families
refuse and others do not. If that decision is ever revisited, this is the
sentence that has to be revisited with it.

## The decisions this plan settles

**1. One durable `ProjectId`, minted rather than derived.** UUIDv7, per the law every durable identity in `giwri-domain` answers to. Minted by `giwri init`. Derived from nothing — every candidate source is either machine-specific, which is what `PROJECT_ROOT_TOKEN` exists to keep out of history, or changes when the project changes, which identifies a state rather than an entity.

**2. It is declared in `giwri.toml`, in a `[project]` table.** It must travel with the project, because a copy must keep it. It is therefore **a claim** in the same sense the project root is a claim: an assertion by whoever holds the project, honoured because they are entitled to make it. Decision 5 keeps that honest. The `[project]` table already exists and already requires `name`. `id` is refused today only incidentally — `crates/giwri-definition/src/project.rs:1024` uses `id = 1` as its sample of an unknown key in the closed-surface test — so the change includes giving that test a different sample rather than retiring a deliberate reservation. The few projects that exist are edited in place; there is no migration command and none is wanted.

**3. Attribution rides `AuthorityContext` as a required member.** One change to one canonicalization, reaching all nine authority-bearing families including every history family. Nothing is repeated per record family, and no family gains an envelope it does not have. Required rather than optional because there is no reachable state in which an observation has no project, and a member that may be absent cannot carry the guarantee this plan exists to make.

**4. A copy preserves the identity; a fork mints a new one and records derivation.** Intent is not observable at copy time — `cp -r`, a clone, a restored backup and a deliberate fork are indistinguishable to the filesystem — so the default must be chosen, and preserving fails in the recoverable direction: an undeclared fork reads as one project with a confusing history, where a copy that silently minted a new identity fragments analysis irreversibly and announces nothing. A declared fork follows `docs/history-identity-vocabulary.md:129`: new identity, plus a separate provenance fact naming the original.

**5. Attribution is not authorization.** A `ProjectId` in an authored file is editable by whoever holds the project. That is fine for statistics — attribution occasionally wrong degrades an average, and the party editing it is the party whose data it is — and it is not a basis for access control, which may not rest on an assertion by the party requesting access. Enforcement, if ever wanted, belongs to whatever serves a shared store, treating the identity as a label it verifies rather than a credential it trusts.

## What this reaches, and what it does not

It reaches every authority-bearing observation: all six history families, and Capture, Publish and boundary-failure in the engine. A RitualRevision recorded into a Grimoire consumed by three projects will say which of them recorded it, which is the case shared-Grimoire residency turns on.

It does **not** reach the execution families. `Waking`, `WakingResult`, `ActivationResolution`, `ReuseDecision` and `TerminalDisposition` carry no provenance envelope, and this plan does not give them one — that would be a claimed member on versioned families, which is the bump the `Waking` precedent describes, and it is a separate decision with its own cost.

That is defensible rather than merely convenient, and the reason belongs in the vocabulary document: **the project is attributed where authority is exercised, and everything downstream is caused by that.** An operator ran `giwri` against this project; the admission Capture records that exercise of authority and names the project. A Waking is not an authority-bearing observation, it is a consequence of one. Repeating the fact on every consequence is what an immutable causal fact graph exists to avoid.

The cost is that recovering a run's project is a **join** rather than a member read, and Q1 is whether that join is always available.

## Open questions for the owner

**Q1 — is a run always reachable to an attributed observation?** _(narrowed: every command resolves a project before acting, so the question is only about the join, never about whether a project existed.)_ Every GraphInstance admission performs exactly one project Capture, which is authority-bearing and would carry the attribution. Whether every execution record can be joined back to it durably is not established: `project.capture` is a dataflow slot, not a record edge, and `InvocationCause::Workflow` names a graph instance but is never constructed in production. *Recommendation: establish this in phase 1 before anything is written. If the join is unavailable for some runs, the honest answers are to say so as a stated limitation or to construct `InvocationCause::Workflow` where it belongs — not to widen the execution families by reflex.*

**Q2 — the `giwri.toml` change is larger than a key.** The surface is closed, acceptance is equality rather than compatibility, `[project] id` is a pinned refusal, and the sibling capture-allowlist plan measured this same bump as "hundreds of fixtures plus the four examples". *Recommendation: land after that plan's `0.4.0` and ride it, rather than paying the fixture cost twice. If this must go first, it takes `0.3.2` and pays it.*

**Q3 — where does the type live?** `PrincipalId` and the identity vocabulary are in `giwri-domain::identity`, and `giwri-domain` parses its own identities rather than delegating. *Recommendation: type and parsing in `giwri-domain::identity` beside `PrincipalId`; only the `giwri.toml` binding in `giwri-definition`.*

**Q4 — does anything digest the envelope in a way an added member would disturb?** The envelope is canonicalized and digested; a record written with an attribution has different bytes than the same record without one. That is correct for new records and irrelevant for old ones, but whether any *equivalence* — a reuse key, a correspondence check — compares envelopes across records is not established. *Recommendation: establish before phase 3. This is the question whose wrong answer is most expensive.*

## Implementation checklist

### 1. Establish what is not yet known, and write the laws as failing tests

- [ ] Answer Q1 by measurement: trace whether an arbitrary execution record can be joined to its GraphInstance's admission Capture durably, and record the answer with evidence. Nothing else in this plan proceeds on an assumption about it.
- [ ] Answer Q4 by measurement: enumerate every digest and equivalence that includes an authority envelope, and record whether an added optional member disturbs any of them.
- [ ] Assert that a body written at the previous schema is **refused**, per family, rather than read as unattributed — the breaking property, witnessed rather than assumed, with a refusal that names the schema it found.
- [ ] Confirm the schema cut is the single `CANONICAL_RECORD_SCHEMA` and that no family carrying the envelope has diverged through `body_with_schema` — the Waking is the only divergence today and carries no envelope, but that is a fact to re-measure at execution rather than inherit from this plan.
- [ ] **The copy law:** a project directory copied byte for byte yields the same `ProjectId`, and observations recorded from each copy attribute to the same project.
- [ ] **The fork law:** a declared fork mints a new `ProjectId` and records a derivation fact naming the original; the original's records are unchanged.
- [ ] **The attribution-is-not-authorization law:** a witness that no admission or access decision consults the attribution. It fails the moment something starts to.
- [ ] Attribution survives an identity-compatible history join between two replicas of one project.

### 2. The identity

- [ ] `ProjectId` in `giwri-domain::identity` (Q3), UUIDv7, canonical `project:<uuid>` spelling, sharing the check every durable identity uses.
- [ ] The `[project] id` key in `giwri.toml`, retiring the pinned refusal and its test, refusing a malformed value with a located error rather than defaulting.
- [ ] `giwri init` mints one and writes it. Already-initialized projects are edited by hand, by owner decision — no migration command, and the plan does not build one.
- [ ] The `giwri_schema` consequence, per Q2.

### 3. Attribution on the envelope

- [ ] `project: ProjectId` on `AuthorityContext`, required, taken by `AuthorityContext::new` alongside the timestamp, principal and invocation it already takes — so a context cannot be constructed without one and no call site can forget.
- [ ] Emit it unconditionally in `authority_envelope` and read it as required.
- [ ] Bump `CANONICAL_RECORD_SCHEMA` once, and update every fixture that pins canonical bytes.
- [ ] State the change in `docs/persistence-schema-freeze-requirements.md` as a non-additive one with its version bumps and its reason, the way the ceilings absorption is recorded — that document records each such change, and an unexplained one is what it exists to prevent.

### 4. Say what it means

- [ ] `docs/history-identity-vocabulary.md`: a `ProjectId` row in the identity summary at `:172`, and the question it answers beside the others.
- [ ] The copy and fork laws, beside the cross-Grimoire fork pattern at `:129` they follow.
- [ ] The attribution-is-not-authorization law, as a law.
- [ ] What attribution reaches and what it does not, and why authority-bearing observations are the right carrier.
- [ ] `docs/decentralized-project-state.md`: how attribution behaves under convergence.
- [ ] A `DEFERRED.md` entry for shared-Grimoire residency and resolution, now statable precisely.

### 5. Validation

- [ ] `cargo fmt --all --check`, `scripts/rules-check.sh`.
- [ ] `scripts/check.sh`, which includes the coverage gate at `check.sh:33`; do not run `scripts/coverage.sh` again afterwards.
- [ ] `scripts/portable-check.sh` and `scripts/dylint.sh`, neither of which `check.sh` runs.
- [ ] `cargo clean` in the worktree before reporting completion.

## Risks

**Q4 is the expensive one.** If some equivalence compares authority envelopes across records, an added member changes what compares equal, and that is a correctness change wearing the costume of a schema addition. Phase 1 settles it before phase 3 exists.

**The copy law cannot be recovered from.** Everything else here is revisable; a copy that silently mints a new identity produces fragmented history no later change can reassemble.

**A claim in an editable file will be mistaken for a guarantee.** The test can only witness that nothing consults it today; the durable mitigation is the documented law.

**The breaking change is cheap only while it is true that no data matters.** That is true on 2026-09-09 and stops being true silently. If this plan waits, the premise must be re-established rather than inherited — it is the one assumption here with an expiry date and no alarm attached to it.

**The `giwri.toml` surface is closed and its acceptance is equality.** Q2's cost is measured, not estimated, and it is the reason to sequence rather than race.
