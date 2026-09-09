# Plan: a project has a durable identity, and observations say which project they were for

**Date:** 2026-09-09
**Status:** Not Started
**Scope:** GIWRI has no project identity. Nothing in the identity vocabulary names a project, and the one place a project's identity could reach durable history — the project root path — is deliberately erased before a record is written. That is correct for portability and wrong for provenance: a run cannot be attributed to the project it was run for, so history from several projects cannot be scoped to one, and history from one project cannot be amalgamated across the machines it ran on. This plan mints a `ProjectId`, states where it lives and what it means, attaches attribution to the GraphInstance and to standalone boundary observations, and fixes the two laws that are hard to change later: a copy preserves identity while a fork is an explicit act, and attribution is not authorization.
**Consumes:** `docs/history-identity-vocabulary.md` (the identity summary and its cross-Grimoire fork pattern); `docs/persistence-schema-freeze-requirements.md` §3, §5 and the additive-widening precedent; `docs/execution-identity-and-environment.md` (executor identity, and the copy/merge invariance law); `docs/decentralized-project-state.md`; `docs/definition-revision-store.md` (the Grimoire binding a project already declares); `docs/principal-and-invocation-provenance.md`; `crates/giwri-engine/src/capture.rs` `PROJECT_ROOT_TOKEN`.
**Unblocks:** shared-Grimoire residency — a store several projects reach, which cannot be designed until runs in it can be told apart; retrospective analysis across projects, which is the EAGE thesis's own instrument; scoped access to one project's history; and reclamation phrased as "everything this project accounted for" rather than only as reference counting.
**Does not implement:** the shared Grimoire store itself, its resolution order, or any residency mechanism; access control or any enforcement of scoping; a fork command; a project-state schema change; any change to `ExecutorInstanceId` or the pseudonymous machine-identity work; any change to what `PROJECT_ROOT_TOKEN` does.

## Why now rather than later

Freeze has not happened. `docs/persistence-schema-freeze-requirements.md` records changes permissible "only because this work precedes freeze", and additive widening of a record body is an established, governed operation there rather than a novelty. After freeze this becomes a migration; before it, it is a member.

The irreversibility is the argument. Once a shared store holds runs from several projects with nothing distinguishing them, they cannot be separated afterwards — no later identity can reconstruct which project an existing record was for. Every other question here can be revisited; that one cannot.

## What is established, and how

Measured against `c690984`. Anything not listed is a question for the work rather than a premise of it.

| Claim | Evidence |
|---|---|
| No project identity exists | `crates/giwri-domain/src/lib.rs:27-32` exports the whole identity vocabulary — `ExpansionSiteId`, `GraphDefinitionId`, `PrincipalId`, `StorageObjectId`, and fourteen observation ids. None names a project |
| The closest concept is a branch, not a project | `docs/history-identity-vocabulary.md:172` — Chronicle is "named maintained ProjectState history"; one project may maintain several. Chronicle and Quill are the only rows in that table with no ID type named |
| The project root is deliberately erased from records | `crates/giwri-engine/src/capture.rs:486` — `PROJECT_ROOT_TOKEN = "<project_root>"`, the token an absolute root is replaced by before it reaches history |
| A project already declares which Grimoire it consumes, by identity | `docs/definition-revision-store.md:66` — "A Grimoire is a portable historical entity. It floats across projects: a project consumes one and never owns its identity", bound in `giwri.toml` as `grimoire = "grimoire:…"` |
| Identity must survive copy and merge | `docs/execution-identity-and-environment.md:339` — graph-instance and observation identities must be unchanged when project histories are copied or merged |
| Location-derived identity is already refused for the executor | `docs/execution-identity-and-environment.md:183` — executor identity is machine-local and referenced by project observations, because a copied project would otherwise make two machines appear to be one executor |
| Residency may not contaminate identity | `docs/persistence-schema-freeze-requirements.md` §5 — physical placement, residency policy and observed placement are distinct from logical content identity |
| Additive widening is governed, not forbidden | Same document, the 2026-09-05 and 2026-09-06 entries: `Waking` widened additively with `policy` and `key`; a non-additive absorption advanced `WAKING_RECORD_SCHEMA` 4 → 5 and refuses pre-bump bodies rather than migrating them |
| The fork pattern already exists one level up | `docs/history-identity-vocabulary.md:111` — a forked Grimoire "receives a new `GrimoireId`" and "a separate authoritative provenance/correspondence fact records that Grimoire B … was forked or derived from Grimoire A" |
| Every durable identity is UUIDv7 | `crates/giwri-domain/src/observation.rs:33`, the canonical check shared by every durable identity in the crate |

