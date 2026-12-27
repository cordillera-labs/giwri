# Boundary Summon semantics

**Status:** normative architecture, 2026-08-29; implemented 2026-09-03  
**Scope:** GraphInstance admission Capture, explicit Capture Summons, Publish Summons, the project Capture authority envelope, Publish ambiguity, preservation-first publication, executor locality, and the relationship of these engine-side transitions to ordinary command Summons  
**Non-goals:** Waking effect interfaces such as devices/sockets/IPC; direct host-filesystem access from a Waking; implementation of merge/force Publish; remote-executor boundary operations; changing Capture/Publish codecs or tree identity

The central architecture laws are:

> **Filesystem bindings describe a Waking's private view. Runtime capabilities and future typed interfaces describe Waking external-effect authority. Capture and Publish are engine-side mutable/immutable filesystem transitions. These are separate authoring and execution dimensions.**

> **The project `[capture]` configuration is the maximum authority to import project filesystem state. A Ritual may refine that authority through an explicit Capture Summon; it may never widen or bypass it.**

> **`project.capture` is captured once during GraphInstance admission, before any entry Activation becomes eligible, and remains the pinned instance-initial immutable project state. It is not a hidden or lazily scheduled Summon.**

> **Publish is a dataflow sink, not necessarily a control-flow leaf. It produces no value slots, but consumers may be admitted on its recorded terminal disposition.**

> **Safe Publish is create-or-refuse and therefore needs no preservation Capture. Any future Publish mode that may overwrite or delete destination state must perform its own preservation Capture as part of the Publish transition before destructive mutation.**

---

## 0. Reconciliation and precedence

This document is the controlling semantic source for the boundary-Summon decisions accepted on 2026-08-29. Where older documents still contain narrower pre-decision wording, interpret them through this document until their implementation-facing text is mechanically reconciled.

In particular, this document deliberately resolves these previously open or superseded clauses:

- [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §21 no longer leaves the Ritual semantics of Capture/Publish graph nodes open; this document freezes them while standalone CLI spelling remains open.
- Older state-transition prose calling Publish a generic "effect" means only that it is an externally mutating engine-side transition. It does **not** make Publish Waking effect authority; [`effect-authority-semantics.md`](effect-authority-semantics.md) remains controlling for the word *effect* in the Waking model.
- The preservation-first destination-prestate requirement in `state-transition-and-dataflow-semantics.md` applies to Publish modes that may overwrite/delete state. Safe/create-only Publish has no displaced pre-state and therefore performs no ceremonial preservation Capture.
- `authored-surface-schema.md` remains correct that `giwri.toml` is the single authority for project Capture boundaries and that `project.capture` is instance-initial immutable state. This document makes the consequences explicit: project `[capture]` is the **maximum grant**, explicit Capture Summons only refine it, and the initial Capture occurs at GraphInstance admission rather than first reference.
- The generic terminal-disposition vocabulary is widened by the accepted boundary architecture with `publish_ambiguous`, scoped to Publish boundary Activations. This does **not** silently modify the frozen `GatherPopulation` schema-1 encoding: whether boundary Summons may be expansion templates must be settled before that independent record family can carry the new disposition.
- Merge/force Publish remains engine-side. It does not reopen Waking filesystem authority or Waking supplementary-group/credential provenance merely because Publish gains destructive modes.

This precedence rule is intentionally narrow: it reconciles only the Capture/Publish boundary decisions above and does not reopen unrelated graph, persistence, tree-codec, or Waking semantics in the referenced documents.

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

Admission reports the shallowest project-root nodes that the tracked Capture
grant neither includes nor excludes. It treats each unmapped node as a leaf:
the walk does not open or descend it. The effective `unmapped` policy defaults
to `warn` and becomes `refuse` when either the project or the machine-local
scope demands refusal. The walk writes observed payloads to an unlinked
temporary spool and preserves them to CAS only after the complete walk finds no
unmapped root. If one is found, dropping the spool leaves no source bytes in
CAS and no Capture record is written. The warning and policy are host
observations, not recorded Capture facts. An explicit Capture Summon does not
classify its narrower selection as unmapped and cannot receive a machine-local refusal. The
machine-local file's location and search order are documented in
[`packaging-and-host-integration.md`](packaging-and-host-integration.md).

Bare `giwri status` is the read-only classification report for this same
grant: it lists included, excluded and unmapped host roots, marks only the
fixed `giwri.toml` manifest as project-reserved under included, reports
reachable grant entries that match no host node, and shows the effective
policy with the project and machine-local values' provenance. It prunes
unmapped directories instead of recursively listing unrelated trees. To
classify an authored exclusion beneath one, it probes only that exclusion's
path components; it does not list siblings or read file/link contents. If a
component cannot be inspected or descended, descendant entries remain unknown
rather than being reported unmatched. Status does not preserve content, create
the engine substrate, or record anything. Under effective `refuse`, an unmapped
root makes the completed report exit nonzero, just as it prevents admission
Capture from being recorded.

`project.capture` remains the reserved producer-like reference used by ordinary immutable input binding, but it is not a Summon terminal-disposition source: no admission condition can name its disposition. Every consumer in the instance sees the same pinned immutable value.

A command Summon may be an entry whether or not it consumes `project.capture`. An explicit Capture Summon may also be an entry. GIWRI does not require authoring a ceremonial Capture node merely to start a graph because the instance-initial Capture already exists at admission.

---

## 3. Project Capture authority is the grant; Capture Summons refine it

`giwri.toml` remains the single authority for the project's Capture boundary. Its `[capture]` include/exclude path-scope algebra defines the maximum mutable project state GIWRI may import for Ritual execution.

**The grant is the explicit `include` set.** `include` is required: a manifest that states none states no boundary, and is refused rather than admitting the whole root. The fixed `giwri.toml` manifest is the one project-owned addition to the grant and is not authored:

- **The manifest always participates.** `giwri.toml` is captured whatever `include` says, and its proper ancestors are traversed to reach it. Without that, an admission Capture could not be read back against the grant that produced it. An `exclude` reaching the manifest does not parse, so this exception is an invariant of every parsed configuration. Every `[ritual.<alias>].path` is ordinary project content: the effective grant must include it, and an exclude that removes it makes the binding invalid. A directory-valued binding adds no authority; any subtree it observes must be explicitly covered by `include`.
- **The resolved reserved set travels with the observation.** It is recorded on the Capture record's source evidence, so a reader re-derives the boundary from the record alone.

A Summon reserves nothing of its own. It observes the project-reserved manifest only when its selection names it. A bound Ritual path is observable only when both the project grant and the Summon's selection authorize it, so selecting a binding can never widen the project grant. Refinement validation otherwise applies the same grant `exclude` relation as before.

**A `tree` slot and a Publish destination pre-state are not project Captures.** Both take their whole subtree through the engine's `WholeRoot` boundary: the binding algebra already decided what is in a `tree` slot's view, and the project's `[capture]` grant has no authority to make an unrelated Publish destination unrecoverable. Neither reads the grant, and neither may be narrowed by it.

An explicit Capture Summon is a later causal observation inside that grant. It may select a narrower source subtree and may further narrow it with the same path-scope include/exclude vocabulary. It may not:

- capture outside the project root;
- author an include outside the project Capture grant;
- undo or bypass a project-level exclusion;
- capture `.giwri`, `.git`, CAS/registry state, or another engine-reserved path;
- turn path spelling, a symlink, or another alias into authority the project did not grant.

The effective explicit Capture boundary is therefore a refinement of the project grant, never an independent grant. Static path-scope widening is a located validation error; alias/symlink escape discovered only against live filesystem state is an execution refusal.

Capture include/exclude entries are path scopes, not glob patterns. A trailing slash is insignificant under the existing Capture grammar; wildcard strings such as `*.o` do not acquire glob meaning merely because Capture becomes a Summon kind.

### 3.1 Where the boundary relation is stated

The Capture boundary relation — what an authored `[capture]` table says about one project-relative node — is **stated once, in the authored-grammar crate**, as `crates/giwri-grammar/src/capture_disposition.rs`. It is a pure function of the authored table and the node: `disposition(capture, node)` answers `Included`, `Traverse`, `Excluded` (naming the authored entry that removed the node), or `Unmapped` — a node the grant neither includes nor excludes nor is an ancestor of an include of.

The relation is stated there because `giwri.toml` is the single authority for the boundary (§0), so the boundary's meaning belongs beside the table that carries it rather than beside any one consumer of it. Three consumers ask it and none restates it:

- **validation** — `capture_refinement.rs` decides whether an explicit Capture Summon refines the project grant or widens past it;
- **traversal** — `giwri-engine`'s admission walk composes the relation with its own descent policy, and composes two boundaries (grant and selection) by conjoining their answers;
- **authoring feedback** — `Capture::useless_narrowing` reports an authored include some exclude empties.

What the executor owns is *descent*, not algebra: whether a directory is entered, whether a subtree is listed, and what is preserved from it are questions only a walk has, and the walk answers them from the relation's answer rather than from a second reading of the authored table. Admission reports `Unmapped` separately from `Excluded` while treating both as "nothing here participates": an unmapped node is one the author has not spoken for, and admission does not look inside it.

The composed walk answer retains an exclusion's origin. An authored index is
identified as belonging to the project grant or to the explicit selection;
when no authored exclude removed the node, the answer names which side left it
unmapped. Grant reasons take precedence when both sides remove the node. This
origin is an engine-side explanation of the composition, not another rule for
interpreting either authored table.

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
- produces exactly one immutable `tree` slot, whatever kind the source names: a directory source produces the tree beneath it, and a file source produces the single-entry tree holding exactly that file (§4.1). A source that is neither — a symbolic link above all — is refused at execution by kind, before a byte of it is read;
- records a real `CaptureRecord` caused by the boundary Activation;
- may be an entry or may occur later in the graph after ordinary control dependencies;
- resolves `resolved` when the Capture observation is durably recorded, or `execution_failed` when the source cannot be observed/imported under the declared authority.

### 4.1 What a source names, and what it preserves

A Capture source is a project-relative node, and that spelling encodes no kind: `results/` and `results/report.json` are equally ordinary sources. The engine resolves the source's own final component against the held descriptor of its parent rather than descending it, and preserves accordingly:

```text
directory source -> the subtree beneath it, under the effective boundary
file source      -> the single-entry tree holding exactly that node
anything else    -> refused by kind, before a byte of it is read
```

A file-valued source is observed by the same walk that would have observed it as an entry of its parent — same closed kind vocabulary, same owner-execute bit, same refusals — so the two agree on identity and only the tree that names it differs.

Anything else is a refusal. A symbolic link, a socket, a fifo, and a device node have no `tree` or `file` value for the slot to match, and honouring an alias would be worse than an omission: it would let path spelling, rather than the project grant, decide which content leaves the project. That is the same live-state refusal §3 states for an alias discovered against the filesystem rather than against the authored text.

Two separate Capture Activations may converge on the same content identity when the observed bytes are equal while retaining distinct Capture observation identities.

This role is intentionally different from the instance-admission Capture: the latter establishes one stable initial project fact for the whole GraphInstance, while an explicit Capture Summon deliberately asks for a later observation at a particular causal position.

---

## 5. Publish Summons

A Publish Summon applies one immutable value to a mutable project destination through the engine:

```toml
[ritual.summon.release]
publish = { from = "build.artifacts", destination = "dist/" }
```

That form is **safe/create-only**. One other form is authored, a merge into the project's own root:

```toml
[ritual.summon.release]
publish = { from = "build.work", destination = ".", mode = "merge", base = "project.capture" }
```

It merges a tree three ways ([`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §13.2) against the admission Capture and what the root holds now. The base is written rather than assumed, and each key admits only the value shown. A merge whose sides disagree changes nothing and settles `publish_conflict`. Nothing was displaced, so a consumer may resolve the conflict and a later Publish may follow it. Force, and merge into any other destination, remain standalone CLI operations (`giwri publish --mode`), so a Ritual cannot express a mode the boundary would have to refuse.

A Publish Summon:

- is distinguished from command and Capture by a mutually exclusive `publish` key;
- consumes exactly one upstream `file` or `tree` value through `from` on the ordinary resolved-value dataflow path;
- executes in the engine under the invoking host credentials, with no Runtime, sandbox, Waking, filesystem binding, timeout, `ambiguous_retry`, or reuse substitution;
- has no slots and therefore produces no downstream value edge;
- records a terminal disposition that consumers may name in `after` or `when`, and that `<publish>.disposition` delivers as a fact;
- records a `PublishAttempt` caused by the boundary Activation;
- is executor-bound to the host containing the project root.

Publish is therefore a **dataflow sink**, not a graph-theoretic leaf. A later node that needs the immutable value binds the original producer; it never reads "the files that were published" back as an implicit graph value.

V1 Publish destinations are project-root-relative. `.giwri`, `.git`, CAS/registry state, and other engine-reserved paths are invalid destinations. Runtime containment checks must be race-resistant: validation of path spelling is not a substitute for an execution mechanism that prevents a mutable symlink/path race from escaping the authorized root.

### 5.1 The descriptor-anchored walk, and what it settles

Both boundary crossings resolve paths through one primitive, `giwri_threshold::anchored_walk`: an **anchor**, which is a directory the walk holds open, and a descent that resolves exactly one component at a time against the descriptor it is holding. The mechanism lives in the operating-system boundary crate rather than in the engine because a name resolved twice is a defect of the same kind wherever it happens — the sandbox helper's scope binding is the second place GIWRI has it — and `docs/engineering-rules.md` records the test that put it there. Nothing the walk has inspected is ever resolved again — the descriptor a descent produced is the descriptor the creation writes through, and a file's mode is applied to the descriptor the exclusive creation returned. That is the execution mechanism the paragraph above requires; path spelling remains the static half.

Three consequences are settled rather than incidental:

**The anchor for a standalone `giwri publish --to`.** An absolute destination is anchored at the filesystem root and a relative one at the process working directory — the two anchors the operating system itself uses, so the destination a person types means what it has always meant, and the recorded destination evidence stays byte-identical to what they wrote. There is no separate "resolve the deepest existing ancestor" step: that point is simply where the walk stops descending held descriptors and starts creating relative to the last one. For an engine-executed boundary Summon the anchor is the project root instead, with the same discipline below it.

**A symbolic link anywhere along a Publish destination — an ancestor included — is a recorded collision refusal, not a path Publish resolves through.** This is deliberate rather than a limitation of the mechanism. Publish coexists with what is already at a destination; a link is something already there, and following one would let whatever a link points at decide where an effect lands. The refusal is recorded as an ordinary collision, so "GIWRI declined to publish through your symlink" is a historical fact rather than an error somebody has to reproduce.

**Containment is what the walk guarantees; a single instant is not.** The anchored descent proves that every node a Capture observes is a node beneath the anchor the invocation opened — no link redirects it out, no rename relocates it, and the descriptor a step inspected is the descriptor the next step reads. That is a statement about *where* the observed bytes came from, and it is the whole of what the walk claims. It is not a statement that the observed tree is the project as it stood at one moment.

A project mutated while a Capture is running yields a tree that is a valid **interleaving** of the states the project passed through, not a photograph of any one of them. A file rewritten after the walk has passed it is preserved as it was; one rewritten before the walk reaches it is preserved as it became; a directory gaining an entry mid-walk may contribute it or not according to where the walk had reached. Every one of those bytes really was in this project, and no arrangement of them need ever have existed all at once.

This is deliberate and it is not a defect to be fixed by a lock. A Capture observes a mutable root that GIWRI does not own and that the operator is free to keep working in; the alternatives are freezing somebody's working tree for the duration or refusing observations that a concurrent editor touched, and neither is a bargain worth making for an operation whose whole purpose is to record what is there. What the operator gets instead is an honest identity: the recorded `TreeDigest` names exactly the bytes that were preserved, so a tree assembled from an interleaving is still a tree that reproduces, verifies, and can be reasoned about afterwards. It simply may not correspond to a moment.

The same-user bound of §7.1 applies here for the same reason: an actor deliberately racing the walk is not what this addresses, and coherence is not a defence against one. What is addressed is the ordinary case — an editor saving, a build running, a sync daemon writing — and there the answer is that the result is a real subset of real states rather than a corrupted one.

**The engine-reserved names are one vocabulary applied at a stated depth.** The names themselves are the authored Capture vocabulary and are not restated anywhere: a project-relative node whose first segment is reserved has no `CapturePattern` spelling at all, which is the same rejection that stops an author from listing one. What a walk chooses is only *where* that applies — at the first segment for a project-anchored walk, which is the whole-project Capture behavior and leaves a nested `sub/.git` as ordinary content; or at every depth for an operator-anchored walk whose anchor may sit above a project, where a nested engine-private directory is some other project's state rather than content. The engine-private-root classifier (`EnginePrivateRoot::classifies`, which knows only `.giwri`) is a strict subset of that vocabulary, not an equal of it; where the two meet, the wider capture vocabulary governs.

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
- diagnosis, Capture, notification, or human-review Summons may be admitted on it (`when = { producer = "<publish>", disposition = "publish_ambiguous" }`);
- a second Publish must not be admitted automatically from `publish_ambiguous` as a retry/recovery shortcut. Validation refuses a Publish Summon any of whose admission alternatives an upstream `publish_ambiguous` can satisfy, directly, through `.disposition`, or through a cohort outcome that counts it ([consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §7.3).

A boundary crossing that does not resolve — a Capture that never observed, a Publish refused before it reached an outcome, and an ambiguous Publish alike — records a `BoundaryFailure` beside its terminal disposition, in one transaction. That record states which crossing it was, the authored source pattern or destination path it was aimed at, the typed refusal, and the destination paths it had established. It is annotation and never control: the terminal disposition remains the fact the frontier is reconstructed from, nothing reads this family to decide anything, and a history recorded without it resumes identically. What it exists for is the operator question after a restart — for an ambiguous Publish, the established paths above are exactly the progress facts a diagnosis Summon needs, and they survive the process that established them.

This is separate from Waking `ambiguous_retry`. No Waking exists, and the uncertainty concerns the mutable destination relative to the Publish intent rather than whether an arbitrary payload process may have exercised external authority.

Safe Publish consumes one immutable **file or tree**; neither the Summon surface of §5 nor the standalone operation is tree-only. Standalone invocation selects the source by `ContentRef` — a bare 64-hex content id or a full canonical digest — and dispatches on the resolved logical kind:

```text
file  -> create exactly one destination file, create-only, byte-exact;
         a bare file-content value carries no intent flags, so it publishes
         at mode 0644 — an executable single file is published from the
         tree that records its bit
tree  -> the safe tree Publish above, unchanged
other -> refused before any external mutation, naming the kind
```

Collision refusal is unchanged for a file source: an occupied destination is established and refused before mutation. A file destination the pre-flight found absent but whose creation the kernel then refuses — an unwritable parent, or a lost race — records the same truthful partial outcome a one-node tree attempt would: the created paths listed exactly (for a single file, truthfully empty), the refusal named.

`execution_failed` is used only when the Publish attempt can establish a failed outcome without uncertain external mutation. If the engine cannot establish that distinction, it must prefer `publish_ambiguous`.

---

## 7. Merge/force Publish owns its preservation

The existing preservation-first law remains unchanged:

> **GIWRI must not irreversibly overwrite or delete mutable state under its control until the exact displaced state is recoverable through recorded immutable GIWRI content or equivalent preservation staging that will be recorded before becoming disposable.**

For the destructive Publish modes, this is an invariant of **Publish itself**, not an authored graph precondition that users must remember to wire.

Conceptually:

```text
merge Publish
    source immutable value
        |
    internal Capture of current destination
        |
    preserve + record destination pre-state
        |
    compute/preserve merge result
        |
    mutate destination

force Publish
    source immutable value
        |
    internal Capture of displaced destination state
        |
    preserve + record destination pre-state
        |
    mutate destination
```

The preserved pre-state is real durable immutable GIWRI content and is causally associated with the `PublishAttempt`, but it is not an authored Capture Summon and does not create a graph value edge unless a future explicit interface deliberately exposes one.

The **full Capture-observation form** of that preservation — a `CaptureRecord` with source-root evidence beside it — is scoped to a future authored boundary mode operating inside project Capture authority. A standalone destination-anchored preservation records **no `CaptureRecord`**: source-root evidence structurally carries project-configuration facts, and an arbitrary destination on somebody's filesystem has none, so recording one would be a false statement about where the content came from. What is recorded instead is the preserved pre-state tree in the CAS and a digested `preserved_pre_state` member on the `PublishAttempt` that names it — which is exactly what §15 of [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) asks for: the displaced state recoverable through recorded immutable GIWRI content.

The preservation is also **grant-independent**. The project's authored `[capture]` boundary governs what a Capture of the *project* takes; it has no authority to make a file at somebody else's destination unrecoverable. Preservation is the data-loss law, and the data-loss law is absolute. A merge into the project's own root preserves only the paths its base and target name, because those are the only paths it can displace ([`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) §13.2).

If preservation cannot be completed, destructive mutation must not begin.

Safe Publish is different: because it never overwrites or deletes existing state, there is no displaced pre-state to preserve.

### 7.1 Concurrent writers, and what the destination protocol closes

A Publish destination is an ordinary directory on somebody's filesystem, and other processes may write to it while an attempt is running. The threat model is bounded and worth stating exactly.

**Out of model: a same-user adversary.** A hostile process running as the invoking user can attach a debugger to the engine, read and write its memory, replace the binary it re-executes, and rewrite the destination after the attempt finishes. Nothing a filesystem protocol does inside the engine is a defence against that, and this document does not claim one.

**In model: an uncoordinated concurrent writer.** Editors, build tools, sync daemons, and a second GIWRI invocation all write to shared directories without malice and without coordination. Against those, the obligation is the preservation-first law above: GIWRI must not delete, displace, or settle away a node it cannot prove is the one it is answerable for.

Proving that a name still refers to the intended node and then acting on that name are two operations, and a replacement made between them is acted on instead — so no ownership check placed before a destructive step closes the gap, because the check and the step address the same *name*. The engine therefore takes the contested name under a private one first, in a single atomic kernel operation, and proves what it took under that private name: the object proved and the object acted on are the same object by construction. Proven, it is removed or staged under the private name. Not proven, it is put back exactly where it was found and the entry is reported retained.

Where the host filesystem has no atomic exchange, the engine falls back to a plain no-replace move aside. The move is still atomic and still destroys nothing, but the restore can be refused by a name a concurrent writer has retaken in the meantime. That case degrades to preservation-first ambiguity: the entry is retained under an engine-private staging name, that path is named in the outcome, and the attempt reports `publish_ambiguous` rather than a clean result. A degraded protocol may report less certainty; it may never report more.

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

The parser, normalizer, and elaboration of this surface landed at `0.3.0`, together with the instance-admission Capture of §2. The engine-side *execution* of a boundary Activation has since landed beside them: the `invoke` decider forks on the boundary kind before any Runtime is consulted, an explicit Capture performs a fresh authorized observation inside the refined project grant and supplies its one tree slot, and a safe Publish applies one immutable value to a project-relative destination and terminalizes `resolved`, `execution_failed`, or `publish_ambiguous`. Both record their crossing under the boundary Activation as immediate cause, with the executor that performed it, and create no Waking. The race-resistant containment §5 requires is the descriptor-anchored walk of §5.1, which both crossings resolve through.

Two consequences are worth stating explicitly, because they are what a boundary Activation has *instead* of a Waking's machinery:

- A resolved Capture records no separate terminal disposition. The durably recorded observation is the operation, so the `CaptureRecord` caused by the Activation is its resolution fact, and restart derives the Activation's resolved state from that record's own cause. No `ActivationResolution` is minted — its basis names a Waking, and there is none.
- Every other boundary disposition records an ordinary `TerminalDisposition` with no Waking behind it, through the one preserve-then-admit sequence every Waking-free terminal disposition is recorded by.

On the consumer-declared surface (`giwri_schema = "0.6.0"`, the only accepted schema) a boundary Summon is admitted by an ordinary `AdmissionDecision` (a Publish's input set pins the source fact it publishes), crosses in the engine with none of a Waking's machinery, and settles exactly as above. A boundary Summon may not be a fail-fast group member there, because group settlement arbitration stages and stops Wakings and a crossing has none.

The standalone `giwri capture` / `giwri publish` operations are the same implementations reached from a direct invocation rather than a workflow one; the difference between them and a boundary Activation is the recorded cause and the executor, not the transition.

The `file` half of §4's slot law is not executable at `0.3.0`: the `CaptureRecord` family names a tree, so a Capture Activation fills a `tree` slot whichever kind its `source` names. A regular-file `source` is therefore observed — as the single-entry tree that file selects — while a Summon declaring a `file` slot is refused before the filesystem is consulted at all, terminalizing `execution_failed` with a diagnosis naming the mismatch rather than recording a value of a kind the record cannot state. A `source` of neither kind — a symbolic link, which the descent never follows, or a socket, fifo, or device node — is refused by kind rather than dying on a bare `ENOTDIR`. See `DEFERRED.md`.

---

## 10. Conformance

The architecture is satisfied when:

- GraphInstance admission performs exactly one project Capture before entry Activations become eligible and pins it as `project.capture`;
- `project.capture` timing cannot vary with first consumer or scheduler order;
- project `[capture]` remains the maximum Capture authority and explicit Capture Summons only refine it;
- Capture grammar remains path-scope based, not glob based;
- an explicit Capture Summon can be an entry or later graph node and records a fresh Capture observation per Activation;
- filesystem bindings remain exactly `read` / `edit` / `create` / `scratch` and contain no generic effect case;
- a Publish Summon has one immutable source, no output slots, and a recorded disposition consumers may be admitted on;
- no Publish Summon can be admitted automatically on an upstream `publish_ambiguous`;
- a boundary Publish without a `mode` is safe/create-only and takes no pre-state Capture;
- a merge Publish into the project root changes nothing on a conflict and settles `publish_conflict`;
- collision refusal that made no external mutation is `execution_failed`;
- uncertain partial external mutation is `publish_ambiguous` and is never automatically replayed as another Publish;
- merge/force Publish performs and records its own preservation before destructive mutation rather than relying on an authored predecessor;
- `.giwri` / `.git` and other reserved state cannot be Capture/Publish targets;
- boundary operations are engine-side and do not create Waking host-filesystem authority or Waking credential provenance.
