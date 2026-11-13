# Bounded recurrence and typed routing: v1 contract

**Status:** The authoring syntax was approved by the owner on 2026-10-03. It is accepted by the current working implementation but has not been publicly released; implementation and conformance verification are still in progress. The latest-only parser accepts `giwri_schema = "0.5.1"` and maps it to Ritual `0.3.2`, fault overlay `0.0.1`, and project `0.3.0`. Existing `0.5.0` histories retain their recorded meaning; once `0.5.1` is released, authored `0.5.0` manifests must migrate. Durable record schemas are versioned independently of this authored mapping.

**Intent:** A Ritual can accept typed invocation values, repeat a bounded body with explicit immutable carry, route one completed Summon's result to any number of independent successors, run them concurrently, and explain every decision after restart. Payloads receive values through authored process bindings. They neither know the values' provenance nor decide scheduler routing.

The companion [typed-value-flow design](typed-value-flow-design.md) explains the value model. This document fixes the first-slice syntax and operational protocol where the earlier [bounded-recurrence design](bounded-recurrence-design.md) remained open. It specifies **one local coordinator** and a bounded pool of local executors; transport to remote workers is outside this slice.

## Consumer-declared admission limits (0.6 contract)

The consumer-declared admission design is specified by the [0.6 semantic amendment](conditional-outcomes-and-causal-eligibility.md), its [candidate record protocol](conditional-admission-record-freeze.md), and the [implementation plan](../agent-plans/2026-11-07-consumer-declared-admission.md), in that semantic/record/roadmap order. The producer-directed 0.5.1 contract below remains the **historical implemented behavior**, not a source of competing 0.6 routing laws, until the schema cutover. For the new design, loop nesting is limited to **8** levels and a GraphInstance is limited to **100,000** worst-case Summon Activations. The worst case uses each enclosing loop's declared maximum budget and the computed scope of each admission. An Expansion template contributes its site's maximum population for every site using it; a template shared by sites contributes the sum of those sites' bounds. Analysis refuses missing bounds, arithmetic overflow, and totals above the ceiling. These limits are implementation constraints, not a claim that 0.6 execution is available.

### Planned 0.6 execution semantics

The consumer declares its admission requirements; producers do not route to
successors. An unadmitted Summon has no Activation. A resolved classifier has
one engine disposition plus a possibly empty **set of ritual-authored outcome
labels**; failed or unsettled classifications have no authoritative empty
set. Multiple labels can independently enable several conditional consumers
without duplicating a single consumer's admission.

**Historical/optional inputs** use the bounded causal-latest walk inside
the reader's enclosing round: if the latest producer did not write the slot
the source is absent, and it does not fall back to an earlier matching slot.
Previous-visit historical reads have no special marker. **Current-occurrence
conditional inputs** are different: a successful classifier's outcome set
proves that the source from this exact visit is required or is absent.
That proof is pinned to the classifier fact. A nonselected branch does not
create a `skipped` Activation, and its input never resolves by searching
prior visits. A selected pending/failed branch cannot be replaced by an older
successful result. Nested loops qualify the current occurrence by their
complete parent visit path. Declared loop `state` still provides memory
across enclosing rounds. The validated reference-model cases and remaining
record-level proof obligations are in
[conditional outcomes and causal eligibility](conditional-outcomes-and-causal-eligibility.md).

Loops may be nested or sequential, and budget exhaustion is a fact that a
consumer can handle. Groups may stop their members on specified results; a
stopped member settles as `cancelled`. Groups and Gathers both support count
outcomes, including quorum. The precise admission, history, cohort, recovery,
and validation rules are in the plan; these paragraphs do not replace them.
The versioned topology documents describe the computed structure without layout
coordinates, leaving layout to each renderer.

## 1. Authoring surface

The example below is owner-approved TOML accepted by the current working parser. Names use the existing producer namespace; `invocation` and `visit` are reserved source prefixes and cannot be Summon names. Invocation and slot names are unique in their respective scopes. Authoring order is not semantic.

