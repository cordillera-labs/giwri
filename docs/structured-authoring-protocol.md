# Structured authoring protocol — design sketch

**Status:** design sketch; protocol names, wire schema, and transport framing are not frozen.

## Motivation

GIWRI already has three authoring requirements that point at one shared interface:

1. tracked Ritual changes should preserve workflow-definition history and longitudinal intent when that intent is knowable;
2. humans, agents, and a future GUI editor should not maintain separate mutation semantics;
3. Ritual should remain a constrained declarative execution language rather than growing general-purpose abstraction features such as loops, macros, conditionals, or functions.

The current CLI is intentionally CLI-first rather than a claim about the eventual reconciliation surface. Raw text and externally generated definitions remain valid inputs, but text diffs cannot reliably express historical intent such as rename, replacement, split, merge, or maintained correspondence.

The design direction is therefore a **versioned, transport-neutral JSON request/response protocol for structured GIWRI authoring operations**. The Rust authoring implementation remains authoritative for Ritual semantics, validation, normalization, and definition-history operations. CLI commands, agents, language libraries, and a future GUI become clients of that same semantic interface.

This protocol is an authoring interface. It is not an execution protocol and does not grant a running workflow authority to rewrite its own definition history.

## Architectural boundary

Conceptually:

```text
                     Python library
                          |
CLI ----------------------+---------------- future GUI
                          |
agents -------------------+
                          |
                          v
              structured authoring protocol
                 JSON request / response
                          |
                          v
                 Rust authoring engine
                  /               \
        definition semantics    lineage/history
                  \               /
                          v
                normalized candidate
                          |
                 validate / elaborate
                          |
                          v
                 RitualRevision record
                          |
                          v
                 revision-pinned execution
```

The protocol does not replace Ritual TOML. TOML remains a readable, inspectable, source-control-compatible authored projection and a convenient direct authoring surface for small Rituals.

The protocol also does not replace durable authority-record schemas. Three versioned layers remain distinct:

1. **Ritual authored schema** — what a Ritual means and how the TOML surface represents it;
2. **authoring protocol** — how external clients ask GIWRI to construct, modify, validate, reconcile, and record definitions;
3. **durable record schema** — how GIWRI permanently records authoritative historical facts.

An authored-key rename, protocol evolution, or durable-record migration must not automatically force the other two layers to change.

## Design law

> **Ritual defines execution meaning. The authoring protocol expresses structured authoring intent. General-purpose languages may provide abstraction over those authoring operations.**

General-purpose abstraction therefore stays outside Ritual. A Python library may use loops, functions, modules, or ordinary package composition to construct a static Ritual candidate, but GIWRI still validates and records the resulting definition before execution. This does not weaken the static-topology law: configuration may elaborate the graph before GraphInstance admission; execution still only traverses the pinned graph.

## Protocol speaks GIWRI concepts, not syntax patches

JSON is the wire representation, not the abstraction level.

The protocol should not primarily expose JSON Patch, TOML AST edits, or generic path mutation such as:

```json
{"op":"replace","path":"/ritual/summon/build/command","value":["cargo","build"]}
```

Those operations describe serialization structure but discard GIWRI-specific authoring intent.

Instead the protocol should expose typed semantic authoring operations. Exact method names remain open, but operation families include:

- Ritual construction and top-level configuration;
- Runtime creation, replacement, modification, and removal;
- Summon creation, replacement, modification, and removal;
- lineage-aware Summon rename, split, merge, replacement, and explicit non-continuation;
- slot/result-contract creation and modification;
- immutable input binding and stdin source declaration;
- outcome-policy routing and pure-ordering `after` declarations;
- Expansion and Gather construction;
- validation, normalization, elaboration, semantic diff, reconciliation, and recording;
- definition-history operations whose authority is already distinct from execution.

The authoring API should preserve domain intent even when several operations happen to produce the same final Ritual text.

## Connectivity is derived and typed by its authoring source

The protocol must not introduce a generic first-class `edge.add` abstraction that contradicts the current Ritual model.

Ritual has no authored edge list. Elaborated connectivity is derived from authored facts:

- consumer `input` entries express immutable semantic value flow through producer slots;
- consumer `stdin` expresses immutable semantic value flow through the process boundary without a filesystem projection;
- producer `policy` expresses terminal-disposition activation routing;
- consumer `after` expresses pure ordering under the producer's effective policy.

These are meaningfully different authoring intents even where elaboration represents them through one derived producer/consumer edge relation with optional value bindings.

Accordingly, the protocol should expose operations at the level of the owning declaration — for example input binding, stdin sourcing, outcome routing, and ordering — rather than flattening them into generic graph-edge mutation.

