# Typed value flow across invocation, control, and Summons

**Status:** Historical design rationale, 2026-10-02.
**Superseded (2026-11-27):** its control half — producer-side routes selecting outgoing edges, the routed-predecessor join barrier, and `carry`/`visit.*` loop values — is replaced by consumer-declared admission ([plan](../agent-plans/2026-11-07-consumer-declared-admission.md) §1, §4.4, §5; §8 supersession table), and the producer-routed surface has been removed. The value-flow half (typed invocation arguments, the `json` kind and its shapes, and the `env`/view/stdin delivery adapters) stands and is specified in [`authored-surface-schema.md`](authored-surface-schema.md). The sections below are restated for that model where they described push control.
**Scope:** Extend the existing slot and consumer input-binding model to typed invocation and loop sources and to author-declared bindings from several producers, with environment, filesystem-view, or stdin delivery to a Summon.
**Motivation:** Bounded recurrence needs values from an invocation, values produced by work, and values produced by the control engine itself. Those sources should compose through one typed dataflow model.

## Core model

An immutable **semantic value** has a kind and content identity. The existing slot contract names a value and says what kind it has. The existing consumer input binding names an exact source and a process-visible target. Extend those two concepts to accept typed values from invocation and loop visits, including values from several producers. A **producer adapter** obtains candidate bytes or a typed value from a command, Capture, an API, or a future Vigil. A **delivery adapter** supplies the accepted value to a Summon through its filesystem view, process environment, or stdin. An authoritative observation supplies the provenance that a digest alone cannot.

```text
ValueRef        = semantic kind + immutable content identity
SlotContract    = name + kind + optional pinned constraint
InputBinding    = exact typed source -> Summon input target + delivery adapter
ValueOrigin    = authoritative invocation, Activation resolution, Capture,
                 or loop-visit fact
```

This is an extension of the consumer `input` binding model. Today an ordinary `from` names a producer's resolved slot and `evidence-from` names retained failed-Waking evidence; the target is a sandbox path. The added source forms have their own provenance and availability rules, but feed the same input-resolution and Waking-construction path. They should not be modeled as fake Summons or as a second binding graph. An author-facing spelling such as `invocation.model_tier` or `review.iteration.number` can look slot-like while its normalized source variant remains explicit. An admission decision is not a producer of selected semantic values.

The existing kinds remain `file`, `tree`, and `collection`; the proposed generic `json` kind admits scalars, objects, and arrays. `collection` retains its separate mapped-population meaning. `string`, `boolean`, `integer`, and finite `enum` are constraints on `json`, not new storage kinds or one-off control types. Integers follow the existing JCS exact-integer range; a `max_visits` slot may narrow that range further to positive values below a declared ceiling. A constraint belongs to the pinned definition and is checked at every ingress boundary. Changing it changes definition identity.

The same value may flow through several slots without changing content identity. The slot names, constraints, and source observations are still distinct. A selector Summon may output a reference to an existing value, but its own `ActivationResolution` records that semantic choice; no scheduler-specific selection fact or copy of the value is required. A loop visit that supplies integer `3` may share content storage with any other integer `3`, but its origin is that specific visit.

For `json` object slots read by a `when` `value` atom or a value outcome selector, the pinned slot contract must name every field a predicate reads, its type, and whether it is required. Those fields are required; missing or ill-typed fields fail the producer's result contract before resolution. A bounded static field path through declared object fields may be read as a typed value. Arbitrary JSONPath, implicit casts, and inspection of an unvalidated output file are outside this contract. The same named-field rule can later support an explicit derived-value binding to a Summon input.

## Three ingress paths, one downstream contract

1. **Invocation arguments.** A Ritual declares typed named input slots, required/default status, and constraints. The CLI or API supplies candidate values at GraphInstance admission. Admission validates and preserves them, records their exact value references and source in the effective configuration, and refuses missing/unknown/out-of-contract arguments. Defaults are authored values resolved once at admission and recorded as effective values. The selected entry's ordinary input bindings may consume them immediately; there is no special entry-node parameter language.
2. **Summon outputs.** Existing slots remain named output sources. A command's `path` or `stream` adapter can produce `file`, `tree`, `collection`, or the proposed `json`; a typed producer may provide the same semantic value directly. Contract checking occurs before the `ActivationResolution` makes a successful slot authoritative. Failed Waking evidence retains its distinct source class and never masquerades as a resolved output.
3. **Engine-produced values.** A loop entry `<entry>` exposes `<entry>.iteration.number` (one-based) and `<entry>.iteration.max_visits` as typed `json` integers, and its declared `<entry>.state.<name>` slots as engine-selected inputs. The engine derives them from the recorded `LoopVisit` and admitted effective configuration. Engine-owned sources have typed origin facts and use ordinary input bindings downstream. A producer's `<p>.disposition` is likewise an engine-projected fact source. Admission decisions do not produce selected-value slots.

All three paths supply `ValueRef` plus causal source. A receiving Summon declares which values it needs and whether each is delivered at a sandbox filesystem path, environment variable, or stdin. Its command reads those process-visible targets; it does not need to know whether GIWRI obtained a value from invocation, loop state, a branch, or a prior Summon. A value's ability to drive control is declared by the receiving control construct, not by its JSON shape or its originating adapter.

