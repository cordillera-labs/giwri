# Plan: a project has a durable identity, carried by the provenance envelope

**Date:** 2026-09-09
**Status:** In Progress
**Scope:** GIWRI has no project identity. Nothing in the identity vocabulary names a project, and the one signal that could have served — the project root path — is deliberately erased before a record is written. That is right for portability and wrong for provenance: an observation cannot be attributed to the project it was made for, so one project's history cannot be scoped out of a store several projects share, and one project's history cannot be amalgamated across the machines it ran on. This plan mints a `ProjectId` and carries it as a **required** member of `AuthorityContext`, the provenance envelope every authority-bearing observation already carries through one canonicalization. It is a breaking change with no migration path, by owner decision on 2026-09-09: there is no data worth preserving yet, the few existing projects are updated in place, the retired-store importer is deleted rather than taught to attribute, and records written before it are refused by the required member's own absence. It fixes the two laws that are expensive to revisit — a copy preserves identity while a fork is an explicit act, and attribution is not authorization — and it states plainly which observations this reaches and which it does not.
**Consumes:** `crates/giwri-domain/src/principal.rs` (`AuthorityContext`); `crates/giwri-definition/src/authority_envelope.rs` (`authority_envelope`, the one canonicalization); `crates/giwri-history/src/record_body.rs` (`BodyWriter::authority`, `read_authority`); `docs/persistence-schema-freeze-requirements.md` §3 and §5; `docs/principal-and-invocation-provenance.md`; `docs/history-identity-vocabulary.md`; `docs/execution-identity-and-environment.md`; `docs/definition-revision-store.md`; `crates/giwri-engine/src/capture.rs` `PROJECT_ROOT_TOKEN`.
**Unblocks:** shared-Grimoire residency — a store several projects reach, which cannot be designed until observations in it can be told apart; retrospective analysis across projects; scoped access to one project's history.
**Deletes:** the one-way M1 importer, whose removal inventory `DEFERRED.md:91-97` already holds: `crates/giwri-lore/src/legacy_import.rs`; the `giwri ritual migrate` subcommand (`crates/giwri-cli/src/cli.rs:519`, `ritual_command.rs:54-55,577,968,1724`); the seven legacy `LoreErrorKind` variants; `giwri-lore/src/lib.rs:42-55`'s importer-shaped crate doc and `pub use`; `LoreStore::admit` (`lore_store.rs:418`), whose only caller outside `giwri-lore` is the importer; the two `clone-accepted: owner-decision` markers at `crates/giwri-history/src/record_body.rs:554,635`, whose open question the deletion answers; the `migrate` rows at `docs/definition-revision-store.md:40,176` and its §"Migrating a pre-M2 project"; the "one-way migration" clause in `CLAUDE.md:43`; and the `DEFERRED.md` entry itself, closed with this plan as its completing reference. Owner decision on 2026-09-09: no M1 data matters, and no importer is wanted today. This is a product statement, not a refactor — the path closes, and anyone still holding an M1 store is out of luck.
**Does not implement:** the shared Grimoire store, its resolution order, or any residency mechanism; access control or enforcement of any scoping; a fork command; attribution on the execution record families, which carry no provenance envelope today and are not given one here; any change to `ExecutorInstanceId` or the machine-identity work; any change to `PROJECT_ROOT_TOKEN`.

## Why the envelope, and why not a record member

The provenance envelope already exists, is already shared, and already carries the *other* half of this question. `AuthorityContext` is `timestamp`, `principal`, `invocation`, an optional `executor` and an optional `message` — so *where* an observation happened is already an optional member of this shape, and *what project it was for* is its natural neighbour. `docs/persistence-schema-freeze-requirements.md` §3 reserved the space in advance: the actor/origin dimension must be "capable of representing … experiment/cohort ownership/labels", carried by "the common `AuthorityContext` shape".

There is exactly one canonicalization of it — `giwri_definition::authority_envelope`, which `crates/giwri-history/src/record_body.rs:339` calls "the one canonicalization of this envelope in the workspace … two hand-written encoders of one provenance could disagree". One change reaches every family that carries it.

