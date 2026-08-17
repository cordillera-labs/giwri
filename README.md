# GIWRI — Goblin Loop Engine

> **Nothing is dead. It is merely cached incorrectly.**
>
> — Skivrik Gravegrin, Senior Dependency Necromancer

GIWRI is a Rust-first, local-first declarative graph engine for agentic loop engineering.

Its shortest product definition is:

> **Build-system-style incrementality underneath an agent workflow control graph.**

The repository is currently at the bootstrap / Milestone 0 stage. The technical design is intentionally ahead of the implementation; later roadmap features are documented so early identity, authority, storage, and lifecycle choices do not paint the implementation into a corner.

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
