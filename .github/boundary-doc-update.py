from pathlib import Path


def replace_once(path: str, old: str, new: str) -> None:
    p = Path(path)
    text = p.read_text()
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"{path}: expected one match, found {count}: {old[:120]!r}")
    p.write_text(text.replace(old, new))


boundary_doc = r'''# Boundary Summon semantics

**Status:** normative architecture, 2026-08-29; implementation pending  
**Scope:** GraphInstance admission Capture, explicit Capture Summons, Publish Summons, the project Capture authority envelope, Publish ambiguity, preservation-first publication, executor locality, and the relationship of these engine-side transitions to ordinary command Summons  
**Non-goals:** Waking effect interfaces such as devices/sockets/IPC; direct host-filesystem access from a Waking; implementation of merge/force Publish; remote-executor boundary operations; changing Capture/Publish codecs or tree identity

The central architecture laws are:

> **Filesystem bindings describe a Waking's private view. Runtime capabilities and future typed interfaces describe Waking external-effect authority. Capture and Publish are engine-side mutable/immutable filesystem transitions. These are separate authoring and execution dimensions.**

> **The project `[capture]` configuration is the maximum authority to import project filesystem state. A Ritual may refine that authority through an explicit Capture Summon; it may never widen or bypass it.**

> **`project.capture` is captured once during GraphInstance admission, before any entry Activation becomes eligible, and remains the pinned instance-initial immutable project state. It is not a hidden or lazily scheduled Summon.**

> **Publish is a dataflow sink, not necessarily a control-flow leaf. It produces no value slots, but its terminal disposition may route ordinary control edges.**

> **Safe Publish is create-or-refuse and therefore needs no preservation Capture. Any future Publish mode that may overwrite or delete destination state must perform its own preservation Capture as part of the Publish transition before destructive mutation.**

---

## 1. Three execution dimensions

After the pre-alpha `effect` binding is retired, GIWRI has three independent execution dimensions:

```text
filesystem binding
    -> what a private Waking filesystem contains
       read / edit / create / scratch

Waking authority
    -> what externally observable non-filesystem authority a payload has
       Runtime network today; future typed devices/sockets/channels/etc.

boundary transition
    -> where mutable filesystem state crosses GIWRI's immutable boundary
       Capture / Publish, executed by the engine with no payload Waking
```

A Linux pathname or file descriptor used to realize a future effect interface does not move that effect into the filesystem-binding dimension. Likewise, Capture or Publish being implemented with ordinary filesystem syscalls does not make either operation a Waking filesystem scope.

---

## 2. GraphInstance admission Capture and `project.capture`

Every GraphInstance establishes its instance-initial project state during admission:

```text
mutable project root
        |
Capture under project [capture] envelope
        |
        v
CaptureRecord + immutable tree/value
        |
        v
project.capture pinned on GraphInstance
        |
        v
entry Activations become eligible
```

This Capture happens exactly once per GraphInstance and before any selected entry Activation may run. It is not triggered by the first consumer of `project.capture`, and its timing must not depend on scheduler order or which selected branch reaches a consumer first.

If the admission Capture cannot be completed and recorded, graph execution does not begin. This is an instance-admission failure, not a failed hidden Activation and not a Waking outcome.

`project.capture` remains the reserved producer-like reference used by ordinary immutable input binding, but it is not a Summon terminal-disposition source and has no policy routing. Every consumer in the instance sees the same pinned immutable value.

A command Summon may be an entry whether or not it consumes `project.capture`. An explicit Capture Summon may also be an entry. GIWRI does not require authoring a ceremonial Capture node merely to start a graph because the instance-initial Capture already exists at admission.

---

## 3. Project Capture authority is the grant; Capture Summons refine it

`giwri.toml` remains the single authority for the project's Capture boundary. Its `[capture]` include/exclude path-scope algebra defines the maximum mutable project state GIWRI may import for Ritual execution.

An explicit Capture Summon is a later causal observation inside that grant. It may select a narrower source subtree and may further narrow it with the same path-scope include/exclude vocabulary. It may not:

- capture outside the project root;
- author an include outside the project Capture grant;
- undo or bypass a project-level exclusion;
- capture `.giwri`, `.git`, CAS/registry state, or another engine-reserved path;
- turn path spelling, a symlink, or another alias into authority the project did not grant.

The effective explicit Capture boundary is therefore a refinement of the project grant, never an independent grant. Static path-scope widening is a located validation error; alias/symlink escape discovered only against live filesystem state is an execution refusal.

Capture include/exclude entries are path scopes, not glob patterns. A trailing slash is insignificant under the existing Capture grammar; wildcard strings such as `*.o` do not acquire glob meaning merely because Capture becomes a Summon kind.

---

## 4. Explicit Capture Summons

An explicit Capture Summon makes mutable project state observed at a specific causal point into immutable graph data:

```toml
[ritual.summon.snapshot-results]
capture = { source = "external-results/" }
slots.tree = { kind = "tree" }
```

A Capture Summon:

- is distinguished from a command or Publish Summon by a mutually exclusive `capture` key;
- executes in the engine, under the invoking host credentials, with no Runtime, sandbox, Waking, filesystem binding, timeout, `ambiguous_retry`, or reuse substitution;
- performs a fresh Capture for every Activation because observing current mutable state is the operation's purpose;
- produces exactly one immutable `tree` or `file` slot matching the captured source kind;
- records a real `CaptureRecord` caused by the boundary Activation;
- may be an entry or may occur later in the graph after ordinary control dependencies;
- resolves `resolved` when the Capture observation is durably recorded, or `execution_failed` when the source cannot be observed/imported under the declared authority.

Two separate Capture Activations may converge on the same content identity when the observed bytes are equal while retaining distinct Capture observation identities.

This role is intentionally different from the instance-admission Capture: the latter establishes one stable initial project fact for the whole GraphInstance, while an explicit Capture Summon deliberately asks for a later observation at a particular causal position.

---

## 5. Publish Summons

A Publish Summon applies one immutable value to a mutable project destination through the engine:

```toml
[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/" }
```

The `0.3.0` boundary-Summon surface initially exposes **safe/create-only Publish only**. There is no authored `mode` key while `safe` is the only executable mode. Future merge/force support may add an explicit mode field additively when those semantics are implemented rather than accepting Rituals that are known in advance to be unexecutable.

A Publish Summon:

- is distinguished from command and Capture by a mutually exclusive `publish` key;
- consumes exactly one upstream `file` or `tree` value through `from` on the ordinary resolved-value dataflow path;
- executes in the engine under the invoking host credentials, with no Runtime, sandbox, Waking, filesystem binding, timeout, `ambiguous_retry`, or reuse substitution;
- has no slots and therefore produces no downstream value edge;
- may route ordinary control successors from its terminal disposition;
- records a `PublishAttempt` caused by the boundary Activation;
- is executor-bound to the host containing the project root.

Publish is therefore a **dataflow sink**, not a graph-theoretic leaf. A later node that needs the immutable value binds the original producer; it never reads "the files that were published" back as an implicit graph value.

V1 Publish destinations are project-root-relative. `.giwri`, `.git`, CAS/registry state, and other engine-reserved paths are invalid destinations. Runtime containment checks must be race-resistant: validation of path spelling is not a substitute for an execution mechanism that prevents a mutable symlink/path race from escaping the authorized root.

---

## 6. Safe Publish and `publish_ambiguous`

Safe Publish may create destination paths that do not exist. If a required destination path already exists, it refuses before mutating the collision.

Therefore safe Publish does **not** require a Capture predecessor or an internal pre-state Capture merely for ceremony:

```text
destination absent
    -> create safely

destination collision established before mutation
    -> execution_failed
    -> destination unchanged
```

A Publish operation becomes `publish_ambiguous` when external mutation may have occurred but GIWRI cannot establish that the intended Publish completed exactly. For example, a multi-path safe Publish may successfully create some paths and then lose power before it can establish the final destination state.

`publish_ambiguous` means:

- the immutable source remains valid;
- the `PublishAttempt` retains every progress fact GIWRI did establish;
- the destination may now differ partially from both its prior state and the complete intended state;
- there is no automatic replay and no automatic cleanup;
- control policy may route diagnosis, Capture, notification, or human-review work;
- a second Publish must not be triggered automatically from `publish_ambiguous` as a retry/recovery shortcut.

This is separate from Waking `ambiguous_retry`. No Waking exists, and the uncertainty concerns the mutable destination relative to the Publish intent rather than whether an arbitrary payload process may have exercised external authority.

`execution_failed` is used only when the Publish attempt can establish a failed outcome without uncertain external mutation. If the engine cannot establish that distinction, it must prefer `publish_ambiguous`.

---

## 7. Future merge/force Publish owns its preservation Capture

The existing preservation-first law remains unchanged:

> **GIWRI must not irreversibly overwrite or delete mutable state under its control until the exact displaced state is recoverable through recorded immutable GIWRI content or equivalent preservation staging that will be recorded before becoming disposable.**

For future destructive Publish modes, this is an invariant of **Publish itself**, not an authored graph precondition that users must remember to wire.

Conceptually:

```text
future merge Publish
    source immutable value
        |
    internal Capture of current destination
        |
    preserve + record destination pre-state
        |
    compute/preserve merge result
        |
    mutate destination

future force Publish
    source immutable value
        |
    internal Capture of displaced destination state
        |
    preserve + record destination pre-state
        |
    mutate destination
```

The preservation Capture is a real durable Capture observation and is causally associated with the `PublishAttempt`, but it is not an authored Capture Summon and does not create a graph value edge unless a future explicit interface deliberately exposes one.

If preservation cannot be completed, destructive mutation must not begin.

Safe Publish is different: because it never overwrites or deletes existing state, there is no displaced pre-state to preserve.

---

## 8. Authority, principal, and locality

Boundary Summons run in the engine process with the invoking host credential set because they operate on the mutable project filesystem outside the Waking sandbox. Their evidence must record the boundary Activation as the immediate workflow cause, the authority/principal context where known, and the executor that physically performed the operation.

This does not give a Waking those credentials and does not add those host credential details to Waking provenance.

Capture/Publish outside the project-authorized root remains a separate consent/principal architecture problem. Remote execution of boundary Summons likewise remains deferred because a project-local path on one executor is not automatically meaningful on another.

---

## 9. Authored-surface consequence

The same breaking pre-1.0 Ritual revision that removes `binding.kind = "effect"` introduces the two boundary Summon kinds and is reserved as `giwri_schema = "0.3.0"`.

Conceptually:

```toml
[ritual.summon.observe]
capture = { source = "incoming/" }
slots.snapshot = { kind = "tree" }

[ritual.summon.build]
command = ["make", "build"]

[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/" }
```

The three keys `command`, `capture`, and `publish` are mutually exclusive. Boundary Summons reject command-only fields such as Runtime selection, filesystem bindings, timeout, `ambiguous_retry`, and reuse.

The exact parser/normalizer implementation remains pending. Until it lands, the current pre-alpha `0.2.3` parser and standalone `giwri capture` / `giwri publish` operations remain the implementation truth.

---

## 10. Conformance

The architecture is satisfied when:

- GraphInstance admission performs exactly one project Capture before entry Activations become eligible and pins it as `project.capture`;
- `project.capture` timing cannot vary with first consumer or scheduler order;
- project `[capture]` remains the maximum Capture authority and explicit Capture Summons only refine it;
- Capture grammar remains path-scope based, not glob based;
- an explicit Capture Summon can be an entry or later graph node and records a fresh Capture observation per Activation;
- filesystem bindings remain exactly `read` / `edit` / `create` / `scratch` and contain no generic effect case;
- a Publish Summon has one immutable source, no output slots, and may still route control outcomes;
- the initial boundary-Summon surface implements safe/create-only Publish without pre-state Capture;
- collision refusal that made no external mutation is `execution_failed`;
- uncertain partial external mutation is `publish_ambiguous` and is never automatically replayed as another Publish;
- future merge/force Publish performs and records its own preservation Capture before destructive mutation rather than relying on an authored predecessor;
- `.giwri` / `.git` and other reserved state cannot be Capture/Publish targets;
- boundary operations are engine-side and do not create Waking host-filesystem authority or Waking credential provenance.
'''

