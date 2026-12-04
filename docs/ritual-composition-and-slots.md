# Ritual composition and slots

**Status:** draft; exploratory design note, not normative semantics. Nothing here is settled or scheduled. Where this note and [`authored-surface-schema.md`](authored-surface-schema.md), [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md), or [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) disagree, they are correct and this note is a proposal against them  
**Scope:** how a shared Ritual can declare a typed empty place that a project-owned sub-Ritual fills; the contract across that place; static filling and flattening into one graph; where fills are bound; identity and lineage of a composed definition; why this places project-relative Runtime references; authority ceilings; interaction with loops, expansion, boundary Summons and acknowledgements; a minimal first slice  
**Non-goals:** runtime imports, nested GraphInstances or project instances, dynamic or data-dependent filling, a package registry or dependency resolver, general multi-file imports, settling surface grammar (every TOML block below is illustrative)

## 1. The problem

The owner's framing (2026-12-04):

> "have a shared ritual optionally compose project specific summons or even entire project specific rituals. [...] the larger SDLC ritual might be shared across projects, while the specific build rituals are project specific, but are designed to slot into a generic build slot in the larger SDLC ritual."

**What is shared and what is project-owned.** The *control shape* of an implement → build → test → review loop is shared: the loop, its budget, the agent Summons, what a failed build or a requested change sends back to `implement`, and the review gate. What a *build* is belongs to the project: its commands, how many steps it takes, its toolchain environment, whether it has its own retry loop, and how it decides pass from fail. The plan-review process ([`agent-plans/2026-08-29-plan-review-process-plan.md`](../agent-plans/2026-08-29-plan-review-process-plan.md)) and automated code review are already shared across the owner's projects and need no project-specific part; builds are not, and today each project's is "unique and honestly haphazard".

**Why arguments are not enough.** An invocation argument ([`authored-surface-schema.md`](authored-surface-schema.md) § *Invocation arguments*) is one JSON value. It can parameterize a command string, but a project's build may be one Summon or five, may declare a fail-fast group of test shards, its own Runtimes, a retry loop, and outcomes chosen from a JSON verdict. A value cannot carry Summons, Runtimes, loops or outcome selectors, and making it try would reintroduce a scripting language inside a string. The filler has to be a sub-graph.

**Why this subsumes the environment question.** Runtimes travel in the Ritual text ([`authored-surface-schema.md`](authored-surface-schema.md) § *Runtimes*), and a relative Nix installable is relative to the project root (settled 2026-12-03, same section). In a Ritual shared by several projects, `./nix#toolchain` names a different flake per project under one definition identity. That is a small case of the general fact that a shared Ritual should not name project things. Project Capture sources and Publish destinations are the same kind of reference ([`authored-surface-schema.md`](authored-surface-schema.md) § *Boundary Summons*: both are project-root-relative). If project-specific steps live in project-owned fillers, a project-relative reference inside a filler is unambiguous, because the filler belongs to one project.

**Terminology.** GIWRI already uses *slot* for a definition-local named semantic output (`slots.artifacts = { … }`, [`authored-surface-schema.md`](authored-surface-schema.md) § *Slots*; [`semantic-value-and-slot-model.md`](semantic-value-and-slot-model.md)). To keep the two apart, this note calls the owner's "build slot" a **hole**: a typed empty place in a Ritual. "Slot" below always means an output slot. The final word is open question Q1.

## 2. Proposal: a hole is a typed place with a contract

A parent Ritual declares a **hole** with a **contract**:

- **inputs** the parent supplies, each named and kinded (`file`, `tree`, `json` with an optional shape, `collection`), each bound by the parent to an ordinary source (`implement.work`, `invocation.x`, `<entry>.state.y`, `project.capture`);
- **outputs** the filler must produce, as named output slots with kinds, optionally conditional on outcomes, exactly as an outcome's `slots = [...]` is today ([`authored-surface-schema.md`](authored-surface-schema.md) § *Declared outcomes*);
- **outcomes**: the closed label vocabulary the parent routes on;
- the hole's **admission**: an optional `when`, as on a Summon.

A **filler** is a Ritual document that declares the contract it satisfies and maps it onto its own graph:

- contract inputs are read through a reserved producer (illustratively `contract.<name>`), as `invocation.<name>` is read today;
- each contract output is mapped to one slot of one filler producer;
- one filler producer (a Summon, group, or Gather) is the **result producer**. Its outcome set and disposition *are* the hole's. Its declared outcome labels must be exactly the contract's.

