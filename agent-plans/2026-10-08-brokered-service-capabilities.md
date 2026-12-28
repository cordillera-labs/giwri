# Brokered service capabilities for sandboxed Wakings

**Date:** 2026-10-08  
**Status:** Proposed — architecture/implementation plan, not an accepted change to normative semantics  
**Branch:** `plan/brokered-service-capabilities`  
**Scope:** Narrow, credentialless HTTP access to declared external API operations from isolated Wakings, initially model inference for ACP-compatible agents and Hellion. No per-Waking broker process, no ambient outbound network grant.

## Motivation and architectural fit

Agents need inference calls, but currently `network` is coarse ambient authority and Runtime secrets are injected into the payload. We want a Waking to use a configured model provider without access to the provider credential, DNS, upstream TLS/network connectivity, or arbitrary external URLs.

This is **not** an agent-specific execution category. GIWRI remains semantically opaque to Summon purpose: any command Waking selecting a Runtime with the relevant typed service authority may use it. The agent use case motivates the first adapter, but the mechanism is generic. Hellion remains a standalone ACP-capable agent, not a dependency of the GIWRI execution kernel.

Follow the current authoritative documents:
- `docs/technical-spec.md`: generic command graph, immutable evidence, effective Waking envelope and bounded work.
- `docs/effect-authority-semantics.md` §§3–7: effects are semantic authority, separate from filesystem bindings; explicitly anticipates sockets, brokered service channels, and adapter-specific delivery; service grant is external-effect authority.
- `docs/execution-sandbox-isolation.md`: private kernel-enforced execution view, network-denied namespace, isolated siblings, no engine-private state.
- `docs/runtime-environment-and-secret-semantics.md`: Runtime selection owns capabilities; engine-side secret resolution, authority before action; resolved secret values never enter records.
- `docs/effect-ambiguity-and-retry-semantics.md`: unknown post-launch outcomes with external effects default to `ambiguous_retry = unsafe`, no generic exactly-once claims.
- `docs/waking-resource-ceiling-semantics.md`: machine resource ceilings are generic; model tokens/credits are not generic resource dimensions.

The existing canonical Runtime capabilities and effect envelope are authoritative; do not resurrect `BindingKind::Effect`, add writable socket paths as `ScopeGrant`, or expose an unscoped generic string `effect` permission.

## Proposed behavior

A Runtime declares a *typed service capability* resolved to an operator-controlled service definition. Non-secret effective binding includes service identity, contract/adapter version, allowed operations, provider/model selection constraints, authentication *reference* (never the value), relevant request/response limits, and enforcement semantics. A Summon chooses a Runtime according to existing law; no per-Summon arbitrary privilege widening or narrowing.

The operator binding, not payload fields, determines upstream scheme/host/port, credential source, accepted HTTP routes/methods, redirect policy, and backend identity. A request cannot nominate an arbitrary host, alter an upstream URL, inject authority-bearing headers, or override service policy. Define an explicit distinction between service *operation contracts* and transport/HTTP syntax: an HTTP parser is not by itself an authorization policy. The first adapter permits selected model inference operations in provider-native formats (OpenAI Responses / Chat Completions, Anthropic Messages), including streaming, while preserving provider-specific tool/reasoning/continuation semantics. Do **not** force everything through a lossy OpenAI-compatible translation.

The Waking receives a conventional configurable model API base URL such as `http://127.0.0.1:<port>` and a non-secret dummy token where a client library requires one. It receives no real provider credential. A headless agent that permits a configurable endpoint can use its standard HTTP client; ACP controls the agent session **separately** and supplies no model transport standard. Agents with hardcoded provider endpoints/authentication are not automatically compatible. Hellion can optionally use HTTP over a Unix-domain socket using the same broker semantics.

## Proposed transport: one executor-resident async broker

Do not spawn one proxy process per Waking. The existing GIWRI executor hosts an asynchronous, bounded HTTP broker and shared upstream connection pools. For generic clients prefer isolated **TCP loopback HTTP** rather than assuming generic HTTP libraries support Unix-domain sockets.

Proposed Linux fast path (requires feasibility evidence before freeze):

1. Sandbox helper creates the Waking's isolated network namespace (which still has no route to external networks).
2. Inside that namespace it activates only loopback and binds a listener at a fixed internal address/port.
3. It conveys an open listening FD to the executor via a controlled Unix-domain channel (`SCM_RIGHTS`), without granting the payload an engine-private path or creating a per-Waking service.
4. The executor accepts and serves that listener with its existing async runtime, associating accepted requests with the **trusted Waking identity and resolved capabilities from listener registration**, not client-supplied IDs or headers.
5. The selected provider adapter validates an allowed operation, adds external credentials only outside the sandbox, issues outbound TLS on the executor side, and streams a bounded response back on the same channel.
6. Revoke listener/channel on Waking termination. Keep sibling Wakings' listener identities, state, budgets and connections isolated; internal port may be reused across different namespaces.