An earlier version of this plan attached attribution to the `GraphInstance` record instead. That was wrong three ways, and the corrections are the reason this version exists: there is no `GraphInstance` record body to widen; nothing durably carries a `GraphInstanceId` in production, `InvocationCause::Workflow` being the only carrier and never constructed; and the six history families, which are precisely what shared-Grimoire residency is about, could never have reached a GraphInstance at all.

## What is established, and how

Measured against `c690984`. Anything not here is a question for the work rather than a premise of it.

| Claim | Evidence |
|---|---|
| No project identity exists anywhere | `crates/giwri-domain/src/lib.rs:27-32`, and no other crate or document names one |
| The project root is deliberately erased from records | `crates/giwri-engine/src/capture.rs:486` — `PROJECT_ROOT_TOKEN = "<project_root>"` |
| The envelope already carries an optional machine axis | `crates/giwri-domain/src/principal.rs:392-400` — `executor: Option<ExecutorInstanceId>` and `message: Option<OperationMessage>` |
| An absent optional member is **not emitted** | `crates/giwri-definition/src/authority_envelope.rs:275-287` — `if let Some(executor) = … { members.push(…) }`, the same for `message` |
| There is one canonicalization of the envelope | `crates/giwri-history/src/record_body.rs:339`, and `read_authority` at `:813` delegating to `read_authority_envelope` |
| Nine families carry the envelope | six history families (`grimoire`, `bloodline`, `ritual_revision`, `tether`, `derivation`, `advance`) and three engine families (`capture`, `publish`, `boundary_failure`) |
| The execution families carry **no** envelope | `grep -c AuthorityContext crates/giwri-engine/src/exec_records.rs` → `0`. The Waking carries `executor`, `authorized_at`, `continuation` and `activation` instead |
| Additive *in shape* is not the same as needing no bump | `crates/giwri-engine/src/exec_records.rs:415` — "Both are additive in *shape* and still a version bump, because the decoder claims them: a body written before them is refused rather than read as a Waking that happened to declare `never`" |
| `giwri.toml` refuses unknown keys; `[project] id` is refused incidentally, as a plausible-key sample in an error-catalogue test | `crates/giwri-definition/src/project.rs:1024` |
| `giwri_schema` is `0.3.1`, and the `project` document domain carries its own version in the schema table | `crates/giwri-definition/src/document.rs` |
| Identity must survive copy and merge | `docs/execution-identity-and-environment.md:339` |
| Location-derived identity is already refused for the executor | `docs/execution-identity-and-environment.md:183` |
| A duplicated `ProjectId` across replicas is **not** an integrity failure | `docs/causal-history-and-convergence-semantics.md:400` scopes same-identity/different-body to record identity |
| Nothing else a copy duplicates is supposed to be unique | `ExecutorInstanceId` is generated per invocation and never persisted |
| The fork pattern exists one level up | `docs/history-identity-vocabulary.md:129` — a forked Grimoire receives a new `GrimoireId` plus a separate provenance fact naming what it derived from |

## Why required, and why nothing needs a version bump

The owner settled the premise on 2026-09-09: no data matters, existing projects are edited in place, and no importer is wanted. Two consequences follow, and together they make this smaller than any earlier version of the plan.

**Required is available, because the only project-less construction site is going.** The workspace has five production sites that build an `AuthorityContext`. `crates/giwri-cli/src/provenance.rs:27` is the main CLI path and has a project. `crates/giwri-cli/src/ritual_command.rs:693` has one too — `resolve_project` resolves it and discards only the *held anchor*, returning the path. `crates/giwri-definition/src/authority_envelope.rs:499` is the decoder rather than a construction. `crates/giwri-lore/src/history_probe.rs:32` is test support. The fifth is `legacy_import.rs:545`, which genuinely has none — an imported observation predates the concept, and its own documentation refuses to attribute authorship to whoever ran the migration. Deleting the importer leaves every remaining site with a project available.

