# Typed value flow across invocation, control, and Summons

**Status:** Historical design rationale, 2026-10-02. Its open proposals are superseded by the owner-approved [bounded-recurrence-v1-contract.md](bounded-recurrence-v1-contract.md), which specifies the first-slice syntax, value shapes, admission, delivery, and records. The current working branch implements this surface and runtime; conformance work remains in progress, and no public release has been made.

For the planned 0.6 surface, the [consumer-declared admission plan](../agent-plans/2026-11-07-consumer-declared-admission.md) supersedes this document's producer-directed routing and binding-derived edge admission. The existing 0.5.1 implementation and recorded histories retain their meaning until cutover.
**Scope:** Extend the existing slot and consumer input-binding model to typed invocation and loop sources and to author-declared bindings across joins, with environment, filesystem-view, or stdin delivery to a Summon.
**Motivation:** Bounded recurrence needs values from an invocation, values produced by work, and values produced by the control engine itself. Those sources should compose through one typed dataflow model.

## Core model

An immutable **semantic value** has a kind and content identity. The existing slot contract names a value and says what kind it has. The existing consumer input binding names an exact source and a process-visible target. Extend those two concepts to accept typed values from invocation and loop visits, including values from selected predecessors at a join. A **producer adapter** obtains candidate bytes or a typed value from a command, Capture, an API, or a future Vigil. A **delivery adapter** supplies the accepted value to a Summon through its filesystem view, process environment, or stdin. An authoritative observation supplies the provenance that a digest alone cannot.

```text
ValueRef        = semantic kind + immutable content identity
SlotContract    = name + kind + optional pinned constraint
InputBinding    = exact typed source -> Summon input target + delivery adapter
ValueOrigin    = authoritative invocation, Activation resolution, Capture,
                 or loop-visit fact
```

This is an extension of the current `InputSource`/`InputEntry` and derived-edge binding model. Today an ordinary `from` names a producer's resolved slot and `evidence-from` names retained failed-Waking evidence; the target is a sandbox path. The added source forms have their own provenance and availability rules, but feed the same input-resolution and Waking-construction path. They should not be modeled as fake Summons or as a second binding graph. An author-facing spelling such as `invocation.model_tier` or `visit.number` can look slot-like while its normalized source variant remains explicit. A control decision authorizes edges but is not a producer of selected semantic values.

The existing kinds remain `file`, `tree`, and `collection`; the proposed generic `json` kind admits scalars, objects, and arrays. `collection` retains its separate mapped-population meaning. `string`, `boolean`, `integer`, and finite `enum` are constraints on `json`, not new storage kinds or one-off control types. Integers follow the existing JCS exact-integer range; a `max_visits` slot may narrow that range further to positive values below a declared ceiling. A constraint belongs to the pinned definition and is checked at every ingress boundary. Changing it changes definition identity.

The same value may be routed through several slots without changing content identity. The slot names, constraints, and source observations are still distinct. A selector Summon may output a reference to an existing value, but its own `ActivationResolution` records that semantic choice; no scheduler-specific selection fact or copy of the value is required. A loop visit that supplies integer `3` may share content storage with any other integer `3`, but its origin is that specific visit.

For `json` object slots used by control policy, the pinned slot contract must name every field a predicate reads, its type, and whether it is required. The first control slice should require those fields; missing or ill-typed fields fail the producer's result contract before resolution. A bounded static field path through declared object fields may be read as a typed value. Arbitrary JSONPath, implicit casts, and inspection of an unvalidated output file are outside this contract. The same named-field rule can later support an explicit derived-value binding to a Summon input.

## Three ingress paths, one downstream contract

