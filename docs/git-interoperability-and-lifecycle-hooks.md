# Git interoperability and generic lifecycle hooks

**Status:** draft; exploratory design note. Not normative semantics and not a milestone commitment. [`technical-spec.md`](technical-spec.md) § *Project state, configuration, and Git coexistence* is authoritative for the coexistence model; this note carries prior art, rationale, and proposals that are not yet settled  
**Scope:** why external tooling layers on Git rather than replacing it, the shape an inbound push would have to take to be a Capture and how a Chronicle could be explicitly bound to a ref, which Git/forge failure modes are worth answering, how the tentative hook shape relates to the coexistence model already settled in the technical specification, the case for lifecycle hooks being generic rather than Git-specific, the hooks-versus-declared-effects trade-off and where hook stance is declared, why GIWRI commands are unavailable inside an execution view, and why reusable components need no recursion mechanism  
**Non-goals:** replacing Git for ordinary source control, freezing CLI syntax, specifying a forge integration, committing to a hosted service, restating the coexistence model in [`technical-spec.md`](technical-spec.md), or weakening the authority rule in [`experimental-version-control.md`](experimental-version-control.md)

This note records a design discussion about GIWRI's relationship to Git. It is written to be revisited, not to be enforced.

## One source for the coexistence model

There must be exactly one place that states what GIWRI's Git behavior is. Today that place is [`technical-spec.md`](technical-spec.md) § *Project state, configuration, and Git coexistence*, and this note is subordinate to it.

> **Where this note and the specification appear to disagree, the specification is correct and this note is stale.**

This note therefore states no Git behavior of its own. Where behavior is already settled, § *What the technical specification already settles* cites it and does not restate it. What remains here is the material the specification has no genre for: prior art, the reasoning behind a choice, alternatives considered and rejected, and proposals that are not yet decisions.

**Intended end state.** `technical-spec.md` describes itself as a repository-local architecture snapshot aligned with the normative semantic documents, and every other detailed semantic area already lives in a normative companion beside it. Git coexistence is the outlier. Once the hook design settles and the current milestone work stops editing that section, the coexistence semantics should move out of the snapshot into this document, which then becomes a normative companion, leaving a condensed summary and a pointer behind. That produces one source organized the way every other area already is. Until then the specification holds the semantics and this note holds the reasoning.

## The authority rule

The existing authority rule is unchanged and is the premise of everything below:

> **Git may be an origin or interoperability layer. It is not GIWRI's historical authority.**
> — [`experimental-version-control.md`](experimental-version-control.md)

**History vocabulary.** This branch now follows the accepted vocabulary in [`history-identity-vocabulary.md`](history-identity-vocabulary.md). A **Grimoire** is the enduring history envelope for one evolving workflow, not a category containing several Rituals. Its immutable authoring observations are **RitualRevisions**; named maintained continuations through that revision graph are **Bloodlines**, each nominating a **Scion**. A **Chronicle** is instead a named maintained ProjectState history whose selected revision is its **Quill**. Grimoire/Bloodline/Scion and Chronicle/Quill are independent state domains. The earlier exploratory wording in this note that used Grimoire for a family of related Rituals and said it accumulated Chronicles is superseded.

## The pattern worth copying

Every successful tool that improves on Git has done the same thing: it kept Git for the ecosystem and owned one layer above it. None of them rebuilt the ecosystem.

The ecosystem is the expensive part. Three-way merge quality, blame, editor integration, CI runners, hosting, review interfaces, and the long tail of tools that shell out to `git rev-parse` represent decades of accumulated work. A version-control system that cannot interoperate with that tail pays for it in adoption regardless of how much better its data model is.

GIWRI is in a favorable position here, because it does not need Git's ecosystem for its own correctness. It needs Git only where GIWRI state must be legible to ordinary software tooling and to humans who have never installed GIWRI.

## What other tooling does about Git's failings