The listener/FD approach is a **hypothesis**, not an established property of GIWRI's current two-stage namespace helper. A Linux kernel spike must measure FD transfer across namespaces and helper stages, accepted socket behavior, `pivot_root`/Landlock interaction, cleanup, concurrent fixed-port listeners, and isolation. Alternative: expose an explicitly selected Unix socket within the private root for clients supporting it, or use an inherited connected FD with HTTP-over-UDS. If ordinary TCP loopback cannot be implemented without compromising existing isolation or necessitating per-worker processes, document the compatibility compromise; do not silently enable host network access.

**Important threat boundary:** user code within a Waking can invoke its allowed service. The broker must not rely on only Hellion calling it. A broker in the authoritative executor process is an untrusted-input parsing surface and must not have direct read/write authority to CAS/RecordRegistry through requests. Evaluate a separate in-process module with strict bounded parsing; benchmark/process isolation remains a future consideration, not an excuse to add per-Waking proxy processes.

## Explicit capability and adapter contracts

Freeze semantics **before** TOML spelling. The typed interface must answer the six requirements of `effect-authority-semantics.md` §4:
1. What external authority is granted (service identity, provider-bound operation set, parameters)?
2. How is the facility delivered to the Waking (listener/descriptor + nonsecret connection settings)?
3. Which effective non-secret fields are part of the Waking's envelope, comparison/reuse policy and history?
4. Which kernel/host mechanisms actually enforce endpoint and credential isolation?
5. Which bounded usage and failure facts can safely be retained?
6. Why does missing-outcome replay remain unsafe or become narrowly safe, if ever; and can this binding move to a different executor?

Additionally specify: adapter versioning and upgrade compatibility; maximum request and response bodies/streams, headers, request concurrency, connection lifetime and idle timeout; timeout/cancellation semantics; upstream streaming/backpressure; rate limit propagation; per-Waking versus host-wide budget arbitration; and redaction at diagnostic and storage boundaries.

No arbitrary CONNECT, arbitrary reverse proxy, redirects, WebSockets, raw TCP forwarding, user-controlled Host/proxy headers, open method/path pass-through, or cloud-instance metadata reachability. Path, query, and body validation must address alternate encodings, absolute-form URLs, JSON field extensions, token-bearing headers and upstream redirects. Where native API compatibility forces opaque fields, explicitly state what is allowed and how security-relevant keys are constrained; unknown fields are not a bypass of authorization policy.

The broker needs no credentials inside a Waking. Resolve secrets only after durable authority, minimize secret copies, do not record response authentication metadata or headers which can carry tokens, and avoid echoing secret-derived upstream diagnostics into durable stdout/stderr. Broker configuration and operator credential bindings cannot be authored by a workflow to request arbitrary host secrets.

## Lifecycle and history

- Provision only for an authorized Waking, after its durable Waking authority; fail before payload launch if the service definition, secret, adapter or listener cannot be provisioned. Preserve typed `NeverLaunched` versus post-launch failure; don't falsify a process failure.
- A service call is an external effect even when it looks like inference. Effective service grant participates in the Waking effect set and defaults ambiguous retries to **unsafe**.
- Keep `reuse = "exact"` incompatible with effect-capable authority under existing semantics. Neither a model response cache nor upstream idempotency is a license to override this without a separate accepted semantic change.
- Record service identity, contract version, non-secret effective policy and actual available usage observations with appropriate parent Waking linkage. Secret bytes and stable password/token hashes never become provenance. Exact cost enforcement is not guaranteed by approximate provider usage estimates.
- Distinguish request **accepted by broker**, **sent upstream**, **upstream outcome observed**, and **outcome delivered to Waking**. If the Waking disconnects after upstream acceptance, outcome may be externally ambiguous. Correlation IDs alone do not provide exactly-once semantics.
- On cancellation or Waking death: cease accepting calls; propagate abort upstream where supported; release all FDs and buffers, drain/close streams, and do not claim remote rollback.
- Remote executors would host equivalent local broker adapters and resolve appropriately scoped credentials: one host-local socket endpoint is not durable identity.

## Dependencies / milestones

### B0 — Contract reconciliation and architectural decision (documentation only)
- Confirm exact current Runtime capability syntax, Waking effect-envelope record shape, sandbox helper version, secret-resolution boundaries, and existing Waking startup paths.
- Specify the typed service-binding authority and process-visible contract in an amendment proposal to `effect-authority-semantics.md`, including the provision/failure path and effect ambiguity. Do not freeze an authored surface before this.
- Decide how trusted operator service registry/configuration is pinned (and whether an adapter/provider version becomes part of environment identity). Explicitly prohibit untrusted workflow-controlled credential refs/URLs.