```toml
giwri_schema = "0.5.1"

[ritual]
name = "review-plan"
entries = ["review"]
default-runtime = "offline"

[ritual.runtime.offline]

[ritual.argument.model_tier]
kind = "json"
shape = { type = "enum", values = ["mid", "high"] }
default = "mid"

[ritual.argument.max_rounds]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 5

[ritual.summon.review]
command = ["scripts/review"]
max_visits = { from = "invocation.max_rounds" }
carry.plan = { kind = "tree", first = "project.capture", next = "fold.plan" }
binding = [{ kind = "create", path = "/out/" }]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "invocation.model_tier", env = "MODEL_TIER" },
  { from = "visit.number", env = "ROUND" },
]
slots.notes = { path = "/out/notes.json", kind = "file" }
policy.resolved = ["summarize", "check"]

[ritual.summon.summarize]
command = ["scripts/summarize"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.summary = { path = "/out/summary.txt", kind = "file" }

[ritual.summon.check]
command = ["scripts/check"]
input = [{ from = "review.notes", target = "/in/notes.json", access = "read" }]
binding = [{ kind = "create", path = "/out/" }]
slots.findings = { path = "/out/findings.json", kind = "file" }

[ritual.summon.decide]
command = ["scripts/decide"]
input = [
  { from = "summarize.summary", target = "/in/summary.txt", access = "read" },
  { from = "check.findings", target = "/in/findings.json", access = "read" },
]
binding = [{ kind = "create", path = "/out/" }]
slots.assessment = { path = "/out/assessment.json", kind = "json", shape = { type = "object", fields = { verdict = { type = "enum", values = ["revise", "done"] } } } }
route = [
  { when = { output = "assessment.verdict", eq = "revise" }, to = ["fold"] },
  { when = { output = "assessment.verdict", eq = "done" }, to = ["report"] },
]

[ritual.summon.fold]
command = ["scripts/fold"]
binding = [{ kind = "create", path = "/out/" }]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
policy.resolved = ["review"]

[ritual.summon.report]
command = ["scripts/report"]
input = [
  { from = "visit.plan", target = "/in/plan", access = "read" },
  { from = "decide.assessment", target = "/in/assessment.json", access = "read" },
]
```

`[ritual.argument.<name>]` declares a retained, non-secret semantic value. `default` is JSON represented by a TOML value; absent means required. CLI admission accepts repeatable `--argument name=<JSON>`; the library accepts a name-to-JSON map. The API and CLI reject duplicate, unknown, missing, or invalid arguments. The effective values, including defaults and their invocation-versus-default origins, are frozen once in the GraphInstance configuration. An invocation change creates a different effective configuration; no invocation argument is read from an ambient process environment. An invocation argument is not a credential delivery mechanism.

`max_visits` and `carry.<name>` are authored directly on the Summon that is the cycle's entry. Static analysis discovers the control-graph strongly connected component, proves that the annotated Summon is its unique entry, and identifies exactly one edge whose removal makes the component acyclic: the back edge. This first slice rejects a component where that edge is ambiguous, two annotated entries, multiple interacting cycles, or unbounded recurrence. The ordinary derived artifact dependency graph remains acyclic when visit-scoped sources are accounted for; the back edge is control connectivity, not a same-visit dependency. The cycle entry is the one exception to the existing “entry has no incoming edge” rule: its identified back edge is legal, but no other incoming edge is. No dedicated region/loop table or authored `back_from` is needed.

`max_visits` names a constrained integer invocation value; the effective integer is admitted and frozen within the first-slice hard ceiling of **100 visits**. `carry.<name>` gives a kind and exact `first`/`next` sources. Only a resolved source on the identified back-edge path may supply `next`. On visit one, `visit.<name>` binds `first`; on visit `i+1`, it binds `next` from visit `i`. The engine also exposes read-only `visit.number` and `visit.max_visits` JSON integers, scoped to the current cycle. `visit.*` is available to Summons in that visit and to descendants on its exit path (such as `report`); the path token carries the origin visit. A cross-cycle or otherwise unscoped reference is rejected. A successful stop on the last allowed visit is success; an attempted next visit beyond the maximum produces `exhausted`, with no next Activation or Waking.

`route = [{ when = ..., to = [...] }, ...]` lives in the source Summon's table. Its rules are unordered. `when` may test one own-output `output = "slot.required.field"`, which implies `resolved`, or an explicit `disposition` plus **one** `source`, `detail`, or `attempt` test. An `output`/`source` test names a statically declared slot/field path and one operator: `eq`, `in`, `lt`, `le`, `gt`, or `ge`. Equality/membership use same-type JSON scalar constants; ordering uses bounded integers only. An explicit `source` reference may name an invocation or visit value as well as a resolved slot. `detail` matches a registered terminal detail code and, where defined, a typed detail member such as `exit_code`. `attempt` matches the explicitly governing `WakingResult` outcome: `exited` plus `exit_code`, `signalled` plus `signal`, `timed_out`, or a known pre-launch/sandbox failure. There is no test of absent evidence, arbitrary JSONPath, free-form expression, or current wall clock. An explicit disposition and its extra test are conjunctive; multiple rules provide disjunction and fan-out. `when = "otherwise"` is allowed at most once per Summon and matches only when no ordinary rule matches. `to` is a set of declared Summon targets (possibly empty), sorted and deduplicated in normalized form. A rule may select multiple targets; several matches union their target sets. No match and no `otherwise` selects an empty set and ends that path.