Path("docs/boundary-summon-semantics.md").write_text(boundary_doc)

plan = r'''# Plan: boundary Summons — first-class Capture and Publish authoring at the mutable/immutable boundary

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Implement the accepted boundary-Summon architecture at `giwri_schema = "0.3.0"`: retire the path-shaped `effect` binding; preserve `project.capture` as the GraphInstance-admission Capture; add explicit Capture Summons that only refine the project Capture grant; add safe/create-only Publish Summons as engine-side dataflow sinks with control outcomes; and add the terminal `publish_ambiguous` disposition for uncertain partial publication. Boundary Summons never launch a payload or enter the Waking sandbox.
**Consumes:** `docs/boundary-summon-semantics.md`, `docs/effect-authority-semantics.md`, `docs/waking-host-filesystem-boundary.md`, `docs/state-transition-and-dataflow-semantics.md`, `docs/portable-tree-and-effect-semantics.md`, the existing `giwri-exec::capture` / `publish_safe` / `CaptureRecord` / `PublishAttempt` machinery, `docs/principal-and-invocation-provenance.md`, and the pre-1.0 compatibility policy.
**Unblocks:** complete Ritual descriptions of mutable filesystem ingress/egress; a Vigil before publication; later causal Capture observations inside a graph; deletion of legacy `BindingKind::Effect`; and a first-class `publish_ambiguous` outcome without conflating Publish with Waking effects.
**Does not implement:** merge/force Publish execution or an authored `mode` field; non-filesystem Waking effect interfaces; Capture/Publish outside project authority; remote-executor boundary Summons; direct host filesystem inside a Waking; lore names; Capture/Publish codec changes; tree-identity changes.

## 1. Accepted semantic shape

The architecture is frozen in `docs/boundary-summon-semantics.md`.

```text
GraphInstance admission
    -> one project Capture under giwri.toml [capture]
    -> project.capture pinned before entries run

explicit Capture Summon
    -> later mutable observation
    -> must refine project Capture authority
    -> one immutable file/tree slot

command Summon
    -> Runtime + private filesystem bindings
    -> Waking

Publish Summon
    -> one immutable input
    -> safe/create-only engine transition
    -> no value slots
    -> control outcomes allowed
    -> resolved | execution_failed | publish_ambiguous
```

Future merge/force Publish owns its preservation Capture internally. No graph author must wire a Capture predecessor to make destructive publication safe.

## 2. Important corrections to the superseded draft

- `project.capture` is **not** a lazy hidden Capture Summon and is not performed on first reference. It is GraphInstance admission state, captured once before entries become eligible.
- A Capture Summon is **not entry-only**. It may be an entry or a later causal observation.
- Project `[capture]` remains the maximum authority. Explicit Capture Summons refine it and can never widen or bypass project exclusions.
- Capture include/exclude syntax remains the existing path-scope algebra. No glob syntax is introduced.
- Publish is a **dataflow sink**, not a control-flow leaf: it has no slots/value outputs but may route terminal control outcomes.
- The ambiguity disposition is `publish_ambiguous`, not `effect_ambiguous`.
- `0.3.0` exposes safe/create-only Publish only. No `mode` key is accepted until another mode exists.
- Safe Publish does not need a pre-Publish Capture because it cannot overwrite/delete existing state.
- Future merge/force modes perform their own preservation Capture as an internal durable part of the Publish transition.
- `.git` joins `.giwri` and engine-private state as an invalid Capture/Publish target; execution containment must be race-resistant rather than check-then-use path validation.
- Future merge/force Publish remains engine-side and therefore does not reopen Waking supplementary-group/credential provenance.

## 3. Implementation sequence

Every implementation slice is red-first. Do not begin B1 or later without explicit user authorization. The Rust gate is `scripts/architecture-check.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the workspace test suite, and `scripts/coverage.sh`.

### B0 — architecture/documentation freeze — completed by explicit documentation authorization

- [x] Add `docs/boundary-summon-semantics.md` as the normative owner of GraphInstance admission Capture, explicit Capture Summons, Publish Summons, `publish_ambiguous`, project Capture authority, and preservation Capture inside destructive Publish.
- [x] Reconcile `effect-authority-semantics.md`, `waking-host-filesystem-boundary.md`, `state-transition-and-dataflow-semantics.md`, `authored-surface-schema.md`, and `principal-and-invocation-provenance.md`.
- [x] Reconcile persistence vocabulary with `publish_ambiguous` and record the remaining GatherPopulation encoding consequence as an implementation/schema gate rather than silently changing a frozen content-identity encoding.
- [x] Correct the payload-user-identity plan so merge/force Publish does not reopen Waking credential provenance.
- [x] Index the new normative document in `CLAUDE.md` and update `DEFERRED.md`.

### B1 — authored surface `0.3.0`

- [ ] Write parser/normalization tests first for three-way `command` / `capture` / `publish` exclusivity; boundary-Summon forbidden fields; Capture slot cardinality/kind; Publish no-slots rule; `publish.from`; project-relative paths and reserved-path refusals; explicit Capture refinement of the project `[capture]` grant; absence of a `mode` key; retirement of `binding.kind = "effect"`; and ordinary refusal of `0.2.3` under the `0.3.0` build.
- [ ] Add the `0.3.0` `SCHEMA_TABLE` row moving only the Ritual domain; remove `BindingKind::Effect` and its canonical case; introduce normalized Capture/Publish Summon kinds; re-pin Ritual-definition fixtures.
- [ ] Regenerate fixtures/examples/worked example under `0.3.0`, using valid path-scope Capture syntax and a Vigil before safe Publish.
- [ ] Run the slice gate.

### B2 — GraphInstance admission and elaboration

- [ ] Write tests first proving GraphInstance admission Capture occurs exactly once before any entry Activation, is independent of first reference/scheduler order, pins `project.capture`, and prevents graph execution when admission Capture cannot be recorded.
- [ ] Write graph tests for explicit Capture Summons as entry or later nodes, fresh Capture per Activation, project-grant refinement, Publish as a no-slot dataflow sink with permitted control successors, and prohibition on automatic Publish-to-Publish recovery from `publish_ambiguous`.
- [ ] Remove `Origin::External`, generic effect scope/refinement participation, effect `ScopeGrant` conversion, and effect contribution to `ambiguous_retry`; derive Waking ambiguity only from Runtime effect-capable authority plus future typed interfaces.
- [ ] Run the slice gate.

### B3 — boundary execution and provenance

- [ ] Write executor tests first: explicit Capture performs a fresh authorized observation and resolves one file/tree slot; safe Publish creates absent destinations, refuses collisions without mutation, records partial progress, and yields `publish_ambiguous` when complete external state cannot be established.
- [ ] Prove project-root and reserved-path containment against symlink/path races using a race-resistant descriptor-relative mechanism rather than check-then-use canonicalization.
- [ ] Thread existing Capture/Publish implementations through boundary Activations rather than reimplementing codecs; record Activation cause, principal/authority context, and executor identity; create no Waking.
- [ ] Run the slice gate.

### B4 — persistence, inspection, examples, final reconciliation

- [ ] Widen the generic terminal-disposition persistence model with `publish_ambiguous` and give PublishAttempt/Activation resolution an exact durable association.
- [ ] Before changing `GatherPopulation` canonical encoding, decide whether Capture/Publish Summons may be expansion templates. If they may, evolve the frozen GatherPopulation disposition encoding under its explicit version/domain-evolution law rather than silently adding a seventh value to schema 1; if they may not, freeze that restriction and leave the population encoding unchanged.
- [ ] Extend `why` and awaken summaries for admission Capture and boundary Activations, including established partial-Publish progress and `publish_ambiguous` operator guidance.
- [ ] Keep standalone `giwri capture` / `giwri publish` as direct operations sharing the same underlying implementation.
- [ ] Ship an example where instance `project.capture` feeds work, a later explicit Capture demonstrates causal re-observation, and selected immutable artifacts pass a Vigil before Publish.
- [ ] Reconcile the docs against landed implementation, move the reserved `0.3.0` row into the published mapping table, mark the DEFERRED entry complete, and run the full repository gate.

## 4. Deferred adjacent work

- merge/force Publish execution and the future authored mode vocabulary;
- the mutation codec/private intent-flag work already tracked in `DEFERRED.md`;
- Capture/Publish outside project authority;
- remote-executor boundary operations;
- typed non-filesystem Waking effects;
- direct external host filesystem objects inside a Waking;
- lore naming.
'''

