# Plan: Nix package-list Runtime sources GIWRI owns

**Date:** 2026-12-04
**Status:** Not Started
**Scope:** Add a Nix Runtime source that GIWRI owns: a pinned nixpkgs commit plus a package list. GIWRI renders it into a plain (non-flake) expression under `.giwri/` and realizes that with `nix build --file`, so Nix's git semantics never reach it. The exact evaluated input is preserved in the CAS and named by the result. The nixpkgs content hash is recorded by GIWRI on first resolution. Nix refusals become bounded pieces from which the CLI composes a rerunnable command. GIWRI states `--extra-experimental-features` itself.
**Consumes:** the M2.3 Nix provider (`hermetic_provider.rs`, `hermetic_store_resolution.rs`, `hermetic_store_tooling.rs`); `materialization_cache`; `survey_provider_operations`; the pre-1.0 schema policy (#178).
**Unblocks:** dogfooding with a Nix Runtime declared inline in the Ritual, in a git checkout with no flake.
**Does not implement:** local-flake snapshots, a project-local store, or any schema bump (the follow-up plan `agent-plans/2026-12-04-nix-local-flake-snapshot-and-project-store.md`); a supply-chain cooldown (§2.6); shipping Nix; OCI changes; multi-system builds; overlays or non-nixpkgs packages in the list form (the `nix = "<installable>"` escape hatch serves those and is unchanged); Nix GC; anything in `agent-plans/2026-12-04-dogfood-prerequisites.md`.

## 1. Law: reproduce, don't retain

> **A realization is cache. The durable thing is the exact input GIWRI handed Nix, recorded well enough to rebuild the realization from history alone.**

- **Preserved, and retained with its result:** the rendered expression. It is evidence, not cache.
- **Discardable at any time:** store outputs, held roots, and materializations under `.giwri/runtime/nix-inputs/`.
- **Identity:** Runtime-definition identity stays the normalized authored text (owner, 2026-12-04). Each result records the exact input it evaluated. A package list therefore behaves like a rolling tag whose every resolution says what it used. Realization identity stays the output store path. `REUSE_KEY_LAYOUT` does not move.

## 2. Decisions

### 2.1 Grammar (owner Q1: nested)

```toml
[ritual.runtime.toolchain.source.nix]
nixpkgs  = "<40 lowercase hex>"      # a commit; a branch or short SHA is refused
packages = ["bashInteractive", "coreutils", "python3Packages.numpy"]
allow_unfree = true                  # optional; joins the record only when true
```

- **`packages`** is a non-empty set: order is not identity and a duplicate is a located error. Each entry is a `.`-separated attribute path whose components match `[A-Za-z_][A-Za-z0-9_'-]*`.
- **Bounds:** at most 256 entries and 128 characters per entry (open question O5).
- **Closed surface:** an unknown key is refused.
- **Schema:** the string form and every existing record are byte-identical. The addition is optional, so under #178 `giwri_schema` stays `0.6.0`.

### 2.2 Rendered expression

- **Form:** `fetchTarball { url = <fixed GitHub archive URL for rev>; sha256 = <pin>; }`, then `import` with explicit `config = { allowUnfree = …; }` and `overlays = [ ]`, then `buildEnv { name = "giwri-runtime"; paths = map (p: lib.getAttrFromPath p pkgs) [ … ]; }`.
- **Determinism:** packages are sorted, and every component is emitted as a string literal, never as code. The character set and the literal form are independent guards against injection.
- **Purity:** explicit `config` and `overlays` stop nixpkgs reading `~/.config/nixpkgs`, which matters because the child still receives `HOME`. The existing child-environment scrub removes `NIXPKGS_ALLOW_UNFREE` and `NIX_PATH`.
- **Template changes:** a header carries the layout number. Changing the template cannot rewrite history, because the preserved bytes (§2.4) are what a result names.

### 2.3 The nixpkgs pin: recorded on first use

1. **Lookup.** The provider surveys recorded successful Nix results whose `nixpkgs-rev` fact matches, under *any* definition, once per invocation. Pins obtained during the invocation are added in memory. Nothing mutable is kept on disk.
2. **No pin.** After the `RuntimeResolution` is durable, the provider runs `nix-prefetch-url --unpack --name source --type sha256 <url>`. The tool comes from the located installation's directory. It accepts one 52-character base-32 line and reads nothing else. It records `nixpkgs-sha256` and `nixpkgs-sha256-origin = fetched`.
3. **One pin.** It is used with no prefetch, and the result records `origin = recorded`. If upstream content has changed, Nix's fixed-output check fails the build truthfully.
4. **Two or more pins** (only possible after merging histories that pinned independently): refuse with `nix_source_pin_divergent` and never choose by recency.

- **Reproducing elsewhere:** a machine holding the merged history renders identical bytes and Nix verifies the download against the pin, giving the same output path.
- **Without shared history:** pinning is trust-on-first-use, and a conflict surfaces at merge.

### 2.4 Preserved provider input

- **New field:** `RealizationFacts` gains an optional, provider-neutral `provider_input: ContentDigest`.
- **Ordering:** inside `realize`, the Nix provider preserves the rendered bytes to the CAS, materializes them through `materialization_cache` at `.giwri/runtime/nix-inputs/<digest>.nix`, and only then hands that path to Nix. The evaluated bytes are the preserved bytes by construction, and Preserve completes before Record.
- **Retention:** `record_references` counts the member, so CAS reclamation keeps it for as long as its result is kept.
- **Other providers:** OCI and bootstrap bodies are byte-identical.

### 2.5 Command surface and refusals

- **Realize:** `nix --extra-experimental-features nix-command build --out-link <held root> --print-out-paths --option sandbox true --file <materialized>.nix`.
- **Installable form:** unchanged except that it also states `--extra-experimental-features 'nix-command flakes'`.
- **Provenance invocations:** gain the `nix-command` flag.
- **`--file`:** appears only with a path GIWRI wrote from a preserved object. `--expr`, `--impure` and substituter overrides remain unspellable, and no authored text reaches an option position.
- **Refusal pieces:** a Nix refusal states `status`, `invocation` and `installable`.
  - `invocation` lists GIWRI's options, with the held root rendered as `--no-link`.
  - `installable` is the project-relative input path, or the authored string, which is already bounded at 256.
  - The probe paths of `nix_tooling_unavailable` become one fact per probe.
  - Each piece fits `PROVIDER_TEXT_LIMIT` by construction for worst-case input.
- **Rerun command:** the CLI composes `cd <project root> && nix …` at display time.
- **Credential law:** unchanged. Nix's standard error is never read, and that now includes the prefetch tool.

### 2.6 Supply-chain cooldown (recorded, not designed)

**Risk:** moving a pin to a very fresh nixpkgs commit can pull in a compromised package. A cooldown would refuse or warn on a commit younger than N days, like the repository's pnpm minimum-release-age policy.

**Out of scope here.** It can attach later without changing anything slice A records, in either of two places:
- a `giwri check` warning computed from the commit date;
- a pin-selection helper that proposes the newest commit older than N days.

### 2.7 Composition

- **Dogfood prerequisites:** listing `cacert` puts `etc/ssl/certs/ca-bundle.crt` in the `buildEnv` output, so that plan's single realized-output rule fires. No list-specific branch is added.
- **Architecture scan:** the new rendering module joins the Nix-exempt allowlist. Generic code learns only `provider_input`.

## 3. Risks

- **Pin trust:** without shared history, a pin is only as strong as GitHub serving one tree per commit. An authored hash key would close this later as an additive change (O1).
- **`nix-command` still required:** the new `nix` CLI needs it even though flakes are no longer needed. GIWRI now supplies the flag rather than relying on `nix.conf`.
- **Pin-lookup cost:** O(recorded results) per invocation. That is the same survey reclamation already runs, within present-scale choices.
- **Optional field and the decoder:** if `RealizationFacts::decode` is closed, the optional member needs a record-schema step under `persistence-schema-freeze-requirements.md`. Item 0.4 settles this.

## 4. Documents to amend

| Document | Change |
| --- | --- |
| `docs/runtime-environment-and-secret-semantics.md` §3/§3.1 | the law; the package-set re-resolution case |
| same, §4.1 | command surface, the `--file` restatement, GIWRI-stated features, pin, provider input; refusal pieces replace "renders the exact command" |
| same, §9 and §14 | provider input as distinct from definition and realization identity |
| `docs/authored-surface-schema.md` §Runtimes | the `source.nix` table form and its validation |
| `docs/execution-identity-and-environment.md` | the Runtime-definition paragraph (around lines 73–83) |
| `docs/retention-residency-and-archive-semantics.md` §7.3 | provider inputs are retained evidence; `nix-inputs/` is cache; reconstruction comes from the recorded input where one exists |
| `docs/payload-release-and-cremation-semantics.md` §7.1 | a provider input is neither payload nor cache |
| `docs/technical-spec.md` and `docs/roadmap.md` | one line each |
| `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md` | a dated supersession note on the "V1 source restriction" and the four-command surface |

**Conflicts these amendments resolve:**
- §4.1's frozen four commands and "`--file` refused by absence";
- §4.1's "renders the exact command", which is truncated at 256 in practice;
- N0's "one locked flake installable";
- `hermetic_store_tooling.rs`'s reliance on the account `nix.conf` for feature enablement;
- §7.3's "reconstructible from its authored source".

## 5. Open questions (with recommendation)

- **O1:** add an optional authored `nixpkgs_sha256` key now? *No;* add it later if needed.
- **O2:** refuse divergent pins and defer a reconciliation verb? *Yes.*
- **O3:** fix the nixpkgs URL to the GitHub archive, with no mirror setting? *Yes;* forks use the escape hatch.
- **O4:** have GIWRI state `--extra-experimental-features`? *Yes.*
- **O5:** bounds of 256 packages and 128 characters per entry? *Yes.*

## 6. Checklist

### Step 0 — Measurements on the Nix host (no code)
- [ ] 0.1 Baseline on `main` in a fresh `git init` checkout:
  - an untracked flake is refused;
  - the repository is copied to the store;
  - the dirty-tree warning appears;
  - the refusal detail is truncated at 256.
- [ ] 0.2 Expression, realize and `buildEnv` checks:
  - Under `env -i HOME=$HOME`, `nix --extra-experimental-features nix-command build --file <§2.2 expression>` realizes a `buildEnv` with `bin/`, with no features enabled in `nix.conf`.
  - Two packages that ship one path fail with a collision, which confirms set semantics.
  - A planted `~/.config/nixpkgs/config.nix` is ignored.
- [ ] 0.3 `nix-prefetch-url --unpack --name source --type sha256 <url>` prints the `sha256` that `fetchTarball` accepts, and the following build does not download the tarball again.
- [ ] 0.4 Two checks:
  - In a git checkout, `--file` on a path under `.giwri/` consults no git: no warning, and no repository copy in the store.
  - Read `RealizationFacts::decode`, decide whether the optional member needs a record-schema step, and record the answer in §3.

### Step 1 — Tests first (red)
- [ ] 1.1 Grammar:
  - The table form parses, and its inline and standalone-table spellings normalize alike. A normalized-record fixture is pinned.
  - These are located refusals: a non-40-hex revision, an empty list, a duplicate, a bad component (`"`, `$`, `\`, a space, a leading digit, `a..b`), exceeded bounds, a non-boolean `allow_unfree`, an unknown key.
- [ ] 1.2 Invariants:
  - Order is not identity.
  - `allow_unfree = false` and omission are one identity.
  - Every existing normalized-record fixture is byte-identical.
  - `giwri_schema` stays `0.6.0`.
  - `REUSE_KEY_LAYOUT` stays `5`.
  - The architecture scan stays clean.
- [ ] 1.3 Rendering:
  - The bytes are pinned for a fixed definition and pin.
  - Equal definitions give equal bytes.
  - A property test shows no `"`, `\` or `${` reaches code position.
- [ ] 1.4 Pin, with scripted tooling:
  - With no pin, prefetch runs only after authority, uses the frozen argv, and records `fetched`.
  - A pin recorded under a different definition is reused and records `recorded`.
  - Pins are reused within one invocation.
  - Divergent pins refuse with `nix_source_pin_divergent`, and no build is run.
  - A prefetch failure refuses with `nix_source_unfetchable`.
  - Malformed prefetch output is refused rather than parsed.
- [ ] 1.5 Command and input:
  - The package-set argv is frozen, with no `--`, `--impure` or `--expr`.
  - The installable form and provenance calls gain only the feature flag.
  - The result carries `provider_input`, and the CAS bytes equal the materialized file.
  - A tampered materialization is restored from the CAS.
  - CAS reclamation does not offer the input.
  - OCI and bootstrap fixtures are unchanged.
- [ ] 1.6 Refusals:
  - Every Nix refusal code with worst-case input stays within `PROVIDER_TEXT_LIMIT`, with no truncation and no held-root path.
  - The CLI-rendered rerun, run against a scripted `nix`, equals GIWRI's invocation minus the root.
  - The credential conformance covers the prefetch tool: a credential echoed on stderr reaches no record.
- [ ] 1.7 Real Nix, in `hermetic_store_conformance`:
  - In a git checkout with no flake, a package set realizes and the closure holds no repository copy.
  - A fresh process records `recorded` with the same output path.
  - A sandboxed Waking runs `bash` from the closure.

### Step 2 — Grammar and identity (green 1.1–1.2)
- [ ] 2.1 `NixRuntimeSource` becomes two-armed (installable | package set), with the validation of §2.1.
- [ ] 2.2 `runtime_source_record`: a sorted list, with `allow_unfree` only when true. The string arm is untouched.

### Step 3 — Provider (green 1.3–1.5, 1.7)
- [ ] 3.1 Rendering module, added to the scan allowlist.
- [ ] 3.2 `NixTool::NixPrefetchUrl` and the line validation.
- [ ] 3.3 Recorded-pin projection supplied at provider construction, with divergence refusal.
- [ ] 3.4 `RealizationFacts.provider_input`: encode, decode and `record_references`. The provider preserves and materializes under `nix-inputs/`.
- [ ] 3.5 The feature flag on every `nix` call. New refusal codes are added to the CLI error-code table.

### Step 4 — Refusals and docs (green 1.6)
- [ ] 4.1 Refusal pieces, per-probe facts, and the CLI rerun rendering.
- [ ] 4.2 The §4 doc amendments and the N0 supersession note.
- [ ] 4.3 `DEFERRED.md` entries:
  - the supply-chain cooldown (§2.6: the risk, the two attachment points, and this plan as context);
  - divergent-pin reconciliation (O2).

### Step 5 — Validation
- [ ] 5.1 Run `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (setsid-detached), then `scripts/dylint.sh` and `scripts/portable-check.sh`, and fix every failure.
- [ ] 5.2 End-to-end probe on the Nix host:
  - **Setup:** a fresh `git init` checkout with a committed `giwri.toml` and Ritual and no flake, using `source.nix = { nixpkgs = <rev>, packages = ["bashInteractive","coreutils","cacert","curl"] }` with `network`, and no feature enablement in `nix.conf`.
  - **Expect:** a sandboxed `giwri awaken` succeeds and records `fetched`. A rerun records `recorded` with the same output path. There is no dirty-tree warning and no repository copy in the closure.
  - **Misspelled package:** it yields `nix_installable_unrealized`, and its rendered rerun reproduces the failure from the project root.
  - **TLS:** if the dogfood-prerequisites plan has landed, `curl https://…` validates TLS with no authored `env`.
- [ ] 5.3 Record the revision, set **Status: Complete**, and run `cargo clean`.