For example, `when = { disposition = "execution_failed", attempt = { kind = "exited", exit_code = 2 } }` may route a known exit-code failure, while `when = { disposition = "contract_failed", detail = { code = "slot_missing" } }` may route a missing-output contract failure. A resolved-output rule may use `when = { output = "assessment.score", ge = 80 }`. The attempt and detail registries determine which members exist for which outcomes; a mismatched member is a validation error, not a false predicate. An `otherwise` never overrides an ordinary match, even if that match's `to` is empty.

For `never_launched`, attempt matching reads a closed `WakingResult.outcome.reason`, never the diagnostic `detail` string. Its category is one of `sandbox_unavailable`, `sandbox_refused`, `sandbox_setup_failed`, `sandbox_spawn_failed`, `secret_unresolved`, and `capture_unenforceable`. The unavailable category carries a typed `reason`; setup failure carries typed `stage` and `step`; secret failure carries a typed `reason`. The category must agree with the terminal detail code. Older records lacking the structured reason remain readable, but do not satisfy a pre-launch cause predicate. Free-form sandbox, capture, and provider diagnostics are not persisted in the new reason or detail fields.

Authored attempt predicates may match a whole category, such as `attempt = { kind = "never_launched", category = "sandbox_unavailable" }`, or narrow it with an exact typed member, such as `reason = "userns-denied"`. A setup predicate may name `stage`, `step`, or both; if both are named they must be compatible. Unrelated or unknown members are a definition error.

An authored `detail` predicate may name only a registered `code`, or narrow a code with its registered scalar evidence member: `exit_code`, `signal`, or `slot`. Binding-collection evidence is code-matchable in this slice, but does not have a collection-literal predicate. A member registered under a different code is an error.

For a Summon, authored `policy` and new `route` are mutually exclusive; different Summons may use either. Old policy documents keep their exact default and disposition mapping. When executed by the new scheduler, a policy is normalized to equivalent route decisions; it does not acquire the new no-match fallback. Input-derived edges remain owned by consumer bindings, and route targets are checked against those edges. Each pair `(source, target)` has one edge identity regardless of how many rules select it. If two rules select it, its authored bindings must be identical, or validation refuses the definition; declaration order cannot resolve a conflict. Route rules need no authored IDs: their canonical normalized content identifies them within the pinned definition, and identical rules coalesce. A route decision chooses **control edges only**, never a value among candidates.

`input` accepts `from = "invocation.<name>"`, `from = "visit.<name>"`, read-only `visit.number`/`visit.max_visits`, and existing resolved slot sources. Each entry has exactly one delivery target: `target` plus the existing `access`, or `env`. A Summon's `stdin = { from = "..." }` admits the same source grammar but only for an immutable `file` value; it is still one input and not a live pipe. `env` accepts constrained JSON string/enum, integer, or boolean, encoded as UTF-8 content, canonical decimal, or `true`/`false`; objects, arrays, NUL, and non-JSON values are refused. JSON materialized at `target` uses canonical JSON bytes. File/tree/collection delivery retains its existing semantics. An input env name may not collide with another input, Runtime-authored env, a secret, or an engine-owned name; collisions refuse before Waking authorization. Every source identity, delivery target, and encoding belongs to resolved input and exact-reuse identity. Dynamic argv, inherited file descriptors, and arbitrary host env import are not in this slice.

`kind = "json"` has an optional `shape`. Omitted shape means opaque, valid canonical JSON, usable as a value but not by a field predicate. The first shape vocabulary is `boolean`, bounded `integer`, bounded `string` (`max_bytes`), nonempty string `enum`, and `object` with required named `fields` recursively using those forms. Object shape defaults to rejecting undeclared fields; no optional fields, null union, array field predicates, coercion, or schema references are admitted in this slice. Opaque arrays remain valid JSON values. Predicate field paths must traverse required object fields and end at a scalar. A malformed/out-of-shape output is `contract_failed` before `ActivationResolution`; a predicate never treats it as an unmatched rule. Ingress and loop carry must be kind-compatible and have a statically provable constraint refinement; uncertain compatibility is a definition error. Runtime violation is recorded at the responsible ingress, never silently cast.

