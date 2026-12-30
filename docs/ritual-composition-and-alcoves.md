# Ritual composition: Alcoves and imported subgraphs

**Status:** design note. The owner settled its open questions on 2026-12-05 (§11), and the first slice is implemented by [`agent-plans/2026-12-05-alcove-first-slice.md`](../agent-plans/2026-12-05-alcove-first-slice.md), which amended the specialist documents (§12 records where this note's proposals landed differently). The specialist documents are authoritative. Where this note and [`authored-surface-schema.md`](authored-surface-schema.md), [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md), or [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) disagree, they are correct and this note is a proposal against them  
**Scope:** how a shared Ritual can declare a typed empty place that a project-owned sub-Ritual fills; the contract across that place; static filling and flattening into one graph; where fills are bound; identity and lineage of a composed definition; why this places project-relative Runtime references; authority ceilings; interaction with loops, expansion, boundary Summons and acknowledgements; a minimal first slice  
**Non-goals:** runtime imports, nested GraphInstances or project instances, dynamic or data-dependent filling, a package registry or dependency resolver, general multi-file imports, settling surface grammar (every TOML block below is illustrative)

## 1. The problem

The owner's framing (2026-12-04):

> "have a shared ritual optionally compose project specific summons or even entire project specific rituals. [...] the larger SDLC ritual might be shared across projects, while the specific build rituals are project specific, but are designed to slot into a generic build slot in the larger SDLC ritual."

**What is shared and what is project-owned.** The *control shape* of an implement → build → test → review loop is shared: the loop, its budget, the agent Summons, what a failed build or a requested change sends back to `implement`, and the review gate. What a *build* is belongs to the project: its commands, how many steps it takes, its toolchain environment, whether it has its own retry loop, and how it decides pass from fail. The plan-review process ([`agent-plans/2026-08-29-plan-review-process-plan.md`](../agent-plans/2026-08-29-plan-review-process-plan.md)) and automated code review are already shared across the owner's projects and need no project-specific part; builds are not, and today each project's is "unique and honestly haphazard".

**Why arguments are not enough.** An invocation argument ([`authored-surface-schema.md`](authored-surface-schema.md) § *Invocation arguments*) is one JSON value. It can parameterize a command string, but a project's build may be one Summon or five, may declare a fail-fast group of test shards, its own Runtimes, a retry loop, and outcomes chosen from a JSON verdict. A value cannot carry Summons, Runtimes, loops or outcome selectors, and making it try would reintroduce a scripting language inside a string. The imported Ritual has to be a sub-graph.

**Why this subsumes the environment question.** Runtimes travel in the Ritual text ([`authored-surface-schema.md`](authored-surface-schema.md) § *Runtimes*), and a relative Nix installable is relative to the project root (settled 2026-12-03, same section). In a Ritual shared by several projects, `./nix#toolchain` names a different flake per project under one definition identity. That is a small case of the general fact that a shared Ritual should not name project things. Project Capture sources and Publish destinations are the same kind of reference ([`authored-surface-schema.md`](authored-surface-schema.md) § *Boundary Summons*: both are project-root-relative). If project-specific steps live in project-owned imported Rituals, a project-relative reference inside an imported Ritual is unambiguous, because the imported Ritual belongs to one project.

**Terminology (owner, 2026-12-04).** An **Alcove** is a typed empty place in a shared Ritual that a project-owned Ritual fills. The owner's original phrase was "build slot", but GIWRI already uses *slot* for a definition-local named semantic output (`slots.artifacts = { … }`, [`authored-surface-schema.md`](authored-surface-schema.md) § *Slots*; [`semantic-value-and-slot-model.md`](semantic-value-and-slot-model.md)), and *socket* is reserved for typed effect interfaces. The Ritual that fills an Alcove is an **imported Ritual**. Mechanically it embeds in the parent as an **imported subgraph**, the precise technical term from [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) § *Recursion and reusable components*. "Slot" below always means an output slot. Sketch syntax uses lowercase `alcove` keys.

**Every Ritual is first class (owner, 2026-12-05).** "Imported Ritual" names a *role* a Ritual plays in one composition, not a kind of document. Some Rituals are general and are used across many projects: a planning loop, code review, a high-level SDLC loop. Others are tied to one product's stack: a build, a test matrix. Both are ordinary, fully fledged Rituals. Each has its own Grimoire and revisions, is bound in `giwri.toml` the same way, and is invoked the same normal way. A Ritual that can fill an Alcove remains a Ritual that can be awakened on its own. Composition adds a way to use a Ritual; it never creates a second-class one. The general-versus-stack-specific distinction is a fact about how a Ritual is used, not something GIWRI records or enforces (§6), and its vocabulary is still open. "Floating" is the existing description of a Grimoire, and every Grimoire floats (`authored-surface-schema.md` § *`giwri.toml`*), so it cannot name one side of the distinction. Until better words are chosen, this note says *shared* and *project-specific*.

## 2. Proposal: an Alcove is a typed place with a contract

A parent Ritual declares an **Alcove** with a **contract**:

- **inputs** the parent supplies, each named and kinded (`file`, `tree`, `json` with an optional shape, `collection`), each bound by the parent to an ordinary source (`implement.work`, `invocation.x`, `<entry>.state.y`, `project.capture`);
- **outputs** the imported Ritual must produce, as named output slots with kinds, optionally conditional on outcomes, exactly as an outcome's `slots = [...]` is today ([`authored-surface-schema.md`](authored-surface-schema.md) § *Declared outcomes*);
- **outcomes**: the closed label vocabulary the parent routes on;
- the Alcove's **admission**: an optional `when`, as on a Summon.

A **imported Ritual** is a Ritual document that declares the contract it satisfies and maps it onto its own graph:

- contract inputs are read through a reserved producer (illustratively `contract.<name>`), as `invocation.<name>` is read today;
- each contract output is mapped to one slot of one imported Ritual producer;
- one imported Ritual producer (a Summon, group, or Gather) is the **result producer**. Its outcome set and disposition *are* the Alcove's. Its declared outcome labels must be exactly the contract's.

**Filling is static.** At invocation, before admission, the engine reads the parent and every imported Ritual and produces one flattened graph:

1. **Namespacing.** Every imported Ritual construct (Summon, group, Runtime, argument, acknowledgement) is renamed under the Alcove: `compile` in the `build` imported Ritual becomes `build/compile`. Two Alcoves filled by the same imported Ritual produce two disjoint node sets.
2. **Aliasing.** A parent reference to the Alcove is rewritten to the imported Ritual node it denotes: `build.artifacts` → `build/compile.dist`; `{ producer = "build", outcome = "fail" }` and `build.disposition` → the result producer. No node, fact, or record named `build` exists at runtime.
3. **Input substitution.** `contract.source` in the imported Ritual is rewritten to the parent's bound source (`implement.work`).
4. **Admission push-down.** The Alcove's `when` is conjoined onto every imported Ritual Summon whose only requirements are contract inputs. An imported Ritual Summon that waits for nothing is refused: it would become an unanchored root of the composed graph and escape the Alcove's occurrence (for example, run once outside a loop the Alcove is inside).
5. **Ordinary validation.** The flattened graph is then validated as one Ritual by the existing validator. Loop membership, gated-loop checks, exclusive alternatives, satisfiability, ceilings, and `giwri check` reports all run unchanged on the composed graph.

This is the rule [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) § *Recursion and reusable components* already states for imports, "exactly as if the imported definitions were written inline", with the direction reversed. In an import the importer names what it imports. With an Alcove, the shared parent names only a contract, and the project names the imported Ritual. It remains one graph, one GraphInstance, no child execution, no child store, and no runtime import.

**What the parent may depend on:** the contract's inputs, outputs and outcome labels, and the result producer's disposition (`build.disposition`, `{ producer = "build", disposition = "execution_failed" }`). **What it may not depend on:** any imported Ritual-internal name, slot, Runtime, loop exhaustion, or evidence. `build/compile.log` written in the parent is a located refusal in the parent. **The imported Ritual likewise** sees only its contract inputs. It may not read parent producers, the parent's `invocation.*`, or `project.capture` unless the contract supplies them (Q7).

## 3. Worked example: a shared SDLC loop

The shape is `examples/feature-loop` with its inner implement loop lifted into a shared parent, and with the test group and the build moved into project imported Rituals. The syntax is illustrative only.

**Shared parent**, `rituals/sdlc.ritual.toml`, bound in every project to one shared Grimoire:

```toml
[ritual]
name = "sdlc"
entries = ["implement"]

[ritual.runtime.agent]                 # agents never build, test or lint
capabilities = ["network"]
secrets = [{ ref = "agent-api", env = "AGENT_API_KEY" }]

[ritual.summon.implement]              # loop entry
command = ["agent", "implement"]
runtime = "agent"
max_visits = { from = "invocation.rounds" }
again = { any = [{ producer = "build", outcome = "fail" },
                 { producer = "test", outcome = "fail" },
                 { producer = "review", outcome = "changes" }] }
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [
  { from = "implement.state.work", target = "/in/work", access = "read" },
  { from = "build.log",   target = "/in/last-build.txt", access = "read", optional = true },
  { from = "test.report", target = "/in/last-test.txt",  access = "read", optional = true },
]
binding = [{ kind = "create", path = "/out/" }]
slots.work = { path = "/out/work", kind = "tree" }

[ritual.alcove.build]                    # ILLUSTRATIVE: the typed empty place
input.source       = { kind = "tree", from = "implement.work" }
output.artifacts   = { kind = "tree", with = ["pass"] }
output.log         = { kind = "file" }
outcomes           = ["pass", "fail"]

[ritual.alcove.test]
when               = { producer = "build", outcome = "pass" }
input.source       = { kind = "tree", from = "implement.work" }
input.artifacts    = { kind = "tree", from = "build.artifacts" }
output.report      = { kind = "file" }
outcomes           = ["pass", "fail"]

[ritual.summon.review]                 # agent review gate
when = { producer = "test", outcome = "pass" }
# … reads implement.work and test.report; outcomes approve / changes
```

**A project's build imported Ritual**, `rituals/build.ritual.toml`, bound to that project's own Grimoire:

```toml
[ritual]
name = "giwri-build"

[ritual.contract]                      # ILLUSTRATIVE: restates the contract it satisfies
input.source     = { kind = "tree" }
output.artifacts = { kind = "tree", with = ["pass"], from = "compile.dist" }
output.log       = { kind = "file", from = "compile.log" }
result           = "compile"

[ritual.runtime.toolchain]
source = { nix = "./nix#rust-toolchain" }   # project-relative, unambiguous here

[ritual.summon.compile]
command = ["scripts/build.sh"]
runtime = "toolchain"
input = [{ from = "contract.source", target = "/src/", access = "read" }]
binding = [{ kind = "create", path = "/dist/" }]
slots.dist = { path = "/dist/", kind = "tree" }
slots.log  = { stream = "stderr", kind = "file" }
outcomes.pass = { exit = 0, slots = ["dist"] }
outcomes.fail = { exit = 1 }
```

Another project's imported Ritual may be three Summons with a final verdict gate as `result`. Its test imported Ritual may be the fail-fast `test_shards` group from `examples/feature-loop`, with the group as `result`. The parent cannot tell the difference and does not need to.

**The binding**, in each project's `giwri.toml`:

```toml
[ritual.sdlc]
path = "rituals/sdlc.ritual.toml"
grimoire = "grimoire:…shared"
default_bloodline = "bloodline:…"
fill = { build = "build", test = "test" }   # ILLUSTRATIVE: alcove -> alias of a bound import

[ritual.build]
path = "rituals/build.ritual.toml"
grimoire = "grimoire:…project-owned"

[ritual.test]
path = "rituals/test.ritual.toml"
grimoire = "grimoire:…project-owned"
```

After flattening, `again`'s atoms name `build/compile` and the `test/test_shards` group, both gates at the loop's own level. That satisfies the gated-loop rule ([`authored-surface-schema.md`](authored-surface-schema.md) § *Loops*). The atoms are exclusive because `test` runs only on `build` pass and `review` only on `test` pass, the same argument as feature-loop's `again`. `build/compile` and the test members are computed loop members, re-admitted on every visit. `implement`'s optional reads of `build.log` and `test.report` are ordinary previous-visit reads.

## 4. Binding: who fills an Alcove

| Source of the fill | Fit |
| --- | --- |
| Project configuration (`giwri.toml`, on the parent's `[ritual.<alias>]`) | The project is the owner of the imported Ritual, and `[ritual.<alias>]` is already where a project says which history it consumes. The fill is durable, reviewed, and tracked. |
| Invocation (`--fill build=other`) | Useful for experiments (trying an alternative build), but a fill that changes each run makes runs of one project incomparable by default. |
| Parent default | A shared parent can carry no project-specific default without naming project things, which is the problem itself. It could carry a generic fragment, but nothing needs one yet. |

**Recommendation:** fills live in `giwri.toml` and name *aliases* of imported Rituals that are themselves bound `[ritual.<alias>]` documents. Then every imported Ritual can have a Grimoire, recorded revisions and tethering, and has Capture-grant coverage, through existing machinery. A binding's `grimoire` is optional (owner, 2026-12-05; [`authored-surface-schema.md`](authored-surface-schema.md) § *`giwri.toml`*), so a fill may name an untracked binding; a run pins fill texts, never Grimoires, either way. Defer invocation override and parent defaults. `giwri.toml` "never contains Ritual definitions" ([`authored-surface-schema.md`](authored-surface-schema.md) § *Two authored files*), and a fill is a binding, not a definition. It does make `giwri.toml` execution-affecting in a new way, so the GraphInstance must pin the resolved fill, as it records the selected entry set in the effective configuration snapshot (§ *Entries*).

**Errors, each located in the file whose text is wrong** (the cross-file diagnostics requirement of [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md) §4):

- *missing fill*: an Alcove with no fill is refused at the parent's `[ritual.<alias>]` in `giwri.toml`, naming the Alcove's declaration in the parent;
- *unknown Alcove*: a `fill` key naming no Alcove of the parent revision is refused at that key, like `stale_acknowledgement`;
- *multiple fills*: impossible by construction, since `fill` is a keyed map and a duplicate key is a TOML parse error;
- *contract mismatch*: refused in the imported Ritual, at its `[ritual.contract]` member, naming the parent's Alcove member it disagrees with;
- *parent names an imported Ritual internal*: refused in the parent;
- *composition-only failures* (for example an unsatisfiable admission that exists only once both are joined): reported in the file whose construct the existing validator locates, with a secondary location in the other file.

## 5. Identity and lineage

**Components keep their own identity.** The parent's normalized definition covers its Alcove declarations (the contracts and the parent-side input bindings) and nothing of any imported Ritual. One parent revision is therefore the same RitualRevision, with the same normalized digest, in every project that consumes it. Each imported Ritual is an ordinary RitualRevision in its own Grimoire. RitualRevision parent edges never cross a Grimoire ([`history-identity-vocabulary.md`](history-identity-vocabulary.md) § *RitualRevision ancestry is strictly intra-Grimoire*), and a composition is a *reference* between components, never ancestry.

**The composition is pinned by the GraphInstance, not recorded as a revision.** Today a GraphInstance pins one `definition_text` and, when linked, one `ritual_revision`, and the static topology is recomputed from that text ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *Authored definition and elaborated graph are not necessarily the same identity*). A composed run pins the parent's text, each imported Ritual's text keyed by Alcove, and the fill map. A derived **composition identity**, a digest over the parent's normalized digest and the sorted `(alcove, import normalized digest)` pairs, answers "same composed definition?" without minting a new history entity. This is the authored-versus-elaborated distinction the lineage document anticipated ("the same authored Ritual may elaborate differently"): one parent revision elaborates to different static graphs under different fills. DB-04 then applies to the flattened static topology: an inline-authored Ritual with the same qualified names and structure must yield the same topology digest. The composition record is provenance beside it, as authored source is beside normalized identity in bundling §5.

**What each reader sees:**

- **`giwri graph`** renders the flattened topology. Every node carries its origin component and revision, and an Alcove is drawn as a labelled boundary around its imported Ritual's nodes, never as a single opaque node.
- **`giwri why`** answers per node against the component that defined it: `why summon build/compile` names the imported Ritual revision, and `why ritual-revision` on the parent lists its runs whatever their fills.
- **Reuse keys are unchanged.** The key is a digest over the process-visible execution contract and nothing else ([`technical-spec.md`](technical-spec.md), exact reuse). Node names, definition identities and composition are not in it, so `build/compile` reuses across parent revisions, across Alcoves, and across fill changes that leave its contract equal.
- **Tethering and Bloodlines** apply per component, unchanged ([`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md)). Linking a run to revisions links each component independently. A component whose text matches no recorded revision leaves that component unlinked, a fidelity gap rather than a refusal of the run (proposal).

**"Same Ritual" across two projects.** Runs in projects A and B of parent revision R are runs of the same Ritual at the parent level: `implement`'s visit counts, `review` round counts, and how often each Alcove's `fail` sent the loop round again are comparable entities across projects. The Alcove is comparable *at its contract*: outcome distributions, occurrence counts, and durations of the Alcove's occurrence. Imported Ritual internals are different entities in different Grimoires and are never pooled by spelling. `build/compile` in A and in B share a name and nothing else ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *Entity lineage is necessary for longitudinal graph statistics*).

**Independent evolution.** A parent revision that leaves a contract unchanged needs nothing from any project. An imported Ritual revision changes that project's composition identity and nothing in the parent. A parent revision that changes a contract breaks every imported Ritual of it, and each project's composition is refused at its imported Ritual until the imported Ritual is revised. `ritual status <parent>` compares the structured contract members in the current parent and selected fill definitions, names the fill path, and explains differing members. It shows existing normalized-definition identities by that scope; it does not invent a contract digest. The view describes current working definitions and configuration. Resume continues against pinned components and never re-resolves a fill ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *A graph instance is pinned to a definition revision*).

## 6. Environments: the Nix question (O5)

- **An imported Ritual's Runtimes belong to the imported Ritual.** They are namespaced with it, and imported Ritual Summons select only imported Ritual Runtimes; parent Summons select only parent Runtimes. No Runtime crosses the boundary in either direction. This also keeps the owner's principle structural: the parent's agent Runtime never needs a toolchain, because the build is a different node with a different Runtime.
- **A project-owned imported Ritual may use project-relative references unambiguously**: `./…` installables, Capture sources, Publish destinations. It is consumed by one project, so one definition identity names one project's thing in practice.
- **A shared parent should not use them.** It should use package-list Runtimes (pinned nixpkgs plus packages, which travel with the text) or non-relative pinned references, and push anything project-shaped into an Alcove.

**Recommendation for O5:** keep `./…` as settled: project-root-relative, legal in any document, and the identity is the authored string. Add no refusal. GIWRI cannot tell a shared document from a project-owned one, because a Grimoire "floats across projects" ([`authored-surface-schema.md`](authored-surface-schema.md) § *`giwri.toml`*) and nothing records that a document is consumed by only one. The answer to the ambiguity is architectural (Alcoves), not a validation rule. A `giwri check` report for "relative installable in a Ritual that declares Alcoves" is a cheap later heuristic if misuse appears (YAGNI until then).

**A related gap the Nix plan should check, not decided here.** "Sandboxes must be reproducible from recorded definitions" holds for a package-list Runtime, whose text determines the environment. For `./flake#attr` the text does not: the flake's content does, and per the schema Nix runs with the project root, the live tree, as its working directory. The realization's store path is recorded, but the flake source that produced it may not be. Realizing a relative installable from the GraphInstance's admission Capture rather than the live root, or at least requiring the flake directory to lie inside the Capture grant, would close the gap. This applies with or without Alcoves.

## 7. Authority

**Recommendation: a contract may carry an authority *ceiling*, checked statically at composition, and never applied as a runtime narrowing.** Illustratively, `authority = { capabilities = [], secrets = false, publish = false }` on `[ritual.alcove.build]` means "build gets no network, no credentials, and mutates nothing outside GIWRI". Every imported Ritual Runtime selected by an imported Ritual command Summon must lie within the ceiling. An imported Ritual that exceeds it is a composition refusal, located at the offending Runtime.

- This does not contradict "a command Summon selects a Runtime; it never narrows or extends" ([`authored-surface-schema.md`](authored-surface-schema.md) § *Runtimes*; per-Summon narrowing is "deliberately excluded" under § *Deliberately open*). No Runtime is altered: compositions that would exceed the ceiling are refused. The shape is the project `[capture]` grant's, which Capture Summons "may refine but never widen".
- Effective Waking authority remains derived from the resolved Runtime ([`effect-authority-semantics.md`](effect-authority-semantics.md) §4), so `ambiguous_retry` derivation, the exact-reuse prohibition for effectful Summons (§6.1), and fail-fast membership rules are untouched. A no-effect ceiling does let the parent rely on effect authority never being what blocks an imported Ritual Summon from `reuse = "exact"`.
- Authority never flows from parent to imported Ritual. An imported Ritual inherits no Runtime, secret, or capability. The ceiling only bounds; it never grants ([`effect-authority-semantics.md`](effect-authority-semantics.md) §8: no mechanism "grants authority by itself").
- An absent ceiling means no ceiling. In the owner's current setup the parent and imported Rituals have one author, so the ceiling protects against mistakes, not adversaries; defer it from the first slice (Q8).

## 8. Interactions

- **Loops.** An Alcove may sit inside a loop body. Loop membership is computed after flattening, so imported Ritual nodes on a path to `again` become members and are re-admitted per visit (§3). State crosses the contract only as inputs: the parent may bind `<entry>.state.x` or `<entry>.iteration.number` to a contract input. An imported Ritual cannot declare `state` on a parent loop. An imported Ritual may contain its own loops, nested under the forest rule and counted toward the nesting limit on the composed graph. Its `max_visits` must read an invocation argument, which an imported Ritual does not have today (Q6). An imported Ritual loop's `Exhaustion` is internal, and the imported Ritual must funnel it into its result producer.
- **Mapped expansion and gather.** An expansion template is one Summon ([`authored-surface-schema.md`](authored-surface-schema.md) § *Expansion sites and gathers*), so an Alcove cannot be a template and an imported Ritual cannot be expanded per item. An imported Ritual may contain expansion sites once their runtime exists. A *mapped Alcove* (one imported Ritual occurrence per collection item) would need subgraph templates and a population record over subgraphs. It is out of scope, and must be reopened with the population-encoding care [`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md) demands. An Alcove cannot be a group member, because members are Summons or one expansion site.
- **Boundary Summons in imported Rituals** are allowed and are the natural home of project-specific Capture and Publish. A Capture Summon still only refines the project grant ([`boundary-summon-semantics.md`](boundary-summon-semantics.md)). The template prohibition and the fail-fast exclusion are unchanged. A Publish result producer would give the Alcove `publish_ambiguous` as a possible disposition, and the parent's Publish-after-ambiguous refusal then applies through aliasing.
- **Acknowledgements and leaves.** Each document acknowledges reports about its own nodes in its own `[ritual.acknowledge]`, which is namespaced with it. The parent acknowledges Alcove-level reports, such as an unhandled `fail` or `execution_failed` of `build`, and cannot name imported Ritual internals. An imported Ritual-internal failure that the imported Ritual does not funnel to its result producer is a leaf of the composed graph that `giwri check` attributes to the imported Ritual. Recommendation: check a parent's acknowledgements against the Alcove as an abstract producer (any subset of its labels, any disposition), so a parent acknowledgement is valid for every imported Ritual and never stale under one fill only. **First-slice limit (2026-12-05):** some reports exist only once a fill sits inside a parent loop: `side_branch_per_visit` and `continuation_only_on_final_visit` at fill nodes. The fill cannot acknowledge them, because standalone they do not exist, and the parent cannot name fill internals. So a composed graph with such fill shapes may not be strict-clean under `giwri check --strict`. This is recorded in `DEFERRED.md`; no new acknowledgement form is added yet.

## 9. Answers to the subgraph failure modes

[`workflow-tooling-failure-matrix.md`](research/workflow-tooling-failure-matrix.md) lists "Subgraph abstraction hides global scheduling/caching" and reference case 22, *Subgraph reuse*: "same component instantiated twice remains visible to global scheduler/provenance".

| Failure mode | Answer |
| --- | --- |
| Nested graph becomes an opaque black box | No nested graph exists. Flattening yields one graph; `giwri graph` and `why` see every imported Ritual node, with its origin. |
| Hidden scheduling | One scheduler admits imported Ritual nodes by the same recorded-fact rules; there is no child executor or child instance. |
| Hidden caching / reuse invisible | Reuse keys are per Summon and over the process-visible contract only. One imported Ritual in two Alcoves is two node sets whose equal contracts share keys, visible per node in `ReuseDecision`. |
| Resource/authority hidden inside the component | Imported Ritual Runtimes are declared, namespaced and shown; ceilings make the parent's expectation checkable (§7). |
| Provenance loses which component ran | Each node names its component revision; the GraphInstance pins every component text and the fill. |
| Definition drift under a suspended run | Components are pinned; resume never re-resolves fills. |

## 10. Reconciliation with existing text

The idea conflicts with, or needs amendments to, these statements:

1. **Terminology.** "Slot" is taken ([`authored-surface-schema.md`](authored-surface-schema.md) § *Slots*). The owner's term cannot become an authored keyword without collision. "Socket" collides too: [`effect-authority-semantics.md`](effect-authority-semantics.md) §4 and the schema's § *Deliberately open* reserve sockets as typed effect interfaces.
2. **V1 boundary.** [`roadmap.md`](roadmap.md) says V1 "explicitly does **not** require … graph composition"; [`technical-spec.md`](technical-spec.md) repeats it. The owner moved the first slice into V1 (§11.13), and both are amended to say so.
3. **Imports.** [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) assumes the importer names the imported Ritual. Alcoves invert that while keeping its static, one-graph rule. The section needs a sentence, not a reversal.
4. **One normalized object.** DB-INV-05 requires imports to "resolve to the same normalized execution bundle as equivalent inline authoring". With Alcoves, the parent's normalized identity deliberately excludes its imported Rituals, so the equivalence must be stated at the flattened topology and composition identity (§5), not at the parent's RitualRevision.
5. **One pinned text.** A GraphInstance pins one `definition_text`, and on 0.6.0 "there is no separate elaborated-graph record" ([`workflow-definition-lineage.md`](workflow-definition-lineage.md)). Composition needs several pinned texts plus the fill.
6. **Entries.** "A Summon that waits for nothing … must be listed" in `entries`. An imported Ritual has no entries, and its roots wait on contract inputs (§2, push-down). Because every Ritual is first class (§1), a Ritual that fills an Alcove may also have entries for standalone runs. When it fills an Alcove, its entries are not roots of the composed graph; its roots are anchored by its contract reads. The first-slice plan settles how the two coexist (§11.10).
7. **Loop budgets.** `max_visits` "accepts only an invocation source", which leaves an imported Ritual loop without a budget source (Q6).
8. **Runtime scope.** "Runtimes are declared once, at Ritual scope." The composed graph has several Ritual scopes, and namespacing must say whose `default-runtime` applies (each component's own).
9. **`giwri.toml` content.** Today the only execution-affecting project configuration is the Capture grant. A fill is a second kind and must be pinned per GraphInstance (§4).

Not a conflict: [`history-identity-vocabulary.md`](history-identity-vocabulary.md) rejects a Grimoire as "a family of related Rituals". This proposal keeps one Grimoire per evolving Ritual; parent and imported Rituals are separate Grimoires joined by reference.

## 11. Decisions (owner, 2026-12-05)

The owner approved every recommendation below, together with the first-class principle in §1. The options considered for each question, with their trade-offs, were presented in conversation on 2026-12-05.

1. **Name:** **Alcove** for the empty place, "for now", and **imported Ritual** / **imported subgraph** for what fills it (2026-12-04). "Slot" and "socket" are taken (§10.1).
2. **Where fills are bound:** a `fill` map in `giwri.toml`, on the parent's `[ritual.<alias>]`, naming other bound Ritual aliases. There is no invocation override and no parent default yet (§4).
3. **How an Alcove settles:** pure aliasing to one result producer, with no Alcove-level fact or record family.
4. **Contract matching:** exact. The imported Ritual restates the contract, and `ritual status` compares the structured members directly. Variance can come later, under real evolution pressure.
5. **Pinning and identity:** the GraphInstance pins each component's text and the fill, and a derived composition digest identifies the composed definition. There is no composed RitualRevision and no new Grimoire (§5).
6. **Arguments and loop budgets of imported Rituals:** lifted into the composed invocation, namespaced by Alcove (`--argument build/retries=3`), each with a required default. Deferred past the first slice, whose fills have no loops.
7. **Reads beyond the contract:** none. `project.capture` and parent arguments reach an imported Ritual only as contract inputs.
8. **Authority ceilings:** the static-refusal form of §7, deferred past the first slice.
9. **Relative installables (Nix plan O5):** `./…` stays project-root-relative and legal everywhere, with no refusal. Whether a relative installable realizes from the admission Capture stays with the shelved Nix plan (§6).
10. **A Ritual that fills an Alcove, run on its own:** it is an ordinary Ritual (§1), so it is awakened the normal way. What its contract reads (`contract.<name>`) resolve to when it runs standalone is a first-slice design question. The first slice must at least validate such a Ritual on its own against its restated contract, and should make standalone invocation work if that stays small.
11. **Modular validation:** validation of the composed graph is authoritative. Checking a parent against abstract Alcoves is an early check, and its guarantee is not claimed until proven.
12. **First slice:** the scope listed below, joining the surface as optional additive fields under the pre-1.0 policy (no `giwri_schema` bump). If the plan grows large, the `giwri graph`/`why` display becomes a second plan.
    - Alcoves with `tree` inputs, `file`/`tree`/`json` outputs, outcomes and an optional `when`; imported Rituals with a restated contract, `contract.<name>` reads, and one result producer. `file` and `json` contract inputs were narrowed out of the first slice (owner, 2026-12-05): a required `standalone` source has no `file` or `json` form yet (see `DEFERRED.md`).
    - `fill` in `giwri.toml`.
    - Static flattening (namespacing, aliasing, input substitution, admission push-down), followed by the existing validator, with diagnostics located per file.
    - GraphInstance pinning of every component text and the fill; component origin in `giwri graph` and `why`.
    - The conformance example: `examples/feature-loop`'s implement loop split into a parent plus `build` and `test` imported Rituals, whose flattened topology equals the equivalent inline Ritual's (DB-04).
    - Excluded: `file` and `json` contract inputs; ceilings; imported-Ritual arguments and loops; invocation-time fills; parent defaults; Alcoves in expansions; contract variance.
13. **V1 boundary (§10.2):** the first slice moves into V1, because the dogfood SDLC loop needs it. `roadmap.md` and `technical-spec.md` are amended accordingly, and all broader composition stays in Milestone 11.

## 12. The first slice as implemented

[`agent-plans/2026-12-05-alcove-first-slice.md`](../agent-plans/2026-12-05-alcove-first-slice.md) settled the questions this note left to the plan. Where they differ from the sections above, these hold:

- **§2/§3, standalone fills.** Each contract input declares a required `standalone` source (`project.capture` in this slice), so a fill is an ordinary Ritual that runs on its own (§10.6 and §10.7 resolved: a fill's `entries` are its standalone roots and its composed push-down points). Contract outputs have no `with`: aliasing lets the validator check conditional-slot deliverability on the real slot.
- **§5, identity.** The "composition digest" is the **flattened-definition identity**: the normalized-definition digest of the flattened Ritual, pinned with each fill text in configuration schema 3. It is an identity, not a revision association, and no locator is pinned.
- **§8, acknowledgements.** A fill's acknowledgements of its result producer's unhandled outcomes and failures are dropped when composed. A parent entry keyed by an Alcove is checked against the contract, and is stale only when a parent claimant covers the case completely. Capture Summons in fills need the Alcove's `when` or `after`. Reports that only composition creates at fill nodes may leave a composed graph not strict-clean ([`DEFERRED.md`](../DEFERRED.md)).
- **§11.12.** Contract inputs are trees only, as recorded there.
- **Display.** Component origin in `giwri graph` and `why`, and the composed JSON documents, are the second plan, [`agent-plans/2026-12-05-alcove-graph-why-origin.md`](../agent-plans/2026-12-05-alcove-graph-why-origin.md); until then the JSON documents of a composed definition are refused and the text views render.