1. **Invocation arguments.** A Ritual declares typed named input slots, required/default status, and constraints. The CLI or API supplies candidate values at GraphInstance admission. Admission validates and preserves them, records their exact value references and source in the effective configuration, and refuses missing/unknown/out-of-contract arguments. Defaults are authored values resolved once at admission and recorded as effective values. The selected entry's ordinary input bindings may consume them immediately; there is no special entry-node parameter language.
2. **Summon outputs.** Existing slots remain named output sources. A command's `path` or `stream` adapter can produce `file`, `tree`, `collection`, or the proposed `json`; a typed producer may provide the same semantic value directly. Contract checking occurs before the `ActivationResolution` makes a successful slot authoritative. Failed Waking evidence retains its distinct source class and never masquerades as a resolved output.
3. **Engine-produced values.** A loop visit exposes a typed, one-based `visit_number` integer and its bounded `max_visits` integer as read-only slot-like sources. The engine derives them from the recorded loop entry and admitted effective configuration. Engine-owned sources have typed origin facts and use ordinary input bindings downstream. Scheduler control decisions authorize edges; they do not produce selected-value slots.

All three paths supply `ValueRef` plus causal source. A receiving Summon declares which values it needs and whether each is delivered at a sandbox filesystem path, environment variable, or stdin. Its command reads those process-visible targets; it does not need to know whether GIWRI obtained a value from invocation, loop state, a branch, or a prior Summon. A value's ability to drive control is declared by the receiving control construct, not by its JSON shape or its originating adapter.

## One semantic input boundary, three delivery adapters

The semantic input contract resolves an exact source before Waking authorization; the delivery adapter determines where the payload sees it. The approved first-slice syntax admits `invocation.<name>` and visit-scoped `visit.<name>` / `visit.number` alongside resolved Summon slots. The three adapters are: `env = "NAME"` for a bounded scalar, `target = "inputs/name"` for a file/tree/collection/JSON value in the private execution view, and the existing Summon-level `stdin = { from = "producer.slot" }` for one immutable file value delivered as bytes on standard input. Existing stdin is deliberately separate from filesystem `input` entries because it has no view target or overlap semantics, but it shares source validation, causal provenance, and the effective execution contract. A future source-class extension can let invocation or visit values feed stdin without redefining stdin as a filesystem node. No live pipe between Summons is implied.

The fourth plausible immutable-input adapter is a **dynamic argv element**. Today's authored `command` is static argv; it is not a semantic value binding. Dynamic argv would help tools that accept parameters only on their command line, but would need one typed scalar per argument, bounded encoding and length, no shell interpolation or implicit list expansion, explicit position, and inclusion in Waking/exact-reuse identity. It should not be used for secrets, which may be visible in process listings and diagnostics. This is a defensible additive adapter, not necessary to express the first recurrence slice: env, view files, and stdin already cover its workflow inputs. Inherited file descriptors/memfd and sockets are different mechanisms with additional authority/lifetime questions, not a missing ordinary value-binding mode to add by default.

For a `json` scalar delivered through `env`, the binding declares a text encoding: a string/enum becomes its UTF-8 contents, an integer its canonical decimal spelling, and a boolean `true` or `false`. Objects, arrays, `file`, `tree`, and `collection` are refused for environment delivery. A `json` value delivered as file data uses canonical JSON bytes; a `file` uses its exact bytes; a `tree` is projected as a read-only directory; a `collection` uses its existing canonical representation. No implicit conversion between semantic kinds occurs. Environment values must fit an explicit byte ceiling and contain no NUL. File inputs use the existing private execution-view machinery and its size/resource rules; they never write back to the project root.

Runtime `env` remains fixed authored machinery configuration. A Summon input `env` is a resolved semantic value for **this Activation**. The sandbox receives their composed process environment, and the Waking records the effective result. A dynamic input name may intentionally replace a provider default, as Runtime-authored `env` already can, but it must not collide with Runtime-authored `env`, delivered secrets, engine-owned variables, or another input binding. Such collisions are refused before Waking authorization. The exact value reference, source, target name/path, and encoding participate in the resolved input set and effective execution/reuse contract. The payload never inherits the host invocation's ambient environment.

