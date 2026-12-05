# Plan: Nix package-list Runtime sources GIWRI owns

**Date:** 2026-12-04
**Status:** Complete
**Scope:** Add a Nix Runtime source GIWRI owns: a pinned nixpkgs commit plus a package list.
- GIWRI renders it into a plain (non-flake) expression under `.giwri/` and realizes it with `nix build --file`, so Nix's git semantics never reach it.
- The exact input is preserved in the CAS and named by the result, whether the result succeeded or failed.
- GIWRI records the nixpkgs content hash on first resolution.
- Nix refusals become bounded pieces the CLI composes into a rerunnable command.
- GIWRI states `--extra-experimental-features` itself.

**Consumes:** the M2.3 Nix provider (`hermetic_provider.rs`, `hermetic_store_resolution.rs`, `hermetic_store_tooling.rs`); `survey_provider_operations`; the `optional_member` decoding precedent (`scratch_poll_ms`, `persistence-schema-freeze-requirements.md`); the pre-1.0 schema policy (#178).
**Unblocks:** dogfooding with a Nix Runtime declared inline, in a git checkout with no flake.
**Does not implement:**
- project-declared environments (a flake or devShell in the captured project tree), a project store, or any schema bump (shelved: `agent-plans/shelved/2026-12-04-nix-project-declared-environments-and-project-store.md`); Ritual-carried local flakes are omitted (owner, 2026-12-04);
- `allow_unfree` (later, if needed);
- the supply-chain cooldown (§2.6);
- shipping Nix, OCI changes, multi-system builds, Nix GC;
- overlays or non-nixpkgs packages (the unchanged `nix = "<installable>"` escape hatch serves those);
- anything in the dogfood-prerequisites plan (`agent-plans/2026-12-04-dogfood-prerequisites.md`, on branch `plans/dogfood-prerequisites`, not on this base).

## 1. Law: reproduce, don't retain

> **A realization is cache. The durable thing is the exact input GIWRI handed Nix, recorded well enough to rebuild the realization from history alone.**

- **Retained with its result:** the rendered expression, which is evidence.
- **Discardable at any time:** store outputs, held roots, and `.giwri/runtime/nix-inputs/`.
- **Identity:**
  - Runtime-definition identity stays the normalized authored text (owner, 2026-12-04). Each result records the exact input it evaluated, so a package list behaves like a rolling tag whose every resolution states what it used.
  - Realization identity stays the output store path.
  - `REUSE_KEY_LAYOUT` does not move.

## 2. Decisions

### 2.1 Grammar (owner: nested)

```toml
[ritual.runtime.toolchain.source.nix]
nixpkgs  = "<40 lowercase hex>"   # a commit; a branch or short SHA is refused
packages = ["bashInteractive", "coreutils", "python3Packages.numpy"]
```

- **`packages`** is a non-empty set:
  - authored order is not identity, and the rendering sorts it, so order never reaches Nix;
  - a duplicate is a located error;
  - each entry is a `.`-separated attribute path of components matching `[A-Za-z_][A-Za-z0-9_'-]*`.
- **Bounds:** at most 256 entries and 128 characters each (O4).
- **Closed surface:** any other key is refused.
- **Schema:** the string form and every existing record are byte-identical. The addition is optional, so `giwri_schema` stays `0.6.0`.

### 2.2 Rendered expression, and what purity rests on

- **Form:** `fetchTarball { url = <fixed GitHub archive URL for rev>; sha256 = <pin>; }`, then `import` with explicit `config = { }` and `overlays = [ ]`, then `buildEnv { name = "giwri-runtime"; paths = map (p: lib.getAttrFromPath p pkgs) [ … ]; }`.
- **Determinism:** components are sorted and emitted only as string literals. A header carries a layout number.
- **Purity is not Nix's.** `nix build --file` evaluates impurely (`getEnv` and `currentSystem` work without `--impure`). Purity rests on two GIWRI guarantees together:
  - the **template**, which has no `getEnv`, no `<…>` lookup, and no path literal, and passes explicit `config`/`overlays` so `~/.config/nixpkgs` is never read;
  - the **tooling's cleared environment**, which passes only `HOME` and `NIX_SSL_CERT_FILE`.
- **Platform:** taken from `builtins.currentSystem`, which is the same Nix's `system` that the result already records.
- **Template changes cannot rewrite history,** because results name the preserved bytes (§2.4).

### 2.3 The nixpkgs pin: recorded on first use

1. **Lookup, on every `realize`.** Survey **authorized, successful** results of provider `nix` whose `nixpkgs-rev` fact matches, under any definition. Each recorded `nixpkgs-sha256` must pass the same 52-character base-32 check as fresh prefetch output, because merged-in history is untrusted input that is about to be rendered into code. A malformed pin is refused with `nix_source_pin_malformed`. There is no in-memory cache, and re-realization only happens on an executor-local miss.
2. **No pin.** After the `RuntimeResolution` is durable, run `nix-prefetch-url --unpack --name nixpkgs-<rev> --type sha256 <url>` *(revised 2026-12-05, owner ruling on PR #183 review: the revision-specific store name, shared with the rendered `fetchTarball`, so a recorded hash can only be satisfied by that revision's archive; Step 0 measured the default name `source`)*, taken from the located installation's directory. Accept one validated line and nothing else. Record `nixpkgs-rev`, `nixpkgs-sha256`, and `nixpkgs-sha256-origin = fetched`.
3. **One pin.** Use it without prefetching and record `origin = recorded`. If upstream content has changed, Nix's fixed-output check fails truthfully.
4. **Two or more pins** (only possible after merging independently pinned histories): refuse with `nix_source_pin_divergent`, never choosing by recency.
   - The refusal names each pin and the result that recorded it, for the first four pins; any more are counted in `divergent-pins-unstated` *(revised 2026-12-05, so the refusal stays bounded)*.
   - It states the recovery: change `nixpkgs` to another commit, or a future authored hash key (O1).
   - The revision stays refused until then. That is accepted, because the case needs GitHub to have served two trees for one commit.

- **Reproducing elsewhere:** a machine holding the merged history renders identical bytes and gives the same output path.
- **Without shared history:** pinning is trust-on-first-use.

### 2.4 Preserved provider input, on success and on failure

- **The field:** `RealizationFacts` **and** `ProviderRefusal` each gain an optional, provider-neutral `provider_input: ContentDigest`. It may be any digest domain: a file today; the shelved project-environment plan would record a captured flake subtree's tree digest.
- **Reclamation:** `record_references` returns it for both outcomes. Today it returns nothing for `RuntimeResolutionResult` (`record_references.rs`). When the digest names a tree, reclamation walks it.
- **Decoding:** read with `optional_member`, following the `scratch_poll_ms` precedent. A body without it decodes unchanged, so no record schema moves. Older builds refuse bodies that carry it; the decoder is closed, which is acceptable before 1.0.
- **Order inside `realize`:** render, preserve to the CAS, then **write the in-memory bytes** to `.giwri/runtime/nix-inputs/<digest>.nix` (temp file plus rename, rewritten on every realize), then hand that path to Nix. The evaluated bytes are therefore the preserved bytes, without trusting a cache entry. Preserve completes before Record.
- **Other providers:** OCI and bootstrap bodies are byte-identical.

**Reaching the CAS and the history.** `NixRuntimeProvider` holds no content store or registry today, and `select_provider(definition, cache_root, project_root)` is called once per Waking (`waking.rs`). The change:
- `select_provider` gains a `ProviderHistory<'_>` argument, built by the executor from the content store and registry it already holds.
- `ProviderHistory` has two narrow capabilities, and the bootstrap and OCI arms ignore it:
  - `preserve(bytes) -> ContentDigest`;
  - `recorded_facts(provider, fact, value)`, which yields facts from authorized successful results.

### 2.5 Command surface and refusals

- **Realize:** `nix --extra-experimental-features nix-command build --out-link <held root> --print-out-paths --option sandbox true --file <nix-inputs path>`.
- **Installable form:** unchanged except that it also states `--extra-experimental-features 'nix-command flakes'`.
- **Provenance calls:** gain the `nix-command` flag.
- **Restated §4.1 law:** no authored text reaches an option position. `--file` names only a file GIWRI wrote from a preserved object. `--expr`, `--impure`, and substituter overrides stay unspellable.
- **Refusal pieces.** A Nix refusal states three facts:
  - `status`;
  - `invocation`: GIWRI's options, with the held root rendered as `--no-link`;
  - `installable`: the project-relative `nix-inputs` path, or the authored string, which the grammar bounds at 256.

  Each fits `PROVIDER_TEXT_LIMIT` by construction. `nix_tooling_unavailable` keeps its existing detail unchanged; its probe paths come from `HOME`/`GIWRI_NIX` and are not bounded by construction, so they are out of scope.
- **Rerun command:** the CLI re-materializes the refusal's `provider_input` from the CAS, then shows `cd <project root> && nix …`, composed from GIWRI's own typed options (never the recorded text) and offered only when the recorded provider and pieces match what GIWRI states. It uses the operator's `PATH` `nix` and environment, so it is not GIWRI's exact invocation *(revised 2026-12-05, PR #183 review)*.
- **Credential law:** unchanged. The transport discards stderr (`Stdio::null`), and that now includes the prefetch tool.

### 2.6 Supply-chain cooldown (recorded, not designed)

**Risk:** moving a pin to a very fresh nixpkgs commit can pull in a compromised package. A cooldown would refuse or warn on commits younger than N days, like the repository's pnpm minimum-release-age policy.

**Out of scope here.** It can attach later without changing anything this plan records, in either of two places:
- a `giwri check` warning computed from the commit date;
- a pin-selection helper that proposes the newest commit older than N days.

### 2.7 Composition

- **Dogfood prerequisites:** listing `cacert` puts `etc/ssl/certs/ca-bundle.crt` in the `buildEnv` output, so the CA-default rule in the dogfood-prerequisites plan fires with no list-specific branch.
- **Architecture scan:** the new rendering module joins the Nix-exempt allowlist. Generic code learns only `provider_input` and `ProviderHistory`.

## 3. Risks

- **Pin trust:** without shared history, a pin is only as strong as GitHub serving one tree per commit (O1).
- **`nix-command` still required:** the new `nix` CLI needs it, and GIWRI now supplies the flag rather than relying on `nix.conf`.
- **Survey cost:** one survey per `realize` is O(recorded results). That is the same survey reclamation already runs, within present-scale choices.

## 4. Documents to amend

| Document | Change |
| --- | --- |
| `runtime-environment-and-secret-semantics.md` §3/§3.1 | the law; the package-set re-resolution case |
| same, §4.1 | command surface, the restated `--file` law, GIWRI-stated features, pin, provider input; purity rests on template plus cleared environment; refusal pieces replace "renders the exact command" |
| same, §9 and §14 | provider input as distinct from definition and realization identity |
| `authored-surface-schema.md` §Runtimes | the `source.nix` table form |
| `execution-identity-and-environment.md` | the Runtime-definition paragraph (around lines 73–83) |
| `retention-residency-and-archive-semantics.md` §7.3 | provider inputs are retained evidence; `nix-inputs/` is cache |
| `payload-release-and-cremation-semantics.md` §7.1 | a provider input is neither payload nor cache |
| `technical-spec.md`, `roadmap.md` | one line each |
| `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md` | dated note that the "V1 source restriction" and the four-command surface are superseded |

## 5. Owner decisions (2026-12-04)

The owner authorized slice A for execution on 2026-12-04.

- **O1:** no authored `nixpkgs_sha256` key now. It is the later recovery path for a divergent pin.
- **O2:** the nixpkgs source is fixed to the GitHub archive URL, with no mirror setting.
- **O3:** GIWRI states `--extra-experimental-features` itself.
- **O4:** bounds of 256 entries and 128 characters each.
- **O5:** deferred. Slice A does not refuse or change the `./…` relative installable. The owner reframed the shared-versus-project environment question as Ritual composition: a shared Ritual with slots that project-specific sub-Rituals fill, embedded statically at invocation. A project-owned sub-Ritual's `./` reference is unambiguous, so the form's fate belongs to that design note, not to this plan.

## 6. Checklist

### Step 0 — Pre-implementation measurements (Nix host; no code)

Each check runs with an **empty temporary `HOME`** passed through the tooling's stated-environment seam (`NixEnvironment::passing`), so the account's `nix.conf` enables nothing.
- [x] 0.1 `nix --extra-experimental-features nix-command build --file <§2.2 expression>` realizes a `buildEnv` with `bin/`. The same build without the flag fails.
  - *Measured 2026-12-04, Nix 2.35.4, empty `HOME`, env cleared to `HOME` + `NIX_SSL_CERT_FILE`:* without the flag, `error: experimental Nix feature 'nix-command' is disabled`, exit 1. With it, `bashInteractive` + `coreutils` at nixpkgs `478c8314…` realized `/nix/store/iwzf5gqalj1w32141fxg37gdv5j6avkq-giwri-runtime` with `bin/bash`, `bin/cat`, … in 4.7 s.
- [x] 0.2 `nix-prefetch-url --unpack --name source --type sha256 <url>` prints the `sha256` that `fetchTarball` accepts, and the following build does not download the tarball again.
  - *Measured:* stdout was exactly one line, `0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6` (52 base-32 characters); `path is '/nix/store/zf7wvq…-source'` went to stderr. The prefetch itself downloads every time (54 s here). That `source` path is the one the spike flake's input had already registered, so the pin agrees with Nix's own narHash. The following build registered only the `.drv` and the output (store DB), and its stderr carried no download line.
- [x] 0.3 Inside a git checkout, `--file` on a path under `.giwri/` consults no git: no warning, and no repository copy in the store.
  - *Measured:* in a fresh `git init` checkout, both with `.giwri/` ignored and with it untracked, stderr was only `this derivation will be built` / `building …`; the store DB gained only the `.drv` and the output. A misspelled package fails evaluation with `cannot find attribute 'coreutilz'`, exit 1.

### Step 1 — Tests first (red, except where marked as a regression guard)

- [x] 1.1 Grammar:
  - The table form parses, and its inline and standalone spellings normalize alike. A record fixture is pinned.
  - These are located refusals: a non-40-hex revision, an empty list, a duplicate, a bad component (`"`, `$`, `\`, a space, a leading digit, `a..b`), exceeded bounds, an unknown key (including `allow_unfree`).
- [x] 1.2 Regression guards (green on day one):
  - order is not identity;
  - existing record fixtures are byte-identical;
  - `giwri_schema` stays `0.6.0`;
  - `REUSE_KEY_LAYOUT` stays `5`;
  - the architecture scan is clean.
- [x] 1.3 Rendering:
  - The bytes are pinned, and equal definitions render alike.
  - A property test shows no `"`, `\` or `${` reaches code position.
  - The template contains no `getEnv`, no `<…>` lookup, and no path literal.
- [x] 1.4 Pin, with scripted tooling and history:
  - With no pin, prefetch runs only after authority, uses the frozen argv, and records `fetched`.
  - A pin recorded under another definition is reused and records `recorded`.
  - Pins from unauthorized or failed results, or from another provider, are ignored.
  - A malformed recorded pin refuses with `nix_source_pin_malformed`.
  - Divergent pins refuse with `nix_source_pin_divergent`, naming both pins and results, and no build runs.
  - A prefetch failure refuses with `nix_source_unfetchable`.
  - Malformed prefetch output is refused rather than parsed.
- [x] 1.5 Command and input:
  - The package-set argv is frozen, with no `--`, `--impure` or `--expr`. The installable form and provenance calls gain only the flag.
  - A success **and** a Nix refusal each carry `provider_input`, and the CAS bytes equal what Nix was given.
  - A stale `nix-inputs` file is overwritten before evaluation.
  - CAS reclamation keeps both inputs.
  - OCI and bootstrap fixtures are unchanged.
  - A body without the member decodes unchanged.
- [x] 1.6 Refusals:
  - Every refusal piece with worst-case input stays within `PROVIDER_TEXT_LIMIT` with no truncation and no held-root path.
  - With the `nix-inputs` file deleted, the CLI rerun re-materializes it, and the rerun run against a scripted `nix` equals GIWRI's invocation minus the root.
  - *Regression guard:* a credential the prefetch tool echoes on stderr reaches no record.
- [x] 1.7 Real Nix, with an empty temporary `HOME` (`hermetic_store_conformance`): *(landed as the `#[ignore]`d CLI integration test `crates/giwri-cli/tests/real_nix_package_set.rs`, because the gate host has no Nix and the coverage gate admits no branch only a real Nix exercises; the sandboxed-`bash` law is measured there and by 5.2)*
  - In a git checkout with no flake, a package set realizes and its closure holds no repository copy.
  - A fresh process records `recorded` with the same output path.
  - A sandboxed Waking runs `bash` from the closure.

### Step 2 — Grammar (green 1.1–1.2)

- [x] 2.1 `NixRuntimeSource` becomes two-armed (installable | package set), with §2.1 validation. `runtime_source_record` emits a sorted list and leaves the string arm untouched.

### Step 3 — Provider (green 1.3–1.5, 1.7)

- [x] 3.1 Rendering module, added to the scan allowlist.
- [x] 3.2 `NixTool::NixPrefetchUrl` and the shared base-32 validator, used for fresh and recorded pins alike.
- [x] 3.3 `ProviderHistory` and the widened `select_provider`. The executor builds it at `waking.rs`. Pin survey and divergence handling per §2.3.
- [x] 3.4 `provider_input` on `RealizationFacts` and `ProviderRefusal`: encode, `optional_member` decode, and `record_references` (which walks trees).
- [x] 3.5 Render, preserve, write, then build. The feature flag on every `nix` call. New codes registered in the CLI error-code table.

### Step 4 — Refusals and docs (green 1.6)

- [x] 4.1 Refusal pieces, plus the CLI re-materialization and rerun rendering.
- [x] 4.2 The §4 amendments and the N0 supersession note.
- [x] 4.3 `DEFERRED.md` entries:
  - the supply-chain cooldown (§2.6: the risk, the two attachment points, and this plan);
  - divergent-pin recovery through an authored hash key (O1).

### Step 5 — Validation

- [x] 5.1 Run `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (setsid-detached), then `scripts/dylint.sh` and `scripts/portable-check.sh`, and fix every failure.
- [x] 5.2 End-to-end probe on the Nix host, with an empty temporary `HOME` for the Nix child: *(2026-12-04, packaged helper, rev `478c8314…`: first run 60 s, `fetched`; second `recorded`, same output `/nix/store/dnrm3bay…-giwri-runtime`, 32-path closure with no checkout copy; committed checkout, no dirty-tree warning; `coreutilz` → `nix_installable_unrealized`, and the `why` rerun — run after deleting `nix-inputs/` — reproduced `cannot find attribute 'coreutilz'`. TLS: the dogfood-prerequisites CA default has not landed, and `curl https://…` fails with `unable to get local issuer certificate`, as expected without it; plain-HTTP egress under `network` succeeds)*
  - **Setup:** a fresh `git init` checkout with a committed `giwri.toml` and Ritual and no flake, using `source.nix = { nixpkgs = <rev>, packages = ["bashInteractive","coreutils","cacert","curl"] }` with `network`.
  - **Expect:** a sandboxed `giwri awaken` succeeds and records `fetched`. A rerun records `recorded` with the same output path. There is no dirty-tree warning and no repository copy in the closure.
  - **Misspelled package:** it yields `nix_installable_unrealized`, whose rendered rerun, run from the project root with `nix` on `PATH`, shows Nix's own error for it.
  - **TLS:** if the dogfood-prerequisites plan has landed, `curl https://…` validates TLS with no authored `env`.
- [x] 5.3 Record the revision, set **Status: Complete**, and run `cargo clean`. *(gate passed at `3fe50aa5`: portable-check, dylint and `scripts/check.sh` with `GIWRI_REQUIRE_SANDBOX=1`; coverage 100% functions, lcov lines clean, regions 99.09%)*
