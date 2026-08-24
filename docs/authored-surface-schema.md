# Authored surface schema — V1 settlement

This document settles the V1 TOML authoring surface for GIWRI project configuration and Ritual root documents. It is a surface over already-settled semantics: nothing here introduces execution behavior, and where this document and a semantic document disagree, the semantic document wins.

The shapes below were validated by a naive-author reconstruction exercise: independent weaker models from two model families authored candidate surfaces from the semantic documents alone, and the shapes adopted here are those the authors converged on independently, with divergences resolved by explicit decision. Prior art informed the edge model: consumer-side input declaration (CWL/WDL/Bazel/GitHub Actions tradition) combined with producer-side outcome routing (Step Functions tradition), matching GIWRI's settled producer-side output policy.

## Two authored files

- **`giwri.toml`** — tracked project configuration at the project root. Single authority for Capture boundaries. Never contains Ritual definitions.
- **Ritual root documents** — one physical TOML document per Ritual, conventionally named `<name>.ritual.toml`, containing the three independently normalized semantic domains. The filename is not semantic identity.

## Authoring style is not identity

The canonical authoring style is **one keyed header per construct with inline-table arrays for entries**:

- constructs are keyed tables (`[ritual.summon.build]`), so a duplicate name is a TOML parse error rather than a validation pass;
- entry lists (`input`, `binding`) are arrays of single-line inline tables, one entry per line;
- small maps use dotted keys (`slots.artifacts = {...}`, `policy.resolved = [...]`).

Any TOML representation producing the same parsed structure is equally valid: normalization erases formatting, comments, and table order, so authoring style never affects normalized identity.

## `giwri.toml`

```toml
schema_version = 1

[project]
name = "example-service"        # human label; not a GIWRI identity

[capture]
include = [
    "src/",                     # trailing slash: recursive directory scope
    "Cargo.toml",               # no trailing slash: exact file
]
exclude = [
    "target/",
    "src/generated/",           # narrower exclude refines broader include
]
```

Capture patterns use the **binding path-scope algebra** — exact file or recursive directory, refined by the narrower scope — not a glob or gitignore pattern language. `.giwri/` and `.git/` are never listed: the engine excludes them regardless of configuration, and listing them would imply they are configurable.

Open, deferred to the tracked-Ritual registration design: whether `giwri.toml` carries a tracked-Ritual registry or default-Ritual pointer.

## Ritual root document

Three top-level domain tables, each independently normalized and digested under its own domain:

```toml
schema_version = 1

[ritual]        # functional definition — normalized-definition domain
[fault_overlay] # execution overlay — its own domain; absent when unfaulted
[metadata]      # descriptive only — its own domain; never execution-affecting
```

No key may straddle domains; the table boundary is the domain boundary.

## Entries

Every Ritual declares its activation roots explicitly:

```toml
[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]
```

- `entries` is **required** and names declared Summons. Entry is never inferred from graph structure: a Summon with no derived incoming edges that is not a declared entry (and not an expansion template) is a validation error, not a silent second root.
- An entry Summon must have no derived incoming edges — a root that waits on predecessors could never activate.
- Every Summon must be reachable from a declared entry or be an expansion template; unreachable Summons are a validation error.
- **Selection**: at invocation (including deferred/queued starts) the invoker selects which entries activate. A Ritual with exactly one declared entry needs no selection — the sole entry is selected automatically. With two or more, selection is mandatory: invocation without one fails with a message enumerating the configured entry points and telling the user to pass one. Several entries may be selected together.
- The selected entry set is recorded in the effective configuration snapshot, never in the definition: same definition revision, different selections are different instance configurations.
- Why an entry was chosen — the external precondition — stays outside GIWRI, per semantic opacity. Alternative entries whose branches converge on a shared tail are reserved for the later OR-join/conditional-control work; V1 fan-in is an AND-join, so an unactivated alternative branch skips shared consumers.

## Summons

```toml
[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"                    # omitted -> "never"
runtime = { capabilities = [], timeout = "15m" }
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "output",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }
```

- **`command`** — argv array. Shell interpretation only when explicitly spelled (`["sh", "-c", ...]`).
- **`reuse`** — reuse policy; `"never"` when omitted, per the settled conservative default.
- **`runtime`** — the runtime/capability contract. The V1 vocabulary is deliberately minimal (`capabilities` string list, `timeout`); the full capability/resource vocabulary is open and additive.
- **`binding`** — filesystem bindings: `kind` is one of the closed five (`read` / `edit` / `output` / `scratch` / `effect`); `path` uses the trailing-slash scope convention. Non-filesystem effect addressing is open; V1 `effect` bindings name filesystem paths.
- **`slots`** — the named output slots of the result contract (below).
- **`input`** — consumer-side value bindings (below). A `read` binding for an input target is implied by the input entry itself and is not declared twice.