Secrets continue through declared secret requirements and ephemeral delivery. An ordinary typed argument or input binding is retained semantic data and must not be used to sneak a credential into durable JSON or the recorded non-secret environment.

## Invocation example: model tier

Conceptual shape, not TOML syntax:

```text
ritual input model_tier: json enum {"mid", "high"} = "mid"
ritual input max_review_rounds: json integer 1..10 = 10

summon review:
    input {from = invocation.model_tier, env = "MODEL_TIER"}
    input {from = invocation.max_review_rounds, target = "/inputs/max_rounds.json"}
    command = ["/usr/local/bin/review"]
```

`review` sees `MODEL_TIER=high` and canonical JSON `10` at `/inputs/max_rounds.json`. It cannot tell whether either value came from a CLI, API, default, or a predecessor if the same binding contract is used. An unknown tier is refused at admission. The effective GraphInstance configuration records the selected argument values, and the Waking records the exact values delivered to its sandbox. The command chooses the model using its own declared input. GIWRI does not need a special Runtime selector to support this case; the Summon's Runtime remains the one pinned by its definition. A workflow that truly needs different authorities can declare distinct Summons/Runtimes and route to one through ordinary typed control.

## Control routes; ordinary Summons select and merge values

Scheduler decisions only identify matching declared rules and their selected outgoing edges. They do not expose selected-value output slots or run an embedded expression language that chooses or merges values. If several candidate values reach one node, an ordinary Summon receives **only the inputs the Ritual declares**, executes arbitrary author-controlled selection/merge/rejection logic in its sandbox, and emits normal contracted output slots. Prebuilt selector and merger Summons can make common policies convenient without adding special scheduler semantics.

Conceptually, **not proposed syntax**:

```text
route after judge:
    on resolved -> inspect_draft
    on resolved -> inspect_revision

join selected predecessors of [inspect_draft, inspect_revision] -> choose_plan
summon choose_plan:
    input {from = inspect_draft.plan, target = "in/draft"}
    input {from = inspect_revision.plan, target = "in/revision"}
    output plan: tree

publish_candidate.input {from = choose_plan.plan, target = "/inputs/plan"}
```

The barrier waits for the two routed predecessors. `choose_plan` can choose one value, merge both, or refuse the pair. Its choice is an ordinary authoritative `ActivationResolution` with ordinary reuse, failure, and provenance behavior, not a scheduler control decision. The two targets above are illustrative authored bindings, **not** a mandatory join directory or an engine-chosen layout. Each ordinary `from` binding is required: static analysis checks that the named slot exists with a compatible type and that its control edge can activate only when the source is `resolved`; successful source resolution guarantees its declared required slots are populated. If either predecessor fails to resolve, the consumer cannot execute with a missing value. A Ritual that wants to inspect a failure declares an appropriate disposition/evidence projection and recovery route rather than treating failed output as an optional successful slot.

### Optional evidence on failure routes

Failure evidence has a different availability type from successful output. A declared `evidence-from` source may be compatible with `execution_failed` or `contract_failed` and still lack a retained candidate: the process may not have produced the slot, observation may have failed, or retention policy may have omitted it. Static analysis can therefore infer `Maybe<Value>` for this source class, while ordinary `from` on a resolved Summon is `Value`. That inference does **not** by itself say what the recovery Summon should do when the evidence is absent.

The existing V1 `evidence-from` binding requires the candidate and cannot resolve without it. A later schema can add an explicit optional-delivery mode on that same source class: when a triggering failed Waking has no authoritative retained candidate, the receiving Summon may still run, with the declared target absent and the absence recorded in its resolved input set. If evidence is present, it is materialized at the authored target. An absent optional target is an **absence constraint**, not merely an omitted copy operation: another binding must not silently fill that target and make the payload see unrelated bytes. A referenced retained value that is temporarily unavailable in local storage is not semantic absence; it remains a retrieval/hydration failure. An ambiguous Waking without a terminal result likewise cannot establish absence.