That matters beyond convenience. `legacy_import` derives a record identity from its input rather than minting a fresh `UUIDv7`, so two replicas importing one retired store produce bodies that must be byte-identical. A required project member would have made them differ, turning a convergence law into the same-identity/different-body integrity failure `docs/causal-history-and-convergence-semantics.md:400` forbids. It is also the **only** place in the tree where a record identity is a function of its inputs, so deleting it closes that whole class rather than one instance of it. It closes a standing question as well: the two `clone-accepted: owner-decision` markers in `crates/giwri-history/src/record_body.rs` ask whether `giwri-lore`'s legacy decoder may share the live parser's cursor across the crate boundary. With no legacy decoder there is nothing to share, and the markers go with it.

**No version bump is needed, because a required member's absence is already a refusal.** The envelope reader's accessors are required or optional by name — `required_text` and its siblings at `crates/giwri-definition/src/authority_envelope.rs:318` — so a body written before this change fails to decode on the missing member, with no schema constant moving.

That is the whole reason not to reach for `CANONICAL_RECORD_SCHEMA`, and reaching for it would have been a serious mistake. It is not only a record-layout marker: `document_normalization.rs:279`'s `schema_marker()` puts it inside the normalized-definition, normalized-run-metadata, normalized-fault-overlay and elaborated-graph records, which are **content identities**. Bumping it to announce an authority-envelope change would re-identify every `DocumentIdentity` in GIWRI. It also would not even have cut cleanly: the Waking gates on its own `WAKING_RECORD_SCHEMA` and would have survived the bump while `WakingResult` did not, splitting an atomicity group.

So `CANONICAL_RECORD_SCHEMA` stays at 1, no content identity moves, and the refusal comes from the member itself. If a better diagnostic is ever wanted — "this body is layout 1, I read layout 2" rather than "missing member `project`" — the mechanism already exists in `body_with_schema`, and it is a later question rather than this plan's.

## The decisions this plan settles

**1. One durable `ProjectId`, minted rather than derived.** UUIDv7, per the law every durable identity in `giwri-domain` answers to. Minted by `giwri init`. Derived from nothing — every candidate source is either machine-specific, which is what `PROJECT_ROOT_TOKEN` exists to keep out of history, or changes when the project changes, which identifies a state rather than an entity.

**2. It is declared in `giwri.toml`, in a `[project]` table.** It must travel with the project, because a copy must keep it. It is therefore **a claim** in the same sense the project root is a claim: an assertion by whoever holds the project, honoured because they are entitled to make it. Decision 5 keeps that honest. The `[project]` table already exists and already requires `name`. `id` is refused today only incidentally — `crates/giwri-definition/src/project.rs:1024` uses `id = 1` as its sample of an unknown key in the closed-surface test — so the change includes giving that test a different sample rather than retiring a deliberate reservation. The few projects that exist are edited in place; there is no migration command and none is wanted.

**3. Attribution rides `AuthorityContext` as a required member.** One change to one canonicalization, reaching all nine authority-bearing families including every history family. Nothing is repeated per record family, and no family gains an envelope it does not have. Required rather than optional because, once the importer is deleted, every site that constructs one has a project available — and a member that may be absent cannot carry the guarantee this plan exists to make.

**4. A copy preserves the identity; a fork mints a new one and records derivation.** Intent is not observable at copy time — `cp -r`, a clone, a restored backup and a deliberate fork are indistinguishable to the filesystem — so the default must be chosen, and preserving fails in the recoverable direction: an undeclared fork reads as one project with a confusing history, where a copy that silently minted a new identity fragments analysis irreversibly and announces nothing. A declared fork follows `docs/history-identity-vocabulary.md:129`: new identity, plus a separate provenance fact naming the original.

**5. Attribution is not authorization.** A `ProjectId` in an authored file is editable by whoever holds the project. That is fine for statistics — attribution occasionally wrong degrades an average, and the party editing it is the party whose data it is — and it is not a basis for access control, which may not rest on an assertion by the party requesting access. Enforcement, if ever wanted, belongs to whatever serves a shared store, treating the identity as a label it verifies rather than a credential it trusts.