## 2. Fan-out, join, and path scope

A route decision's complete selected edge set is one unordered set. Independent selected successors may execute in parallel. A local `max_in_flight` positive integer caps authorized simultaneous local Wakings; queued obligations remain live. The first slice exposes `--max-in-flight N` and the equivalent API field, with default **2** and maximum **64**; a route may admit at most **256** successors at once. These are implementation safety ceilings, not Ritual predicates or a change to selected edges. Each `ExecutionContinuation` records the chosen pool size governing new Awakening dispatch in that continuation, so a resumed child may use a different cap without changing `GraphInstance` or normalized Ritual identity. No worker may create a new route from a notification.

Each **admitted** edge creates one obligation and one path token scoped to `(GraphInstance, ExecutionContinuation, cycle visit if any, fork cohort if any)`. An edge selected twice by overlapping rules creates one obligation. Selection of the identified back edge when the visit ceiling is reached is recorded as a **requested but not admitted** edge: it produces an `exhausted` terminal occurrence, never a successor obligation. Other selected side edges are admitted normally. A branch that loops may begin its next visit while an independent side branch from an earlier visit remains live; visit identity prevents accidental cross-visit joins. The recurrence chain has one back-edge token, but side branches may overlap it. The bounded visit ceiling and local executor cap bound admitted work; an implementation must also reject a graph whose static fan-out could exceed its safety ceiling.

For this slice, a multi-predecessor consumer's required `from` bindings derive its AND-join, as they already do in the existing authored surface. Those inputs bind to separate authored `target`/`env`/`stdin` destinations; no `join` key is introduced. A join consumes obligations from one common fork decision and **one cycle visit**; no cross-visit or arrival-order pairing is allowed. Each fork edge obligation is the stable root identity for that branch, preserved through single-edge successors and listed in the join's required-branch set. `JoinDecisionKey` is `(continuation, join Summon, visit, unordered set of required branch-root EdgeObligation IDs)`; the shared RouteDecision cohort remains provenance, not a substitute for the branch set. The first slice accepts only a structured fork: one decision selects the branches, no nested fork before their join, and every required branch has one statically unique path to its corresponding join edge. Static analysis of derived edges must prove that cohort pairing; it rejects alternative-subset reconvergence, cross-cohort joins, and unprovable branch pairing. The join is eligible when every required edge has been selected and its producer resolved; it then creates one joined Activation, which runs an ordinary selector/merger command if value selection is needed. If a required branch closes or fails without supplying its edge, the join is skipped after that absence is causally final. An arrived sibling cannot make the join eligible by itself. It is recorded as blocked at the join; the failing branch's own terminal occurrence and each stranded sibling's blocked terminal occurrence are counted once. Input overlap/conflict at an otherwise eligible join yields a recorded `input_conflicted` terminal occurrence for the joined activation, not an arbitrary winner. A join is not a special value selector and invents no manifest; future mapped Gather/population projections remain the authored way to feed a collection.

The author specifies only the inputs and ordinary selector/merger Summon, not a separate join declaration:

```toml
[ritual.summon.choose]
command = ["scripts/choose"]
input = [
  { from = "inspect_draft.plan", target = "/in/draft", access = "read" },
  { from = "inspect_revision.plan", target = "/in/revision", access = "read" },
]
slots.plan = { path = "/out/plan", kind = "tree" }
```

The fork decision must select the branches that reach `inspect_draft` and `inspect_revision` together. `choose` computes its own selected/merged plan and exposes it through a normal resolution. The snippet assumes its ordinary writable output binding and Runtime declarations are supplied elsewhere in the full Ritual.

An unjoined side branch is not detached or best-effort: it contributes to the live frontier and final outcome. A tracker Publish branch obeys existing effect-attempt and ambiguity rules. If one path ends with no selected successor, only that path closes. The Ritual finishes when no selected obligation is queued, running, awaiting a settled retry, pending a route decision, waiting at an undecided join, or blocked by an ambiguous physical outcome. Unselected alternatives are not live.

## 3. Durable record protocol

The following durable record families are implemented in the current working branch, with independent UUIDv7 observation identities and causal references. Their schema versions and canonical encodings are explicit in code and covered by conformance tests; no ID is inferred from wall-clock or visit ordinal.