## One semantic input boundary, three delivery adapters

The semantic input contract resolves an exact source before Waking authorization; the delivery adapter determines where the payload sees it. The 0.6 surface admits `invocation.<name>`, `<entry>.state.<name>` and `<entry>.iteration.<name>` alongside resolved Summon slots. The three adapters are: `env = "NAME"` for a bounded scalar, `target = "inputs/name"` for a file/tree/collection/JSON value in the private execution view, and the existing Summon-level `stdin = { from = "producer.slot" }` for one immutable file value delivered as bytes on standard input. Existing stdin is deliberately separate from filesystem `input` entries because it has no view target or overlap semantics, but it shares source validation, causal provenance, and the effective execution contract. A future source-class extension can let invocation or visit values feed stdin without redefining stdin as a filesystem node. No live pipe between Summons is implied.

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

`review` sees `MODEL_TIER=high` and canonical JSON `10` at `/inputs/max_rounds.json`. It cannot tell whether either value came from a CLI, API, default, or a predecessor if the same binding contract is used. An unknown tier is refused at admission. The effective GraphInstance configuration records the selected argument values, and the Waking records the exact values delivered to its sandbox. The command chooses the model using its own declared input. GIWRI does not need a special Runtime selector to support this case; the Summon's Runtime remains the one pinned by its definition. A workflow that truly needs different authorities can declare distinct Summons/Runtimes, each admitted by its own `when`.

## Admission decides; ordinary Summons select and merge values

The scheduler only decides which declared consumers are admitted, from recorded facts. It does not expose selected-value output slots or run an embedded expression language that chooses or merges values. If several candidate values reach one node, an ordinary Summon receives **only the inputs the Ritual declares**, executes arbitrary author-controlled selection/merge/rejection logic in its sandbox, and emits normal contracted output slots. Prebuilt selector and merger Summons can make common policies convenient without adding special scheduler semantics.

A Summon that reads two producers' slots with ordinary required `from` inputs is admitted only when both have resolved (plan §5.3). Its choice is an ordinary authoritative `ActivationResolution` with ordinary reuse, failure, and provenance behavior, not a scheduler decision. If either producer fails to resolve, the consumer is never admitted with a missing value; a Ritual that wants to inspect the failure declares a recovery Summon whose `when` names the failure disposition, with the appropriate `<producer>.disposition` or `evidence-from` input. When exactly the branches a classifier selected must be joined, a conditionally required current-occurrence input binds each selected branch and pins the rest `Absent` ([conditional outcomes](conditional-outcomes-and-causal-eligibility.md) §3–4).

### Optional evidence on failure paths

Failure evidence has a different availability type from successful output. A declared `evidence-from` source may be compatible with `execution_failed` or `contract_failed` and still lack a retained candidate: the process may not have produced the slot, observation may have failed, or retention policy may have omitted it. Static analysis can therefore infer `Maybe<Value>` for this source class, while ordinary `from` on a resolved Summon is `Value`. That inference does **not** by itself say what the recovery Summon should do when the evidence is absent.

An `evidence-from` input requires the candidate unless it is declared `optional = true`: then, when the failed Activation has no authoritative retained candidate, the receiving Summon may still run, with the declared target absent and the absence recorded in its resolved input set. If evidence is present, it is materialized at the authored target. An absent optional target is an **absence constraint**, not merely an omitted copy operation: another binding must not silently fill that target and make the payload see unrelated bytes. A referenced retained value that is temporarily unavailable in local storage is not semantic absence; it remains a retrieval/hydration failure. An ambiguous Waking without a terminal result likewise cannot establish absence.

This keeps output completeness and recovery flexibility separate. A failure-recovery Summon is admitted on the producer's authoritative disposition and declared terminal detail, **not** from whether a retained evidence candidate happens to be present. The Ritual may choose fail-closed required evidence or optional evidence and test for its path in the recovery Summon's sandbox. It may explicitly bind a typed presence fact if that payload needs one without probing the filesystem. If presence should change what runs later, the recovery Summon evaluates it and resolves with an ordinary declared outcome; evidence availability itself is not an admission atom. No ordinary successful `from` binding becomes optional by implication, and no failed candidate is promoted into a successful output slot.

The same contract must handle a fan-out population of parallel Activations. Existing Gather already observes an authoritative mapped population and exposes authored projections as slots. A Ritual can bind a projected collection to one file, or declare a keyed per-occurrence projection into a directory when the payload needs individual files. Membership, stable keys/occurrence identities, included slots, failure observations, and target layout belong to the authored projection; the engine only validates and materializes it. A consumer of several different Summons may instead bind their named slots separately to independent paths or environment variables, as above. Nothing forces either shape into a universal predecessor manifest, and a Ritual may combine population and individual bindings in one receiving Summon.