## What this reaches, and what it does not

It reaches every authority-bearing observation: all six history families, and Capture, Publish and boundary-failure in the engine. A RitualRevision recorded into a Grimoire consumed by three projects will say which of them recorded it, which is the case shared-Grimoire residency turns on.

It does **not** reach the execution families. `Waking`, `WakingResult`, `ActivationResolution`, `ReuseDecision` and `TerminalDisposition` carry no provenance envelope, and this plan does not give them one — that would be a claimed member on versioned families, which is the bump the `Waking` precedent describes, and it is a separate decision with its own cost.

That is defensible rather than merely convenient, and the reason belongs in the vocabulary document: **the project is attributed where authority is exercised, and everything downstream is caused by that.** Stated as the intended shape rather than as an established fact — `crates/giwri-engine/src/instance_recovery.rs:843` records that a `direct` cause "belongs to none", so the join is not universal today, and Q1 settles what it actually covers. An operator ran `giwri` against this project; the admission Capture records that exercise of authority and names the project. A Waking is not an authority-bearing observation, it is a consequence of one. Repeating the fact on every consequence is what an immutable causal fact graph exists to avoid.

The cost is that recovering a run's project is a **join** rather than a member read, and Q1 is whether that join is always available.

## Open questions for the owner

**Q1 — is a run always reachable to an attributed observation?** _(narrowed: every site that constructs an authority context has a project once the importer is gone, so the question is only about the join, never about whether a project existed. The earlier form of this narrowing — "every command resolves a project" — is false: `validate`, `inspect` and static `why` do not, and they construct no authority context either, which is why it does not matter.)_ Every GraphInstance admission performs exactly one project Capture, which is authority-bearing and would carry the attribution. Whether every execution record can be joined back to it durably is not established: `project.capture` is a dataflow slot, not a record edge, and `InvocationCause::Workflow` names a graph instance but is never constructed in production. *Recommendation: establish this in phase 1 before anything is written. If the join is unavailable for some runs, the honest answers are to say so as a stated limitation or to construct `InvocationCause::Workflow` where it belongs — not to widen the execution families by reflex.*

**Q1 — answered by measurement on 2026-09-09, against `46c97c8`. The join is not available at all, durably, for any run.** Not "for some runs": for every run. Recorded here as a stated limitation, which is the honest answer the recommendation names. The execution families are not widened and `InvocationCause::Workflow` is not constructed — it could not be, because nothing mints a `GraphInstanceId` at all, so constructing it would be a new run-identity mechanism rather than the small fix the recommendation contemplated.