| System | Relationship to Git | What it fixes | Where identity lives |
|---|---|---|---|
| Gerrit | Git is storage; Gerrit owns a ref namespace | Change identity, dependent chains, review as a first-class object | **In-band**: a `Change-Id` trailer in the commit message |
| GitLab | Forge | Retargets open merge requests when their target branch merges | Branch names |
| GitHub | Forge | Best-effort retarget of dependent pull requests | Branch names |
| Graphite | Client plus hosted service over GitHub | Stack creation, restacking, correct base refs, branch cleanup that understands squash | **Sidecar**: local metadata and service state |
| Sapling | Own client and local format; Git as remote | Stacks, rebase-safe change identity, better large-repo behavior | Own commit identity, exported to Git |
| Git LFS | Bolted-on second object store | Large binary payloads | Pointer files in the tree |

Two lessons come out of the table.

**The failures are one failure.** Git has no durable identity for a *change*, only for a tree and for a commit with parents. Rewriting history destroys every identity, so tooling above Git must guess by name or by reachability, and both guesses fail. The observable symptoms look unrelated but are not:

- `git branch -d` refuses a squash-merged branch, because the branch's commits are not ancestors of the target even though their content landed. Reachability cannot see content equality.
- A dependent pull request is closed rather than retargeted when its base branch is deleted on merge, because the dependency was only ever a branch name and the name is now gone.

Gerrit has neither symptom, and not because it reasons better about branches. It is because `Change-Id` survives rebase, cherry-pick, amend, and reformatting.

**Where identity lives decides whether the layer can desynchronize.** Gerrit's identity is inside the commit message, so it survives operations performed by tools that have never heard of Gerrit, and there is no reconciliation step because there is nothing to reconcile. Graphite's identity is beside the object, so it desynchronizes whenever a user runs plain Git, which is why its `sync` command exists and why that command is where its failures concentrate.

> **Interoperability metadata that lives beside the object requires reconciliation. Interoperability metadata that lives inside the object does not.**

Git LFS is the same lesson in the payload dimension. It is unsatisfying precisely because it is a second, weaker object store attached to the side of the first, with its own identity, its own transport, and its own failure modes. GIWRI's payload-sparse replica model is a better answer to the same problem and should not be surrendered to a Git projection.

## What GIWRI already has that Git lacks

These are properties of the existing architecture, not proposals:

- **Immutable content identity and Merkle project states.** Content equality is decidable, so the squash-style question ("did this content land?") is not a reachability guess.
- **Explicit project-state ancestry, and Chronicles only where selection matters.** See [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md). Dependency between states is a recorded fact rather than a branch name.
- **Immutable workflow history, execution, and provenance records.** Git records the resulting tree and nothing about what produced it. GIWRI records the exact RitualRevision (called `DefinitionRevision` in the transitional M1 implementation), the resolved inputs, the environment cohort, the observations, and the outcome.
- **Displaced state is recoverable before it is lost.** [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md) already requires that GIWRI must not irreversibly overwrite or unlink mutable state under its control until the displaced state is recoverable as immutable GIWRI content. Git has no equivalent guarantee for working-tree state.

The last point deserves emphasis, because it inverts the intuition that Git is the safe system and GIWRI is the experimental one. A safe Publish is strictly more careful with the working tree than `git checkout` is.

## What the technical specification already settles

[`technical-spec.md`](technical-spec.md) § *Project state, configuration, and Git coexistence* is the existing normative position. This note is additive to it and does not restate it. The parts that bound everything below:

- **Ownership domains are separate.** Workflow execution does not mutate the project root by default; the live root is external mutable state and therefore an explicit effect.
- **Capture participation is decided by `giwri.toml` alone.** There is deliberately no `.giwriignore`. Git metadata may inform sensible defaults, but the semantic input set stays explicit, and ignored or untracked content must not silently become a semantic input.
- **Git provenance at Capture is already required.** Starting commit, current ref or detached-HEAD state, dirty-state summary, and relevant index/submodule/LFS information are recorded as observations. They explain where a Captured state came from; they do not replace `ContentDigest`.
- **The observed repository never chooses what runs.** A Captured project carries its own Git configuration and its own attributes, and several of those name programs Git will spawn — `core.fsmonitor` before an ordinary read, and a `filter.<driver>` clean program whenever a status query re-hashes a worktree path whose attributes select one. Provenance is therefore observed with those doors shut: the attribute source is pointed at the repository's own empty tree, so no path acquires a filter attribute and no driver is selected however the repository defines it; `core.fsmonitor` and `core.pager` are forced; and the status query runs without optional locks, so the refresh it performs is never written back to a repository GIWRI does not own. Where the installed Git is too old to be told where attributes come from, provenance is *absent* rather than taken unguarded — absence is an ordinary answer here, and an annotation is never worth executing a program the observed project chose. The cost is accepted deliberately: a path Git would have cleaned before comparing (an LFS pointer, most visibly) may be counted as changed in the dirty summary, and the dirty summary is annotation, not identity.
- **Publish safety is optimistic concurrency against an expected preimage.** If a run Captured `A` and produced `B` while the live root independently moved to `C`, GIWRI must not silently replace `C` with `B`: identify the preimage, compare, apply only when compatible, otherwise refuse or reconcile explicitly, and never discard unrelated live changes.
- **Publish destinations are already plural.** The current working tree, a new Git branch, a new Git worktree, or another explicitly selected filesystem target.
- **Publish is an ordinary action, not a privileged node role**, whose contract includes an explicit project-root or Git-repository effect. Commit, reset, checkout, ref mutation, branch deletion, and push against the real repository are external effects.
- **A third Git seam exists beyond Capture and Publish.** § *Git-aware private execution views* anticipates giving an Activation private HEAD, index, refs, and working-tree state so agents can run `git status` and `git log`, under the rule that Git mutations inside a private view must not touch the user's live repository unless an explicit effect was declared.
- **The near-term rule** is to integrate with Git deliberately without making Git necessary to GIWRI's internal state model.

## Tentative integration shape

There are three seams, not two. The private execution view faces inward and is the specification's concern. The two that face outward are the operations that already cross the mutable boundary, and they are where external systems attach.

```text
mutable project root  --Capture-->  immutable CAS / project state
immutable project state  --Publish-->  working tree | new branch | new worktree | other target  [+ Chronicle]
```

The mapping to Git is direct, and it is direct because these are the same two directions Git itself crosses at the index boundary:

- **Import from Git needs no separate operation.** The Git work tree *is* the mutable project root, so importing is Capture. What Capture takes is still decided by `giwri.toml`, not by what Git happens to track.
- **Export to Git is a Publish plus an ordinary Git commit.** A Chronicle corresponds roughly to a branch, so attaching a Publish to a Chronicle and committing on a branch line up without translation.

**Prefer a Publish destination that is not the live working tree.** Publishing to a new branch or a new worktree is already an allowed destination, and it removes the whole class of hazards that come from writing the directory Git is watching. The working-tree destination remains useful for an interactive loop, but it should not be the default shape of an export.

### Capture and Publish are not symmetric hazards

Capture observes the mutable root and does not write to it. A Capture hook is advisory, and a failure there is recoverable by definition.

Publish writes its destination. When that destination is the live working tree, Publish is a checkout performed by a system Git has no knowledge of, and Git cannot distinguish a Publish from a human editing several hundred files.

This needs no new safety machinery. The preimage rule above already answers it, and a Git-backed destination is one instance of it: the recorded preimage is the commit and dirty-state summary observed at Capture, and the comparison is against the destination's current commit and dirty state. Framing it that way keeps one safety model instead of two, and avoids a Git-specific precondition drifting away from the general one.

Because workflow nodes are isolated and Publish is the only writer to the mutable root, there is no concurrent-mutation hazard inside a run. The residue is ordinary and small: serialization between two Publish operations targeting one destination, and a human or editor touching the destination out of band. A preimage comparison is sound under a single writer, which it would not be under many.

### Export is lossy in the direction that matters

A Git commit preserves the tree and discards the provenance. That is precisely the information GIWRI exists to keep, so the export path should carry an identity forward rather than assume the Git side is disposable.

