# Vigil interaction contract

**Status:** Initial design proposal. The existing Manual Gate / Vigil control semantics are established; the portable interaction contract, response shape, and presentation vocabulary described here are new proposals and are not implemented.  
**Scope:** Transport-neutral Vigil interaction envelopes, declarative context/presentation, named outcomes, structured response slots, client capability/fallback behavior, resolution submission, provenance, concurrency, and rich-content safety.  
**Consumes:** `control-execution-semantics.md`, `operation-message-semantics.md`, `causal-history-and-convergence-semantics.md`, and the proposed `semantic-value-and-slot-model.md`.

The established GIWRI model is:

- a **Manual Gate** is the dedicated human-in-the-loop control node;
- its durably suspended instance/state is a **Vigil**;
- no Servitor/process remains alive merely because judgment is pending;
- the Vigil consumes declared request/evidence;
- the human selects/supplies one of the Ritual's declared outcomes;
- the gate cannot widen the authority of an already-authorized Waking;
- a Vigil may select only declared continuations in the pinned graph;
- notification/Bell Tower delivery is separate from authoritative gate state;
- operation messages are immutable annotation, not policy or control.

This document adds the interaction layer needed to make that model usable consistently from:

- the CLI;
- a local desktop GUI;
- a hosted web GUI;
- direct API clients;
- chat/notification integrations;
- external review systems;
- other autonomous agents acting through explicitly granted integration authority.

The central requirement is:

> **Every client receives the same interaction problem, even if each client renders it differently.**

---

## 1. The interaction contract is not a GUI schema

A Vigil needs a declarative contract, but GIWRI should not become a general-purpose UI framework.

The contract describes:

1. **which exact immutable values form the decision context;**
2. **how those values may be meaningfully presented;**
3. **which declared outcomes are available;**
4. **what structured response values may be supplied;**
5. **what exact gate instance and pinned definition the response resolves.**

It does not prescribe pixel layout, colors, animation, platform widgets, or a particular frontend library.

A CLI can render the same interaction as text and prompts that a GUI renders as a rich decision surface.

---

## 2. Architectural layers

The intended layering is:

```text
immutable semantic value substrate
            |
        named slots
            |
  authored Manual Gate contract
            |
     pending Vigil instance
            |
  VigilInteractionEnvelope
      /      |       \
    CLI   local GUI   web/API/integration
            |
   VigilResolutionRequest
            |
 authoritative Vigil decision record(s)
            |
 declared continuation + response values
```

The interaction envelope is a **versioned machine projection** of authoritative/pinned state. It is not itself the mutable source of truth.

The exact pending/decision record family names remain to be frozen with Manual Gate persistence work.

---

## 3. Authored Manual Gate interaction contract

A gate definition should be able to declare four independent surfaces:

```text
ManualGate
|- input/context bindings
|- presentation contract
|- declared outcomes/continuations
`- response slot contract
```

### 3.1 Context bindings

Every dynamic value shown to the decision-maker must arrive through declared dataflow.

Examples:

- recommendation JSON;
- evaluation report;
- candidate workspace;
- diff;
- diagram;
- operation-message text;
- image;
- structured metrics;
- prior failure evidence.

The UI must not ambiently query "latest report", scan the workspace, or consult mutable state not bound into the gate.

> **If the human is expected to use a value to decide, that value should be part of the gate's declared causal context.**

### 3.2 Presentation descriptors

The gate may declare presentation hints over bound values.

Examples:

- render this file as Markdown;
- render this file as Mermaid;
- render this file as an image with declared media type;
- render this JSON object as selected fields;
- show this tree as an artifact browser;
- show this file as a source diff against another bound file;
- collapse this evidence section by default.

Presentation does not change value identity.

### 3.3 Declared outcomes

A Vigil is not intrinsically binary and not intrinsically approval-oriented.

Outcome examples:

- `promote`
- `revise`
- `retain`
- `candidate_a`
- `candidate_b`
- `increase_budget`
- `continue_without_optional_stage`
- `route_to_specialist`

Each outcome maps to an already-declared continuation in the pinned Ritual.

The gate does not create a new continuation at resolution time.

### 3.4 Response slots

A gate may optionally declare named semantic values the decision-maker must or may supply.

Examples:

- reviewer note as JSON string;
- structured decision object as JSON;
- additional budget as JSON number;
- uploaded patch as file;
- annotated diagram as file;
- selected workspace/tree supplied by an external integration.

Response slots use the same generic semantic-value/slot primitive as other producers.

---

## 4. Illustrative authored shape

The exact TOML grammar is not frozen.

A future surface could express the concept approximately as:

```toml
[vigil.release-candidate]
message = { from = "review.operation_message" }