**Filling is static.** At invocation, before admission, the engine reads the parent and every filler and produces one flattened graph:

1. **Namespacing.** Every filler construct (Summon, group, Runtime, argument, acknowledgement) is renamed under the hole: `compile` in the `build` filler becomes `build/compile`. Two holes filled by the same filler produce two disjoint node sets.
2. **Aliasing.** A parent reference to the hole is rewritten to the filler node it denotes: `build.artifacts` → `build/compile.dist`; `{ producer = "build", outcome = "fail" }` and `build.disposition` → the result producer. No node, fact, or record named `build` exists at runtime.
3. **Input substitution.** `contract.source` in the filler is rewritten to the parent's bound source (`implement.work`).
4. **Admission push-down.** The hole's `when` is conjoined onto every filler Summon whose only requirements are contract inputs. A filler Summon that waits for nothing is refused: it would become an unanchored root of the composed graph and escape the hole's occurrence (for example, run once outside a loop the hole is inside).
5. **Ordinary validation.** The flattened graph is then validated as one Ritual by the existing validator. Loop membership, gated-loop checks, exclusive alternatives, satisfiability, ceilings, and `giwri check` reports all run unchanged on the composed graph.

This is the rule [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) § *Recursion and reusable components* already states for imports, "exactly as if the imported definitions were written inline", with the direction reversed. In an import the importer names what it imports. With a hole, the shared parent names only a contract, and the project names the filler. It remains one graph, one GraphInstance, no child execution, no child store, and no runtime import.

**What the parent may depend on:** the contract's inputs, outputs and outcome labels, and the result producer's disposition (`build.disposition`, `{ producer = "build", disposition = "execution_failed" }`). **What it may not depend on:** any filler-internal name, slot, Runtime, loop exhaustion, or evidence. `build/compile.log` written in the parent is a located refusal in the parent. **The filler likewise** sees only its contract inputs. It may not read parent producers, the parent's `invocation.*`, or `project.capture` unless the contract supplies them (Q7).

## 3. Worked example: a shared SDLC loop

The shape is `examples/feature-loop` with its inner implement loop lifted into a shared parent, and with the test group and the build moved into project fillers. The syntax is illustrative only.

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

[ritual.hole.build]                    # ILLUSTRATIVE: the typed empty place
input.source       = { kind = "tree", from = "implement.work" }
output.artifacts   = { kind = "tree", with = ["pass"] }
output.log         = { kind = "file" }
outcomes           = ["pass", "fail"]

[ritual.hole.test]
when               = { producer = "build", outcome = "pass" }
input.source       = { kind = "tree", from = "implement.work" }
input.artifacts    = { kind = "tree", from = "build.artifacts" }
output.report      = { kind = "file" }
outcomes           = ["pass", "fail"]

[ritual.summon.review]                 # agent review gate
when = { producer = "test", outcome = "pass" }
# … reads implement.work and test.report; outcomes approve / changes
```

**A project's build filler**, `rituals/build.ritual.toml`, bound to that project's own Grimoire:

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

Another project's filler may be three Summons with a final verdict gate as `result`. Its test filler may be the fail-fast `test_shards` group from `examples/feature-loop`, with the group as `result`. The parent cannot tell the difference and does not need to.

**The binding**, in each project's `giwri.toml`:

```toml
[ritual.sdlc]
path = "rituals/sdlc.ritual.toml"
grimoire = "grimoire:…shared"
default_bloodline = "bloodline:…"
fill = { build = "build", test = "test" }   # ILLUSTRATIVE: hole -> alias of a bound filler

[ritual.build]
path = "rituals/build.ritual.toml"
grimoire = "grimoire:…project-owned"