| Measured | Evidence |
|---|---|
| The admission Capture body names no execution identity | `crates/giwri-engine/src/capture.rs:187-194` (`CaptureRecord` is `observation`, `tree`, `source`, `selection`, `git`, `authority`) and the encoder at `:354-368`, which writes exactly `authority`, `id`, `source`, `tree` and the two optionals. `crates/giwri-engine/src/lib.rs:83-87` says so deliberately: Capture has "no `GraphInstance`, Activation, or Waking anywhere in its signature" |
| There is no GraphInstance record body at all | `RecordKind::GraphInstance` is vocabulary only — `crates/giwri-domain/src/record.rs:78,124,157,299,356-357` — and `crates/giwri-engine/src/capture.rs:1102-1112` asserts the family is *empty* |
| No `GraphInstanceId` is ever minted in production | every `generate()`/`from_uuid` site is a test or fixture: `crates/giwri-domain/src/principal.rs:672,722`, `crates/giwri-definition/src/authority_envelope.rs:540`, `crates/giwri-engine/src/boundary_failure.rs:1030`, `crates/giwri-history/src/history_fixture.rs:73`. `crates/giwri-domain/src/principal.rs:284-289` states it: the boundary cause names the continuation "rather than a `GraphInstanceId` nothing in the engine ever generates" |
| `InvocationCause::Workflow` is constructed in tests and fixtures only | `principal.rs:671,726`, `authority_envelope.rs:539`, `boundary_failure.rs:1029`, `history_fixture.rs:72` — every one inside a test module or the fixture module. Production sites only *match* it, and every match treats it as no association: `instance_recovery.rs:851`, `boundary_failure.rs:503`, `why_execution_command.rs:1546`, `awaken_command.rs:4499` |
| The admission Capture is durably indistinguishable from a hand-typed `giwri capture` | `crates/giwri-cli/src/awaken_command.rs:465-476` records it under `provenance::invocation_authority()`, which is `Direct { interface: Cli }` with no executor (`crates/giwri-cli/src/provenance.rs:41-50`) — byte-for-byte the cause `crates/giwri-cli/src/capture_command.rs:133-139` records. `awaken_command.rs:4570-4576` asserts exactly that ("the admission Capture stays direct") |
| `instance_recovery.rs:839-853` says the association lives only in the cause, and admission belongs to none | "The cause is where the association lives — no second record family names it … A `direct` cause is a standalone or admission Capture and belongs to none." |
| The association exists only in memory | `struct AdmissionCapture` at `crates/giwri-cli/src/awaken_command.rs:436-439`, held as `Engine.admission` (`:558`) and handed out by `produced_value` (`:783-793`). It dies with the process; `project.capture` is a dataflow slot, exactly as the plan said |
| Every run does perform one, so nothing is missing *except* the edge | `awaken_command.rs:1770-1774` admits unconditionally before `traverse(` at `:1796`, and failure is a hard stop (`ExecErrorKind::GraphInstanceAdmission`, `:456-461`) |
| The strongest durable run correlator that exists is the `ExecutionContinuationId` | shared by every boundary-caused record and every `Waking` body (`crates/giwri-engine/src/exec_records.rs:391-392,652,762`), minted in memory at `awaken_command.rs:1779`. No `ExecutionContinuation` record is ever written (`crates/giwri-domain/src/record.rs:300,361`), and the admission Capture is deliberately outside it |

**The stated limitation, then:** a project attribution recorded on an authority-bearing observation reaches every history family and Capture, Publish and boundary-failure. An execution record — a `Waking`, its result, an `ActivationResolution`, a `ReuseDecision`, a `TerminalDisposition` — carries no attribution and cannot be joined to one. Within a run, the `ExecutionContinuationId` gathers the boundary crossings and the Wakings together, and each boundary crossing carries the attribution, so a run *that performed at least one boundary Capture or Publish* is attributable through that correlator. A run that performed none is not attributable at all after the process exits. Making it so is a separate decision with its own cost — a durable run-identity edge, which does not exist today — and this plan deliberately does not take it.

**Q2 — settled by the owner on 2026-09-09: this plan goes first and takes `0.4.0`; the capture-allowlist plan takes `0.5.0`.** The reasoning that led there is kept. The surface is closed, acceptance is equality rather than compatibility, `[project] id` is a pinned refusal, and the sibling capture-allowlist plan measured this same bump as "hundreds of fixtures plus the four examples". A required key is a **breaking** change under the rule at `crates/giwri-definition/src/grammar/documents.rs:19-21` — "a breaking change to the surface the minor while the major is 0, and a backward-compatible addition the patch" — because a `giwri.toml` accepted today is refused afterwards. Four options were weighed: ride the capture-allowlist plan's `0.4.0` (one sweep, but the identity waits on a much larger plan); go first at `0.4.0` (two sweeps, the identity exists before more history accrues); merge into that plan (one sweep, but a broadened plan coupling a small provenance change to a large capture change); or land `id` optional at `0.3.2` (cheap, but an optional key with a required member is a breaking change wearing a patch number). The owner chose to go first, because the identity is the foundational decision and the second sweep is mostly a version string the capture-allowlist plan already budgets. Measured cost of this plan's sweep: 60 literal `[project]` manifests in 18 Rust files, 5 in docs and examples, and 216 occurrences of `0.3.1`.