All admitted bindings retain exact source/value provenance and participate in the receiving Activation's resolved input set and reuse contract. Projection order and worker completion order never select a value. Conditional absence is **not** needed to explain a successful source failing to populate a required slot; that is a contract failure, not success. A consumer that runs after either of several alternatives declares a `when` with an `any` and optional inputs; a consumer of exactly the branches a classifier selected uses conditionally required current-occurrence inputs. Neither reinterprets ordinary required `from` bindings.

Admission predicates (`when`, `again`) and value outcome selectors are simple typed predicates: equality on constrained JSON scalars and required named object fields, with bounded integer comparison where required. Arbitrary expressions, implicit coercion, general JSONPath, and runtime-defined branch targets are separate features. Arbitrary value selection and merging need no special predicate vocabulary because they are normal Summon computation.

## Loop values use the same slots

A loop entry's `state.<name>` values are named typed visit sources under this contract (plan §4.4). Each has one `initial` source for visit 1 and one `previous` source, an output slot of a loop member from the previous visit. The engine selects the source fact at admission; it does not choose among candidate values. If the next state needs selection or merging, a member Summon computes it. The engine also exposes `<entry>.iteration.number` and `<entry>.iteration.max_visits` as constrained JSON integers. A reviewer can receive the number as a normal declared input; `why` can trace it to the visit fact. The `max_visits` budget is enforced even if `again` holds: on the final visit an `again` that holds records an `Exhaustion` fact instead of a continuation.

The budget is `max_visits = { from = "invocation.<budget>" }`, an invocation argument constrained by its declared shape. Changing the argument creates a different effective GraphInstance configuration without editing the Ritual definition. A Summon may bind the visit number as `env = "REVIEW_ROUND"` or as canonical JSON file data. A retry of one Activation sees the same input values and therefore the same sandbox input bytes. A later visit's Activation sees the newly selected state values and a new visit number.

## Validation, identity, and safety rules

- Check a value's semantic kind and pinned constraint at admission, successful producer output (including an ordinary selector/merger Summon), input projection, and loop state selection. No implicit `file`/`json`, string/integer, or collection/json conversion.
- A consumer may accept an exact contract or a statically proven refinement. Unprovable compatibility is a definition error; runtime mismatch is a terminal contract/input-resolution fact at the responsible boundary.
- Preserve normalized invocation values and defaults in the effective configuration; preserve their content and provenance with the same durability ordering as other resolved inputs. Secret *values* remain in the secret-delivery system and must not enter ordinary arguments or retained JSON by accident.
- An admission predicate reads only authoritative typed facts. It is pure, deterministic, versioned with the definition, and evaluated on settled facts. Its `AdmissionDecision` retains the matched alternative, its anchor facts, and the evaluated facts it read, including when a fact follows exact substitution. Worker completion notifications only prompt reevaluation of durable facts; they cannot admit Summons or select values.
- A value bound to `env` or file data is process input, not a new capability. It cannot be treated as a host path, command, credential, or authority grant by GIWRI without a separate declared adapter/grant. Branches with different Runtimes remain statically declared and checked.
- The CLI, API, and eventual GUI must submit the same typed invocation values to one admission validator. Presentation widgets do not decide type or identity.

## Choice of type architecture

| Model | Advantage | Cost |
| --- | --- | --- |
| Every value is generic JSON | Uniform parser | Files/trees lose their existing semantic identity; mapped collections become ordinary arrays by accident. |
| Separate primitive storage kinds for string, integer, bool, enum | Direct scalar APIs | Multiplies digest domains and adapters, while object-shaped results still need JSON. |
| Existing semantic kinds plus generic JSON and pinned constraints | Reuses slot/value identity, supports scalar and structured control, preserves file/tree/collection meaning | Needs a small constraint vocabulary and type checking at each ingress. Recommended. |

## Specification closure

The authored spelling of invocation arguments, `json` shapes, engine-produced state and iteration values, and `env`/view/stdin delivery is in [`authored-surface-schema.md`](authored-surface-schema.md); admission and input resolution are in the plan's §5. Dynamic argv remains an additive later option.

## Relationship to existing design contracts

- `semantic-value-and-slot-model.md` owns value kinds, slot contracts, and the separation of semantic value from producer/delivery adapter. This proposal extends its **consumer** side; dynamic argv does not create a new value kind.
- `authored-surface-schema.md` owns the current `command` argv array, filesystem `input` declarations, and Summon-level `stdin` grammar. Any bound-argv syntax or expansion form requires an explicit later schema version; the examples here are conceptual.
- `state-transition-and-dataflow-semantics.md` owns immutable input resolution, coherent filesystem projections, and the stdin boundary. Env and future argv delivery belong to the same resolved execution contract but have no filesystem overlap projection.
- `gather-projection-and-materialization-semantics.md` owns the distinction between an authoritative mapped population, an authored Gather projection, and the receiving Summon's chosen materialization. This proposal must reuse that division for fan-out consumers rather than impose a universal input manifest.
- `runtime-environment-and-secret-semantics.md` owns Runtime environment composition and **secret** adapters. A dynamic non-secret argv value is not a secret adapter; deferred memfd/descriptor secret delivery does not become ordinary argv binding.