The Capture direction is already covered: Git provenance is recorded as an observation on the Capture. The export direction is not.

**Record the identity in-band on export.** An exported commit should carry the project-state or instance identity as a commit-message trailer. A trailer survives rebase, cherry-pick, amend, and forge-side squash, so the Git-side commit remains traceable to the run that produced it by someone who never installs GIWRI. This is the Gerrit lesson applied to GIWRI's own identities, and it costs one line per commit.

The trailer is the cheapest useful thing in this note. It is not integration; it is evidence, and it makes the answer to "which run produced this commit?" survive in a repository that GIWRI may never see again.

## Inbound pushes are a Capture, and a bound Chronicle may advance

The two seams above assume the mutable project root is a directory GIWRI observes. There is a second way mutable state can arrive: a Git repository that GIWRI itself serves as a remote, into which someone who has never installed GIWRI pushes. Nothing in this section is settled; it is the shape a push would have to take to fit the model that already exists, written down so the model is not bent later to fit a push.

**A push is a Capture with a different codec.** The pack that arrives is mutable external state crossing into immutable recorded state, which is exactly what Capture is. The objects become content-addressed payload, the pushed tree receives a tree identity through the same Capture path a directory import uses, and the push is recorded as an observation with provenance. What Capture takes is still decided by `giwri.toml`. Git's own `pre-receive` and `post-receive` are the natural validate-then-record points, so no new lifecycle is needed.

**Two identities arrive with every push, at different strengths.** The transport identity is whoever the served remote authenticated, by key or token, and it is strong attribution for the push. The author and committer fields inside the commits are self-reported and may say anything; they are recorded as a claim at the weaker strength [`principal-and-invocation-provenance.md`](principal-and-invocation-provenance.md) already provides for, and a signed commit may raise it. The served remote never promotes the weak claim to the strong one.

**Without a binding, a push records and nothing advances.** The objects and the tree exist as facts, the pushed ref is a recorded proposal that a Chronicle could later select, and no maintained lineage moves. This is the default because it is the only behavior that needs no policy.

### A Chronicle may carry an explicit binding to a ref

The open question below asks whether a Chronicle maps to a Git branch strongly enough to synchronize. The answer this note proposes is: never by name, and only by an explicit recorded fact on the Chronicle that names the ref it is bound to and the policy that binding carries. Name-based inference is the coupling this note exists to avoid; a recorded binding is a decision someone made, with provenance.

With a binding in place, one push composes Capture and Promotion, the way [`bloodline-advancement-semantics.md`](bloodline-advancement-semantics.md) already allows a convenience action to compose Record and Advance. Recording the tree and advancing the Chronicle's Quill remain separate facts even when one push causes both. The correspondence to Git's protocol is close enough that nothing needs translating:

- A push is a compare-and-set from an old ref value to a new one. That old value is the observed frontier of [`project-state-lineage-and-selection.md`](project-state-lineage-and-selection.md) § *Promotion / Advance is the selection event*: the pusher's parent tree is the Capture of the Quill they observed.
- A fast-forward push is ordinary ancestry-monotonic advancement.
- A branch deletion against a bound ref is a request to Inter the Chronicle, and the resurrection ambiguity that document already describes covers a deletion racing a push.
- A ref moved by any other means does not move the Quill. Refs remain a projection of selection, never its source.

**The one real choice is the non-fast-forward push, and the binding carries it.** Git refuses a non-fast-forward push; GIWRI records rival claimants and asks for the succession to be settled. Both are legitimate, and neither should be imposed on the other silently:

- *Refuse* mirrors Git. The pusher sees the familiar fetch-first rejection, the objects are still recorded, and the Chronicle does not change.
- *Rival* mirrors GIWRI. The push is accepted, the Chronicle now has rival Quills, and the succession has to be settled explicitly. The hazard is that the pusher's Git client believes the push succeeded while the projected ref may not move. Whatever serves the remote must make the rivalry visible, or the outcome reads as data loss to someone who only sees Git.