This keeps output completeness and recovery flexibility separate. The scheduler activates a failure-recovery edge from the producer's authoritative disposition and declared terminal detail, **not** from whether a retained evidence candidate happens to be present. The Ritual may choose fail-closed required evidence or optional evidence and test for its path in the recovery Summon's sandbox. It may explicitly bind a typed presence fact if that payload needs one without probing the filesystem. If presence should change later routing, the recovery Summon evaluates it and emits an ordinary typed result; evidence availability itself is not a scheduler predicate. No ordinary successful `from` binding becomes optional by implication, and no failed candidate is promoted into a successful output slot. The exact authored optional spelling and absence-record shape belong to the later schema/record design, not a reinterpretation of existing V1 documents.

The same contract must handle a fan-out population of parallel Activations. Existing Gather already observes an authoritative mapped population and exposes authored projections as slots. A Ritual can bind a projected collection to one file, or declare a keyed per-occurrence projection into a directory when the payload needs individual files. Membership, stable keys/occurrence identities, included slots, failure observations, and target layout belong to the authored projection; the engine only validates and materializes it. A heterogeneous join of different Summons may instead bind their named slots separately to independent paths or environment variables, as above. Nothing forces either shape into a universal predecessor manifest, and a Ritual may combine population and individual bindings in one receiving Summon.

All admitted bindings retain exact source/value provenance and participate in the receiving Activation's resolved input set and reuse contract. Projection order and worker completion order never select a value. Conditional absence is **not** needed to explain a successful source failing to populate a required slot; that is a contract failure, not success. If a later Ritual needs one consumer to run after either of several alternative predecessors while receiving only the ones actually routed, it will need an explicit authored population projection or optional-input contract. That is a distinct alternative-reconvergence feature, not a default reinterpretation of ordinary required `from` bindings.

For the first routing slice, allow simple typed predicates: equality on constrained JSON scalars and required named object fields, with bounded integer comparison where required. Arbitrary expressions, implicit coercion, general JSONPath, and runtime-defined branch targets are separate features. Arbitrary value selection and merging need no special predicate vocabulary because they are normal Summon computation.

## Loop values use the same slots

An entry Summon's `carry.<name>` values are named typed visit sources under this contract. Each has one `first` binding for the first visit and one `next` binding from an ordinary predecessor Summon's resolved slot. Static graph analysis identifies the cycle/back edge; the recurrence decision identifies the next visit and its exact predecessor references, but does not choose among candidate values. If the next carried value needs selection or merging, a Summon computes it before the back edge. The engine also exposes `visit.number` and `visit.max_visits` as constrained JSON integers. A reviewer can receive the number as a normal declared input; the stop predicate can compare it; `why` can trace it to the visit fact. The engine still enforces the hard maximum even if an authored predicate asks to continue.

The effective maximum may be supplied by an invocation argument constrained by the Ritual's declared upper bound. Changing the argument creates a different effective GraphInstance configuration without editing the Ritual definition. A Summon may bind the visit number as `env = "REVIEW_ROUND"` or as canonical JSON file data. A retry of one Activation sees the same input values and therefore the same sandbox input bytes. A revenant Activation sees the newly selected carried values and a new visit number.

## Validation, identity, and safety rules