**Q3 — where does the type live?** `PrincipalId` and the identity vocabulary are in `giwri-domain::identity`, and `giwri-domain` parses its own identities rather than delegating. *Recommendation: type and parsing in `giwri-domain::identity` beside `PrincipalId`; only the `giwri.toml` binding in `giwri-definition`.*

**Q4 — answered, and closed by the importer's deletion.** The reuse key does not contain the authority envelope: its members are `command`, `environment`, `envelope`, `inputs`, `layout`, `runtime`, `secrets`, `slots` and an optional `stdin` (`crates/giwri-engine/src/reuse_key.rs:206-247`), and its `envelope` member is the *execution* envelope — a trap for anyone grepping the word. The equivalence that could have broken is not across records but across two derivations of one record identity, which existed in exactly one place, `legacy_import`, now deleted. _Superseded, kept because the trap is worth naming:_ The envelope is canonicalized and digested; a record written with an attribution has different bytes than the same record without one. That is correct for new records and irrelevant for old ones, but whether any *equivalence* — a reuse key, a correspondence check — compares envelopes across records was not established until the enumeration above.

## Implementation checklist

### 1. Establish what is not yet known, and write the laws as failing tests

- [x] Answer Q1 by measurement: trace whether an arbitrary execution record can be joined to its GraphInstance's admission Capture durably, and record the answer with evidence. Nothing else in this plan proceeds on an assumption about it. **Measured: the join does not exist durably for any run** — the evidence table and the stated limitation are recorded under Q1 above.
- [ ] Assert that a body written before the change is **refused** by the required member's own absence, uniformly across every family carrying the envelope, and that the refusal names the missing member.
- [ ] Confirm no family carrying the envelope decodes it by any route but `read_authority_envelope`, so the refusal is uniform rather than ragged — a fact to re-measure at execution rather than inherit from this plan.
- [ ] **The copy law:** observations recorded from two byte-for-byte copies of one project directory attribute to the same project. (That the copies read the same `ProjectId` is a property of `cp`, not of GIWRI, and is not what the test asserts.)
- [ ] State the fork law in documentation only. It gets **no test here**: `Does not implement` excludes a fork command and no project-derivation record family exists, so a test would be red with nothing to make it green. The law is written down now because its shape is decided; it is asserted when something can perform it.
- [ ] **The attribution-is-not-authorization law** as a `scripts/rules-check.sh` assertion with a `rules-check.test.sh` fixture, not a unit test. It is a negative universal — *nothing* consults the attribution for an access decision — and a test witnesses only the sites it knows about where a repository rule scans every site there is.
- [ ] Attribution survives an identity-compatible history join between two replicas of one project.

### 2. The identity

- [ ] `ProjectId` in `giwri-domain::identity` (Q3), UUIDv7, canonical `project:<uuid>` spelling, sharing the check every durable identity uses.
- [ ] The `[project] id` key in `giwri.toml`, retiring the pinned refusal and its test, refusing a malformed value with a located error rather than defaulting.
- [ ] `giwri init` mints one: one generated `id = "project:<uuid>"` line in the `[project]` table its template at `crates/giwri-cli/src/init_command.rs:36-50` already writes, and a test that two inits mint different identities. Already-initialized projects are edited by hand, by owner decision — no migration command, and the plan does not build one.
- [ ] The `giwri_schema` bump to `0.4.0` — a minor, per Q2 and the rule at `grammar/documents.rs:19-21`; the append-only mapping table in `docs/authored-surface-schema.md` §"Schema versions" gains the row, and `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md` is updated to take `0.5.0`. It is the `project` domain's own version in `document.rs`'s schema table, not only the `giwri_schema` string, and 320 occurrences of that string were measured.
- [x] Delete the importer by the inventory in `Deletes`, which is `DEFERRED.md:97`'s own "What remains" line: `legacy_import.rs` and its tests; the `giwri ritual migrate` subcommand, its payload, its help text and its test; the seven legacy `LoreErrorKind` variants; the `pub use` and the importer-shaped paragraph of `giwri-lore/src/lib.rs`'s crate doc; `LoreStore::admit`, unless a caller other than the importer is found at execution, in which case say so. Found: `admit`'s only caller outside `giwri-lore`'s own test suite was the importer; kept `admit` because `giwri-lore`'s own forged-record tests (integrity-law tests, not tests of `admit` itself) use it as the seam to inject records that bypass ordinary authoring validation, and rewrote its doc comment accordingly.
- [x] Remove the two `clone-accepted: owner-decision` markers at `record_body.rs:554,635` and note in the clone-triage table (`agent-plans/2026-09-06-clone-triage-table.md:63-64`) that the question dissolved with the importer.
- [x] `docs/definition-revision-store.md`: remove `migrate` from the operation tables at `:40` and `:176` and the §"Migrating a pre-M2 project" section, saying the path is closed rather than leaving it documented and absent; drop "one-way migration" from the `CLAUDE.md:43` index line; close the `DEFERRED.md:91-97` entry with this plan as its completing reference.