### Grimoires and Bloodlines are excluded from this crossing, deliberately

A Grimoire is its own history envelope. It may be attached to several projects, and execution data references both a Bloodline's RitualRevision and a ProjectState, so a Grimoire has no single repository to be mapped to. A Ritual document inside a pushed tree is therefore ordinary content of that project state and nothing more: no RitualRevision is recorded from a push, no Scion moves, and no attachment of a Grimoire to a project is inferred from the tree. Authoring a Ritual remains a GIWRI operation.

This is an exclusion, not a decision that the mapping is impossible. Any rule for deriving Grimoire-side facts from a repository would have to invent the relationship between a Grimoire and a repository, and inventing it under Git's one-tree-per-repository constraint is how name-based coupling would come back. Until that relationship is settled on its own terms, inbound Git interoperability is project-state only.

**What this asks of the model now.** Three things should stay representable as the history vocabulary evolves, so that this shape remains available later without a schema change: a Chronicle can hold an explicit external-binding fact; Promotion can carry an observed-frontier precondition and a non-fast-forward policy; and Capture's codec set can grow a pack codec beside the directory one.

## Hooks versus declared effects

Central lifecycle hooks and per-Summon declared effects look like competing answers to the same question. They are not, and the trade-off is real but narrower than it appears.

**The case for central hooks.** A project may host several independent Grimoires—several evolving workflows—with one external integration policy. Central configuration avoids copying the same Capture/Publish integration boilerplate into every Ritual and keeps unrelated workflows consistent where they cross the same project boundary. This is a project-level policy argument; it does not make those Grimoires one history or give a Grimoire ownership over project-state Chronicles.

**The case against.** Hooks are semi-implicit machinery outside the Ritual definition. They live in the tracked `giwri.toml`, so they are not nowhere, but a mechanism that can block a workflow is awkward to keep outside the definition of the workflow it can block.

**Two independent axes are being conflated.**

1. **Where the integration is declared** - project-wide configuration versus per-Summon definition.
2. **Whether it participates in the effect and provenance model** - a declared effect with a recorded observation, versus opaque engine machinery running beside the graph.

The specification's position is about the second axis. The boilerplate argument is about the first. Nothing forces them to move together: a project-wide hook can be a fully declared effect. The question is therefore what a Summon must declare, not whether hooks may exist.

### The shape

> **The project configuration says what a hook does. The Summon says whether it happens.**

- **Hooks are defined in the project configuration.** `giwri.toml` binds implementations to lifecycle points, so a project states its integration policy once across the Grimoires whose executions cross that project boundary.
- **A standalone command always runs the hooks bound to its lifecycle point.** A person running `giwri capture` stands in the project whose configuration they can read, so the configuration is a sufficient declaration for that invocation.
- **A Summon that crosses a lifecycle point declares its stance on that point's hooks.** A Ritual is authored once and may run in a project it was never written against, so it cannot inherit an integration policy silently.
- **An unstated stance is a static error at invocation.** When the configuration binds hooks at a lifecycle point and a Summon crosses that point without turning them on or off, invoking the Ritual fails before execution. There is no default, because either default is wrong: on means a project can change what an existing workflow does, and off means a project's declared policy silently does not apply.

The check is scoped to lifecycle points, not to projects. A Summon that Captures states a stance on Capture hooks, and only when the configuration binds hooks at Capture. Binding a Publish hook does not invalidate every Capture in the project, which would teach authors to blanket-disable.

### What this costs

The check can only run at invocation, because project configuration is bound later than a RitualRevision. A RitualRevision that validated yesterday therefore becomes invalid the moment a hook is bound at a lifecycle point it crosses.

That is the intended behavior: adding an external effect to a project should force an audit of everything that crosses it. The cost is that a pinned RitualRevision cannot gain the missing stance without a new RitualRevision, so binding a hook invalidates affected pinned revisions until each is revised. State that cost when the mechanism ships, because it is discovered painfully otherwise.

### Reuse never satisfies a hook effect