## Slots

**The commit unit is the snapshot, not the slot.** A terminal Waking commits one immutable result state — the post-state of the Summon's writable scopes, composed with its already-immutable resolved inputs where a whole-view value is wanted — as a Merkle tree in the CAS. That snapshot is the single mechanism: it is what flows between nodes, what persistence policy retains as failure evidence, and what Publish can apply to the mutable project root. Bindings are authority/scope declarations that shape the view and therefore the snapshot; they are not dataflow constructs.

**The snapshot is view-anchored, never project-anchored.** A result state contains exactly what the Summon declared — resolved inputs plus writable post-state — and never undeclared project context riding along. This is a reuse-correctness requirement: a node that read only `/src/` is exactly-substitutable when `/src/` is unchanged, and if its committed result silently carried the rest of the project, substitution would graft stale undeclared content into a run whose project has moved. "Whole current project plus this node's outputs" is a real and common value, but it is produced by **explicit composition**: a downstream Summon binding `project.capture` at `/` alongside the producer's output slot (the fan-in assembly rules compose the descendant project state as Merkle references), or Merge Publish, whose settled semantics already capture the destination and commit the composed state before applying. Not every activation view is a project state — a view assembled from several producers' subtrees has no project-root correspondence — and project-state ancestry belongs to Capture states and their explicitly composed descendants, not to every view.

A slot is **sugar over that snapshot**: a stable name for a `(snapshot, path)` reference.

```toml
slots.<name> = { path = "<view path>", kind = "file" | "tree" | "collection" }
```

- Because the snapshot is a Merkle tree, the subtree at the slot path already has its own digest as an inner node — resolving a slot reads off an existing digest; nothing is extracted or copied. `build.artifacts` and "build's snapshot narrowed to `/dist/`" are the same value.
- What the slot adds beyond the name is the **contract check**: at commit the declared path must exist in the snapshot and match the declared kind, else the Waking is `contract_failed`. A collection slot additionally requires a single JSON array, canonicalized at collection commit.
- The `ActivationResolution` maps slot names to these digests; downstream resolved input sets record `(source_resolution, source_slot)` per the frozen dataflow model.
- Content in writable scopes **not covered by any slot** is still committed into the snapshot — persisted, publishable, present in retained evidence, reachable through a whole-view slot or an evidence input — but has no stable dataflow name and cannot be bound downstream. This is the no-pathname-coupling law: dataflow references are declared names, never agreements about producer-internal paths. A producer may reorganize its view paths as a producer-side edit while every consumer's `from` reference is untouched.
- Producer and consumer view paths never need to agree; the slot is what crosses between private views.
- A whole-view or whole-scope snapshot is expressed by slot granularity (`path = "/"` or an edit scope), not by a separate mechanism.
- Slot names are stable across definition revisions while content changes per run — the longitudinal address of "the same output."

**Collection slots**: the value at a collection slot path must be a **single JSON array** (RFC 8259). The engine parses it, validates finiteness, and commits the canonical JCS-encoded collection value — the frozen encoding for committed collections. JSONL/NDJSON is not accepted in V1 (it is a convention, not a standard, and cannot pass through JCS as one value); accepting it later as a producer convenience would be a purely additive parser change.

## Edges are derived, not declared

There is no authored edge list. The declared edge set of the elaborated graph is derived from three authored sources:

1. **Consumer `input` entries** — `from = "<producer>.<slot>"` derives a value-carrying edge. The entry *is* the consumer-side binding: `target` and `access` are facts about the consumer's view and appear nowhere else.
2. **Producer `policy` entries** — successors named in a disposition class that declare no `input`/`after` from this producer derive a no-value-binding edge (the order-only case).
3. **Consumer `after` entries** — `after = ["<producer>"]` derives a no-value-binding edge for pure ordering under the producer's default policy.

Each edge fact is stated exactly once, by the side that owns it: consumers own value flow; producers own activation routing. Multiple slots flowing between one producer/consumer pair are multiple input entries under one derived edge relation.

## Output policy

```toml
[ritual.summon.unit-tests]
# ...
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]
```

Policy maps the closed disposition vocabulary to sets of **successor Summon names** (not edge identifiers). Omitted entirely, the settled default applies: all derived successors activate on `resolved`, none otherwise. An explicitly empty class activates nothing. Envelope predicates remain reserved and are not authorable in V1.

## Fan-in