[ritual.test]
path = "rituals/test.ritual.toml"
grimoire = "grimoire:…project-owned"
```

After flattening, `again`'s atoms name `build/compile` and the `test/test_shards` group, both gates at the loop's own level. That satisfies the gated-loop rule ([`authored-surface-schema.md`](authored-surface-schema.md) § *Loops*). The atoms are exclusive because `test` runs only on `build` pass and `review` only on `test` pass, the same argument as feature-loop's `again`. `build/compile` and the test members are computed loop members, re-admitted on every visit. `implement`'s optional reads of `build.log` and `test.report` are ordinary previous-visit reads.

## 4. Binding: who fills a hole

| Source of the fill | Fit |
| --- | --- |
| Project configuration (`giwri.toml`, on the parent's `[ritual.<alias>]`) | The project is the owner of the filler, and `[ritual.<alias>]` is already where a project says which history it consumes. The fill is durable, reviewed, and tracked. |
| Invocation (`--fill build=other`) | Useful for experiments (trying an alternative build), but a fill that changes each run makes runs of one project incomparable by default. |
| Parent default | A shared parent can carry no project-specific default without naming project things, which is the problem itself. It could carry a generic fragment, but nothing needs one yet. |

**Recommendation:** fills live in `giwri.toml` and name *aliases* of fillers that are themselves bound `[ritual.<alias>]` documents. Then every filler has a Grimoire, recorded revisions, tethering, and Capture-grant coverage through existing machinery. Defer invocation override and parent defaults. `giwri.toml` "never contains Ritual definitions" ([`authored-surface-schema.md`](authored-surface-schema.md) § *Two authored files*), and a fill is a binding, not a definition. It does make `giwri.toml` execution-affecting in a new way, so the GraphInstance must pin the resolved fill, as it records the selected entry set in the effective configuration snapshot (§ *Entries*).

**Errors, each located in the file whose text is wrong** (the cross-file diagnostics requirement of [`definition-bundling-and-continuation-semantics.md`](definition-bundling-and-continuation-semantics.md) §4):

- *missing fill*: a hole with no fill is refused at the parent's `[ritual.<alias>]` in `giwri.toml`, naming the hole's declaration in the parent;
- *unknown hole*: a `fill` key naming no hole of the parent revision is refused at that key, like `stale_acknowledgement`;
- *multiple fills*: impossible by construction, since `fill` is a keyed map and a duplicate key is a TOML parse error;
- *contract mismatch*: refused in the filler, at its `[ritual.contract]` member, naming the parent's hole member it disagrees with;
- *parent names a filler internal*: refused in the parent;
- *composition-only failures* (for example an unsatisfiable admission that exists only once both are joined): reported in the file whose construct the existing validator locates, with a secondary location in the other file.

## 5. Identity and lineage

**Components keep their own identity.** The parent's normalized definition covers its hole declarations (the contracts and the parent-side input bindings) and nothing of any filler. One parent revision is therefore the same RitualRevision, with the same normalized digest, in every project that consumes it. Each filler is an ordinary RitualRevision in its own Grimoire. RitualRevision parent edges never cross a Grimoire ([`history-identity-vocabulary.md`](history-identity-vocabulary.md) § *RitualRevision ancestry is strictly intra-Grimoire*), and a composition is a *reference* between components, never ancestry.

**The composition is pinned by the GraphInstance, not recorded as a revision.** Today a GraphInstance pins one `definition_text` and, when linked, one `ritual_revision`, and the static topology is recomputed from that text ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *Authored definition and elaborated graph are not necessarily the same identity*). A composed run pins the parent's text, each filler's text keyed by hole, and the fill map. A derived **composition identity**, a digest over the parent's normalized digest and the sorted `(hole, filler normalized digest)` pairs, answers "same composed definition?" without minting a new history entity. This is the authored-versus-elaborated distinction the lineage document anticipated ("the same authored Ritual may elaborate differently"): one parent revision elaborates to different static graphs under different fills. DB-04 then applies to the flattened static topology: an inline-authored Ritual with the same qualified names and structure must yield the same topology digest. The composition record is provenance beside it, as authored source is beside normalized identity in bundling §5.

**What each reader sees:**

- **`giwri graph`** renders the flattened topology. Every node carries its origin component and revision, and a hole is drawn as a labelled boundary around its filler's nodes, never as a single opaque node.
- **`giwri why`** answers per node against the component that defined it: `why summon build/compile` names the filler revision, and `why ritual-revision` on the parent lists its runs whatever their fills.
- **Reuse keys are unchanged.** The key is a digest over the process-visible execution contract and nothing else ([`technical-spec.md`](technical-spec.md), exact reuse). Node names, definition identities and composition are not in it, so `build/compile` reuses across parent revisions, across holes, and across fill changes that leave its contract equal.
- **Tethering and Bloodlines** apply per component, unchanged ([`ritual-revision-tethering-semantics.md`](ritual-revision-tethering-semantics.md)). Linking a run to revisions links each component independently. A component whose text matches no recorded revision leaves that component unlinked, a fidelity gap rather than a refusal of the run (proposal).

**"Same Ritual" across two projects.** Runs in projects A and B of parent revision R are runs of the same Ritual at the parent level: `implement`'s visit counts, `review` round counts, and how often each hole's `fail` sent the loop round again are comparable entities across projects. The hole is comparable *at its contract*: outcome distributions, occurrence counts, and durations of the hole's occurrence. Filler internals are different entities in different Grimoires and are never pooled by spelling. `build/compile` in A and in B share a name and nothing else ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *Entity lineage is necessary for longitudinal graph statistics*).

**Independent evolution.** A parent revision that leaves a contract unchanged needs nothing from any project. A filler revision changes that project's composition identity and nothing in the parent. A parent revision that changes a contract breaks every filler of it, and each project's composition is refused at its filler until the filler is revised. A **contract digest** shown by `ritual status` ("the parent Scion's `build` contract differs from the one `rituals/build.ritual.toml` restates") makes that state legible. Resume continues against the pinned components and never re-resolves a fill ([`workflow-definition-lineage.md`](workflow-definition-lineage.md) § *A graph instance is pinned to a definition revision*).

## 6. Environments: the Nix question (O5)

- **A filler's Runtimes belong to the filler.** They are namespaced with it, and filler Summons select only filler Runtimes; parent Summons select only parent Runtimes. No Runtime crosses the boundary in either direction. This also keeps the owner's principle structural: the parent's agent Runtime never needs a toolchain, because the build is a different node with a different Runtime.
- **A project-owned filler may use project-relative references unambiguously**: `./…` installables, Capture sources, Publish destinations. It is consumed by one project, so one definition identity names one project's thing in practice.
- **A shared parent should not use them.** It should use package-list Runtimes (pinned nixpkgs plus packages, which travel with the text) or non-relative pinned references, and push anything project-shaped into a hole.

**Recommendation for O5:** keep `./…` as settled: project-root-relative, legal in any document, and the identity is the authored string. Add no refusal. GIWRI cannot tell a shared document from a project-owned one, because a Grimoire "floats across projects" ([`authored-surface-schema.md`](authored-surface-schema.md) § *`giwri.toml`*) and nothing records that a document is consumed by only one. The answer to the ambiguity is architectural (holes), not a validation rule. A `giwri check` report for "relative installable in a Ritual that declares holes" is a cheap later heuristic if misuse appears (YAGNI until then).

**A related gap the Nix plan should check, not decided here.** "Sandboxes must be reproducible from recorded definitions" holds for a package-list Runtime, whose text determines the environment. For `./flake#attr` the text does not: the flake's content does, and per the schema Nix runs with the project root, the live tree, as its working directory. The realization's store path is recorded, but the flake source that produced it may not be. Realizing a relative installable from the GraphInstance's admission Capture rather than the live root, or at least requiring the flake directory to lie inside the Capture grant, would close the gap. This applies with or without holes.

