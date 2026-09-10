# Plan: GIWRI desktop frontend scaffold (Svelte + Tauri substrate)

**Date:** 2026-09-10
**Status:** Complete
**Scope:** The repository acquires its first application outside `crates/`: `apps/giwri-desktop/`, a Svelte + TypeScript + Vite web frontend that runs in a browser during development, hosted on the desktop by a thin Tauri 2 Rust crate that reaches GIWRI through the workspace's Rust libraries. The Tauri crate is a satellite Cargo workspace (the `lints/giwri_lints` / `tools/complexity` pattern) with its own `deny.toml`, so the **root Cargo workspace gates remain isolated from the Tauri dependency graph**. The repository-wide gate intentionally grows to include the desktop application once its documented host dependencies are present. Node tooling moves from the ad-hoc root `npm` install to a pnpm workspace, folding the existing jscpd dependency in as `docs/engineering-rules.md` already instructs, and the node graph gets a supply-chain gate of its own. CI gains one `desktop` job: install, typecheck, lint, production web build, Tauri `cargo check` + clippy + fmt, and the node supply-chain gate. The existing `quality` job is migrated to the same pinned pnpm/Node setup because it still owns the duplication scan. The UI is the minimum that proves the substrate: an app shell, one trivial component, and one placeholder host boundary that a browser mock and the Tauri transport both satisfy.
**Consumes:** `package.json`, `package-lock.json`, `scripts/lib/duplication-scan.sh` (`giwri_jscpd_ensure`), `scripts/bootstrap-dev.sh`, `scripts/check.sh`, `.github/workflows/ci.yml`, `.gitignore`, `docs/engineering-rules.md` (the jscpd/npm exemption paragraph and the supply-chain section), `CONTRIBUTING.md`, `README.md` (document index), `crates/giwri-protocol` (`PROTOCOL_VERSION`, used only as a linkage witness by the disposable substrate probe).
**Unblocks:** every later GUI slice (Ritual rendering, inspectors, Vigil Gate surfaces, graph/field scene layers) lands on a substrate that already installs, typechecks, builds, and compile-checks in CI.
**Does not implement:** porting anything from `design/prototypes/`; Ritual or graph rendering; a component library or design tokens; a choice of SVG/Canvas/WebGPU technology or any graph library; GUI↔core protocol semantics or command vocabulary beyond one explicitly disposable probe; any change to GIWRI execution, storage, or history architecture; Tauri bundling, signing, icons, updater, or mobile targets; a root-workspace membership for the Tauri crate.

## Why

`docs/gui-visual-design.md` §10 fixes the frontend direction as a hybrid web renderer — DOM for text, controls, inspectors and accessibility; SVG/Canvas/WebGPU/WebGL for graph, field and effect surfaces — packaged locally for the desktop first and hostable later. Nothing in the tree yet builds a frontend at all; `design/prototypes/` holds single-file HTML experiments. Before any of that direction can be implemented, the repository needs a buildable place for it to go, and that place has to respect the same discipline the Rust side already has: pinned tooling, a supply-chain gate, a CI job that bites, and a README that states the exact commands.

The authority boundary the scaffold must leave open, and must not pre-empt:

- **Rust/GIWRI core owns canonical state and operations.** The Tauri host crate depends on workspace crates by path and calls their library functions. It never spawns `giwri` (the CLI is a sibling client of the same libraries, not the GUI's backend).
- **Svelte owns presentation and interaction state.**
- **Tauri transports structured requests, results, and events.** This plan establishes *where* that transport enters the frontend (one module with one mocked implementation and one Tauri implementation) and deliberately does not define what travels through it.

`docs/engineering-rules.md` ("Future ratchets", the jscpd paragraph) already decided what happens when real node tooling arrives: adopt pnpm and a workspace, fold jscpd into it, and give the grown graph a supply-chain gate analogous to `cargo deny` rather than extending the current exemption. This plan is that moment; it executes that paragraph rather than re-deciding it.

## Execution branch hygiene

This plan is stored on `feat/gui` for planning, but the branch now also contains later visual-prototype commits that do not belong in the frontend-scaffold implementation PR. The executor must **not** implement from the current `feat/gui` tip.

Create a clean implementation branch from the then-current `main`, then carry forward only this revised plan commit if the plan itself should appear in the implementation branch. Do not drag the later Moon/astronomical prototype commits into the scaffold PR. The GUI doctrine needed by this plan is already on `main`.

Suggested implementation branch:

```text
feat/desktop-frontend-scaffold
```

## Settled design choices

1. **Location and layout.**

   ```text
   apps/giwri-desktop/
     README.md                 exact local development commands
     package.json              the frontend package: scripts, pinned devDependencies
     index.html
     vite.config.ts
     svelte.config.js
     tsconfig.json
     eslint.config.js
     .prettierrc
     src/
       main.ts                 mounts App into #app
       App.svelte              root app shell
       lib/
         SubstrateProbe.svelte the one trivial component
         host/
           bridge.ts           HostBridge interface + selection (Tauri vs mock)
           mock.ts             browser-only placeholder implementation
           tauri.ts            Tauri transport implementation (invoke)
     src-tauri/
       Cargo.toml              satellite workspace, `[workspace]` at the bottom
       Cargo.lock
       deny.toml
       build.rs                tauri_build::build()
       tauri.conf.json
       capabilities/default.json
       src/main.rs             one-line delegation to giwri_desktop::run()
       src/lib.rs              run(), the probe function, its #[tauri::command] wrapper
   pnpm-workspace.yaml         at the repository root; packages: ["apps/*"]
   ```

   Root `package.json` keeps its name (`giwri-repository-tooling`), its role, and jscpd; it gains `"packageManager": "pnpm@12.3.4"` (the version installed on the dev host; pin what is verified) and repository-level convenience scripts that fan out to the app (`desktop:check`, `desktop:build`, `desktop:lint`). `package-lock.json` is deleted and `pnpm-lock.yaml` replaces it as the integrity boundary.

2. **The Tauri crate is a satellite workspace, not a root member.** Joining the root workspace would put ~700 Tauri-graph crates under `cargo clippy --workspace`, `cargo test --workspace`, `scripts/coverage.sh`'s 100% gate, `scripts/dylint.sh`, `scripts/portable-check.sh`, the root `cargo deny check`, and the `package-deb` job's `cargo build --release --workspace` — and would make every one of those jobs need webkit2gtk development libraries on the runner. The repository's rule for out-of-workspace members is already written (`docs/engineering-rules.md`, supply-chain section): the crate carries its own `deny.toml` mirroring the root policy with an allow-list narrowed to what its graph actually carries, and CI runs `cargo deny --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml check` beside the others. Add `apps/giwri-desktop/src-tauri` to the root `Cargo.toml` `exclude` list with a comment saying why, beside `lints/giwri_lints`.

   Because it cannot inherit `[workspace.lints]`, the crate declares them itself, identically: `unsafe_code = "forbid"`, `clippy::all` and `clippy::pedantic` denied. `edition = "2024"`, `rust-version = "1.89"`, `publish = false`, `license = "Apache-2.0"`, spelled out (no `.workspace = true`; there is no parent to inherit from).

   Workspace crates are path dependencies (`giwri-protocol = { path = "../../../crates/giwri-protocol" }`). Only `giwri-protocol` is needed for this slice; do not add `giwri-engine`/`giwri-store` until an operation needs them.

   The isolation claim here is deliberately narrow: the root **Cargo workspace commands** do not absorb Tauri. `scripts/check.sh` is a repository-wide gate and, by choice 9 below, intentionally grows a desktop leg once the host prerequisites are documented and provisioned.

3. **The placeholder boundary reports established facts and nothing else.** The Rust side exposes one plain function, `substrate_probe() -> SubstrateProbe`, whose fields are `machine_protocol_version: u32` (from `giwri_protocol::PROTOCOL_VERSION`), `host_crate_version: &'static str` (`env!("CARGO_PKG_VERSION")`), and `transport: &'static str` (`"tauri"`). The field is intentionally named **`machine_protocol_version`**, not `protocol_version`: this is a dependency/linkage witness proving that the satellite host can consume an established GIWRI workspace fact. It is **not** a declaration that the current CLI/machine protocol is the future GUI↔core host protocol.

   The `#[tauri::command]` wrapper around it is named `substrate_probe` and is documented in both `lib.rs` and `bridge.ts` as **a scaffold probe that a later protocol plan replaces; not a command-vocabulary decision.** The browser mock returns the same shape with `transport: "browser-mock"` and `machine_protocol_version: null`, so the frontend never fabricates a protocol version it did not receive.

   Host selection uses the public `isTauri()` API from `@tauri-apps/api/core`, in one place (`bridge.ts`). Do not probe private implementation globals such as `window.__TAURI_INTERNALS__`. No event subscription API is added; a one-line comment marks where events will enter.

   `SubstrateProbe.svelte` calls the bridge on mount and renders the three fields as text. `App.svelte` is a shell with a heading and that component. Styling is a few lines of plain CSS; it must not start a token system, and it must not use the rounded-card idiom `docs/gui-visual-design.md` §4.1 rejects (a plain unstyled block is the correct amount of design for this PR).

4. **Tauri starts least-privileged.** `capabilities/default.json` exists so the security boundary is explicit, but it does **not** grant `core:default`. That aggregate permission currently exposes the default app, event, image, menu, path, resources, tray, webview, and window APIs, none of which the substrate probe needs. Start with an empty/minimal permission set sufficient for the registered custom `substrate_probe` command and add named Tauri/core/plugin permissions only when a real frontend feature requires them.

   `tauri.conf.json` also starts with an explicit restrictive CSP appropriate to a local bundled application. Permit only the local app/IPC sources and the narrow localhost/WebSocket allowance needed for the Vite development server/HMR; do not admit arbitrary remote origins. If the exact Tauri development transport requires a different directive at implementation time, document and test that exception rather than setting `csp: null` or widening to a generic remote policy.

5. **Frontend tooling, all pinned exactly (TOOL-S3).** Versions verified available on the registry on 2026-09-10; re-verify at execution time and pin what installs:

   | package | version |
   | --- | --- |
   | svelte | 5.57.0 |
   | @sveltejs/vite-plugin-svelte | 7.3.0 |
   | vite | 8.2.2 |
   | typescript | 6.0.2 |
   | svelte-check | 4.7.6 |
   | eslint | 10.10.0 |
   | eslint-plugin-svelte | 3.23.0 |
   | typescript-eslint | 8.70.0 |
   | prettier | 3.9.6 |
   | prettier-plugin-svelte | 4.1.1 |
   | @tauri-apps/api | 2.11.1 |
   | @tauri-apps/cli | 2.11.4 |
   | jscpd (unchanged) | 5.1.1 |

   Rust: `tauri = "2.11"`, `tauri-build = "2.6"`, `serde` with `derive`, `serde_json`. No Tauri plugins.

   App `package.json` scripts: `dev` (vite), `build` (vite build), `preview`, `check` (`svelte-check --tsconfig ./tsconfig.json`), `lint` (eslint + prettier --check), `format`, `tauri` (`tauri`). `tauri.conf.json`: `build.devUrl = http://localhost:5173`, `build.frontendDist = ../dist`, `beforeDevCommand = pnpm dev`, `beforeBuildCommand = pnpm build`, `bundle.active = false`, identifier `com.cordillera-labs.giwri`, `app.withGlobalTauri = false`, explicit restrictive CSP as in choice 4. No Tauri plugins and no blanket `core:default` capability.

6. **jscpd moves to pnpm with a minimal touch.** `giwri_jscpd_ensure` currently reads the locked version out of `package-lock.json` and runs `npm ci --ignore-scripts`. It changes to: read the exact pin from root `package.json` `devDependencies.jscpd` (it is an exact version, not a range — assert that with a check that fails if the value is not `^[0-9]`), and install with `pnpm install --frozen-lockfile --ignore-scripts` from the repository root. The preflight names `pnpm` as the host requirement in place of `npm` (`bootstrap-dev.sh` too; suggest `corepack enable` or `npm install -g pnpm@12.3.4`). `scripts/duplication.test.sh` and `scripts/pre-commit.test.sh` are checked for any fixture that carries a `package-lock.json` and updated in the same change. This is the "small migration for a minor npm script" the owner anticipated.

   This migration also changes the existing `quality` CI job: it must provision the same pinned pnpm used by the desktop job before the duplication step. Do not rely on a self-hosted runner already having pnpm installed. Align the quality job's Node setup to Node 22 so both Node consumers use one supported runtime.

7. **Node supply-chain gate: `scripts/node-supply-chain.sh`.** The analogue of `cargo deny check` the engineering rules ask for, sized to what pnpm provides without a new dependency:

   - advisories: `pnpm audit --audit-level=high` over the whole workspace (fails the gate on high/critical);
   - licenses: `pnpm licenses list --json` piped to a short Python check against an explicit allow-list stated in the script (expected: MIT, Apache-2.0, ISC, BSD-2-Clause, BSD-3-Clause, 0BSD, CC0-1.0, Unlicense, Python-2.0 for `argparse`-style stragglers — record exactly what the installed graph carries, nothing wider, the way `tools/complexity/deny.toml` does);
   - package-manager/lock integrity: assert the exact `packageManager` pin and the presence of `pnpm-lock.yaml`. The actual dependency installation in local/CI gates is always `pnpm install --frozen-lockfile --ignore-scripts`, which is the lock-consistency check.

   Do **not** use `pnpm install --offline` as an integrity criterion. Offline success additionally depends on the state of the local pnpm store and would turn a cache miss into a false supply-chain failure.

   Runs in the `desktop` CI job and from `scripts/check.sh`. `docs/engineering-rules.md`'s jscpd paragraph is rewritten in the past tense: the exemption is closed, the gate is named, and the "revisit when the graph grows" sentence is replaced by this section's evidence.

8. **CI: one new `desktop` job, plus the required pnpm migration in `quality`.**

   `desktop`: `runs-on: [self-hosted, linux]`, `needs: classify`, guarded by `docs_only != 'true'` like `test` and `coverage`. Steps: checkout; Node 22 via `actions/setup-node@v4`; pnpm via `pnpm/action-setup@v4` reading the exact root `packageManager` pin; `pnpm install --frozen-lockfile --ignore-scripts`; `pnpm --filter giwri-desktop check`; `pnpm --filter giwri-desktop lint`; `pnpm --filter giwri-desktop build`; `bash scripts/node-supply-chain.sh`; rustup stable with rustfmt+clippy; a **host-library preflight** that runs `pkg-config --exists webkit2gtk-4.1 javascriptcoregtk-4.1 libsoup-3.0 gtk+-3.0` and fails with the exact `apt install` line if missing (`docs/engineering-rules.md`, "Silence is not success"); then `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and `cargo deny check`, each with `--manifest-path apps/giwri-desktop/src-tauri/Cargo.toml`. `CARGO_TARGET_DIR` is left at the crate's own default (`apps/giwri-desktop/src-tauri/target`) so it never collides with the root build tree.

   `quality`: its existing Node-for-jscpd setup moves to Node 22 and adds `pnpm/action-setup@v4` before the duplication witness/check. The duplication scan therefore continues to work after `giwri_jscpd_ensure` switches from npm to pnpm on a freshly registered runner. This is part of the migration, not optional desktop-only CI work.

   `scripts/ci-classify.sh` needs no change: `apps/**` is not a docs path, so any change there takes the full gate, and this plan touches `.github/workflows/ci.yml` and so is refused into the full gate itself.

   The desktop job installs nothing with `sudo`. A runner that lacks the webkit2gtk development packages fails the preflight legibly, and provisioning them is an owner action on zebes and phobos (see "Host requirements" below).

9. **Repository scripts deliberately make desktop part of the all-repository gate.** `scripts/check.sh` gains, after the existing steps, `bash ./scripts/desktop-check.sh` — a new script that runs the same sequence the desktop CI job does (install, check, lint, build, node supply-chain gate, then the Rust checks behind the same pkg-config preflight).

   This is intentional. The satellite Cargo workspace prevents Tauri from contaminating root `cargo ... --workspace`, root coverage, dylint, portable checks, packaging, and root `cargo deny`. It does **not** mean the desktop application is exempt from the repository's top-level quality gate. Once GIWRI has a first-class desktop app, `scripts/check.sh` should fail if that app cannot pass its own checks.

   Consequently `scripts/bootstrap-dev.sh` names Node 22, pnpm, and the webkit2gtk packages as host requirements and explains that `scripts/check.sh` now requires them. A host that intentionally works only on the root Rust workspace may still run the individual root Cargo/script gates directly; the canonical all-repository gate includes desktop.

   `.gitignore` gains `node_modules/` (any depth, replacing the root-only entry), `apps/giwri-desktop/dist/`, `apps/giwri-desktop/src-tauri/target/`, and `apps/giwri-desktop/src-tauri/gen/`.

10. **Documentation.** `apps/giwri-desktop/README.md` states the authority boundary (the four bullets from the request, verbatim in substance), the rendering architecture it leaves open (pointer to `docs/gui-visual-design.md` §10, no graph technology chosen), the least-privilege Tauri posture, the host requirements, and the exact commands:

   ```text
   pnpm install --frozen-lockfile --ignore-scripts     # from the repository root
   pnpm --filter giwri-desktop dev                     # browser at http://localhost:5173, host bridge mocked
   pnpm --filter giwri-desktop check                   # svelte-check
   pnpm --filter giwri-desktop lint
   pnpm --filter giwri-desktop build                   # production web build into apps/giwri-desktop/dist
   pnpm --filter giwri-desktop tauri dev               # desktop host; needs the webkit2gtk packages
   cargo check --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml
   bash scripts/desktop-check.sh                       # everything the desktop CI job runs
   bash scripts/check.sh                               # all-repository gate, including desktop
   ```

   `README.md`'s document index gains the app README; `CONTRIBUTING.md` names `scripts/desktop-check.sh` beside `scripts/check.sh`. `docs/engineering-rules.md` gets the edits named in choices 2, 6, 7, and 9. `DEFERRED.md` records dylint coverage of the desktop crate (the OS-boundary lints run `--workspace` and do not reach a satellite; the crate has no process or filesystem code today, so this is a known gap, not a violation).

## Host requirements (state up front)

The dev host (`sonic`) on 2026-09-10 has node 22.22.3, pnpm 12.3.4, cargo 1.98.0, cargo-deny 0.20.2, and — as of execution start — the webkit2gtk 2.52.6, gtk3 3.24.41, and libsoup3 3.4.4 development packages installed by the owner. `cargo check` of any Tauri crate on Linux runs webkit2gtk-sys's build script, which resolves those libraries through pkg-config, so a host without them needs:

```text
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev
```

The same packages are required on both self-hosted runners (zebes, phobos) before the `desktop` job can go green. Until then the job fails at its preflight with that line, which is the intended behavior, and the plan's "Rust/Tauri compile check" verification item stays unchecked rather than being faked (a `--target x86_64-pc-windows-msvc` check would compile without the libraries but proves a different platform; do not substitute it).

Disk: a Tauri check tree is roughly 1–2 GiB. The volume had 13 GiB free at planning time with other agents active; preflight `df` before the first `cargo check` and do not run it alongside a root coverage build.

## Non-goals (restated as boundaries the executor must not cross)

- No files under `design/prototypes/` are read into the app.
- No Svelte component beyond `App.svelte` and `SubstrateProbe.svelte`; no stores, no routing, no CSS token system.
- No Tauri command other than `substrate_probe`; no event emission; no plugins; no bundling config beyond `active: false`.
- No broad Tauri core permission bundle; add no capability that the substrate probe does not require.
- No new type or module in `giwri-protocol` or any other workspace crate. The desktop crate consumes; it does not extend.
- `machine_protocol_version` is a linkage witness only; it does not define the GUI host protocol.
- No root-workspace membership, no change to `scripts/coverage.sh`, `scripts/dylint.sh`, `scripts/portable-check.sh`, `scripts/rules-check.sh`, or the root `deny.toml`.
- No graph library, no WebGPU/WebGL/Canvas code.

## Implementation checklist

### 1. Tests first (red)

- [x] `apps/giwri-desktop/src-tauri/src/lib.rs`: unit tests for `substrate_probe()` — `machine_protocol_version == giwri_protocol::PROTOCOL_VERSION`; `host_crate_version == env!("CARGO_PKG_VERSION")`; `transport == "tauri"`; the struct serializes with exactly those three field names (a `serde_json::to_value` assertion, so a rename on one side is caught before the frontend sees it).
- [x] `apps/giwri-desktop/src/lib/host/bridge.contract.ts` (named `.contract.ts` after review finding DFE-M1, so no test-file glob claims it; originally `bridge.test.ts`) (vitest is *not* added; write it as a `svelte-check`-typed assertion module instead — a `satisfies HostBridge` check on both implementations and a compile-time exhaustiveness check on the `transport` union). Include a typed witness around the public `isTauri()`-based selection path; do not inspect private Tauri globals.
- [x] `scripts/duplication.test.sh`: a witness that `giwri_jscpd_ensure` reads the pin from root `package.json` and refuses a non-exact value; a witness that it invokes `pnpm install --frozen-lockfile --ignore-scripts` (by shadowing `pnpm` on PATH in the fixture, the way the harness already shadows tools).
- [x] `scripts/node-supply-chain.test.sh`: a fixture graph with a disallowed license fails; the real root graph passes; a missing/mismatched package-manager pin or lockfile is refused. Do not require a warm offline pnpm store.
- [x] `scripts/desktop-check.test.sh`: with `pkg-config` shadowed to report the libraries missing, the script exits non-zero and its stderr contains the `apt install` line; witness registration in `scripts/lib/pre-commit-witnesses.sh` so `pre-commit.sh --all` runs it.

### 2. pnpm workspace and jscpd migration

- [x] Add `pnpm-workspace.yaml`; add `packageManager` and the fan-out scripts to root `package.json`; delete `package-lock.json`; generate `pnpm-lock.yaml` with `pnpm install --ignore-scripts`.
- [x] Update `giwri_jscpd_ensure` (choice 6), `scripts/bootstrap-dev.sh`, and the preflight messages; run `bash scripts/duplication.test.sh && bash scripts/duplication.sh` green.
- [x] Update the existing `quality` CI job to Node 22 + pinned pnpm before its duplication step; prove the duplication scan does not depend on runner-global pnpm.
- [x] `.gitignore` edits (choice 9).

### 3. Frontend scaffold

- [x] `apps/giwri-desktop/package.json` with the pinned devDependencies and scripts; `index.html`, `vite.config.ts`, `svelte.config.js`, `tsconfig.json` (strict), `eslint.config.js` (flat config: typescript-eslint + eslint-plugin-svelte), `.prettierrc`.
- [x] `src/main.ts`, `src/App.svelte`, `src/lib/SubstrateProbe.svelte`, `src/lib/host/{bridge,mock,tauri}.ts` per choice 3; selection uses `isTauri()` from `@tauri-apps/api/core`.
- [x] `pnpm --filter giwri-desktop check`, `lint`, and `build` green; `pnpm --filter giwri-desktop dev` served the shell over HTTP (curl'd `http://localhost:5173/`), confirming the mock transport path is reachable in a plain browser server; client-side rendering of the probe's `transport: browser-mock` text was not visually observed in an actual browser window in this session — only the served HTML/HMR client shell was confirmed by curl.

### 4. Tauri host crate

- [x] `src-tauri/Cargo.toml` (choice 2), `build.rs`, `tauri.conf.json`, `capabilities/default.json`, `src/main.rs`, `src/lib.rs` with `run()`, `substrate_probe()`, and the command wrapper; own `Cargo.lock`.
- [x] Capability grants no `core:default` and no unrelated core/plugin permissions. Add an explicit restrictive CSP; document any narrow Vite-development allowance.
- [x] `src-tauri/deny.toml` mirroring the root policy; run `cargo deny --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml check` and narrow the license allow-list to exactly what the graph carries (expect the Tauri graph to need additions the root does not have — e.g. `MPL-2.0` for some GTK bindings, `BSL-1.0`; record each).
- [x] Root `Cargo.toml`: add the crate to `exclude` with its comment.
- [x] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo check` — all with `--manifest-path apps/giwri-desktop/src-tauri/Cargo.toml`. The host libraries are present on the dev host (see "Host requirements"); if a host lacks them, leave this item unchecked, append `_(deferred)_`, and add the `DEFERRED.md` entry before continuing.

### 5. Scripts, CI, documentation

- [x] `scripts/node-supply-chain.sh` (choice 7) and `scripts/desktop-check.sh` (choice 9); `scripts/check.sh` calls the latter and is documented as the all-repository gate.
- [x] `.github/workflows/ci.yml`: the `desktop` job plus Node 22/pnpm provisioning in the existing `quality` job (choice 8).
- [x] `apps/giwri-desktop/README.md`; `README.md` index line; `CONTRIBUTING.md`; `docs/engineering-rules.md` (choices 2, 6, 7, 9); `DEFERRED.md` (dylint reach).

### 6. Validation from a clean checkout

- [x] Work from a clean branch based on current `main`, not the post-plan `feat/gui` tip. `git clone` into a fresh directory (or `git worktree add` from the implementation-branch tip with no `node_modules`/`target`), then: `pnpm install --frozen-lockfile --ignore-scripts`; `pnpm --filter giwri-desktop check`; `pnpm --filter giwri-desktop build`; `cargo check --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml` (host-library dependent, as above). _Done 2026-09-10 09:18–09:20: `feat/desktop-frontend-scaffold` branched from `main` at 1866f7e; a detached throwaway worktree with no installed trees ran install, svelte-check, build, `cargo check`, and `scripts/duplication.sh`, all PASS, then was removed._
- [x] Existing root Cargo gates green and unchanged in Cargo-workspace scope: `bash scripts/pre-commit.sh --all`, `bash scripts/rules-check.sh`, `bash scripts/duplication.sh`, `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo test --workspace --all-features`, `./scripts/coverage.sh`, `bash scripts/dylint.sh`, `bash scripts/portable-check.sh`, `cargo deny check`. Run the root gate sets setsid-detached and poll (they are killed as "low memory" when run as harness background tasks).
- [x] New desktop gate green where host prerequisites are present: `bash scripts/desktop-check.sh`; then `bash scripts/check.sh` proves the complete repository, including desktop. _Run 2026-09-10 09:08–09:15 setsid-detached: `scripts/desktop-check.sh` then every line of `scripts/check.sh` in its order (pre-commit --all, pre-commit.test, ci-classify.test, clippy, git floor, workspace tests, coverage), plus `cargo deny check`, `portable-check.sh`, `dylint.sh`; all PASS._
- [x] Verify the Tauri capability does not include `core:default` or unrelated permissions and the production build has the intended CSP rather than `null`/unrestricted remote origins. _Verified against the compiled `target/debug/giwri-desktop`: `strings` shows both the production and dev CSP verbatim and no `core:default`; the generated `gen/schemas/capabilities.json` records `"permissions":[]` for `main`._
- [x] `cargo clean` in both the root and the satellite target directories; remove `apps/giwri-desktop/dist` and `node_modules`; record the revision.