Nothing is authored for fan-in. A consumer with multiple derived incoming edges is an AND-join under the settled rules: each activated incoming value binds at its declared target; incompatible overlaps or different values at one target are a typed input-resolution conflict surfaced before any Waking. There is no join-mode field; reconciliation of divergent values is an ordinary downstream Summon.

## Evidence inputs

An `input` entry may bind **retained evidence** instead of a resolution slot:

```toml
[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "implement.workspace", target = "/workspace/", access = "read" },
]
```

- `from` resolves against the producer's `ActivationResolution` and therefore requires a resolved producer.
- `evidence-from` resolves against the **retained evidence of the triggering Waking** — the terminal attempt whose disposition activated the edge into this consumer — and is the ordinary input mechanism for successors on failure dispositions. It names the same slot vocabulary: the slot declaration tells the engine what to harvest into retained evidence (subject to persistence policy) even when the contract as a whole failed.
- The two source classes are identical to the consumer and to the reuse envelope (a digest bound at a target) but remain explicitly distinct in the durable resolved-input record, per the settled law that retained evidence becomes visible only through an explicit evidence/input binding.

## Initial project state

The GraphInstance's pinned Captured project state is addressable as the reserved producer reference `project.capture`:

```toml
input = [
  { from = "project.capture", target = "/workspace/", access = "read" },
]
```

`project` is reserved and cannot name a Summon. A Summon with no inputs receives an empty view plus its own bindings.

## Expansion sites and gathers

```toml
[ritual.expansion.scenario-runs]
template   = "run-scenario"                 # already-declared Summon
collection = "list-scenarios.scenarios"     # committed finite collection slot
key        = "scenario_id"                  # unique mapped key within membership
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"                      # template slot gathered per member
slots.population = { kind = "collection" }
```

- The mapped-item binding is declared **on the expansion site** (`item`), wiring each committed occurrence's value into the template's view; the template itself declares no input for it.
- Summons, expansion sites, and gathers share **one producer namespace**: names must be unique across all three, and a gather's slots are consumed with ordinary `from = "scenario-results.population"` input entries. No special gather-edge syntax exists.
- Gather completion, membership authority, and projection semantics are entirely the settled mapped-expansion rules; the surface adds only names.

## Pattern: threaded workspace slots

A workspace that accumulates changes across nodes is threaded by convention, not by a channel primitive: each **writer** binds the incoming tree, modifies its writable scopes inside it, and re-exposes the slot under the same name; non-writers simply never declare that name.

```toml
[ritual.summon.implement]                 # writer: re-exposes source
input = [
  { from = "project.capture", target = "/src/", access = "read" },
]
binding = [
  { kind = "output", path = "/src/app/ui/" },
]
slots.source = { path = "/src/", kind = "tree" }

[ritual.summon.tests]                     # non-writer: not in the thread
input = [
  { from = "implement.source", target = "/src/", access = "read" },
]
binding = [
  { kind = "output", path = "/report.json" },
]
slots.report = { path = "/report.json", kind = "file" }
policy.resolved = ["review"]

[ritual.summon.review]                    # takes the thread from the LAST WRITER
input = [
  { from = "implement.source", target = "/src/", access = "read" },
  { from = "tests.report",     target = "/inputs/report.json", access = "read" },
]
```

- Thread references are always **qualified by the last writer** (`implement.source`), never a bare Ritual-global name. A bare channel would mean "most recent writer," which is ambiguous under parallel branches and is exactly the banned latest-result resolution. Two parallel writers of one thread force an explicit choice: bind both at distinct targets, or reconcile in an explicit downstream Summon.
- A writer that binds the whole tree carries the whole tree in its reuse envelope. V1 accepts this as an **authorship choice**: bind the whole tree and re-expose the thread (simple wiring, broader invalidation), or stay narrow and let consumers compose base-plus-deltas themselves (minimal envelopes, consumers enumerate the deltas and new writers mean touching consumers). Both are correct; the trade is envelope breadth against wiring effort.
- A **composed slot** — a slot declared as an engine-side Merkle graft of an input base plus the Summon's writable overlays, with substitution recomposing cached overlays onto the current base — would give narrow envelopes and one-hop threading together. It is deterministic engine assembly under the same algebra fan-in already uses, and is reserved below rather than part of V1.

## Worked example