A future GUI should likewise be able to render the distinction: connecting a producer slot to a consumer input is dataflow; connecting a terminal-disposition route is control flow; declaring `after` is pure ordering. The visual editor may render all of them as graph connectivity, but it must not erase why that connectivity exists.

## Construction and lineage-aware mutation are different cases

A new Ritual can be constructed from typed operations without historical ambiguity.

Changing a tracked Ritual may carry longitudinal intent that cannot be reconstructed from the final definition alone. For example, these are not equivalent historical statements:

```text
rename Summon A -> B
```

and

```text
remove Summon A
create unrelated Summon B
```

The resulting definition may be structurally identical while the lineage claim differs.

The protocol should therefore carry explicit lineage-aware operations where the user or client knows the relationship. When a client only has a replacement definition, GIWRI may still accept it through the existing raw/generated-definition path:

```text
replacement definition
        |
parse + semantic diff
        |
lineage reconciliation
        |
new immutable revision
```

Unresolved correspondence remains unbound rather than being guessed from similarity.

## Transactions

A useful authoring unit is larger than one field edit.

Python generation, agent edits, and GUI actions may need to make several related changes that should be validated and recorded as one authoring event. The protocol should therefore support atomic multi-operation transactions.

Illustrative only:

```json
{
  "protocol": "giwri-authoring/1",
  "id": "request-17",
  "method": "authoring.apply",
  "params": {
    "base_revision": "019...",
    "operations": [
      {
        "op": "summon.create",
        "name": "unit-tests",
        "command": ["pytest", "tests/unit"]
      },
      {
        "op": "input.bind",
        "consumer": "unit-tests",
        "source": "build.workspace",
        "target": "/workspace/",
        "access": "read"
      }
    ]
  }
}
```

The response should return structured diagnostics and enough identity information for the client to understand the resulting candidate or recorded revision.

The exact draft model remains open. Two plausible implementations are compatible with this direction:

- stateless requests that submit a base definition/revision plus a transaction and return the new candidate;
- explicit draft handles owned by an authoring process, with a later atomic Record operation.

Whichever is chosen must preserve the invariant that history intent and the definition change it explains are admitted atomically when a new authoritative RitualRevision is recorded.

Recording against tracked history should use exact expected revision/frontier identities so concurrent authors branch or receive a reconciliation refusal rather than silently overwriting each other.

## Transport

The protocol model should be transport-neutral. The first implementation should prefer the simplest local transport that supports machine clients, likely a GIWRI subprocess speaking framed JSON request/response over stdin/stdout.

Potential later transports include a Unix socket, named pipe, GUI IPC mechanism, or another local service boundary. A remote network authoring service is **not** implied by choosing JSON. Remote exposure would require a separate authority/authentication design and should not arrive accidentally.

Framing — one JSON document per invocation, NDJSON, length-prefixing, or another local convention — remains an implementation choice until the request/response semantics are stable.

## Python as the first programmable client

Python is a strong candidate for the first ergonomic language wrapper because it provides the abstraction facilities Ritual should not acquire itself.

The Python package should be thin. It should construct and batch authoring operations, not independently reimplement Ritual validation, normalization, lineage, or elaboration semantics.

Illustrative only:

```python
from giwri import Ritual

r = Ritual("evaluation")

for suite in ["unit", "integration", "behavior"]:
    test = r.summon(
        f"test-{suite}",
        command=["pytest", suite],
        runtime="tester",
    )
    test.input(
        from_="build.workspace",
        target="/workspace/",
        access="read",
    )

r.record()
```

The ordinary Python loop is authoring-time abstraction. The recorded result is still one static GIWRI definition revision.

Higher-level third-party or project-local Python libraries may later grow reusable workflow patterns organically. GIWRI does not need a separate "CDK" construct framework to permit this.

## Authority boundary

Authoring authority remains host/operator authority, separate from workflow execution authority.

A Waking must not gain the authoring protocol merely because the protocol is machine-friendly or locally available. Workflow actions cannot rewrite authoritative definition history unless an external operator deliberately grants some future, separately designed interface outside ordinary Waking capabilities.

Agents operating as host-level authoring clients may use the same protocol as humans and GUI tools. That is distinct from a running Ritual mutating itself.

## Speculative future authored-surface direction

**This section is exploratory only.** It does not commit GIWRI to a custom `.giwri` syntax, to replacing TOML, or to any particular grammar. The point is to record what the structured authoring protocol changes about that future design space.

### Three audiences

GIWRI authoring has at least three materially different audiences:

1. **Humans** need readability, reviewability, locality, understandable diffs, and eventually a useful visual representation of graph structure.
2. **Agents** benefit from the same compact semantic readability humans do when inspecting and reasoning about a Ritual, but benefit from structured mutation when making changes so intent such as rename, split, merge, replacement, dataflow, and control routing does not have to be reconstructed from a text diff.
3. **Tooling** needs exact schemas, typed operations, versioning, diagnostics, transactional behavior, and stable machine interfaces. It does not need a pleasant textual notation.