A Summon whose contract declares a hook effect is not substitutable by exact reuse. A recorded hook result is evidence that the effect happened once; replaying the record does not perform it again. The generic action contract's conservative default (`reuse = never` for arbitrary shell actions) points the right way, but this is a property of declaring an external effect rather than an inherited default.

## GIWRI commands inside an execution view

A workflow that could invoke GIWRI's own mutating commands would escape everything above, because those commands change GIWRI state without any Summon having declared an effect.

Git has an exemption here that GIWRI does not. A private execution view hands `git commit` a private repository to mutate, so the same command is an external effect against the real repository and an ordinary operation inside a view. GIWRI has no private counterpart. There is no sandboxed history for `giwri capture` to write into; it either mutates real GIWRI state or it does nothing.

**The existing materialization rules already resolve this, so no new mechanism is needed.** [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md) binds content into a view as `read`, `edit`, `create`, `scratch`, or `effect`, and nothing under `.giwri/` is ever materialized. A mutating GIWRI command inside a view therefore has no engine state to reach, and an upward path search finds nothing, because the view contains only what was bound.

> **Enforcement is absence, not refusal. The engine state is not in the view, so there is nothing to check, unset, or spoof.**

Capture and Publish are engine-side external filesystem transitions, not Waking effect bindings. A hook attached to one of those transitions inherits that operation's explicit authority and provenance boundary; it does not gain a filesystem scope or a generic Waking-effect grant merely because it can interact with external tooling. Waking effects such as network, selected devices, sockets, or service/process channels are modeled separately under [`effect-authority-semantics.md`](effect-authority-semantics.md).

**The command-line surface still rejects the invocation with a clear message.** Absence alone produces a poor failure shape, because a command that finds no `.giwri/` may try to bootstrap one, which inside a `scratch` namespace would silently create a throwaway instance that appears to work and then evaporates. The rejection is a diagnostic that names the reason and points at declared effects. Materialization remains the mechanism.

**The same rule withholds reads, and nothing is lost by it.** Query and history commands need `.giwri/` as much as mutating ones do, so a process inside a Waking cannot interrogate GIWRI history through the command line. It does not need to. Showing a Waking what an earlier attempt did is an ordinary filesystem scope binding: bind the earlier workspace, a diff, a produced summary, or nothing, in exactly the way any other input is bound. The presentation is chosen per Ritual by what gets bound, so this needs no history-access surface and no exception.

## Recursion and reusable components

Definition-level import answers the component case without any recursion.

> **An imported Ritual embeds as a subgraph in the parent graph at invocation, exactly as if the imported definitions were written inline. There are no runtime imports.**

Elaboration is therefore static: one graph, one GraphInstance, no child execution, no child store, and no second place where effects could be declared. The effect model needs no extension, because the imported nodes' effects are ordinary nodes' effects, and the graph is fully known before execution begins.

