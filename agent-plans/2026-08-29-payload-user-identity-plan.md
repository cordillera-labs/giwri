# Plan: payload user identity — non-root by default, root by declaration

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Give the sandboxed payload an authored user identity on the named Runtime definition: `user = "invoker"` (the default — the payload runs as the invoking uid mapped to itself, gaining no namespace capabilities at exec) or `user = "root"` (today's behavior — the invoking uid mapped to in-namespace uid 0, holding the namespace's capabilities). The declaration is ambient authority and therefore lives exclusively on the Runtime, joins the Runtime-definition identity, does not widen external-effect authority, and cannot be granted by the bootstrap realization.
**Consumes:** the landed M2.1/M2.2 Runtime surface (`giwri_schema = "0.2.3"`, capabilities-on-Runtime law, `EffectiveRuntime` identity with the exhaustive-destructure gate), the v2 helper protocol and its unknown-line refusal property, the kernel conformance suites, and the finding recorded in the composite agent run: the helper maps `0 <uid> 1` unconditionally, so every payload is in-namespace root, tools' "am I root?" checks fire (Claude Code refuses `--dangerously-skip-permissions` without `IS_SANDBOX=1`), and a root payload re-gains full namespace capabilities at exec.
**Unblocks:** agent payloads that pass tool root-checks naturally; least-authority payloads that hold no namespace capabilities; future image/rootfs-assembly workflows that need true uid-0 semantics by declaration rather than by accident.
**Does not implement:** multi-uid maps (`newuidmap`/subuid ranges), setuid transitions between mapped users, per-Summon user overrides, any change to the unsandboxed bootstrap's actual identity (it is the invoker and stays the invoker), or Claude-/codex-specific accommodations beyond what the mapping itself makes unnecessary.

## 1. Why

The helper writes `uid_map = "0 <invoking-uid> 1"` for every sandbox, so every payload is uid 0 inside its user namespace. That was never a declared authority — it is an implementation convenience of the setup phase (mounts, `pivot_root`) leaking into the payload's world. Three costs, all observed live in the composite agent run:

1. a root payload's `exec` re-gains the full capability set over its namespaces, which nothing declared;
2. tools with "refuse as root" safety checks (Claude Code's `--dangerously-skip-permissions`) fire inside the sandbox, requiring out-of-band overrides (`IS_SANDBOX=1`);
3. files the payload creates in its scopes are owned by in-namespace root, which harvests as the invoking uid but reads as uid 0 inside — surprising to multi-step payloads.

Meanwhile in-namespace root is genuinely the product for a real workload family — rootfs/image assembly (arbitrary chown, ownership-faithful archives, mknod), in-sandbox mounts, privileged ports on an owned netns — so it must remain available **by declaration**.

## 2. The authored surface

```toml
[ritual.runtime.imagebuilder]
user = "root"          # closed pair: "invoker" | "root"; omitted -> "invoker"
```

- **Home:** the Runtime definition, exclusively. Payload identity is ambient authority in exactly the sense the capabilities-on-Runtime law froze: a reader answers "what may this process do?" from one named definition, and a Summon selecting less authority selects a smaller Runtime. It is not a per-attempt concern the way `timeout` is.
- **Vocabulary:** the closed pair `"invoker"` / `"root"`. `"invoker"` means the invoking uid/gid mapped to themselves (`uid uid 1`); the payload's `geteuid()` is the operator's own uid and its `exec` clears namespace capabilities. `"root"` means today's `0 uid 1` mapping. Unknown values are located errors.
- **Schema:** backward-compatible authored addition → `giwri_schema` 0.2.3 → 0.2.4, one append-only `SCHEMA_TABLE` row moving only the Ritual domain, per the R4/R5/O1 precedent. **The default flips behavior deliberately:** an existing document that never authored `user` ran root before this change and runs invoker after it. That semantic movement rides the same schema bump that admits the key — the bump *is* the deliberate act — and the refusal of prior schema versions keeps the two regimes from ever being confused in one document.
- **Identity:** `user` is execution-relevant and non-secret → it joins `runtime_definition_record` and the deliberate exhaustive destructure in `runtime_definition_identity`. Two Runtimes differing only in `user` are two environment contracts; a resolution or realization obtained for one is never silently reused for the other.
- **Derivation non-impact:** `user` does not feed `ambiguous_retry`. In-namespace root confers no authority over the host network namespace (its owner is the init userns), so root-ness widens no external effect beyond what `network` already declares. State this in the doc reconciliation so it is a settled non-decision rather than an omission.

## 3. Realization semantics

- **Kernel sandbox:** the helper maps per the declaration. Setup (mounts, projections, `pivot_root`, Landlock, facility construction) is unchanged in either mode: the namespace-creating process holds the namespace capabilities regardless of its mapped uid, so `"invoker"` requires no privilege dance — only the different `uid_map`/`gid_map` contents, written at the same point in the sequence.
- **Helper protocol:** one new `user` request line. Stays **v2** by the O3 rule: transport, header, and escaping are unchanged; a request that omits the line is byte-identical to what v2 sends today; an older helper handed the new line refuses loudly at `protocol-decode` before any namespace exists. The build-fingerprint note in `packaging-and-host-integration.md` gains the same reminder it gained for `runtime` lines.
- **Bootstrap realization:** `user = "root"` is a **refusal**, not an approximation. The bootstrap cannot change identity at all — the payload is the invoking user, full stop — and running a root-declaring Runtime as the invoker would make the recorded envelope a fiction, exactly the lie the Unsandboxed-refuses-projections precedent exists to prevent. `user = "invoker"` (and omission) under bootstrap is truthful and runs. The refusal is a known non-launch surfacing through the existing pre-launch vocabulary, visible in the awaken diagnostic.
- **Recorded envelope:** the Waking's envelope summary states the effective user, so `why waking` can render it beside sandbox kind and network authority.
- **A root invoker:** when the invoking euid is 0, `"invoker"` cannot be granted and is a **refusal**, not an equivalence. The two mappings would converge (`0 0 1`), the no-capabilities-at-exec guarantee inverts (a uid-0 exec re-gains the namespace capability set), and the in-namespace root would map back to *real* root — three separate ways the record `user = "invoker"` would be a fiction. The refusal's diagnostic names the two honest exits: declare `user = "root"` (which a root invoker receives exactly as recorded), or invoke as an unprivileged user. This matters in practice because CI containers routinely run as uid 0. A future widening may let a root invoker deliver a genuinely unprivileged payload by mapping a fixed non-root inner uid (`1000 0 1`), but that changes `"invoker"` from "your identity, mirrored" into "an identity the engine chose" and deserves its own vocabulary decision; it is recorded here as future work, not smuggled in as a special case.

## 4. Implementation sequence

### U1 — authored surface and identity

- [ ] Write failing tests first: `user` parses on `[ritual.runtime.<name>]` with the closed pair; unknown values are located errors; omission means `"invoker"`; the key is refused on a Summon (the capabilities-on-Summon precedent); prior-schema (`0.2.3`) documents are refused.
- [ ] Write failing identity tests: definitions differing only in `user` differ in identity; authored `user = "invoker"` and omission are one contract (mirror the empty-vs-omitted `env` precedent — decide and pin whether the normalized record keeps an explicit restatement, following the `ambiguous_retry` authored-restatement precedent).
- [ ] Write failing schema-table/fixture tests for `0.2.4` with byte-identical unmoved domains.
- [ ] Implement the key, the bump, the identity inclusion (through the exhaustive destructure), and regenerate fixtures.
- [ ] Reconcile `docs/authored-surface-schema.md` (the key, the closed pair, the default, the Runtime-home rationale) and note the `ambiguous_retry` non-impact where the derivation is documented.
- [ ] Run the slice quality gate.

### U2 — helper protocol and mapping

- [ ] Write failing protocol round-trip tests: the `user` line encodes/decodes; a request without it is byte-identical to today's encoding; a malformed value is refused; the decode refusal for an unknown line is re-asserted as the compatibility story.
- [ ] Write failing spec-construction tests: the effective user travels from the Runtime definition into `SandboxSpec` and into the encoded request.
- [ ] Implement the spec member, the protocol line, and the helper's conditional `uid_map`/`gid_map` writes (`uid uid 1` / `0 uid 1`), keeping the setup sequence otherwise identical.
- [ ] Extend `kernel_isolation.rs` (skip-convention): under `"invoker"` the payload observes `id -u` = the invoking uid and cannot mount; under `"root"` it observes uid 0 and can mount a tmpfs in its own namespace. Both assert scope reads/writes are unaffected.
- [ ] Run the slice quality gate.

### U3 — executor wiring, bootstrap refusal, and envelope

- [ ] Write failing tests: the executor threads the selected Runtime's `user` into the spec on the sandboxed path; the bootstrap path refuses `user = "root"` as a known non-launch whose diagnostic names the declaration, and runs `"invoker"` unchanged; a root-invoked sandboxed `"invoker"` is the same class of known non-launch, its diagnostic naming both honest exits (the euid-0 check is unit-testable through the same seam that decides the mapping; the live behavior is asserted where a root test environment exists, skip-convention otherwise); the envelope summary and `why waking` render the effective user.
- [ ] Implement the wiring, the refusal, and the rendering.
- [ ] Re-pin Waking canonical fixtures if the envelope member moves body bytes; assert the UUIDv7 identity law alongside, per precedent.
- [ ] Run the slice quality gate.

### U4 — conformance, examples, and documentation

- [ ] Extend the least-authority conformance suite: an `"invoker"` payload inside a projected rootfs reports the invoking uid and holds no effective capabilities (`/proc/self/status` CapEff zero); a `"root"` payload reports uid 0. Skip-convention on restricted hosts.
- [ ] Update the shipped examples and the agent-loop recipe: the claude/codex Rituals drop `IS_SANDBOX=1` where `"invoker"` suffices, and the examples' READMEs state the default.
- [ ] Reconcile `docs/execution-sandbox-isolation.md` (mapping table, capability consequences at exec, protocol note), `docs/runtime-environment-and-secret-semantics.md` (§ authority envelope), and `docs/packaging-and-host-integration.md` (fingerprint reminder).
- [ ] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`.

## 5. Non-goals

- No uid *ranges* or multi-user maps: single-entry maps only, so no `newuidmap`/subuid dependency and no setuid transitions inside the namespace. A workload needing several distinct uids is future work with its own design.
- No engine-chosen unprivileged identity for a root invoker (the `1000 0 1` widening above): a root invoker declares `user = "root"` or invokes unprivileged.
- No per-Summon override: the capabilities-home law holds; a Summon selects a Runtime.
- No change to what the bootstrap *is*: it stays the invoking user, and only gains the refusal.
- No secret or network semantics change; `user` deliberately does not join the `ambiguous_retry` derivation.

## 6. Completion boundary

Complete when a Ritual authoring nothing runs its sandboxed payloads as the invoking user with no namespace capabilities, a Ritual declaring `user = "root"` runs them as in-namespace root exactly as today, the bootstrap refuses the root declaration truthfully, the effective user is recorded and inspectable, and the composite agent run works without `IS_SANDBOX=1`.