input = [
  { from = "review.summary",          as = "summary" },
  { from = "review.decision_request", as = "request" },
  { from = "review.report",           as = "report" },
  { from = "review.diagram",          as = "diagram" },
  { from = "review.workspace",        as = "candidate" },
]

[[vigil.release-candidate.presentation]]
id = "recommendation"
label = "Recommendation"
from = "summary"
renderer = "markdown"
importance = "primary"

[[vigil.release-candidate.presentation]]
id = "decision"
label = "Decision request"
from = "request"
renderer = "json-fields"
fields = ["summary", "recommended_outcome", "tradeoffs", "evidence"]

[[vigil.release-candidate.presentation]]
id = "architecture"
label = "Proposed architecture"
from = "diagram"
renderer = "mermaid"

[vigil.release-candidate.outcome.promote]
label = "Promote candidate"
continue = "integration-tests"

[vigil.release-candidate.outcome.revise]
label = "Return for revision"
continue = "repair-loop"

[vigil.release-candidate.outcome.retain]
label = "Retain as evidence"
continue = "retained-evidence"
```

This is an interaction-design sketch, not parser-ready schema.

---

## 5. Operation messages

The accepted operation-message semantics fit naturally into a Vigil interaction.

An operation message may be:

- authored literally in the Ritual;
- supplied by a principal at invocation;
- produced by an upstream Summon as ordinary immutable data and bound into the gate.

The interaction envelope may surface that message prominently.

However:

> **The message remains annotation. It does not select an outcome, grant authority, satisfy a response field, or substitute for structured decision state.**

A client should visually distinguish operation-message annotation from machine-readable result or decision values.

---

## 6. Agent-produced decision requests

A common pattern is expected to be:

```text
agent/evaluator Summon
      |
      +--> report.md
      +--> architecture.mmd
      +--> decision_request.json
      +--> candidate tree
      |
      v
    Vigil
```

With the proposed generic JSON slot, an agent may emit a decision request such as:

```json
{
  "summary": "Candidate B removes all known regressions but increases runtime.",
  "recommended_outcome": "promote",
  "tradeoffs": [
    "18% slower benchmark runtime",
    "3 known correctness failures eliminated"
  ],
  "evidence": {
    "passed": 147,
    "failed": 0,
    "runtime_delta": 0.18
  }
}
```

The workflow author decides which fields are meaningful to display and which, if any, participate in the Summon's declared outcome selectors.

GIWRI does not infer the meaning of `recommended_outcome` from arbitrary JSON.

---

## 7. Outcome descriptions may themselves be rich

Presentation context is not limited to one global summary.

Each outcome may have its own declared bound description/evidence.

Conceptually:

```text
PROMOTE
|- explanation.md
|- expected-metrics.json
`- architecture.svg

REVISE
|- remaining-failures.json
`- proposed-repair.mmd

RETAIN
`- provenance-summary.md
```

All dynamic outcome-specific material is still ordinary declared gate input.

This allows an agent to construct a substantive case for each option without giving the agent authority to choose the option.

---

## 8. Transport-neutral interaction envelope