## The decisions this plan settles

**1. A project has one durable `ProjectId`, and it is minted rather than derived.**
UUIDv7, per the law every other durable identity answers to. Minted by `giwri init`. Derived from nothing — not the path, not the host, not the content — because every candidate source is either machine-specific (and `PROJECT_ROOT_TOKEN` exists to keep such things out of history) or changes when the project changes (and an identity that moves when its subject is edited identifies a state, not an entity).

**2. It lives in `giwri.toml`, beside the Grimoire binding.**
It has to travel with the project, because a copy must keep it. `giwri.toml` is the project's own authored surface and is already where the project says which history it consumes. This makes the identity **a claim** in the same sense the project root is a claim: an assertion by whoever holds the project, honoured because they are the ones entitled to make it. Decision 5 is what keeps that honest.

**3. Attribution attaches at the GraphInstance, not to every record family.**
A GraphInstance is the root of a run and already pins the exact project state that run used. One additive member there attributes the entire tree beneath it by reference, rather than widening fourteen families with the same fact. The exception is an observation with no GraphInstance above it — standalone Capture exists outside Ritual execution — which carries its own attribution for the same reason the `StdioFragment` family carries its own `RecordId`: a fact that belongs to no group cannot borrow one.

**4. A copy preserves the identity; a fork is an explicit act that mints a new one and records derivation.**
Intent is not observable at copy time: `cp -r`, a clone, a restored backup and a deliberate fork are indistinguishable to the filesystem. So the default must be chosen, and preserving is the safe direction — an undeclared fork appears as one project with a confusing history, which is legible and recoverable, where a copy that silently minted a new identity fragments analysis irreversibly and nothing announces it. When a fork is declared, it follows the pattern `docs/history-identity-vocabulary.md:111` already sets for Grimoires: new identity, plus a separate provenance fact naming what it was derived from. Keeping the original *and* minting a new one is one operation, not a choice between two.

**5. Attribution is not authorization, and the boundary is stated so it cannot be assumed away.**
A `ProjectId` in `giwri.toml` is editable by whoever holds the project. For statistics and analysis that is fine — attribution that is occasionally wrong degrades an average, and the party editing it is the party whose data it is. For scoped access it is not: an authorization decision may not rest on an assertion made by the party requesting access. Enforcement, if it is ever wanted, belongs to whatever serves a shared store, treating the identity as a label it verifies rather than a credential it trusts. This is written into the vocabulary document because the failure mode is a later reader seeing "runs are attributed to projects" and building a security boundary on a filter.

## Non-goals, stated because they are adjacent and tempting

The shared Grimoire store is **not** built here. This plan makes it designable and deliberately stops there — §5 of the freeze document already forbids residency from contaminating identity, and the way to honour that is for the identity to land first and know nothing about where anything is stored.

No enforcement, no fork command, no change to the machine-identity work, and no change to `PROJECT_ROOT_TOKEN`. Path erasure stays exactly as it is: the identity is what replaces the path as a provenance signal, so removing the erasure would defeat the reason the identity is minted.

## Open questions for the owner

**Q1 — what attributes an operation run outside a project?** Standalone Capture exists with no Ritual execution around it; whether it also exists with no `giwri.toml` around it decides whether attribution is `Option<ProjectId>` or mandatory. *Recommendation: establish this from the CLI's project resolution before phase 2, and prefer an absent attribution to a synthetic one — a record that says "no project" is true, and a record naming a minted placeholder is not.*

**Q2 — does this ride the capture-allowlist plan's `giwri_schema` bump or take its own?**
`agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` moves `giwri.toml` to `0.4.0` with a deliberate breaking change; today's tree is `0.3.1`. Adding a key is additive and would ordinarily be `0.3.2`. *Recommendation: coordinate rather than race — if the allowlist plan lands first, this rides `0.4.0` and needs no bump of its own; if this lands first, it takes `0.3.2` and the allowlist plan's `0.4.0` absorbs it. Whichever executes second reads this line.*

