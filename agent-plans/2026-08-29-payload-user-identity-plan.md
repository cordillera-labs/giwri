# Plan: payload user identity — non-root by default, root by declaration

**Date:** 2026-08-29
**Status:** Not Started
**Scope:** Give the sandboxed payload an authored user identity on the named Runtime definition, a closed three-tier vocabulary: `user = "unprivileged"` (the default — a fixed, host-independent non-root inner identity, gaining no namespace capabilities at exec, grantable under any invoker including root), `user = "invoker"` (the invoking uid mirrored to itself — host-identity parity with the bootstrap realization), or `user = "root"` (today's behavior — in-namespace uid 0, holding the namespace's capabilities). The declaration is ambient authority and therefore lives exclusively on the Runtime, joins the Runtime-definition identity, and does not widen external-effect authority.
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
user = "root"          # closed set: "unprivileged" | "invoker" | "root"; omitted -> "unprivileged"
```

- **Home:** the Runtime definition, exclusively. Payload identity is ambient authority in exactly the sense the capabilities-on-Runtime law froze: a reader answers "what may this process do?" from one named definition, and a Summon selecting less authority selects a smaller Runtime. It is not a per-attempt concern the way `timeout` is.
- **Vocabulary:** the closed set `"unprivileged"` / `"invoker"` / `"root"`, named by the *authority tier* rather than by a mapping. `"unprivileged"` is a fixed non-root inner identity the engine chooses — one constant inner uid/gid (the implementation names the constant once; `1000` is the working choice), identical on every host, whose `exec` clears namespace capabilities. `"invoker"` mirrors the invoking uid/gid to themselves — the payload's `geteuid()` is the operator's own uid, matching exactly what the bootstrap realization runs as, for workflows that need host-identity parity across realizations. `"root"` is today's in-namespace uid 0. Unknown values are located errors.
- **Why `"unprivileged"` is the default:** it is the least-authority tier *and* the most reproducible one — the payload's identity is a constant of the system rather than an accident of the host's account table — and it is the only non-root tier grantable under every invoker.
- **Schema:** backward-compatible authored addition → `giwri_schema` 0.2.3 → 0.2.4, one append-only `SCHEMA_TABLE` row moving only the Ritual domain, per the R4/R5/O1 precedent. **The default flips behavior deliberately:** an existing document that never authored `user` ran root before this change and runs unprivileged after it. That semantic movement rides the same schema bump that admits the key — the bump *is* the deliberate act — and the refusal of prior schema versions keeps the two regimes from ever being confused in one document.
- **Identity:** `user` is execution-relevant and non-secret → it joins `runtime_definition_record` and the deliberate exhaustive destructure in `runtime_definition_identity`. Two Runtimes differing only in `user` are two environment contracts; a resolution or realization obtained for one is never silently reused for the other.
- **Derivation non-impact:** `user` does not feed `ambiguous_retry`. In-namespace root confers no authority over the host network namespace (its owner is the init userns), so root-ness widens no external effect beyond what `network` already declares. State this in the doc reconciliation so it is a settled non-decision rather than an omission.

## 3. Realization semantics

- **Kernel sandbox:** the helper maps per the declaration — `"unprivileged"` writes `<constant> <invoker-uid> 1`, `"invoker"` writes `<invoker-uid> <invoker-uid> 1`, `"root"` writes `0 <invoker-uid> 1`. An unprivileged user namespace may map any *inner* uid so long as the single *outer* uid is its own, so all three are writable without host privilege. Setup (mounts, projections, `pivot_root`, Landlock, facility construction) is unchanged in every mode: the namespace-creating process holds the namespace capabilities regardless of its mapped uid.
- **Helper protocol:** one new `user` request line. Stays **v2** by the O3 rule: transport, header, and escaping are unchanged; a request that omits the line is byte-identical to what v2 sends today; an older helper handed the new line refuses loudly at `protocol-decode` before any namespace exists. The build-fingerprint note in `packaging-and-host-integration.md` gains the same reminder it gained for `runtime` lines.
- **Bootstrap realization:** the bootstrap cannot change identity at all — the payload is the invoking user, full stop — so each tier resolves by whether the invoker already satisfies it. `"invoker"` always runs: it *is* the invoker. `"unprivileged"` names an authority tier, not an exact uid, so a **non-root** invoker satisfies it truthfully (non-root, and the bootstrap grants no capabilities to clear) — the record keeps the authored tier while the realization's weakness is already recorded — but a **root** invoker does not, and is refused. `"root"` is always a refusal: running a root-declaring Runtime as an unprivileged invoker would make the recorded envelope a fiction, exactly the lie the Unsandboxed-refuses-projections precedent exists to prevent. Every refusal is a known non-launch surfacing through the existing pre-launch vocabulary, visible in the awaken diagnostic.
- **Recorded envelope:** the Waking's envelope summary states the effective user, so `why waking` can render it beside sandbox kind and network authority.
- **A root invoker:** when the invoking euid is 0, sandboxed `"invoker"` cannot be granted and is a **refusal**, not an equivalence. Its mapping would converge with `"root"` (`0 0 1`), the no-capabilities-at-exec guarantee inverts (a uid-0 exec re-gains the namespace capability set), and the in-namespace root would map back to *real* root — three separate ways the record `user = "invoker"` would be a fiction. The refusal's diagnostic names the honest exits, and the default makes the common CI-container case a non-event: `"unprivileged"` maps `<constant> 0 1` under a root invoker and delivers exactly what it promises — this totality is precisely why the third tier exists.

## 4. Implementation sequence

### U1 — authored surface and identity

- [ ] Write failing tests first: `user` parses on `[ritual.runtime.<name>]` with the closed three-tier set; unknown values are located errors; omission means `"unprivileged"`; the key is refused on a Summon (the capabilities-on-Summon precedent); prior-schema (`0.2.3`) documents are refused.
- [ ] Write failing identity tests: definitions differing only in `user` differ in identity, pairwise across all three tiers; authored `user = "unprivileged"` and omission are one contract (mirror the empty-vs-omitted `env` precedent — decide and pin whether the normalized record keeps an explicit restatement, following the `ambiguous_retry` authored-restatement precedent).
- [ ] Write failing schema-table/fixture tests for `0.2.4` with byte-identical unmoved domains.
- [ ] Implement the key, the bump, the identity inclusion (through the exhaustive destructure), and regenerate fixtures.
- [ ] Reconcile `docs/authored-surface-schema.md` (the key, the closed pair, the default, the Runtime-home rationale) and note the `ambiguous_retry` non-impact where the derivation is documented.
- [ ] Run the slice quality gate.

### U2 — helper protocol and mapping

- [ ] Write failing protocol round-trip tests: the `user` line encodes/decodes; a request without it is byte-identical to today's encoding; a malformed value is refused; the decode refusal for an unknown line is re-asserted as the compatibility story.
- [ ] Write failing spec-construction tests: the effective user travels from the Runtime definition into `SandboxSpec` and into the encoded request.
- [ ] Implement the spec member, the protocol line, the named inner-identity constant, and the helper's conditional `uid_map`/`gid_map` writes (`<constant> uid 1` / `uid uid 1` / `0 uid 1`), keeping the setup sequence otherwise identical.
- [ ] Extend `kernel_isolation.rs` (skip-convention): under `"unprivileged"` the payload observes `id -u` = the constant and cannot mount; under `"invoker"` it observes the invoking uid and cannot mount; under `"root"` it observes uid 0 and can mount a tmpfs in its own namespace. All assert scope reads/writes are unaffected.
- [ ] Run the slice quality gate.

### U3 — executor wiring, bootstrap refusal, and envelope

- [ ] Write failing tests: the executor threads the selected Runtime's `user` into the spec on the sandboxed path; the bootstrap path refuses `user = "root"` always and `user = "unprivileged"` under a root invoker, as known non-launches whose diagnostics name the declaration, and runs `"invoker"` (and non-root `"unprivileged"`) unchanged; a root-invoked sandboxed `"invoker"` is the same class of known non-launch (the euid-0 checks are unit-testable through the same seam that decides the mapping; live behavior asserted where a root test environment exists, skip-convention otherwise); the envelope summary and `why waking` render the effective user tier.
- [ ] Implement the wiring, the refusal, and the rendering.
- [ ] Re-pin Waking canonical fixtures if the envelope member moves body bytes; assert the UUIDv7 identity law alongside, per precedent.
- [ ] Run the slice quality gate.

### U4 — conformance, examples, and documentation

- [ ] Extend the least-authority conformance suite: an `"unprivileged"` payload inside a projected rootfs reports the constant uid and holds no effective capabilities (`/proc/self/status` CapEff zero); an `"invoker"` payload reports the invoking uid, likewise capability-free; a `"root"` payload reports uid 0. Skip-convention on restricted hosts.
- [ ] Update the shipped examples and the agent-loop recipe: the claude/codex Rituals drop `IS_SANDBOX=1` where `"invoker"` suffices, and the examples' READMEs state the default.
- [ ] Reconcile `docs/execution-sandbox-isolation.md` (mapping table, capability consequences at exec, protocol note), `docs/runtime-environment-and-secret-semantics.md` (§ authority envelope), and `docs/packaging-and-host-integration.md` (fingerprint reminder).
- [ ] Run the full validation gate: `scripts/architecture-check.sh` and `.test.sh`, `cargo fmt --all --check`, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`.

## 5. Non-goals

- No uid *ranges* or multi-user maps: single-entry maps only, so no `newuidmap`/subuid dependency and no setuid transitions inside the namespace. A workload needing several distinct uids is future work with its own design.
- No authored choice of the `"unprivileged"` inner uid: the constant is the engine's, named once, and an authored numeric uid would be a fourth tier with its own design questions.
- No per-Summon override: the capabilities-home law holds; a Summon selects a Runtime.
- No change to what the bootstrap *is*: it stays the invoking user, and only gains the refusal.
- No secret or network semantics change; `user` deliberately does not join the `ambiguous_retry` derivation.

## 6. Completion boundary

Complete when a Ritual authoring nothing runs its sandboxed payloads under the constant unprivileged identity with no namespace capabilities — on any invoker, root included — a Ritual declaring `user = "invoker"` mirrors the invoking identity, a Ritual declaring `user = "root"` runs as in-namespace root exactly as today, every ungrantable combination refuses truthfully, the effective user is recorded and inspectable, and the composite agent run works without `IS_SANDBOX=1`.