[`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md) § 4 defers imports rather than forbidding them, and V1 uses one root document. The rule above holds the line until that arrives.

**Alcoves invert who names the import** ([`ritual-composition-and-alcoves.md`](ritual-composition-and-alcoves.md)). A shared parent declares an Alcove by its contract, and the project's `giwri.toml` names the imported Ritual that fills it, so the importer no longer names what it imports. The one-graph rule above is unchanged: a composed definition is flattened statically into one graph and one GraphInstance, with no runtime import and no child execution.

**A nested project instance was considered and rejected.** Giving an execution view its own `.giwri/`, as the direct analogue of the private Git view, would make nested invocation legal without weakening the parent's authority. It was rejected because it is a large surface with a difficult implementation, and it delivers nothing that import-flattening does not already deliver for the case that actually occurs. Recording the rejection matters as much as recording a decision, because the idea is a natural one to rediscover.

**A consequence worth stating.** Static import and unavailable in-view commands together mean a workflow cannot execute a workflow that was chosen or generated while it ran. A study whose subject is another workflow therefore treats that subject as data, expresses the variation it wants as declared structure such as mapped expansion, or runs the subject as a separate top-level invocation. This is a deliberate bound on what a Ritual can do at runtime, and it is what keeps the graph knowable before execution.

## The hooks are generic, not Git-specific

Git is the first consumer of this seam and should not be the shape of it.

Capture and Publish are the only points where GIWRI state crosses the mutable boundary outward, which makes them the natural extension points for any external system that cares about that crossing. Plausible consumers beyond Git:

- other version-control systems, including ones with better large-payload behavior than Git;
- CI triggers on Publish, so an exported state can be built and tested by ordinary infrastructure;
- artifact, dataset, and object stores that need a copy of a published state;
- notification, provenance-export, and compliance sinks;
- domain-specific sinks for scientific workflows, such as a data repository that mints an external identifier for a published state.

Designing the hooks generically costs almost nothing now and prevents Git assumptions from leaking into the core later. The requirements that follow from treating them as a general extension point:

- **Hooks are effects and are recorded.** A hook that runs is an observation. A hook that fails is evidence, not a silent condition.
- **Hook failure disposition is explicit per hook.** A failing pre-Publish hook should be able to prevent the Publish. A failing post-Publish hook cannot un-publish and must therefore be recorded as a post-condition fault rather than pretended away.
- **Hooks never become authority.** No hook may be required for GIWRI's history to be correct or complete. A project whose hooks are all removed still has an intact history.
- **Hooks receive identities, not paths alone.** A hook is given the project-state identity, the Chronicle if any, and the destination, so a consumer can be idempotent across retries.
- **Post-Publish hooks must tolerate replay.** Publish can be retried, and a hook that pushes to a remote must be safe to run twice.

## Open questions

- Should a previously exported Git commit be recognizable on re-Capture, so a round trip is idempotent rather than producing a new project state each time? The trailer makes this possible, but the semantics of "same state, different Git commit" need deciding.
- Does a Chronicle map to a Git branch strongly enough to synchronize automatically, or should the correspondence stay manual and per-Publish? Automatic synchronization reintroduces name-based coupling, which is the failure mode this note is trying to avoid. § *Inbound pushes are a Capture* proposes the middle: an explicit recorded binding on the Chronicle, never inference from a name, with the non-fast-forward policy carried by the binding. Whether that binding also governs the export direction, so a Publish to a bound Chronicle moves the ref, is still open.
- How a Grimoire relates to a repository at all, given that a Grimoire may be attached to several projects. Until that is settled, inbound Git interoperability is project-state only (§ *Grimoires and Bloodlines are excluded from this crossing*).
- How should payload-sparse replicas behave under export, given that a Git projection cannot represent a state whose payload is archived rather than resident? A projection that silently exports a hydrated subset is a correctness trap.
- Should hook stance remain explicit on each Summon, or may a Grimoire supply a default inherited by its later RitualRevisions? A Grimoire-level default could reduce repeated authoring within one evolving workflow, but it would create another authority layer whose inheritance and revision semantics would need to be explicit.
- Should hook configuration be shareable through tracked `giwri.toml`, given that a clone then inherits push destinations it may not be entitled to use?
- Is there a supported story for a repository where Git remains the team's authority and GIWRI is additive, or is that arrangement explicitly out of scope? The authority rule answers what GIWRI believes, not what a user's team process requires.

## Scope discipline

The temptation this note exists to bound: Git and its forges have many known defects, and GIWRI's model happens to answer several of them cleanly. That is not a reason to answer them.

The defects worth addressing in GIWRI are the ones that are already GIWRI's problem:

1. **Durable change identity across rewriting.** Needed for definition and project-state lineage regardless of Git.
2. **Dependent chains as first-class objects.** The graph is this already.
3. **Large and binary payloads with sparse replication.** Already the storage model, and already better than the LFS approach.
4. **Provenance of how a state was produced.** The actual differentiator, and the one nothing else in the table above has.

The defects to leave alone, because they carry enormous surface and no research payoff: merge and rebase user experience, review workflow, and hosting. Those are exactly where the ecosystem tail bites hardest, and they are exactly what the layering pattern at the top of this note exists to avoid paying for.