## 7. Authority

**Recommendation: a contract may carry an authority *ceiling*, checked statically at composition, and never applied as a runtime narrowing.** Illustratively, `authority = { capabilities = [], secrets = false, publish = false }` on `[ritual.hole.build]` means "build gets no network, no credentials, and mutates nothing outside GIWRI". Every filler Runtime selected by a filler command Summon must lie within the ceiling. A filler that exceeds it is a composition refusal, located at the offending Runtime.

- This does not contradict "a command Summon selects a Runtime; it never narrows or extends" ([`authored-surface-schema.md`](authored-surface-schema.md) § *Runtimes*; per-Summon narrowing is "deliberately excluded" under § *Deliberately open*). No Runtime is altered: compositions that would exceed the ceiling are refused. The shape is the project `[capture]` grant's, which Capture Summons "may refine but never widen".
- Effective Waking authority remains derived from the resolved Runtime ([`effect-authority-semantics.md`](effect-authority-semantics.md) §4), so `ambiguous_retry` derivation, the exact-reuse prohibition for effectful Summons (§6.1), and fail-fast membership rules are untouched. A no-effect ceiling does let the parent rely on effect authority never being what blocks a filler Summon from `reuse = "exact"`.
- Authority never flows from parent to filler. A filler inherits no Runtime, secret, or capability. The ceiling only bounds; it never grants ([`effect-authority-semantics.md`](effect-authority-semantics.md) §8: no mechanism "grants authority by itself").
- An absent ceiling means no ceiling. In the owner's current setup the parent and fillers have one author, so the ceiling protects against mistakes, not adversaries; defer it from the first slice (Q8).

## 8. Interactions