Path("agent-plans/2026-08-29-boundary-summons-plan.md").write_text(plan)

replace_once(
    "docs/authored-surface-schema.md",
    "- **`giwri.toml`** — tracked project configuration at the project root. Single authority for Capture boundaries. Never contains Ritual definitions.",
    "- **`giwri.toml`** — tracked project configuration at the project root. Single authority for the maximum project Capture boundary. Ritual Capture Summons may refine this grant but never widen it. Never contains Ritual definitions."
)
replace_once(
    "docs/authored-surface-schema.md",
    "Capture is **preservation-first**. Omitting `[capture]`, or declaring it without `include`, captures the whole mutable project root except the engine-reserved paths. An explicit `include = []` is an intentionally empty Capture, distinct from omission. `exclude` entries refine whichever effective boundary applies. A narrowing that is valid but has no effect — an `exclude` against an explicitly empty capture, one that refines no `include`, or one that swallows an `include` whole — is a loud warning, not a rejection.",
    "Capture is **preservation-first**. Omitting `[capture]`, or declaring it without `include`, captures the whole mutable project root except the engine-reserved paths. An explicit `include = []` is an intentionally empty Capture, distinct from omission. `exclude` entries refine whichever effective boundary applies. A narrowing that is valid but has no effect — an `exclude` against an explicitly empty capture, one that refines no `include`, or one that swallows an `include` whole — is a loud warning, not a rejection. This project-level boundary is an authority grant, not merely the default shape of `project.capture`: the accepted `0.3.0` boundary-Summon architecture permits explicit Capture Summons only as refinements of this envelope, never as a way to widen or undo it."
)
replace_once(
    "docs/authored-surface-schema.md",
    "**Accepted next breaking Ritual-surface correction (2026-08-29):** `effect` leaves the filesystem binding vocabulary entirely. The currently implemented parser remains `0.2.3`; when the implementation catches up, this breaking pre-1.0 Ritual-domain change advances the authored surface to reserved `giwri_schema = \"0.3.0\"`. The row is not added to the published mapping table above until that parser/normalizer implementation lands, because the table records released build behavior rather than architecture intent. No backward-compatibility decoder or migration shim is required before 1.0.",
    "**Accepted next breaking Ritual-surface correction (2026-08-29):** `effect` leaves the filesystem binding vocabulary entirely and the Ritual gains first-class engine-side Capture and Publish Summons under [`boundary-summon-semantics.md`](boundary-summon-semantics.md). The currently implemented parser remains `0.2.3`; when implementation catches up, reserved `giwri_schema = \"0.3.0\"` moves only the Ritual domain. `project.capture` remains the instance-admission Capture rather than becoming a hidden Summon; explicit Capture Summons may occur later but only refine the project `[capture]` grant; the initial Publish surface is safe/create-only with no `mode` key and no output slots; uncertain partial publication terminalizes as `publish_ambiguous`. The row is not added to the published mapping table above until that parser/normalizer implementation lands, because the table records released build behavior rather than architecture intent. No backward-compatibility decoder or migration shim is required before 1.0."
)
replace_once(
    "docs/authored-surface-schema.md",
    "`project` is reserved and cannot name a Summon. A Summon with no inputs receives an empty view plus its own bindings.",
    "`project` is reserved and cannot name a Summon. The engine establishes this value by performing the project Capture exactly once during GraphInstance admission, before any selected entry Activation becomes eligible; it is never a lazy first-reference Capture and never a hidden Summon terminal-disposition source. A Summon with no inputs receives an empty view plus its own bindings."
)

replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "Capture is used by at least:\n\n- GraphInstance/project-input initialization;\n- standalone manual checkpoints;\n- pre-merge Publish preservation;\n- pre-force Publish preservation;\n- later external-state reconciliation operations.\n\nExact CLI syntax and capture-label metadata are not frozen.",
    "Capture is used by at least:\n\n- GraphInstance/project-input initialization, performed exactly once during instance admission before entry Activations become eligible and pinned as `project.capture`;\n- explicit Capture Summons that make a later mutable observation into immutable graph data at a particular causal point;\n- standalone manual checkpoints;\n- internal preservation inside future merge Publish;\n- internal preservation inside future force Publish;\n- later external-state reconciliation operations.\n\nThe project `[capture]` configuration is the maximum project Capture authority. Explicit Capture Summons may refine that envelope but may not widen or bypass it. The instance-admission Capture and an explicit Capture Summon are distinct causal roles even when they reuse the same Capture implementation and `CaptureRecord` family. Exact standalone CLI syntax and capture-label metadata remain unfrozen; the Ritual semantics are owned by [`boundary-summon-semantics.md`](boundary-summon-semantics.md)."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "Publish must exist both as a standalone user operation and as a dedicated built-in graph node/state-transition operation. The exact CLI and Ritual syntax remain open.\n\nBecause Publish mutates shared external filesystem reality, it is an explicit effect and requires effect-attempt provenance.",
    "Publish must exist both as a standalone user operation and as a dedicated built-in graph node/state-transition operation. The boundary-Summon Ritual semantics are frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md); exact standalone CLI spelling remains open.\n\nBecause Publish mutates shared external filesystem reality, it is an explicit engine-side external transition with its own `PublishAttempt` provenance. It is not Waking effect authority."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "The architecture freezes three semantic modes while leaving exact flag spelling open. `--merge` and `--force` are the intended CLI concepts.",
    "The architecture freezes three semantic publication modes while leaving future merge/force authored spelling open. The initial `0.3.0` boundary-Summon surface exposes safe/create-only Publish only and carries no `mode` key; merge/force become additive surface work when implemented. `--merge` and `--force` remain the intended standalone CLI concepts."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "The semantic properties are:\n\n1. source immutable state is known;\n2. destination pre-state is captured/preserved;\n3. any novel displaced bytes become recoverable immutable content before GIWRI destroys the live reference to them;\n4. replacement is prepared/applied;\n5. resulting managed projection is verified where practical;\n6. Publish/effect outcome is recorded as provenance.\n\nA crash may leave a mutable root requiring repair, but GIWRI-controlled publication must not make the displaced pre-state unrecoverable.",
    "For a Publish mode that can overwrite or delete existing state, the semantic properties are:\n\n1. source immutable state is known;\n2. destination pre-state is captured/preserved **inside the Publish transition**, not delegated to an authored predecessor;\n3. any novel displaced bytes become recoverable immutable content before GIWRI destroys the live reference to them;\n4. replacement is prepared/applied;\n5. resulting managed projection is verified where practical;\n6. Publish outcome is recorded as provenance.\n\nSafe/create-only Publish is intentionally outside steps 2–3 because it never overwrites or deletes existing state: collision is refusal before mutation, so there is no displaced pre-state to preserve. A crash may leave a mutable root requiring repair after mutation begins, but GIWRI-controlled destructive publication must not make the displaced pre-state unrecoverable."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "A workflow is equally valid with no Publish node at all.\n\n> **A GraphInstance does not inherently modify the user's working tree. Only an explicit external effect such as Publish does.**",
    "A workflow is equally valid with no Publish node at all. A Publish node has no value slots and is therefore a dataflow sink; it may still route ordinary control successors from its terminal disposition, including diagnosis/notification/review after failure or ambiguity.\n\n> **A GraphInstance does not inherently modify the user's working tree. Only an explicit engine-side external transition such as Publish does.**"
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "## 18. Publish is a concrete effect-semantics forcing case\n\nPublish exposes the distinction between immutable result record and external side-effect confirmation.\n\nFor merge mode, for example:\n\n```text\nR18 merge state preserved; merge result recorded\n        |\nPublishAttempt begins\n        |\nexternal filesystem mutation\n        |\nconfirmed / failed / ambiguous\n```\n\nIf the external mutation fails after `R18` was preserved and the merge result was recorded, `R18` remains valid immutable state.\n\nIf process/system failure leaves the external effect outcome uncertain, GIWRI must record that ambiguity rather than pretending exactly-once external mutation.\n\nThis case should inform the generic effect-attempt/idempotency/retry state model rather than creating a one-off loophole for Publish.",
    "## 18. Publish ambiguity is a first-class transition outcome\n\nPublish exposes the distinction between immutable source/result state and confirmation of external mutable destination state.\n\nFor any mode that has begun external mutation:\n\n```text\nimmutable source/result preserved\n        |\nPublishAttempt begins\n        |\nexternal filesystem mutation\n        |\nresolved / execution_failed / publish_ambiguous\n```\n\nIf external mutation fails after an immutable merge result or source was preserved, that immutable state remains valid regardless of destination outcome.\n\n`execution_failed` means the Publish attempt can establish failure without uncertain external mutation. `publish_ambiguous` means mutation may have occurred but GIWRI cannot establish that the destination reached the complete intended state. The attempt retains whatever progress facts were established, but there is no automatic replay or cleanup. Control may route diagnosis, Capture, notification, or human review, but a second Publish must not be automatically triggered from `publish_ambiguous` as a retry shortcut.\n\nThis outcome is Publish-specific and is separate from Waking `ambiguous_retry`: no Waking exists and no inference about arbitrary payload effects is required."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "23. Publish effect failure does not invalidate or mutate the immutable source/merge result;\n24. physical storage/materialization backend changes do not alter resolved input/dataflow identity or input-coherence decisions.",
    "23. GraphInstance admission captures `project.capture` exactly once before entry Activations become eligible, independent of first consumer or scheduler order;\n24. an explicit Capture Summon may occur later but can only refine the project `[capture]` authority and records a distinct observation;\n25. safe Publish needs no pre-state Capture, refuses established collisions before mutation, and leaves the immutable source unchanged;\n26. a partial/uncertain Publish records `publish_ambiguous` with established progress and is not automatically replayed;\n27. physical storage/materialization backend changes do not alter resolved input/dataflow identity or input-coherence decisions."
)
replace_once(
    "docs/state-transition-and-dataflow-semantics.md",
    "- exact Ritual syntax for Capture or Publish nodes;\n",
    ""
)