- Check a value's semantic kind and pinned constraint at admission, successful producer output (including an ordinary selector/merger Summon), join input projection, and loop carry. No implicit `file`/`json`, string/integer, or collection/json conversion.
- A consumer may accept an exact contract or a statically proven refinement. Unprovable compatibility is a definition error; runtime mismatch is a terminal contract/input-resolution fact at the responsible boundary.
- Preserve normalized invocation values and defaults in the effective configuration; preserve their content and provenance with the same durability ordering as other resolved inputs. Secret *values* remain in the secret-delivery system and must not enter ordinary arguments or retained JSON by accident.
- A scheduler control predicate reads only authoritative typed values named in its declared bindings. It is pure, deterministic, versioned with the definition, and evaluated after its inputs are final. The record retains the input value identities, all matching rules or the unmatched fallback, and complete selected edge set, including when the decision follows exact substitution. Worker completion notifications only prompt reevaluation of durable facts; they cannot supply new routes or select values.
- A value bound to `env` or file data is process input, not a new capability. It cannot be treated as a host path, command, credential, or authority grant by GIWRI without a separate declared adapter/grant. Branches with different Runtimes remain statically declared and checked.
- The CLI, API, and eventual GUI must submit the same typed invocation values to one admission validator. Presentation widgets do not decide type or identity.

## Choice of type architecture

| Model | Advantage | Cost |
| --- | --- | --- |
| Every value is generic JSON | Uniform parser | Files/trees lose their existing semantic identity; mapped collections become ordinary arrays by accident. |
| Separate primitive storage kinds for string, integer, bool, enum | Direct scalar APIs | Multiplies digest domains and adapters, while object-shaped results still need JSON. |
| Existing semantic kinds plus generic JSON and pinned constraints | Reuses slot/value identity, supports scalar and structured control, preserves file/tree/collection meaning | Needs a small constraint vocabulary and type checking at each ingress. Recommended. |

## Specification closure for the first slice

The four earlier design gaps below are settled by the owner-approved syntax and operational contract in [bounded-recurrence-v1-contract.md](bounded-recurrence-v1-contract.md). The implementation is in the current working branch; remaining work is conformance verification, not unresolved design.

1. The first constraint vocabulary: JSON scalar kind, finite enum, bounded integer, and required named object fields used by predicates. The proposed `shape` syntax rejects undeclared object fields by default.
2. Exact normalized syntax and record placement for invocation arguments, defaults, and engine-produced slots. The effective configuration must carry resolved argument values, while per-visit facts carry derived iteration values.
3. The join barrier's closed-frontier proof and replay protocol for all required predecessors. Optional **failure evidence** is a separate, narrower extension described above; optional alternative-reconvergence inputs, if a concrete Ritual needs them, require an explicit authored projection or optional-input contract. Neither is needed to repair successful slot availability. The Ritual, not the engine, chooses the receiving Summon's workspace layout.
4. The exact authored target syntax and collision checks for per-Activation `env` and file-data bindings, including bounded scalar text encoding and effective-environment recording. Exercise those alongside the existing immutable-file `stdin` adapter in the first end-to-end specimen; dynamic argv remains an additive later option.

These general value-flow decisions are not embedded in a special plan-review or loop-only parser.

## Relationship to existing design contracts

- `semantic-value-and-slot-model.md` owns value kinds, slot contracts, and the separation of semantic value from producer/delivery adapter. This proposal extends its **consumer** side; dynamic argv does not create a new value kind.
- `authored-surface-schema.md` owns the current `command` argv array, filesystem `input` declarations, and Summon-level `stdin` grammar. Any bound-argv syntax or expansion form requires an explicit later schema version; the examples here are conceptual.
- `state-transition-and-dataflow-semantics.md` owns immutable input resolution, coherent filesystem projections, and the stdin boundary. Env and future argv delivery belong to the same resolved execution contract but have no filesystem overlap projection.
- `gather-projection-and-materialization-semantics.md` owns the distinction between an authoritative mapped population, an authored Gather projection, and the receiving Summon's chosen materialization. This proposal must reuse that division for fan-out joins rather than impose a universal input manifest.
- `runtime-environment-and-secret-semantics.md` owns Runtime environment composition and **secret** adapters. A dynamic non-secret argv value is not a secret adapter; deferred memfd/descriptor secret delivery does not become ordinary argv binding.
