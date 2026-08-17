# GIWRI — Goblin Loop Engine

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

GIWRI is a Rust-first, local-first declarative graph engine for agentic loop engineering.

Its shortest product definition is:

> **Build-system-style incrementality underneath an agent workflow control graph.**

The repository is currently at the bootstrap / Milestone 0 stage. The technical design is intentionally ahead of the implementation; later roadmap features are documented so early identity, authority, storage, and lifecycle choices do not paint the implementation into a corner.

## Relationship to Necro Engineering

GIWRI has two roles in the [Necro Engineering](https://github.com/cordillera-labs/necro-engineering) research program: it is both a **tool for running long-horizon agentic engineering experiments** and the program's **first major self-hosting testbed**.

As an instrument, GIWRI is intended to provide generic graph execution, incremental reuse, immutable/private state branching, provenance, gates, bounded recurrence, and other substrate needed to express experimental workflows without baking experiment-specific roles into the engine.

As a specimen, GIWRI is itself intended to be subjected to Necro Engineering practices and measured over repeated generations. Those research practices include:

- **Ablative Reimplementation** — deliberately remove or withhold bounded implementation and reconstruct required behavior from surviving evidence.
- **Test Vitality Analysis / Woundkeeping** — maintain longitudinal evidence about which deliberately introduced faults individual tests have demonstrated an ability to detect.
- **Architectural Repartitioning** — a later research track that challenges inherited module boundaries through bounded merge, repartitioning, and possible interface ablation.

Necro Engineering owns the experimental methodology, evaluator meaning, acceptance policy, longitudinal analysis, and research conclusions. GIWRI remains semantically opaque to node purpose: an evaluator, reconstruction agent, scorer, renderer, compiler, or reviewer is an ordinary workflow participant with declared execution semantics rather than a privileged GIWRI node type.

## Experimental status and safety

> **GIWRI and the Necro Engineering practices it supports are experimental research software. They are not stable and are not intended for production use.**

Necro Engineering deliberately studies **destructive maintenance practices**. Experiments may intentionally delete, damage, merge, repartition, or otherwise withhold portions of working implementations in bounded descendant states so they can be reconstructed and compared with a preserved healthy baseline.

These practices are research hypotheses, **not established methods for improving software correctness, quality, safety, or maintainability**. Their value must be demonstrated empirically against appropriate controls and may be falsified by the research. Passing an evaluator after destructive reconstruction does not by itself prove that the resulting software is equivalent to, safer than, or better than the original.

Nothing in this repository should currently be treated as a stable API, file format, execution contract, compatibility promise, security boundary, or production guarantee. Use GIWRI and destructive Necro Engineering workflows only in appropriately isolated, recoverable development or research environments with valuable state, credentials, and production systems kept outside the experiment's blast radius.

## Design laws

- **Immutable state is shared. Mutable state is private. Shared mutable state is an explicit effect.**
- **GIWRI is semantically opaque to node purpose.** It governs inputs, outputs, resources, capabilities, effects, reuse, gates, notifications, scheduling, and provenance; workflow authors decide what nodes mean.
- **Engine-private state is not a workflow capability.** Physical CAS internals, authoritative provenance, retention roots, and reclamation controls are never workflow-addressable.
- **A workflow may declare disposability; it may not perform historical reclamation.**
- **Module names declare responsibility.** Generic `util`, `utils`, `helper`, and `helpers` buckets are forbidden rather than allowed to become dependency gravity wells.

## Documentation

- [`docs/technical-spec.md`](docs/technical-spec.md) — repository-local Draft 0.9 architecture snapshot; the full canonical specification remains maintained separately until it can be copied byte-for-byte.
- [`docs/roadmap.md`](docs/roadmap.md) — minimal V1 and later milestone boundaries.
- [`docs/engineering-rules.md`](docs/engineering-rules.md) — executable architecture constraints, test-integrity rules, and the policy for future custom checks.
- [`docs/developer-tooling.md`](docs/developer-tooling.md) — the planned `giwri-dev` repository self-inspection and maintenance interface.
- [`docs/lore.md`](docs/lore.md) — GIWRI-focused canonical lore and CLI voice.
- [`CONTRIBUTING.md`](CONTRIBUTING.md) — development and 100% coverage policy.

## Development

GIWRI targets stable Rust. Install the developer tooling and repository hooks with:

```bash
./scripts/bootstrap-dev.sh
```

Then run the same checks used by CI:

```bash
./scripts/check.sh
```

The project requires **100% line, function, and region coverage** for executable Rust source. Pull requests are intended to require the `coverage-100` CI check before merge. Repository-specific architecture rules are also exercised locally and by the `quality` CI job.

The long-term contributor interface is `giwri-dev`: one discoverable repository-maintenance command surface over checks, coverage, rule inspection, hooks, and other development operations. The current scripts remain bootstrap plumbing until that interface is implemented.

## License

Apache License 2.0. See [`LICENSE`](LICENSE).