replace_once(
    "docs/persistence-schema-freeze-requirements.md",
    "- terminal disposition uses the closed top-level vocabulary `resolved` / `execution_failed` / `contract_failed` / `input_conflicted` / `abandoned` / `skipped` with a registered typed detail layer; `pending` is the absence of a disposition record and intermediate Waking lifecycle is inferred from ordinary Waking/`WakingResult` facts rather than a separate transition log;",
    "- terminal disposition uses the closed top-level vocabulary `resolved` / `execution_failed` / `contract_failed` / `input_conflicted` / `publish_ambiguous` / `abandoned` / `skipped` with a registered typed detail layer; `publish_ambiguous` is available only to a Publish boundary Activation whose external destination may have been partially mutated without a complete confirmed outcome; `pending` is the absence of a disposition record and intermediate Waking lifecycle is inferred from ordinary Waking/`WakingResult` facts rather than a separate transition log;"
)
replace_once(
    "docs/persistence-schema-freeze-requirements.md",
    "- **Capture** imports mutable filesystem state by preserving its content and recording the observation; standalone Capture exists conceptually outside Ritual execution;",
    "- **Capture** imports mutable filesystem state by preserving its content and recording the observation; GraphInstance admission performs one project Capture before entry Activations become eligible and pins it as `project.capture`; explicit Capture boundary Summons may make later observations but only within/refining the project `[capture]` authority; standalone Capture also exists outside Ritual execution;"
)
replace_once(
    "docs/persistence-schema-freeze-requirements.md",
    "- **Publish** applies selected immutable state to an external mutable filesystem as an engine-side external transition; it is not Waking effect authority. Promotion does not imply Publish and Publish does not imply Promotion;\n- merge Publish captures the current destination, computes/records a merge result, and only then mutates the destination;\n- force Publish bypasses reconciliation but not preservation: GIWRI-controlled displaced state must become recoverable immutable content before being made unreachable;",
    "- **Publish** applies selected immutable state to an external mutable filesystem as an engine-side external transition; it is not Waking effect authority. The initial boundary-Summon surface is safe/create-only, has no value slots, may route control outcomes, and uses `publish_ambiguous` when external mutation may be partial/uncertain. Promotion does not imply Publish and Publish does not imply Promotion;\n- merge Publish captures the current destination **as an internal preservation step of the Publish transition**, computes/records a merge result, and only then mutates the destination;\n- force Publish likewise owns its preservation Capture internally: it bypasses reconciliation but not preservation, and GIWRI-controlled displaced state must become recoverable immutable content before being made unreachable;"
)