A client-facing `VigilInteractionEnvelope` should be versioned and self-contained enough that a generic integration can understand the pending decision without querying private internal structures.

Illustrative shape:

```json
{
  "protocol_version": 1,
  "kind": "vigil",
  "interaction": "vigil-interaction:...",
  "gate_instance": "vigil:...",
  "graph_instance": "graph-instance:...",
  "definition_revision": "ritual-revision:...",
  "contract": "vigil-contract:b3:...",
  "name": "release_candidate",
  "title": "Choose disposition for candidate B",
  "state": "pending",

  "operation_message": {
    "value": {
      "kind": "file",
      "content": "file-content:b3:..."
    }
  },

  "context": [
    {
      "id": "recommendation",
      "label": "Agent recommendation",
      "value": {
        "kind": "json",
        "content": "json-value:b3:..."
      },
      "presentation": {
        "renderer": "json-fields",
        "fields": ["summary", "recommended_outcome", "tradeoffs"]
      }
    },
    {
      "id": "diagram",
      "label": "Proposed architecture",
      "value": {
        "kind": "file",
        "content": "file-content:b3:..."
      },
      "presentation": {
        "renderer": "mermaid",
        "media_type": "text/x-mermaid"
      }
    }
  ],

  "outcomes": [
    {
      "id": "promote",
      "label": "Promote candidate",
      "continuation": "integration-tests"
    },
    {
      "id": "revise",
      "label": "Return for revision",
      "continuation": "repair-loop"
    },
    {
      "id": "retain",
      "label": "Retain as evidence",
      "continuation": "retained-evidence"
    }
  ],

  "response": {
    "slots": [
      {
        "name": "note",
        "kind": "json",
        "required": false,
        "schema": {"type": "string"}
      }
    ]
  }
}
```

Names and exact field encodings are illustrative.

The envelope should include enough exact identity that a response can prove which pending interaction it observed.

---

## 9. CLI rendering

The CLI is a first-class interaction consumer, not a degraded afterthought.

A generic terminal rendering could be:

```text
VIGIL: release_candidate
Choose disposition for candidate B

Agent recommendation
  Candidate B removes all known regressions but increases runtime.

Proposed architecture
  renderer: mermaid
  value: file-content:b3:...

Outcomes
  [1] Promote candidate        -> integration-tests
  [2] Return for revision      -> repair-loop
  [3] Retain as evidence       -> retained-evidence

Optional note:
> _
```

If the terminal cannot render SVG/HTML/image/Mermaid content, it still:

- names the item;
- identifies the semantic value;
- prints safe textual source where sensible;
- allows export/materialization through an explicit command;
- provides the same outcome IDs and response contract.

A missing rich renderer must not invent a different interaction.

---

## 10. Local GUI and web GUI rendering

The GUI may make much stronger use of presentation descriptors:

- Markdown rendering;
- structured JSON projection;
- tables;
- diff viewers;
- images;
- SVG;
- Mermaid;
- artifact/tree browsers;
- sandboxed HTML;
- diagrams attached to individual outcomes.

The GUI remains a client of the interaction envelope.

It must be possible to inspect the exact underlying semantic value and provenance beneath any rich rendering.

> **Pretty presentation is a projection. The immutable value is the evidence.**

---

## 11. API and integration behavior

API consumers should receive the same logical envelope as local clients.

The exact REST/RPC route is not frozen, but the conceptual operations are:

```text
read pending interaction -> VigilInteractionEnvelope
submit resolution         -> VigilResolutionRequest
inspect resolution        -> authoritative decision/provenance view
```

A Slack/Matrix/chat integration may choose to render only:

- title;
- summary;
- selected context excerpts;
- named option buttons.

A specialized scientific review system may render every artifact.

Another autonomous agent may consume the raw machine envelope and submit a response if the workflow/operator has explicitly authorized that integration to act as a decision principal.

No integration acquires decision authority merely by being able to read the envelope.