| Fact | Required content and causal role |
| --- | --- |
| `InvocationValues` | GraphInstance/config identity, selected entries, sorted effective named value refs and default/provided origin; admitted with or before first entry eligibility. |
| `LoopVisit` | Continuation, statically identified cycle entry, one-based ordinal, prior visit/back-edge decision (except first), budget, exact carried value refs and first/next origins. |
| `RouteDecision` | Continuation, source Activation and terminal fate, visit/cohort, governing WakingResult if used, sorted evaluated typed fact refs, canonical authored matching identities or a typed legacy policy disposition/target set, full requested edge set and admitted subset after the hard visit-budget check. |
| `EdgeObligation` | Owning route decision or initial selected-entry admission, edge/source/target, visit/cohort/path token and exact binding source refs. It authorizes one successor, not a Waking or an external effect. |
| `JoinDecision` | Cohort provenance plus the canonical required branch-root set/visit, per-edge satisfied/closed/blocked state, eligible or skipped outcome, and cause of a joined Activation or blocked paths. |
| `TerminalOccurrence` | Unique closed leaf of an admitted path, joined path, empty route, or requested-but-unadmitted edge: cause decision/Activation/visit/cohort, category `success`, `failure`, `exhausted`, or `blocked`. An exhausted edge names its exact requested target. Ambiguity is not automatically terminal. |

These are logical families; an implementation may encode an obligation as an atomic member of `RouteDecision` rather than as its own registered body **only if** each obligation still has stable addressable identity and the same all-or-none/replay invariants. New families must be added to typed reference traversal, `why`, history verification, resume, and storage reclamation; an opaque digest-shaped JSON scan is not sufficient.

The coordinator reads only authoritative final facts. After retry handling settles an Activation, it evaluates a source exactly once under the pinned normalized definition. A predicate using an attempt names the **governing** terminal `WakingResult`; earlier attempts are history, not a recency choice. A missing WakingResult leaves the source ambiguous and cannot satisfy a signal/crash/failure test. Exact substitution has no current Waking, so validation forbids an attempt predicate on an exactly reusable source unless authored `reuse = "never"`. A nonzero process may retain evidence but has no successful JSON slot. The route cannot inspect it as a resolved value; a recovery Summon can consume explicit `evidence-from` under existing rules.

The local coordinator serializes admission of control decisions for one continuation under a local writer lock. It first reconstructs the existing decision index from complete registered facts, keyed by `(continuation, source Activation, route site, visit)`. At initial admission, `InvocationValues`, selected-entry obligations, and first `LoopVisit` where relevant become authoritative before any entry Activation. For a terminal source, the coordinator preserves record bodies to CAS, then admits the `RouteDecision`, **all admitted** `EdgeObligation`s, any exhaustion/empty-set `TerminalOccurrence`, and any next `LoopVisit` in one registry transaction. The transaction's finalize barrier precedes dispatch. Crash before finalize leaves none authoritative; replay reevaluates immutable inputs. Crash after finalize reuses the recorded decision and obligations, never reevaluates it. A route decision with the same key but a different body or selected set is a divergent claim, not a replacement; projection stops for explicit reconciliation. UUIDv7 IDs remain historical identities, so idempotence is achieved by indexing the causal key and by admitting a transaction once, **not** by fabricating a deterministic UUID.

Each pending obligation is admitted to at most one local Activation under the same coordinator lock. That Activation records the obligation as its cause; on restart the coordinator discovers it by cause instead of minting another. A crash before Activation admission leaves an unclaimed obligation and is safe to replay. A crash after Activation/Waking authorization follows existing Waking recovery and ambiguity policy; reassigning the obligation does not assert the physical effect was absent. A join's complete eligibility/skip decision and all resulting Activation or blocked-leaf facts likewise cross one transaction boundary before dispatch. A local wake-up notification only prompts scanning the registry; it carries no scheduling authority. Remote claims, leases, duplicate physical dispatch control, authorization, and coordinator failover are deferred, but the obligation identity and fact boundary are preserved as their future seam.

History from compatible replicas still unions by immutable identity. Two independent continuations through the same GraphInstance are legitimate sibling histories, not one scheduler queue. A rival control decision for the *same* continuation/source key remains visible as divergence after union; timestamps, UUID order, and arrival order may not choose a winner. The first local scheduler is single-writer only within its own continuation and makes no cross-replica uniqueness promise.

## 4. Outcome projection and interfaces