replace_once(
    "docs/principal-and-invocation-provenance.md",
    "- a workflow Waking that immediately causes an effect is causal provenance, not proof that the human or agent that originally started the graph personally performed the effect;",
    "- a workflow operation's immediate causal fact — a Waking for payload execution or a boundary Activation for engine-side Capture/Publish — is causal provenance, not proof that the human or agent that originally started the graph personally performed every downstream operation;"
)
replace_once(
    "docs/principal-and-invocation-provenance.md",
    "WorkflowInvocation\n    graph_instance: GraphInstanceId\n    activation: ActivationId\n    waking: WakingId",
    "WorkflowInvocation\n    graph_instance: GraphInstanceId\n    activation: ActivationId\n    waking?: WakingId    # present for Waking-caused operations; absent for boundary Activation operations"
)
replace_once(
    "docs/principal-and-invocation-provenance.md",
    "For workflow-caused actions, the Waking is the immediate causal fact. GIWRI should retain that causal chain rather than flattening the event into a claim that the principal which originally started the graph personally performed every downstream action.\n\nFor example:\n\n```text\nPublish P9\n    immediate cause = Waking W17\n    executor = E8",
    "For workflow-caused actions, the immediate causal fact is the closest authoritative execution obligation that actually caused the operation. For payload-mediated activity that is a Waking; for an engine-side boundary Summon there is no Waking, so the boundary Activation is the immediate cause. GIWRI should retain that causal chain rather than flattening the event into a claim that the principal which originally started the graph personally performed every downstream action.\n\nFor example:\n\n```text\nPublish P9\n    immediate cause = Activation A17 (Publish boundary Summon)\n    executor = E8"
)
replace_once(
    "docs/principal-and-invocation-provenance.md",
    "why did P9 happen?\n    -> Waking W17 in GraphInstance G4",
    "why did P9 happen?\n    -> Publish Activation A17 in GraphInstance G4"
)
replace_once(
    "docs/principal-and-invocation-provenance.md",
    "**Publish** applies selected immutable state to external mutable state and is an explicit effect.",
    "**Publish** applies selected immutable state to external mutable state as an engine-side external transition. It is not Waking effect authority."
)
replace_once(
    "docs/principal-and-invocation-provenance.md",
    "A Publish/effect-attempt record should distinguish:",
    "A Publish-attempt record should distinguish:"
)

