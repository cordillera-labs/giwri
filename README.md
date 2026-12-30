# GIWRI — Goblin Loop Engine

**Pronounced “Geary.”**

> **Nothing is dead. It is merely cached incorrectly.**
>
> - Skivrik Gravegrin, Senior Dependency Necromancer

GIWRI is a Rust-first, local-first declarative execution engine for **experimental agentic graph engineering**.

Its two highest-level product definitions are:

> **GIWRI is an execution engine in which the workflow itself can be treated as an experimental system.**
>
> **Build-system-style incrementality underneath an agent workflow control graph.**

Its durable authority is modeled as an **immutable causal fact graph**: observations and immutable values have stable identity, explicit relationships define happens-before, compatible replica histories converge by identity-preserving union, and mutable-looking state is derived rather than made authoritative by recency or overwrite. See [`docs/causal-history-and-convergence-semantics.md`](docs/causal-history-and-convergence-semantics.md).

GIWRI is designed both to **run experiments with agentic graphs** and to **run experiments on the graphs themselves**. It combines resumable incremental execution, retained provenance, explicit deterministic and nondeterministic reuse semantics, controlled perturbation, and later graph simulation so engineers can measure how agentic workflows actually behave rather than treating retry counts, recurrence limits, recovery branches, evaluator placement, fan-out, prompts, and other graph structure as untested convention.

The long-term research target is the **empirical study of agentic graph architecture**: measuring real traversal, latency distributions, failures, retries, recurrence, resource use, branch utility, and recovery behavior; intentionally perturbing those graphs; and using observed distributions to simulate proposed structural changes. See [`docs/empirical-agentic-graph-engineering.md`](docs/empirical-agentic-graph-engineering.md).

The repository is currently at an early implementation stage. The technical design is intentionally ahead of the implementation; later roadmap features are documented so early identity, authority, storage, and lifecycle choices do not paint the implementation into a corner.

## Why GIWRI?

GIWRI has two reasons to exist:
- I want a system optimized for locally running large numbers of parallel agentic engineering experiments that delete, modify, and create code, images, binary files, etc that makes destructive software experimentation safe, robust, resumable, and measurable.
- I want a reasonably sized software project with enough complexity that it has a real possibility of collapsing under its own weight from heavy agentic engineering that I am nonetheless fine writing off as a total loss if it gets to a state where it can't be recovered, which I can experiment on with a set of automated destructive software engineering practices I am calling **Necro Engineering**.

The first goal has grown into a broader research question: **how should agentic graphs actually be engineered for different problems?** If a workflow has three retries, five recurrence passes, twenty parallel candidates, two evaluators, and a recovery branch, those choices are hypotheses about reliability, cost, latency, and output quality. GIWRI should make it possible to measure whether they are true, perturb them deliberately, and eventually simulate counterfactual graph designs from observed evidence.

I do not guarantee that this project will survive, I hope to break it relentlessly so it can be resurrected better.

## Necro Engineering: destroying your codebase to make it better