**Q3 — where does the type live?**
`GrimoireId` and the history identities live in `giwri-history`; `PrincipalId` and the pure identity vocabulary live in `giwri-domain::identity`. A `ProjectId` is vocabulary rather than history. *Recommendation: the type in `giwri-domain::identity` beside `PrincipalId`, its parsing and its `giwri.toml` binding in `giwri-definition` beside `ProjectConfig` — the same split `LogicalPath` already has.*

## Implementation checklist

### 1. The tests that state the laws, written first

- [ ] A `ProjectId` round-trips its canonical `project:<uuid>` spelling, refuses a non-UUIDv7, and two generated identities are always distinct. Mirrors the existing observation-id suite.
- [ ] A project parsed from a `giwri.toml` without the key is refused, or reports absence, per Q1's answer — one test per branch of that answer, written once Q1 is settled.
- [ ] **The copy law:** a project directory copied byte for byte yields the same `ProjectId`, and a GraphInstance recorded from each copy attributes to the same project. This is the law most easily broken by a later convenience and the one with no recovery.
- [ ] **The fork law:** a declared fork mints a new `ProjectId` and records a derivation fact naming the original; the original's records are unchanged and still attribute to it.
- [ ] **The attribution-is-not-authorization law:** a test that a record's attribution is a stated member and not consulted by any admission or access decision. If nothing today can consult it, the test is a witness that nothing does, and it fails the moment something starts.
- [ ] A GraphInstance body written before the widening decodes without migration — the additive property, asserted rather than assumed.
- [ ] Attribution survives an identity-compatible history join: two replicas of one project's history merge without duplicating or reconciling the attribution.

### 2. The identity

- [ ] `ProjectId` in `giwri-domain::identity` (Q3), UUIDv7, with the canonical check every durable identity shares.
- [ ] The `giwri.toml` key, parsed in `giwri-definition` beside the existing Grimoire binding, refusing a malformed value with a located error rather than defaulting.
- [ ] `giwri init` mints one and writes it. `ritual track` reports rather than writes, per that command's existing law; `init` is the one place that authors this file.
- [ ] The `giwri_schema` consequence, per Q2.

### 3. Attribution on the record

- [ ] Widen the GraphInstance body additively with the project attribution, and state in `docs/persistence-schema-freeze-requirements.md` that it is additive and why — the document records each widening with its reason, and an unexplained member is the thing it exists to prevent.
- [ ] Attribute standalone boundary observations that have no GraphInstance above them.
- [ ] Confirm no other family needs it, by reference: every record beneath a GraphInstance reaches it, and a record that cannot is either standalone or a defect.

### 4. Say what it means

- [ ] `docs/history-identity-vocabulary.md`: a `ProjectId` row in the identity summary, and the question it answers — *which project was this for?* — beside the others.
- [ ] The copy and fork laws, in the same document, beside the cross-Grimoire fork pattern they follow.
- [ ] The attribution-is-not-authorization law, stated as a law rather than as a note.
- [ ] `docs/decentralized-project-state.md`: how attribution behaves under convergence, since project state is copyable and mergeable by design.
- [ ] A `DEFERRED.md` entry for shared-Grimoire residency and resolution, now that its prerequisite exists and it can be stated precisely rather than vaguely.

### 5. Validation

- [ ] `cargo fmt --all --check`, `scripts/rules-check.sh`.
- [ ] `scripts/check.sh` — which includes the coverage gate at `check.sh:33`; do not run `scripts/coverage.sh` again afterwards.
- [ ] `scripts/portable-check.sh` and `scripts/dylint.sh`, neither of which `check.sh` runs.
- [ ] `cargo clean` in the worktree before reporting completion.

## Risks

**The copy law is the one that cannot be recovered from.** Everything else here is revisable; a copy that silently mints a new identity produces fragmented history that no later change can reassemble, because the records do not retain what they would need. Phase 1 writes that test before anything exists to pass it.

**A claim in an editable file will be mistaken for a guarantee.** Decision 5 anticipates this and phase 1 gives it a test, but the durable mitigation is the documented law rather than the test — the test can only witness that nothing consults it *today*.

**Widening a record family is exactly where a freeze document earns its keep.** The widening here is additive and the precedent is established, but "additive" is a claim about a decoder, not a wish: phase 1 asserts a pre-widening body still decodes, rather than reasoning that it must.