replace_once(
    "docs/waking-host-filesystem-boundary.md",
    "Raw mutable filesystem state should normally enter GIWRI through **Capture**, before it becomes graph dataflow. Capture observes selected mutable state and turns it into an immutable GIWRI value plus authoritative observation.\n\nMutable filesystem state should normally be changed by GIWRI through **Publish**, after an immutable value has been selected for an explicit external transition. Publish is an engine-side external transition with its own attempt/history semantics; it is not Waking effect authority and it is not a Waking receiving a writable alias to the destination.",
    "Raw mutable filesystem state should normally enter GIWRI through **Capture**, before it becomes graph dataflow. GraphInstance admission performs the project Capture exactly once under the project `[capture]` authority before entry Activations become eligible and pins it as `project.capture`; explicit Capture Summons may make later causal observations but only by refining that same project grant. Capture observes selected mutable state and turns it into an immutable GIWRI value plus authoritative observation.\n\nMutable filesystem state should normally be changed by GIWRI through **Publish**, after an immutable value has been selected for an explicit external transition. Publish is an engine-side external transition with its own attempt/history semantics; it is not Waking effect authority and it is not a Waking receiving a writable alias to the destination. The initial boundary-Summon surface is safe/create-only. Future merge/force Publish performs its own preservation Capture internally before any destructive mutation; that requirement is a Publish invariant, not an authored Capture predecessor."
)

replace_once(
    "docs/effect-authority-semantics.md",
    "The authored successor to the retired key — Summon-level `capture` and `publish` as a third authoring dimension, carried by the same `0.3.0` revision — is proposed in `agent-plans/2026-08-29-boundary-summons-plan.md` and recorded in `DEFERRED.md`; the removal above lands with it rather than as a bare deletion.",
    "The filesystem-boundary successor to the retired key — engine-side Capture and Publish Summons as a third authoring dimension, carried by the same `0.3.0` revision — is frozen in [`boundary-summon-semantics.md`](boundary-summon-semantics.md), planned in `agent-plans/2026-08-29-boundary-summons-plan.md`, and recorded in `DEFERRED.md`. `project.capture` remains an instance-admission Capture rather than a hidden Summon, while later explicit Capture Summons are distinct causal observations."
)

replace_once(
    "agent-plans/2026-08-29-payload-user-identity-plan.md",
    "The question of credential residue reopens only if a future feature lets a payload touch a genuine external host path directly — the deferred `--merge`/`--force` Publish modes or a true in-Waking external scope, each gated by `waking-host-filesystem-boundary.md` §4 and `effect-authority-semantics.md` §5 — and `DEFERRED.md` records that trigger with this analysis as its context.",
    "The question of credential residue reopens only if a future feature lets a payload touch a genuine external host object directly inside the Waking. Future merge/force Publish remains engine-side under `waking-host-filesystem-boundary.md` and therefore does **not** reopen Waking credential provenance merely because its mutation semantics become richer. A true in-Waking external-host-object interface is the trigger that requires reopening this analysis."
)