A path ending after a resolved terminal Summon counts `success`; an unhandled failed disposition or input conflict counts `failure`; a selected back edge beyond the limit counts `exhausted` within failure; a stranded selected path at a skipped join counts `blocked` within failure. A failed source with a selected recovery successor is **not** terminal merely because it failed; its eventual leaf determines the path's terminal count. A retry does not add an occurrence. A revisited terminal Summon does. Two paths joined into one successful downstream leaf count **one** terminal occurrence, while two unjoined leaves count two. This makes the denominator a count of realized path leaves, not static terminal definitions or raw Wakings.

For a closed frontier the final summary is `N = S + F` and success fraction `S/N`; `A` is zero in this slice because an unresolved ambiguous Waking keeps the frontier open, and explicit attention-terminalization is deferred. While open, report a separate provisional observed tally `Nₒ = S + F + A`, where `A` counts distinct unresolved ambiguous physical attempts, alongside the pending-path count and provisional fraction `S/Nₒ` when `Nₒ > 0`. Routing an ambiguous disposition to diagnosis does not erase that unresolved physical outcome. If a retry later settles the same Activation, its provisional `A` is removed and the resulting terminal occurrence is counted instead; it is never counted twice. The provisional fraction does not close the frontier or authorize a scheduler decision, and no final success fraction is emitted while paths remain open. A successful terminal branch does not cancel a failed sibling. A Ritual with no realized terminal occurrence is an invalid/unfinished projection, not `0/0` success. Text may say “Ritual partially succeeded: 3 successes out of 5 terminal occurrences (2 failures).” Exhaustion is reported as its own subcategory of failures.

`awaken` admits named arguments and selected entries; `resume` takes the continuation and rebuilds route, obligation, visit, join, and outcome projections from registered facts. `giwri report <graph-instance-id>` reports the full GraphInstance outcome from one verified registry snapshot. It deduplicates terminal occurrences shared through sibling continuation lineages and includes one independently projected result for each leaf continuation. It shows open/closed status, visit/budget, pending paths, `S/F/A`, exhaustion/blocked subcounts, and the final fraction only when closed. `why` for any repeated Activation traces obligation → matching decision/rules/typed facts → previous visit/carry origins; exhaustion names the requested back edge and hard ceiling. APIs expose typed structures before textual summaries. Existing records remain readable under their own schema; this contract does not reinterpret old histories as if new control facts had existed.

## 5. Validation and conformance gate

Normalize route rules by their canonical content identity and target sets as sorted sets. The definition digest includes annotated-cycle/argument/shape/route/binding semantics; permuting declarations or worker completion order does not change it. Diagnostic source locations do not enter identity. Invocation effective values enter GraphInstance configuration identity, not the normalized Ritual definition. Physical pool size affects execution policy/observations, not chosen control edges or the normalized graph; changing it cannot relabel a prior Waking.

Static validation rejects undeclared/unreachable nodes, unannotated cycles, multiple or ambiguous back edges, ordinary same-visit dependency cycles, ambiguous carry sources, inappropriate predicate facts, unavailable required bindings, duplicate target bindings, env collisions, exact-reuse/attempt-predicate incompatibility, and joins outside the structured cohort restriction. A successful resolved source guarantees all its required output slots; required `from` cannot become optional. Existing required `evidence-from` may still be factually absent; optional evidence delivery is a **separate later schema feature** and does not affect routing. The inferred cycle body is a DAG when its identified back edge is removed; no alternate entry, nested cycle, or mapped expansion occurs in this slice. Every control cycle must contain the bounded identified back edge.

Conformance evidence must cover: invocation/default validation; JSON missing/wrong/extra fields; env/file/stdin delivery and collisions; first-visit stop and last-visit success; exhaustion without a next Waking; overlapping rules and explicit/implicit fallback; true concurrent local successors under a cap; a side branch spanning later visits; one structured join and its failure/blocked case; selector/merger as an ordinary Summon; process exit/signal/timeout/spawn failure and exit-zero contract failure; retry then route; the attempt-predicate restriction for an exact-reuse source; missing result ambiguity; crashes before/after decision and join transactions; duplicate/late notifications; reopen/resume and `why`; and identity-compatible history union with rival same-key claims exposed, not silently selected. No exact-substitution conformance claim is made by the recurrence gate; it remains outside this slice. Vary declaration, completion, and fact-arrival order and assert the same semantic edge set and outcome projection.

The plan-review Ritual's trusted review finalization and immutable history-tree carry are later workflow integration. Dynamic argv, optional failure evidence, alternative-subset joins, nested recurrence, mapped recurrence, attention terminalization, and remote worker dispatch remain deliberately outside this first slice; none is needed for the deterministic end-to-end recurrence specimen.