---

## 12. Client capability and fallback

Presentation hints are advisory unless the contract explicitly requires a capability.

A client may advertise supported renderers/capabilities such as:

```text
text
markdown
json
json-fields
table
diff
image
svg
mermaid
html
tree-browser
```

The protocol should define deterministic fallback behavior.

At minimum:

1. render the preferred renderer when supported;
2. otherwise render a safe generic representation for the semantic value kind;
3. otherwise expose identity/metadata and an explicit materialization/export action.

The initial design should strongly prefer **universal fallback** over making a Vigil impossible to answer from the CLI.

If a future workflow genuinely requires a specialized visualization to make a responsible decision, that should be an explicit declared interaction capability requirement rather than an accidental GUI dependency.

---

## 13. Rich-content trust boundary

Agent-produced rich content is untrusted data.

Rendering it must not give it ambient authority over the GIWRI client.

### HTML

HTML should render only in an isolated sandbox/origin with:

- no host application credentials;
- no ambient filesystem access;
- no parent DOM access;
- no workflow API authority;
- no external network by default;
- script disabled by default.

### SVG

SVG should be sanitized or rendered in an isolated path that prevents active script/external-reference behavior from escaping the presentation boundary.

### CSS

Agent-provided CSS must never be injected into the host application's stylesheet scope.

It may style only an isolated rich-content document/bundle.

### Mermaid

Mermaid should be treated as source data parsed/rendered by the client under a safe configuration, not as executable host code.

### Images/documents

Clients should enforce ordinary size/resource bounds and content-safety handling.

> **Displaying a value is not an authority grant.**

---

## 14. Response contract

A Vigil may resolve with:

1. one declared outcome selection;
2. zero or more declared response-slot values;
3. optional operation message/annotation associated with the resolution, if that operation family admits one;
4. principal and invocation provenance;
5. exact observed gate/interaction identity.

Illustrative request:

```json
{
  "interaction": "vigil-interaction:...",
  "observed_contract": "vigil-contract:b3:...",
  "outcome": "revise",
  "responses": {
    "note": {
      "kind": "json",
      "value": "Fix the persistence regression before promotion."
    }
  }
}
```

For transport convenience an API may accept raw JSON or uploaded bytes.

Before the authoritative resolution is recorded, GIWRI must canonicalize/preserve those values into ordinary semantic identities.

The durable decision should reference semantic values, not transport-specific temporary upload IDs.

---

## 15. Response slots and conditional requirements

Some response values may be relevant only to particular outcomes.

Example:

```text
outcome = promote
    response note optional

outcome = revise
    response note required
    response additional_budget required

outcome = retain
    response note optional
```

This is part of the authored gate contract.

The client should be able to determine locally whether a submission is structurally complete before attempting resolution, while the engine remains the authoritative validator.

A response schema must not be able to widen the authority of the selected continuation.

---

## 16. Causality and provenance

A resolved Vigil should preserve enough information to answer:

- which exact gate instance was pending;
- which pinned Ritual revision defined it;
- which exact context values were available;
- which interaction/presentation contract was in force;
- which principal made the decision;
- through which invocation/integration path;
- which declared outcome was selected;
- which response values were supplied;
- which continuation(s) became eligible because of that decision;
- any operation message attached to the decision.

This is necessary for both ordinary `why` explanations and longitudinal EAGE analysis.

A future study should be able to distinguish, for example, whether a decision changed after the workflow changed the information shown to the human.

---

## 17. Interaction contract identity

The exact interaction contract matters historically because changing:

- which evidence is shown;
- option labels/descriptions;
- response requirements;
- renderer/presentation ordering;
- default collapsed/expanded state;
- outcome ordering;

may affect human behavior even when the underlying continuation graph is unchanged.

Therefore the exact authored interaction contract should be preserved with the pinned Ritual revision, and the pending Vigil/envelope should expose a stable identity for the contract it instantiated.