```toml
schema_version = 1

[ritual]
name = "ci-pipeline"
entries = ["fetch-sources"]

[ritual.summon.fetch-sources]
command = ["scripts/fetch-sources.sh"]
runtime = { capabilities = ["network"], timeout = "5m" }
binding = [
  { kind = "read",   path = "/config/sources.lock" },
  { kind = "effect", path = "/external/sources-registry" },
  { kind = "output", path = "/workspace/" },
]
input = [
  { from = "project.capture", target = "/config/", access = "read" },
]
slots.sources = { path = "/workspace/", kind = "tree" }

[ritual.summon.build]
command = ["make", "build"]
reuse   = "exact"
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "edit",    path = "/workspace/generated/" },
  { kind = "output",  path = "/dist/" },
  { kind = "scratch", path = "/scratch/" },
]
slots.artifacts = { path = "/dist/", kind = "tree" }

[ritual.summon.unit-tests]
command = ["make", "test"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "output", path = "/results/report.json" },
]
slots.test-report = { path = "/results/report.json", kind = "file" }
policy.resolved         = ["report", "audit-log"]
policy.contract_failed  = ["diagnose", "audit-log"]
policy.execution_failed = ["audit-log"]
policy.abandoned        = ["audit-log"]
policy.skipped          = ["audit-log"]

[ritual.summon.lint]
command = ["make", "lint"]
input = [
  { from = "build.artifacts", target = "/dist/", access = "read" },
]
binding = [
  { kind = "output", path = "/results/lint.json" },
]
slots.lint-report = { path = "/results/lint.json", kind = "file" }

[ritual.summon.diagnose]
command = ["scripts/diagnose.sh"]
input = [
  { evidence-from = "unit-tests.test-report", target = "/evidence/report.json", access = "read" },
]
binding = [
  { kind = "output", path = "/diagnosis.json" },
]
slots.diagnosis = { path = "/diagnosis.json", kind = "file" }

[ritual.summon.audit-log]
command = ["scripts/append-audit.sh"]
binding = [
  { kind = "effect", path = "/var/log/giwri/audit.ndjson" },
]

[ritual.summon.list-scenarios]
command = ["scripts/list-scenarios.sh"]
input = [
  { from = "fetch-sources.sources", target = "/workspace/", access = "read" },
]
binding = [
  { kind = "output", path = "/manifest.json" },
]
slots.scenarios = { path = "/manifest.json", kind = "collection" }

[ritual.summon.run-scenario]
command = ["scripts/run-scenario.sh", "/scenario.json"]
binding = [
  { kind = "output", path = "/result.json" },
]
slots.result = { path = "/result.json", kind = "file" }

[ritual.expansion.scenario-runs]
template   = "run-scenario"
collection = "list-scenarios.scenarios"
key        = "scenario_id"
item       = { target = "/scenario.json", access = "read" }

[ritual.gather.scenario-results]
expansion   = "scenario-runs"
member-slot = "result"
slots.population = { kind = "collection" }

[ritual.summon.report]
command = ["scripts/report.sh"]
input = [
  { from = "unit-tests.test-report",      target = "/inputs/tests.json", access = "read" },
  { from = "lint.lint-report",            target = "/inputs/lint.json",  access = "read" },
  { from = "scenario-results.population", target = "/inputs/scenarios/", access = "read" },
]
binding = [
  { kind = "output", path = "/report.html" },
]
slots.report = { path = "/report.html", kind = "file" }

[fault_overlay]
root_seed  = "b7f2a6e1c9d84f3aa210e5c7b8914d02"
derivation = "giwri-fault-prng-v1"

[[fault_overlay.rule]]
target      = "unit-tests"
family      = "process-kill"
probability = 0.05

[metadata]
study     = "ci-pipeline-reliability"
condition = "baseline"
tags      = ["ci", "demo"]
```

## Deliberately open

- non-filesystem `effect` addressing (network, databases, services);
- the full runtime/capability/resource vocabulary beyond the minimal V1 set;
- the typed result-envelope contract (reserved for future policy predicates);
- the fault-overlay rule schema beyond the illustrative shape above;
- tracked-Ritual registry/default pointer in `giwri.toml`;
- JSONL acceptance as a producer convenience for collection slots;
- the composed-slot primitive (base-plus-overlay Merkle grafting with recomposing substitution) for narrow-envelope workspace threading;
- consumer-side input narrowing (`from` plus a subpath, with the envelope reduced to the subtree digest) — the read-side twin of the composed slot.

Everything open is additive: nothing above forecloses these, and none of them may be resolved implicitly by implementation.

## Explicitly rejected

**Streaming pipe/channel dataflow between Summons is a non-goal, not a deferred feature.** Named streaming pipes would require OS-specific integration, make provenance instrumentation of in-flight data intractable, and destroy crash recovery — a partially consumed stream cannot resume from committed facts, so any crash discards the run. The intended agentic workloads exchange committed values, not streams, and a genuine streaming stage always has an escape hatch: run the entire pipe inside a single Summon command, where it is one action with one committed result. This rejection is recorded so the idea is not re-litigated as a hypothetical.