old_deferred = '''## Retire the `effect` binding and land boundary Summons at `giwri_schema = "0.3.0"` (2026-08-29)
- **Deferred from:** `docs/effect-authority-semantics.md` §8 and §10; `docs/waking-host-filesystem-boundary.md`; `docs/state-transition-and-dataflow-semantics.md` §21 ("exact Ritual syntax for Capture or Publish nodes"); `agent-plans/2026-08-29-boundary-summons-plan.md`.
- **Architecture decision:** `effect` is not a filesystem binding kind; Waking effect authority is the resolved Runtime's effect-capable capabilities (today `network`) plus future typed interfaces; persistent filesystem crossings belong to the engine-side Capture and Publish transitions. The authored successor to the retired key is Summon-level `capture = { source, include, exclude }` and `publish = { from, destination, mode }` as a third authoring dimension — boundary Summons, mutually exclusive with `command`, engine-executed as the invoker inside the project root, with no Waking, no sandbox, and a new terminal disposition `effect_ambiguous` for a partial Publish.
- **What remains:** The whole of the boundary-Summons plan, B0–B4: the normative document; the `0.3.0` parser (three-way key exclusivity, forbidden keys on boundary Summons, in-project paths, closed `mode` set, removal of `BindingKind::Effect` and its canonical case, fixture and `worked_example.rs` regeneration); elaboration (`project.capture` as the implicit Capture node performed once per instance, Publish as a leaf, `ambiguous_retry` reading the Runtime alone, deletion of `Origin::External`); execution through the existing `capture` and `publish` modules with the Activation as recorded cause; `why`, an example with a Vigil before its Publish, and final reconciliation.
- **Why deferred:** Removing the retired key without its successor would leave the surface unable to say that a node changes the outside world's filesystem; the two land together so one breaking pre-1.0 bump replaces the pre-alpha shape with its honest form. Implementation is authorized by the plan, not by this entry.
- **Explicitly outside that plan, each its own line when it comes due:** `--merge` / `--force` execution (the `mode` vocabulary is reserved so they arrive additively, with the §2.4 mutation codec of `portable-tree-and-effect-semantics.md`); Publish or Capture outside the project root (a consent/principal decision under `principal-and-invocation-provenance.md`, not a path option); remote-executor boundary Summons (executor-bound by locality); lore names for the two kinds.
- **Until then:** The `0.2.3` parser accepts `effect` and the sandbox converts it through legacy plumbing that materializes nothing; Capture and Publish remain the standalone `giwri capture` / `giwri publish` operations; `awaken` refuses `project.capture` with its existing located diagnostic.
- **Status:** Pending'''
new_deferred = '''## Retire the `effect` binding and land boundary Summons at `giwri_schema = "0.3.0"` (2026-08-29)
- **Deferred from:** `docs/effect-authority-semantics.md` §8 and §10; `docs/boundary-summon-semantics.md`; `agent-plans/2026-08-29-boundary-summons-plan.md`.
- **Architecture decision:** `effect` is not a filesystem binding kind. Waking effect authority is the resolved Runtime's effect-capable capabilities (today `network`) plus future typed interfaces. GraphInstance admission captures `project.capture` once before entry Activations; later explicit Capture Summons are fresh causal observations that may only refine the project `[capture]` grant; Publish Summons are engine-side safe/create-only dataflow sinks with no value slots but ordinary control outcomes; uncertain partial publication is `publish_ambiguous`. Future merge/force Publish owns its preservation Capture internally rather than requiring an authored Capture predecessor.
- **What remains:** implementation B1–B4 of the boundary-Summons plan: `0.3.0` parser/normalizer and removal of `BindingKind::Effect`; GraphInstance admission Capture plus boundary elaboration; engine-side Capture/Publish Activation execution and race-resistant project-root containment; durable `publish_ambiguous` wiring, inspection/examples, and final reconciliation. The frozen GatherPopulation encoding needs a deliberate decision about boundary Summons as expansion templates before its disposition encoding is changed.
- **Why deferred:** removing the retired key and landing its honest filesystem-boundary successor should happen in one breaking pre-1.0 Ritual bump. Architecture/documentation is frozen; implementation still requires explicit authorization under the repository planning rule.
- **Explicitly outside that plan, each its own line when it comes due:** merge/force Publish execution and its future authored mode vocabulary; Publish or Capture outside project authority; remote-executor boundary Summons; direct external host objects inside a Waking; lore names for the two kinds.
- **Until then:** the `0.2.3` parser accepts `effect` and the sandbox converts it through legacy plumbing that materializes nothing; Capture and Publish remain standalone `giwri capture` / `giwri publish` operations; `awaken` retains its current pre-`0.3.0` behavior for `project.capture`.
- **Status:** Pending'''
replace_once("DEFERRED.md", old_deferred, new_deferred)

replace_once(
    "CLAUDE.md",
    "- `docs/state-transition-and-dataflow-semantics.md` — dataflow, bindings, state transitions\n- `docs/execution-identity-and-environment.md` — run identity, environment cohorts, UUIDv7 law",
    "- `docs/state-transition-and-dataflow-semantics.md` — dataflow, bindings, state transitions\n- `docs/boundary-summon-semantics.md` — GraphInstance admission Capture, explicit Capture/Publish Summons, project Capture authority, `publish_ambiguous`, preservation-first Publish\n- `docs/execution-identity-and-environment.md` — run identity, environment cohorts, UUIDv7 law"
)

# This widening is architectural. The frozen GatherPopulation schema is intentionally
# not edited here: the implementation plan must first settle whether boundary Summons
# are legal expansion templates, then evolve that content-identity encoding explicitly
# if publish_ambiguous can appear in a population.

print("=== residual phrases requiring review ===")
needles = [
    "effect_ambiguous",
    "performs it on first reference",
    "project.capture` elaborates to the implicit Capture node",
    "closed set `safe` | `merge` | `force`",
    "Publish is an explicit effect",
    "exact Ritual syntax for Capture or Publish nodes",
    "deferred `--merge`/`--force` Publish modes or a true in-Waking external scope",
]
for p in [Path("README.md"), Path("CLAUDE.md"), Path("DEFERRED.md"), *sorted(Path("docs").glob("*.md")), *sorted(Path("agent-plans").glob("*.md"))]:
    text = p.read_text()
    for i, line in enumerate(text.splitlines(), 1):
        if any(n in line for n in needles):
            print(f"{p}:{i}: {line}")