- **Loops.** A hole may sit inside a loop body. Loop membership is computed after flattening, so filler nodes on a path to `again` become members and are re-admitted per visit (§3). State crosses the contract only as inputs: the parent may bind `<entry>.state.x` or `<entry>.iteration.number` to a contract input. A filler cannot declare `state` on a parent loop. A filler may contain its own loops, nested under the forest rule and counted toward the nesting limit on the composed graph. Its `max_visits` must read an invocation argument, which a filler does not have today (Q6). A filler loop's `Exhaustion` is internal, and the filler must funnel it into its result producer.
- **Mapped expansion and gather.** An expansion template is one Summon ([`authored-surface-schema.md`](authored-surface-schema.md) § *Expansion sites and gathers*), so a hole cannot be a template and a filler cannot be expanded per item. A filler may contain expansion sites once their runtime exists. A *mapped hole* (one filler occurrence per collection item) would need subgraph templates and a population record over subgraphs. It is out of scope, and must be reopened with the population-encoding care [`boundary-summon-expansion-template-decision.md`](boundary-summon-expansion-template-decision.md) demands. A hole cannot be a group member, because members are Summons or one expansion site.
- **Boundary Summons in fillers** are allowed and are the natural home of project-specific Capture and Publish. A Capture Summon still only refines the project grant ([`boundary-summon-semantics.md`](boundary-summon-semantics.md)). The template prohibition and the fail-fast exclusion are unchanged. A Publish result producer would give the hole `publish_ambiguous` as a possible disposition, and the parent's Publish-after-ambiguous refusal then applies through aliasing.
- **Acknowledgements and leaves.** Each document acknowledges reports about its own nodes in its own `[ritual.acknowledge]`, which is namespaced with it. The parent acknowledges hole-level reports, such as an unhandled `fail` or `execution_failed` of `build`, and cannot name filler internals. A filler-internal failure that the filler does not funnel to its result producer is a leaf of the composed graph that `giwri check` attributes to the filler. Recommendation: check a parent's acknowledgements against the hole as an abstract producer (any subset of its labels, any disposition), so a parent acknowledgement is valid for every filler and never stale under one fill only.

## 9. Answers to the subgraph failure modes

[`workflow-tooling-failure-matrix.md`](workflow-tooling-failure-matrix.md) lists "Subgraph abstraction hides global scheduling/caching" and reference case 22, *Subgraph reuse*: "same component instantiated twice remains visible to global scheduler/provenance".

| Failure mode | Answer |
| --- | --- |
| Nested graph becomes an opaque black box | No nested graph exists. Flattening yields one graph; `giwri graph` and `why` see every filler node, with its origin. |
| Hidden scheduling | One scheduler admits filler nodes by the same recorded-fact rules; there is no child executor or child instance. |
| Hidden caching / reuse invisible | Reuse keys are per Summon and over the process-visible contract only. One filler in two holes is two node sets whose equal contracts share keys, visible per node in `ReuseDecision`. |
| Resource/authority hidden inside the component | Filler Runtimes are declared, namespaced and shown; ceilings make the parent's expectation checkable (§7). |
| Provenance loses which component ran | Each node names its component revision; the GraphInstance pins every component text and the fill. |
| Definition drift under a suspended run | Components are pinned; resume never re-resolves fills. |

## 10. Reconciliation with existing text

The idea conflicts with, or needs amendments to, these statements:

1. **Terminology.** "Slot" is taken ([`authored-surface-schema.md`](authored-surface-schema.md) § *Slots*). The owner's term cannot become an authored keyword without collision. "Socket" collides too: [`effect-authority-semantics.md`](effect-authority-semantics.md) §4 and the schema's § *Deliberately open* reserve sockets as typed effect interfaces.
2. **V1 boundary.** [`roadmap.md`](roadmap.md) says V1 "explicitly does **not** require … graph composition"; [`technical-spec.md`](technical-spec.md) repeats it. Holes are post-V1 unless the owner moves them.
3. **Imports.** [`git-interoperability-and-lifecycle-hooks.md`](git-interoperability-and-lifecycle-hooks.md) assumes the importer names the imported Ritual. Holes invert that while keeping its static, one-graph rule. The section needs a sentence, not a reversal.
4. **One normalized object.** DB-INV-05 requires imports to "resolve to the same normalized execution bundle as equivalent inline authoring". With holes, the parent's normalized identity deliberately excludes its fillers, so the equivalence must be stated at the flattened topology and composition identity (§5), not at the parent's RitualRevision.
5. **One pinned text.** A GraphInstance pins one `definition_text`, and on 0.6.0 "there is no separate elaborated-graph record" ([`workflow-definition-lineage.md`](workflow-definition-lineage.md)). Composition needs several pinned texts plus the fill.
6. **Entries.** "A Summon that waits for nothing … must be listed" in `entries`. A filler has no entries, and its roots wait on contract inputs (§2, push-down).
7. **Loop budgets.** `max_visits` "accepts only an invocation source", which leaves a filler loop without a budget source (Q6).
8. **Runtime scope.** "Runtimes are declared once, at Ritual scope." The composed graph has several Ritual scopes, and namespacing must say whose `default-runtime` applies (each component's own).
9. **`giwri.toml` content.** Today the only execution-affecting project configuration is the Capture grant. A fill is a second kind and must be pinned per GraphInstance (§4).

Not a conflict: [`history-identity-vocabulary.md`](history-identity-vocabulary.md) rejects a Grimoire as "a family of related Rituals". This proposal keeps one Grimoire per evolving Ritual; parent and fillers are separate Grimoires joined by reference.

## 11. Open questions for the owner

1. **Name.** "Slot" and "socket" are taken (§10.1). *Recommendation:* use an ordinary word, `hole` (the programming-language term for a typed empty place) or similar. A lore word is justified only if it protects a distinction ([`terminology-design-principle.md`](terminology-design-principle.md)).
2. **Where fills are bound.** *Recommendation:* `giwri.toml`, as a `fill` map on the parent's `[ritual.<alias>]` naming bound filler aliases. No invocation override or parent default yet (§4).
3. **How a hole settles.** *Recommendation:* pure aliasing to one result producer, with no hole-level fact or record family. A first-class settled hole (a group-like result) would let a parent react to "the filler went quiescent without a result", but nothing needs that yet, and filler authors can funnel failures into a gate.
4. **Contract matching.** *Recommendation:* structural; the filler restates the contract and must match exactly. Variance (extra filler outputs, fewer required inputs, narrower json shapes) can come later. Show a contract digest in `ritual status`.
5. **Pinning and identity.** *Recommendation:* the GraphInstance pins each component's text and the fill. A derived composition digest identifies the composed definition. No composed RitualRevision and no new Grimoire (§5).
6. **Filler arguments and loop budgets.** *Recommendation:* lift filler-declared arguments into the composed invocation, namespaced by hole (`--argument build/retries=3`), with a `default` required so invoking the parent needs no filler knowledge. Not needed for the first slice if first fillers have no loops.
7. **What a filler may read beyond its contract.** *Recommendation:* nothing. `project.capture` and parent arguments arrive only as contract inputs, so the parent's contract is the complete statement of the filler's dependencies.
8. **Authority ceilings.** *Recommendation:* yes, in the static-refusal form of §7. Defer them from the first slice.
9. **Relative installables (Nix plan O5).** *Recommendation:* keep `./…` project-root-relative and legal everywhere, with no refusal. Holes remove the need for one in shared parents. Separately, have the Nix plan decide whether relative installables realize from the admission Capture (§6).
10. **Standalone fillers.** Running `rituals/build.ritual.toml` alone would help make builds less haphazard. *Recommendation:* later, as `awaken` on a filler with contract inputs bound on the command line. The first slice only validates a filler alone against its restated contract.
11. **Modular validation.** Is a parent that is valid against abstract holes, plus a filler valid against its contract, always a valid composition? Not obviously: exclusivity and satisfiability can depend on filler internals. *Recommendation:* composed validation is authoritative. Abstract parent validation is an early check whose guarantee is not claimed until proven.
12. **The minimal first slice: what to plan first.** *Recommendation:* one plan, scoped to make the SDLC loop of §3 run:
    - holes with `file`/`tree`/`json` inputs, outputs, outcomes and an optional `when`; fillers with a restated contract, `contract.<name>` reads, and one result producer;
    - `fill` in `giwri.toml` naming bound filler aliases;
    - static flattening (namespacing, aliasing, input substitution, admission push-down), then the existing validator, with diagnostics located per file;
    - GraphInstance pinning of every component text and the fill; component origin in `giwri graph` and `why`;
    - the conformance example: `examples/feature-loop`'s implement loop split into a parent plus `build` and `test` fillers, whose flattened topology equals the equivalent inline Ritual's (DB-04).

    Excluded from the slice: ceilings, filler arguments and filler loops, invocation-time fills, parent defaults, holes in expansions, standalone filler runs, contract variance. Its first decision is whether the slice moves `giwri_schema` or joins as optional additive fields under the pre-1.0 policy ([`authored-surface-schema.md`](authored-surface-schema.md) § *Schema versions*).