These audiences should share one semantic model without requiring one surface to be optimal for all three.

Conceptually:

```text
                     typed GIWRI model
                           |
             +-------------+-------------+
             |             |             |
          humans         agents        tooling
             |             |             |
      text / GUI / CLI   text/inspect   JSON protocol
                          + protocol      typed Rust API
```

The authoring protocol is therefore useful partly because it removes pressure from the textual Ritual format. Tooling does not need to edit or generate source text as its primary interface, and a GUI does not need to become a text-rewriting frontend. Both can operate through semantic authoring operations and ask GIWRI to emit or update a textual projection.

Agents are the middle case: a readable textual or graph projection may be the best surface for understanding a Ritual globally, while the structured authoring protocol may be the better surface for changing it.

### Possible future `.giwri` format

GIWRI has previously left open the possibility of learning from real TOML Rituals before designing a purpose-built textual format. If that transition is ever justified, the protocol suggests a narrower objective for it:

> **A future `.giwri` format should primarily optimize the textual projection for human and agent comprehension, not serve as GIWRI's universal machine interchange format.**

The safest first form would likely remain declarative and map closely to the same typed authored Ritual model that TOML currently parses into. A custom syntax could make domain distinctions more visually explicit — for example semantic slot/input dataflow, stdin sourcing, terminal-disposition control routing, and pure ordering — without turning those relationships into one generic edge syntax.

Several broad syntax families remain possible and intentionally unfrozen:

- a purpose-built block syntax closely bijective with the current authored model;
- an HCL-like block notation without inheriting a general expression/evaluation language;
- a graph-oriented notation that visually distinguishes typed dataflow and control relationships;
- a deliberately minimal line-oriented syntax.

A programmable embedded language such as Starlark/Lua/Rhai, or adding loops/macros/functions directly to Ritual, is less compelling if ordinary languages can instead construct Rituals through the authoring protocol. In that model, Python or another general-purpose language supplies abstraction; the recorded Ritual remains static and inspectable.

### Identity constraint on future syntax sugar

The current normalization contract preserves what was explicitly authored before semantic elaboration. A future surface that is merely alternate notation for the same typed authored value can plausibly coexist with TOML while producing the same normalized Ritual identity.

A richer convenience such as:

```text
pipeline build -> test -> package
```

that desugars into several independently authored relationships is a different question. GIWRI would need to decide explicitly whether the sugar and its expanded form are:

- alternate representations of the same authored value and therefore normalize identically; or
- distinct authored definitions that happen to elaborate to the same graph.

That decision belongs to the normalization/authoring model, not to parser implementation.

For this reason, an initial custom format should probably avoid semantic sugar that cannot map directly into the settled authored model until the normalization contract is deliberately revisited.

### Empirical selection rather than syntax taste

TOML should remain the observation period rather than being treated as a temporary mistake. Real Rituals can show which problems are genuinely caused by the serialization format and which expose semantic-model problems instead.

A future format experiment should be evaluated separately against the three audiences:

- **human:** can an engineer understand, review, and safely edit a nontrivial Ritual?
- **agent:** can weaker/cheaper models reconstruct, explain, diagnose, and propose correct changes from the representation?
- **tooling:** can the representation parse and emit losslessly into the typed authored model? Tooling ergonomics beyond that belong primarily to the structured protocol.

This extends the naive-author reconstruction work already used to settle the V1 TOML surface into an explicit empirical criterion for any later `.giwri` design.

## Non-goals

This sketch does not commit GIWRI to:

- making JSON a second authored Ritual language;
- replacing TOML;
- runtime graph mutation or dynamic undeclared topology;
- a network daemon or remote authoring API;
- a Python-specific semantic implementation;
- JSON Patch or generic AST mutation as the primary authoring abstraction;
- freezing method names before the semantic operation set is tested against real CLI, agent, and generated-authoring workflows;
- requiring a GUI for V1.

## Suggested implementation sequence

1. **Protocol surface design:** inventory the existing CLI/history operations and define typed request, response, diagnostic, transaction, and version envelopes without changing semantics.
2. **Rust dispatcher:** expose the existing authoritative definition/history implementation through the protocol, initially over a local subprocess transport.
3. **CLI dogfooding:** move suitable authoring CLI paths onto the same internal operation dispatcher so protocol and CLI cannot drift semantically.
4. **Python wrapper:** add a thin ergonomic client that batches structured operations and supports static programmatic Ritual generation.
5. **GUI/editor:** build future visualization and editing surfaces over the same operations rather than a parallel workflow model.

The protocol should be considered successful if adding a new authoring surface requires primarily presentation and ergonomics work, not another implementation of what a Ritual change means.