### 3. Attribution on the envelope

- [ ] `project: ProjectId` on `AuthorityContext`, required, taken by `AuthorityContext::new` alongside the timestamp, principal and invocation it already takes — so a context cannot be constructed without one and no call site can forget.
- [ ] Emit it unconditionally in `authority_envelope` and read it as required.
- [ ] Thread the project into the CLI's authority constructors. The history families construct no `AuthorityContext` of their own: every production context comes from `crates/giwri-cli/src/provenance.rs:27` (`authority_for`, behind `invocation_authority` and `boundary_authority`) and `ritual_command.rs:693`, and is passed down. Those take a `ProjectId`; the nine call sites (`capture_command.rs:136`, `publish_command.rs:258-279,476`, `awaken_command.rs:472`, `provenance.rs:80,109`, and `ritual_command`'s own) pass the one carried by the `ProjectConfig` each already holds from `read_anchored_project`. Reading `giwri.toml` again at the construction site would be a second resolution of one name — the seam `read_anchored_project` exists to close — and this must not re-open it. This is mechanical, not large.
- [ ] Move no schema constant. Update every fixture that pins canonical bytes, of which review round 2 measured 76 sites across 24 files, and every test-side `AuthorityContext::new` — 26 sites across 11 files in `giwri-domain`, `giwri-definition`, `giwri-history`, `giwri-engine` and `giwri-lore` — each of which must mint or share a `ProjectId`. Together these are the largest piece of work in the plan.
- [ ] State the change in `docs/persistence-schema-freeze-requirements.md`: a required member added to the shared envelope, refusing pre-change bodies by its own absence, with no version constant moved and why — `CANONICAL_RECORD_SCHEMA` is a content-identity marker as well as a layout one, and moving it would have re-identified every `DocumentIdentity` to announce an authority change.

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

**The copy law cannot be recovered from.** Everything else here is revisable; a copy that silently mints a new identity produces fragmented history no later change can reassemble.

**A claim in an editable file will be mistaken for a guarantee.** The test can only witness that nothing consults it today; the durable mitigation is the documented law.

**The breaking change is cheap only while it is true that no data matters.** That is true on 2026-09-09 and stops being true silently. If this plan waits, the premise must be re-established rather than inherited — it is the one assumption here with an expiry date and no alarm attached to it.

**The `giwri.toml` surface is closed and its acceptance is equality.** Q2's cost is measured, not estimated; going first was chosen with it in view.

---

## Review history

_Everything below this line records how the plan reached its present shape. It is strippable: nothing above depends on it._

### Round 1 — the mechanism was wrong

Fifteen findings, four blocking. The thesis survived an exhaustive attempt to falsify it — no project identity exists anywhere — and the mechanism did not. The plan attached attribution to a `GraphInstance` record body that has no struct, encoder, decoder or writer, reached "by reference" through an `InvocationCause::Workflow` production never constructs, and left the six history families with no route to attribution at all. Replaced wholesale with the shared provenance envelope, which was already in the tree and already reserved for this dimension by freeze requirement §3.