This does **not** mean every cosmetic GUI theme belongs in workflow semantics.

The distinction is:

- **authored interaction contract** — part of the reproducible decision context;
- **client theme/layout implementation** — local presentation choice.

A dark theme versus light theme is not a Ritual revision.

Showing a different report, changing the option label, or removing a warning from the authored contract is.

---

## 18. Concurrency and stale decisions

GIWRI's immutable causal-history model should apply to Vigil decisions.

A client resolution must name the exact pending interaction/contract it observed.

If the local resolver already knows that the gate has moved into a state inconsistent with that observation, it should refuse a stale submission rather than silently overwrite.

In decentralized/offline operation, genuinely concurrent resolution observations may still be discovered after synchronization.

Those are not repaired with last-writer-wins.

The eventual Manual Gate persistence design must specify whether concurrent decisions:

- produce sibling continuations directly;
- enter an explicit divergent gate-resolution state first;
- require a separate reconciliation record before either continuation is treated as selected.

This document does not freeze which of those representations is used.

It **does** freeze the design direction:

> **Concurrent legitimate human decisions are evidence. They must not disappear because one arrived later.**

---

## 19. Bell Tower relationship

The Bell Tower may route attention to a pending Vigil.

It may deliver:

- notification;
- deep link;
- interaction identifier;
- summary.

It is not the Vigil interaction contract and is not authoritative gate state.

A failed notification does not alter the pending interaction.

A successful notification does not count as a decision.

---

## 20. Generic integration pattern

The architecture should support the following without adding special gate types:

### Code candidate review

```text
agent -> report + diff + candidate tree -> Vigil
human -> promote / revise / retain + note
```

### Scientific model selection

```text
analysis -> metrics JSON + plots + report -> Vigil
scientist -> choose model A/B/C + rationale
```

### Budget/authority request

```text
agent -> structured request JSON -> Vigil
operator -> choose declared continuation + budget value
```

The later Summon may have a larger declared resource/authority contract, but the Vigil does not mutate the earlier Waking.

### Creative selection

```text
renderer -> candidate images + evaluation JSON -> Vigil
designer -> choose candidate / request revision + notes
```

### External system adjudication

```text
GIWRI -> interaction envelope -> external review service
external principal -> resolution request -> GIWRI
```

The engine remains semantically opaque to the domain meaning in every case.

---

## 21. Open decisions

The following remain to be designed/frozen:

1. exact authored Manual Gate syntax;
2. exact pending/decision record families and identities;
3. exact interaction-contract digest/identity representation;
4. response-slot requiredness/conditional syntax;
5. JSON schema/constraint vocabulary;
6. renderer vocabulary and extension namespacing;
7. capability-negotiation transport;
8. safe HTML/SVG/CSS rich-bundle representation;
9. whether authored outcome ordering is semantically/presentation significant;
10. whether authored presentation collapse/default-focus hints are preserved in normalized semantic identity or only exact document identity;
11. exact concurrent-decision/reconciliation semantics;
12. CLI command grammar for listing/reviewing/resolving Vigils;
13. HTTP/RPC endpoints and authentication/authorization model;
14. size/resource limits for interaction envelopes and rich context;
15. whether a decision principal may be an autonomous agent by ordinary authority policy or requires a dedicated integration class.

These are follow-on design questions, not reasons to avoid the portable envelope model.

---

## 22. Design laws

> **The Vigil is generic human judgment over declared graph choices, not a built-in approval workflow.**

> **Every client receives the same interaction problem. Rendering may differ; semantics may not.**

> **If evidence influences the decision, bind it into the gate. Do not fetch it ambiently.**

> **Outcome descriptions may be rich. Outcome authority remains exactly the declared continuation.**

> **Human response is data plus a declared control selection. It is not an implicit authority mutation.**

> **Displaying untrusted rich content never grants that content host-application authority.**

> **The interface may be theatrical. The decision record must be exact.**