[Necro Engineering](https://github.com/cordillera-labs/necro-engineering) is a proposed set of interlocking experimental destructive software maintenance engineering practices meant to automate software maintenance, which is pressing as the increased velocity of agentic engineering introduces complexity into a codebase faster than it removes it. Proposed practices include ablative reimplementation, mutation witness testing, rule witness testing, and architectural repartitioning. The intent is to intentionally destroy, damage, mutate, or remove parts of a codebase, test suite, or determinisitc rulesets (e.g. linting) in an attempt to rebuild them with less complexity, less legacy cruft, better architecture, etc.

Necro Engineering as a proposed software engineering practice is distinct from refactoring in general in that the point is to reimplement bounded sections of a codebase without reference to the working code, while tracking the performance of tests, rules, required contracts and interfaces that define the required functional properties to attempt to target the parts of a codebase most in need of destructive reimplementation. As a discipline, it's goal is broader than simple 'reimplement a part of this codebase', but rather to try and codify a set of interlocking engineering practices which support eachother surrounding the intentional removal of code, tests, engineering rules, and legacy decisions which accumulate complexity over time so that software maintenance can be measured and automated as part of a self-renewing engineering practice. The velocity and sloppiness of software coding agents requires that attention move beyond the implementation of code to larger questions which are closer to an ecology of renewal and decay that governs a complex self adjusting system. 

Necromancy seemed like an appropriate metaphor for intentionally destroying and rebuilding your codebase.

## Necro Engineering's Patient Zero

GIWRI has two roles in the [Necro Engineering](https://github.com/cordillera-labs/necro-engineering) research program: it is both a **tool for running long-horizon agentic engineering experiments** and the program's **first major self-hosting testbed**.

As an instrument, GIWRI is intended to provide generic graph execution, incremental reuse, immutable/private state branching, provenance, gates, bounded recurrence, and other substrate needed to express experimental workflows without baking experiment-specific roles into the engine.

As a specimen, GIWRI is itself intended to be subjected to Necro Engineering practices and measured over repeated generations. Those research practices include:

- **Ablative Reimplementation** — deliberately remove or withhold bounded implementation and reconstruct required behavior from surviving evidence.
- **Mutation Witness Analysis** — maintain longitudinal evidence about which deliberately introduced faults individual tests have demonstrated an ability to detect.
- **Rule Witness Analysis** — maintain longitudinal evidence about the enforcement of programmatic rules as an evidence base to assess whether a rule performance over time. 
- **Architectural Repartitioning** — a later research track that challenges inherited module boundaries through bounded merge, repartitioning, and interface ablation.

The goal of studying these techniques as a coherent whole is to synthesize an engineering practice that produces an automated self correcting and self interrogating software maintenance practice. A working development loop must do more than just add code, it must also take it away. This is true of the implementation, the test suite, and the rules which guide the development trajectory of the codebase as a whole. Ignore any layer and complexity simply accumulates elsewhere.

Necro Engineering owns the experimental methodology, evaluator meaning, acceptance policy, longitudinal analysis, and research conclusions. GIWRI remains a tool semantically opaque to purpose: an evaluator, reconstruction agent, scorer, renderer, compiler, or reviewer is an ordinary workflow participant with declared execution semantics rather than a privileged GIWRI node type.

GIWRI also provides a complementary kind of self-interrogation at the workflow layer. As its own Rituals accumulate retries, recurrence, evaluators, prompts, recovery paths, fan-out strategies, and historical exceptions, GIWRI should be able to measure and experimentally challenge those structures rather than preserving them merely because they are inherited. Necro Engineering can therefore study both the software that implements an automated engineering system and, through GIWRI, the graph architecture that organizes its work.

## Experimental status and safety

> **GIWRI and the Necro Engineering practices it supports are experimental research software. They are not stable and are not intended for production use.**

Necro Engineering deliberately studies **destructive maintenance practices**. Experiments may intentionally delete, damage, merge, repartition, or otherwise withhold portions of working implementations in bounded descendant states so they can be reconstructed and compared with a preserved healthy baseline.

These practices are research hypotheses, **not established methods for improving software correctness, quality, safety, or maintainability**. Their value must be demonstrated empirically against appropriate controls and may be falsified by the research. Passing an evaluator after destructive reconstruction does not by itself prove that the resulting software is equivalent to, safer than, or better than the original.

Nothing in this repository should currently be treated as a stable API, file format, execution contract, compatibility promise, security boundary, or production guarantee. Use GIWRI and destructive Necro Engineering workflows only in appropriately isolated, recoverable development or research environments with valuable state, credentials, and production systems kept outside the experiment's blast radius.

## Running a Ritual in a project

Initialize GIWRI in the project you want to work on and review the Capture grant in `giwri.toml`. The default grant is empty; add the project paths the Ritual needs, then use `giwri capture status` to inspect what will be included. Do not include credentials or build caches. `giwri status` gives a project overview, including recent run IDs and Ritual documents; `giwri list runs` and `giwri list rituals` show those inventories directly. Project-state commands walk upward to the nearest initialized root when `--project` is omitted, and identify the resolved root in their human reports. An explicit `--project` always takes precedence and is labeled explicit.

```sh
giwri init                    # once, in the project root
# Edit giwri.toml to grant the paths the Ritual needs.
giwri status
giwri capture status
giwri list rituals
giwri check path/to/ritual.toml
giwri ritual status path/to/ritual.toml  # inspect history and current Alcove fills
giwri --json invoke path/to/ritual.toml --unlinked
```

Scratch is normally removed when each Waking ends. For a debugging run only,
`giwri invoke path/to/ritual.toml --retain-scratch-on-limit` or
`giwri resume <execution-continuation> --retain-scratch-on-limit` keeps a
Waking's scratch when the watchdog stops it for exceeding its limit. The
summary prints the retained path and an `rm -rf --` cleanup command; `--json`
includes the paths in `retained_scratch`. Scratch remains private debugging
residue and is never harvested as workflow evidence.

Use `giwri list rituals` or bare `giwri invoke` to discover project Rituals;
pass the chosen document path to `giwri invoke`. The invocation prints a typed
`GraphInstance` ID; inspect it with `giwri report --latest`, or with
`giwri report <graph-instance-id>` for an earlier run. `giwri show --latest
<step>` prints what one of its steps produced. To start tracking a
document's definition history, run `giwri ritual track <path> --name <alias>`
and add the reported stanza to `giwri.toml` yourself.
`giwri ritual status <path>` shows its current history selection and, for a
parent, the current contract state of each selected Alcove fill.

`giwri ritual status <parent>` compares each selected imported Ritual's current
restated contract with the parent's current Alcove contract. A mismatch names
the affected fill path and differing members; revise the fill or parent before
composing them. The report describes working files and configuration. Existing
runs remain pinned to the composition they recorded. Untracked, unselected,
rival, missing, and malformed fills have distinct findings; one unavailable
fill does not hide the status of the others.

For presentation rules, terminal detection, and the versioned `--json`
project-resolution context, see [the CLI contract](docs/cli-presentation-and-machine-contract.md).

An invocation captures the project and provides private filesystem views to its Wakings. The result identifies the recorded facts and prints its GraphInstance ID; use `giwri why activation <id>` to explain an Activation and `giwri report --latest` to inspect the run. Publish explicitly when retained output should cross back into a mutable filesystem. Runtime network and other external effects follow their declared authority independently of filesystem isolation. See the [runnable examples](examples/README.md) for complete workflows.

### Compare retained project states

`giwri diff <before-tree> <after-tree>` compares two tree identities already retained in the project's content store. Capture a baseline, make changes, and capture again; use the tree identities printed by each Capture:

```sh
giwri capture
# make a change in the project
giwri capture
giwri diff <baseline-tree-id> <current-tree-id>
giwri --json diff <baseline-tree-id> <current-tree-id>
```

The comparison reads immutable CAS content directly and does not require Git or change project history. It reports added, deleted, and modified paths, portable entry kinds and symlink targets, and bounded text changes; binary files are identified without rendering their bytes as text. Machine output is versioned. The report states its limits and marks omitted paths or details as truncated. Diff can inspect a tree only while its content remains retained.

## Design laws

- **Immutable state is shared. Mutable execution state is private. External authority is explicit.** Persistent filesystem state crosses through Capture/Publish; Waking effects such as network or device authority are modeled separately from filesystem bindings.
- **Observation is not authority.** Preserved evidence does not become a successful output, terminal fact, resource-limit cause, or external-effect conclusion without the authoritative record that owns that meaning.
- **Causality is an explicit partial order.** Happens-before comes from recorded ancestry, dataflow, continuation, frontier, and other causal relationships; wall-clock time, UUID order, scheduler order, insertion order, and merge direction never manufacture causality.
- **Compatible authoritative histories converge by identity-preserving union.** Merge is commutative, associative, and idempotent at the fact layer; concurrent legitimate observations survive, while same-identity/different-body history is an integrity failure rather than last-writer-wins.
- **Views are projections over authoritative immutable history; the view is not the history.** Materialized trees, operator views, indexes, caches, and future chunked physical representations may change or be rebuilt without becoming the logical state they project.
- **GIWRI is semantically opaque to node purpose.** It governs inputs, outputs, private filesystem scopes, external-effect authority, resources, reuse, gates, notifications, scheduling, and provenance; workflow authors decide what nodes mean.
- **Declared structure bounds runtime execution.** The pinned definition declares executable templates, expansion sites, and permitted connectivity. Runtime may traverse declared control and instantiate finite mapped activations at declared expansion sites from preserved finite collections; it may not introduce undeclared executable definitions or connectivity relations.
- **The workflow is an experimental object.** Graph structure and policies should be measurable and, where practical, experimentally challengeable.
- **Engine-private state is not a workflow capability.** Physical CAS internals, authoritative provenance, retention roots, and reclamation controls are never workflow-addressable.
- **A workflow may declare disposability; it may not perform historical reclamation.**
- **Module names declare responsibility.** Generic `util`, `utils`, `helper`, and `helpers` buckets are forbidden rather than allowed to become dependency gravity wells.

## Contributing

The research goals of Necro Engineering are intended to compensate for the weaknesses of high velocity agentic engineering. As such, contributions of all types are encouraged, both human and AI written. Before contributing, read the full [contributor guide](https://github.com/cordillera-labs/giwri/blob/main/CONTRIBUTING.md), and be mindful of meeting the requirements. As a standing rule, the project requires 100% code coverage for all PRs. This is to establish a baseline that all code paths have actually been tested. It does not guarantee correctness, and contributors are expected to exercise their own contributions thoroughly before submitting them, including the test suite. Additional contribution gates will be added as the project matures.

If you believe this is a valuable project and want to support me in developing giwri or studying Necro Engineering in other ways, such as compute allocations for large scale experiments, access to preview LLM models, benchmarking, financial support, etc, please contact me at info@cordilleralabs.ca

I will make a discord or matrix server if there's enough interest.

## Lore

giwri and the larger necro engineering project shares a fictional fantasy history grounded in necromancy as a metaphor for the software design, behaviour, commands, and systems engineering principles in the project. It has value as a mnemonic method of anchoring complex technical practices in a memorable way, but it's also just great fun!

giwri was created in a boiler room so deep beneath the ivory spires of the high wizards that its function is not consistently recorded in the municipal ledgers, despite the systems passing through it being critical to the city above. Necroburough is capable of impossible feats of magic, but direct civic heat magic is heavily restricted after centuries of fires, elemental incidents, runaway enchantments, and other reasons the High Ossuary insists are available in the relevant appendices. The legally straightforward solution is therefore an enormous, soot-blackened network of boilers, pumps, heat exchangers, and steam mains that would not look out of place in the nineteenth century.

Much of the steamworks is fed by residual heat leaking upward from the municipal Dragon's lair while it slumbers. The Dragon is an engine of terrifying destructive potential and is, by all available evidence, bored to tears by its accidental career in district heating. The dead do not particularly care whether a chamber is warm, but the living operators, apprentices, clerks, hospitals, kitchens, baths, and residences do. This makes the steamworks both indispensable and strangely easy for a mostly undead bureaucracy to treat as ancillary infrastructure.

Skivrik Gravegrin began there: self taught, effectively outside the formal magical hierarchy, maintaining systems too low in the city and too mundane in purpose to attract prestige but too interconnected to be allowed to fail. He built GIWRI as an illicit system of magical automations to route around the bureaucratic nonsense imposed on his municipal necropolis.

Skivrik called his invention:

>    GIWRI — Gravegrin’s Inferior-but-Working Ritual Index

The word inferior was a strategic choice. Skivrik knew the High Wizards would dismiss something that sounded important. He described GIWRI as a private list that happened to wake only the **Summons** actually required by a **Ritual**. It was also a prank. The official systems were technically sophisticated, highly ceremonial, and routinely over-eager. Skivrik wanted to prove that they could be outperformed by “a list.”

The list worked.

When the city became dependent on GIWRI, the High Ossuary could not bear to acknowledge that critical municipal infrastructure was called Gravegrin’s Inferior-but-Working Ritual Index. Renaming it would have broken source inscriptions, ritual interfaces, cache records, old seals, boiler-room signage, and a great deal of institutional pride. So the Wizards performed the most natural bureaucratic act available: they declared that the acronym had always meant something else.

>    GIWRI — Grimoire Index of Warding, Ritual, and Interment

The official institutional explanation is that giwri is and has always been a sanctioned project of the High Ossuary, given that it stared in their basement. Skivrik doesn't mind too much because his familiar Mori, Principal Raven of Cache Invalidation, reminds all bystanders where it came form.

> “*IN-FER-IOR*.”
>
> - Mori, every single time. 

Necroburough has been around for untold eons, filled with magic, monsters, and mayhem. But centuries ago the high wizards tamed it into a marvel of undead civilization through rigorous bureaucracy, self-enforcing magic with provable outcomes, and rigorous licensure and certification programs on the use of magic, production and enchantment of artifacts, and disposal of damaged, decaying, and wild magical artifacts and creatures. At least, that's what the wizards say. A djinn in the underspires might call it a stifling boot on the natural magical spirit of all living and unliving things. Do mind that the wizards have ruled that no one is to speak or listen to a djinn without at least 5 years of apprenticeship experience in the writing of Arcane Covenants and an 85% score on the Binding Arts & Rites (B.A.R.) Examination as a result of countless incidents. The wizards are not incompetent, per se, but their bureaucracy creaks and groans under it's own weight every minute of every moon. Their rules are just as likely to cause problems as to prevent them, and no one has time to read every tome anyway. But every rune has been written in blood that gives the rule itself a life of sorts to enforce it's edict, often in ways no one predicted and no one remembers how to change, given the age of most of them. And so, the wizards add yet more rules every time a problem arises, and Necroburough creaks along despite the difficulty of doing anything at all.

giwri started as a 'little list' of **Rituals**, each composed of **Summons** that could wake reanimated labor only when work actually needed doing. The runtime workers raised to perform those **Wakings** came to be called **Servitors**. It was neither rigorous nor certified, but it made the plumbing work. The dead are not the most reliable of agents, and the wizards distrust such things which lack their vital judgement and obliviousness to mortal danger. The undead are perfectly happy to build a bridge to nowhere over a lava pit and then route deliveries through it. Relying on the unreliable offends many wizards, but their own systems had broken down to the point where the mostly reliable undead were a substantial improvement in managing the mundane affairs of Necroburough.

Skivrik's rise through the High Ossuary is less a story of institutional acceptance than of accumulating dependency. He starts beneath the bottom of the formal hierarchy and is promoted, titled, licensed, exempted, and repeatedly disciplined because each attempt to treat him as disposable reveals another municipal system that is not. Eventually the self-enforcing disciplinary magic itself begins consulting GIWRI to determine whether Skivrik's access is operationally required. More than one order barring him from critical infrastructure has therefore opened the forbidden door for him because maintaining the system enforcing the order was, according to the Index, necessary work.

The resulting carve-outs are now part of the same blood-written bureaucracy the Wizards intended to use to contain him. Skivrik finds this extremely funny. The High Ossuary does not. GIWRI becomes critical infrastructure of exactly the kind that gains exceptions, approvals, forgotten sections, and sacred compatibility requirements, and the circle of dead bureaucracy begins to repeat again.

That is also where the technical recursion becomes literal. Once GIWRI's own Rituals accumulate enough retries, recovery paths, evaluator stages, prompts, exceptions, and inherited graph structure, Skivrik does not merely turn destructive software-maintenance techniques on GIWRI's source code. He turns the Index on its own operational doctrine: measure which paths are actually traversed, perturb rare failures, ablate inherited branches, compare alternative graph structures, and ask what evidence says each piece still deserves to exist.

> **“Ah. We’ve become Wizards.”**

> Skivrik Gravegrin, Senior Dependency Necromancer, Unauthorized Reanimator of the Lesser Dead, Keeper of the Second Spare Key, and Repeatedly Barred from Six Cemeteries.
> 
> - Skivrik's legal title on Official Letterhead when he must produce a notarized Arcane Covenant.

Skivrik is not evil in a grand, world-ending sense. He is a brilliant, observant, deeply unserious systems necromancer who learned the art because it gave him new and better ways to irritate pompous people.

Under the jokes, Skivrik has a stubbornly serious engineering ethic: wake only what needs waking, explain why it woke, keep known facts separate from guesses, and let failures happen only inside bounded blast radii. He distrusts ceremony without evidence and inherited rules without witnesses; if a High Wizard says “that cannot possibly happen,” Skivrik would rather build the smallest safe counterexample than argue about it for six meetings. His methods are irreverent, but the point is always causal clarity, reversible experiments, and less needless work for both the living and the dead.

> **“The dead deserve rest. The living deserve short feedback loops.”**

## Definition history

GIWRI treats a workflow definition the way Necroburough treats a body: exact
facts about it — what it contained, which revision produced it, what ran
because of it — are always recoverable, even when the longer story of what it
*continues* is still being argued over. `giwri-lore` is the part of GIWRI
that keeps those two questions separate on purpose. It will tell you
precisely which Ritual revision a run used. It will tell you, honestly, when
it doesn't yet know whether that revision is a rename, a replacement, or
something genuinely new — and it will never quietly decide for you. See
[`giwri ritual`](docs/definition-revision-store.md) for the mutation surface;
`giwri why grimoire`, `giwri why ritual-revision`, and `giwri why bloodline`
inspect the recorded facts without reopening the current Ritual document.

## Documentation

- [`docs/empirical-agentic-graph-engineering.md`](docs/empirical-agentic-graph-engineering.md) — research framing for treating agentic graph architecture as a measurable, perturbable, and eventually simulatable experimental object.
- [`docs/empirical-graph-literature-review-agenda.md`](docs/empirical-graph-literature-review-agenda.md) — prior-art agenda spanning manufacturing defect/quality propagation, process and chemical systems engineering, and direct CS empirical-workflow research.
- [`docs/workflow-tooling-failure-matrix.md`](docs/workflow-tooling-failure-matrix.md) — comparative investigation of workflow-tool mechanisms by failure mode, ending in GIWRI adopt/adapt/reject decisions and reference invariants.
- [`docs/control-execution-semantics.md`](docs/control-execution-semantics.md) — pre-format semantic decisions for declared structure, runtime mapped multiplicity, retries, revenance, reuse, outcomes, failure retention, fan-out, Vigils, resume, and fault campaigns.
- [`docs/semantic-value-and-slot-model.md`](docs/semantic-value-and-slot-model.md) — proposal for generic semantic slot values, including canonical JSON distinct from collection/population semantics.
- [`docs/vigil-interaction-contract.md`](docs/vigil-interaction-contract.md) — proposal for a transport-neutral Manual Gate/Vigil interaction envelope consumable by CLI, GUI, web, API, and integrations.
- [`docs/workflow-definition-lineage.md`](docs/workflow-definition-lineage.md) — design direction for durable workflow source history, exact definition revisions, entity lineage, graph-instance pinning, and coherent longitudinal statistics across evolving Rituals.
- [`docs/definition-revision-store.md`](docs/definition-revision-store.md) — the as-built `giwri-lore` revision store and `giwri ritual` CLI: on-disk shape, two-level divergence, and a worked track/record/snapshot/import/verify walkthrough.
- [`docs/technical-spec.md`](docs/technical-spec.md) — repository-local architecture snapshot aligned with the current normative semantic documents and schema-freeze boundaries.
- [`docs/roadmap.md`](docs/roadmap.md) — minimal V1 and later milestone boundaries.
- [`docs/engineering-rules.md`](docs/engineering-rules.md) — executable architecture constraints, test-integrity rules, and the policy for future custom checks.
- [`docs/developer-tooling.md`](docs/developer-tooling.md) — the planned `giwri-dev` repository self-inspection and maintenance interface.
- [`docs/gui-visual-design.md`](docs/gui-visual-design.md) — non-normative GUI visual language, hybrid rendering direction, and desktop/tablet/mobile interaction posture.
- [`apps/giwri-desktop/README.md`](apps/giwri-desktop/README.md) — the desktop application (Svelte frontend, Tauri host crate): authority boundary, least-privilege posture, host requirements, and the exact local commands.
- [`docs/lore.md`](docs/lore.md) — GIWRI-focused canonical lore and CLI voice.
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — development and 100% coverage policy.

## Development

GIWRI targets stable Rust, at the version pinned in `rust-toolchain.toml`. Install the developer tooling and repository hooks with:

```bash
./scripts/bootstrap-dev.sh
```

Then run the same checks used by CI:

```bash
./scripts/check.sh
```

The project requires **100% line and function coverage** for executable Rust source; the region-coverage gate is currently held at 99% only because of a confirmed LLVM coverage-instrumentation artifact and will be restored to 100% once that artifact is resolved (see `scripts/coverage.sh`). Pull requests are intended to require the `coverage-100` CI check before merge. Repository-specific architecture rules are also exercised locally and by the `quality` CI job.

The long-term contributor interface is `giwri-dev`: one discoverable repository-maintenance command surface over checks, coverage, rule inspection, hooks, and other development operations. The current scripts remain bootstrap plumbing until that interface is implemented.

## License

Apache License 2.0. See [`LICENSE`](LICENSE).