### Round 2 — the requiredness argument was wrong, and the schema lever was worse

Fifteen new findings, four blocking, against a mechanism no reviewer had seen. Eight of round 1's findings resolved, four dissolved with the old attachment point, three partly. Seven load-bearing claims were verified independently; four held exactly and three did not.

| Finding | Disposition |
|---|---|
| N1 a required member breaks `legacy_import`'s replica-determinism law | **dissolved** — the importer is deleted by owner decision, closing the only place in the tree where a record identity is derived rather than minted |
| N2 "every command resolves a project" is false | **fixed** — the claim is replaced by the one that matters, that every *authority-construction site* has a project once the importer is gone. `validate`, `inspect` and static `why` resolve none and construct none |
| N3 the history families have no project at their construction site | **fixed** — an item, and named as the largest single piece of work. It must not re-open the resolution seam `read_anchored_project` closes |
| N4 `CANONICAL_RECORD_SCHEMA` is also a content-identity marker | **dissolved** — no schema constant moves at all; a required member's absence is already a refusal |
| N5 the cut is ragged: the Waking survives the bump, `WakingResult` does not | **dissolved** with N4 |
| N6 the fork law is a red test with nothing to implement | **fixed** — documentation only, asserted when something can perform it |
| N7 attribution-is-not-authorization "witness" names no mechanism | **fixed** — a `rules-check.sh` rule, because a negative universal is not a unit test |
| N8 Q4 looks in the wrong place | **fixed** — answered outright, and the `envelope`-member trap in the reuse key is named |
| N9 the `giwri.toml` cost is uncarried | **fixed** — the `project` domain's own version named, 320 occurrences measured |
| N10 the admission-Capture join is stated as settled | **fixed** — stated as intent, with `instance_recovery.rs:843`'s "belongs to none" beside it |
| N11–N15 citation and residue defects | **fixed** — evidence rows cite the tree rather than a review round, and the schema citation no longer points at a test |

**What round 2 verified and found holding:** nine families carry the envelope, exactly as claimed; `exec_records.rs` carries none; `CANONICAL_RECORD_SCHEMA` is one workspace-wide constant with the Waking its only divergence; nothing depends on reading bodies at the current schema; `[project] id` is incidental; and Q3's `giwri-domain` placement is right.

**Convergence:** blocking 4 → 4, but the two rounds attacked different mechanisms, so the trend is not yet a reading. Second-order share was 13/15 in round 2, expected after a wholesale replacement and an alarm if it repeats. Three premise failures went into round 2, all from grep lines read without their surrounding code; the fold has re-measured each.

### Round 3 — the deletion was under-inventoried, and the threading over-sized

Reviewed directly by the session that wrote the fold, at the owner's request. Six findings (1 blocking, 3 major, 2 minor). The mechanism held for a full round for the first time.

| Finding | Disposition |
|---|---|
| P1 the importer's deletion reaches a CLI command, seven error variants, a store seam, two clone-triage markers and an open `DEFERRED.md` entry | **fixed** — `Deletes` and phase 2 carry `DEFERRED.md:97`'s own inventory, and the plan claims the closure of the decoder-sharing question |
| P2 item 3.3 mis-sized: the history families construct no context; it is one parameter on the CLI constructors and nine call sites | **fixed** — item 3.3 says what the work is; the 26 test-side constructor sites join the 76 fixture sites as the real largest piece |
| P3 `0.3.2` is wrong: a required key is breaking, so a minor bump | **fixed** — Q2 and item 2.4 say `0.4.0` |
| P4 Q4 closed in text, open in item 1.2 and Risks | **fixed** — both removed |
| P5 `giwri init` already writes the table | **fixed** — item 2.3 names the template line |
| P6 the copy-law test tested `cp` | **fixed** — the item asserts attribution, not file contents |

**Convergence:** blocking 4 → 4 → 1 → 0 after this fold; second-order share 3 of 6. Round 3 recommends no further independent round.