### B1 — Kernel transport feasibility spike (no public schema)
- Real isolated namespace + fixed-port localhost listener; FD transfer via `SCM_RIGHTS` to an executor; HTTP round trip over accepted listener.
- Demonstrate no internet route, no credential presence in payload, no access to sibling listeners, unique Waking association, close/kill cleanup, working `pivot_root` and Landlock.
- Measure resident memory, FD counts, cold setup latency, throughput at 1/16/64/256 simultaneous clients. Compare HTTP/TCP loopback against direct HTTP-over-UDS and a proxy-process baseline.
- If this fails, select an alternative without weakening the sandbox. Document concrete mechanism behavior rather than assuming namespace tricks work.

### B2 — Minimal broker + service adapter
- Shared async HTTP implementation in executor, bounded connection/task queues and upstream pools, cancellation and backpressure.
- One exact allowed operation using provider-native request/response and streaming; broker-only credential injection.
- Mock upstream first; then permitted real-provider integration with explicit opt-in and no secrets in retained test evidence.
- Deny-by-construction invalid service, method, path, model, malformed header/JSON, redirect, destination forgery and oversized/slow requests.

### B3 — Runtime capability and trusted configuration
- Add named typed service authorization to Runtime selection through a versioned authored schema change where needed; distinguish operator-selected external service registry from workflow-authored references.
- Carry non-secret effective contract in Waking envelope and provenance; include effective differences in compatibility analysis.
- Integrate provisioning with sandbox helper without exposing host authority; provide compatible base URL through composed environment, with a collision-checking law.
- Keep default-deny network mode unchanged for a Waking with only brokered services.

### B4 — Agent interoperability + scale tests
- Exercise one-shot Hellion and at least one independent ACP-capable runtime whose model provider endpoint is configurable (e.g. Pi). ACP is the control protocol; model HTTP is independent.
- Verify streaming, provider-specific tool calls/continuation, grading-to-rework via new process, cancellations and crash recovery.
- Include fault injection at request validation, upstream send, response headers, midstream, broker termination and Waking termination.
- Measure total incremental process count **zero**, executor RSS delta, per-worker kernel FD/socket and buffer costs, and throughput with simultaneous agent-style requests. Track model network latency separately from overhead.

### B5 — Genericity proof
- Add a deliberately different, narrowly permitted authenticated API adapter (not a general proxy); verify shared transport, service policy, secrets, evidence and error semantics.
- Decide whether optional HTTP-over-UDS transport is worthwhile based on measurements; defer generalized extensibility until the second adapter demonstrates common semantics.

## Acceptance criteria

1. A Waking with **no ambient `network` capability** can stream an authorized model API call using ordinary configurable HTTP client software.
2. The payload never sees provider credentials or a directly routable external endpoint. Reject unauthorized destinations/operations; service access cannot be upgraded into arbitrary HTTP proxying.
3. No broker/proxy process is created per Waking; a shared executor broker handles at least 64 isolated concurrent Wakings, with a 256-client performance specimen.
4. Sibling namespace and service authority are isolated, independently of payload claims about identity. Killing any agent, broker stream, or Waking cannot leave a usable orphan listener.
5. All provider failures and canceled/ambiguous calls are classified without implying upstream rollback or exactly-once execution.
6. Effectful service grant preserves GIWRI's conservative ambiguity and exact-reuse rules; record includes only non-secret effective authority and verified observations.
7. Conformance tests run without live credentials; optional live tests do not persist sensitive request/response data.
8. Existing network-denied and secret-delivery behavior remains unchanged for unmodified Runtimes.

## Non-goals

No proprietary replacement for ACP; no requirement that every ACP agent support endpoint overrides; no TLS termination or provider auth inside payload; no sandbox-visible API key; no blanket HTTP proxy or arbitrary secret injection; no per-Waking daemon; no promise of complete model-budget enforcement or replay idempotency; no semantic treatment of all graph nodes as agents; no weakening of Runtime capability ownership or GIWRI's kernel-enforced isolation.

## Open decisions for B0/B1

- Is the listener created inside the nested payload-visible network namespace, and which existing helper phase may legally retain/pass its FD without violating sandbox helper trust separation?
- Does the client need one base URL per allowed provider/API, or one namespace-local origin with pinned routes per service? How are multiple capabilities provisioned without HTTP route confusion?
- How is a remote executor's trusted service configuration resolved and bound to the execution envelope without smuggling executor-local secrets into graph identity?
- How are provider model identifiers, streaming variants, adapter versions, optional headers, and quotas normalized for the effective execution contract?
- Which exact agent runtimes support base-URL overrides without direct-provider authentication or unavoidable auxiliary network connections?

**Implementation gate:** No production authority expansion before the B0 contract and B1 kernel evidence are reviewed. The plan is not itself a normative semantic change.
