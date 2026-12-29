# Plan: Dogfood a review/fix loop Ritual on GIWRI's own branches

**Date:** 2026-12-02
**Status:** Not Started
**Shelved:** 2026-12-28. Only step 0, the feasibility probes, was carried out; its findings are section 6. The Rituals in `examples/real-codex` replaced the rest: they run the build, checks, review and feedback loop on a real GIWRI checkout, and the implementation loop also merges an accepted change into the project, which this plan excluded. **What would bring it back:** wanting to measure how good a Ritual's reviewer is. Step 3.1 describes that comparison, which nobody has run: review an already merged change as it stood before its review fixes, and compare the findings with the manual review's.
**Scope:** The first real (non-busybox) Ritual run on the installed `giwri` package. It captures a GIWRI checkout, then repeats a bounded loop: a build, parallel test and lint, an agent review gated on the verdict, and an agent implementation step that never runs tools itself. The loop exits on a clean verdict or when it runs out of rounds. The result is a reviewed source tree plus a unified diff against the captured input. Nothing is written back into the checkout. The work is mainly feasibility and evidence: it exercises Nix-sourced Runtimes, `network` capability, secret delivery and loops on a real workload, and records every gap it finds as a GIWRI defect or a `DEFERRED.md` entry rather than working around it.
**Consumes:** the installed package (at least main `19e6dea4`, which carries the OCI projection fix #169, plus the Nix out-link fix that step 0 found); the loop surface (`docs/authored-surface-schema.md` "Loops"; `examples/bounded-review`); Runtime secrets and capabilities (`docs/runtime-environment-and-secret-semantics.md`); the Nix provider (same doc, §4.1: a closure projected read-only at its own store paths, `PATH` into the realized output's `bin`).
**Does not implement:** writing the fix back into the checkout (no Publish Summon in this plan); scheduling (cron or timers); Expansion/Gather (fan-out over findings), which is still deferred; an OCI image; any change to GIWRI's engine, schema or CLI. A defect found here gets its own plan.

## 1. Why this workflow

It is the loop we already run by hand on PRs: gate, review, fix findings, repeat until clean or out of budget. A bounded loop is the recurrence GIWRI supports in V1 (roadmap Milestone 5). Each run's history answers questions we currently answer from memory, for example which round introduced a fix, what the gate said before the reviewer saw the tree, and whether a fix regressed the gate. Our manual runs are a baseline to compare against.

## 2. Shape

**Principle (owner, 2026-12-02): agent Summons never build, test or lint.** They edit and emit a tree. Build, test and lint are their own Summons on the `toolchain` Runtime, and their reports return to the agent as inputs on the next visit. Each step type has a different resource profile (an agent mostly waits on the network; a Rust build saturates cores and memory), and declaring them as separate steps is what lets future resource-aware scheduling pack mixed workloads without starving the machine. The `agent` Runtime carries no toolchain, so the split is enforced by least authority rather than by the prompt.

```text
prepare ──source──▶ round (loop, max_visits = invocation.max_rounds)
                      state.source: initial = prepare.source, previous = implement.source
                      ├─ build      cargo build --tests on state.source        → build.report (json), build.target (tree)
                      ├─ test       runs the built tests          (parallel)   → test.report (json)
                      ├─ lint       fmt --check + clippy          (parallel)   → lint.report (json)
                      ├─ review     agent reads source + the three reports     → review.verdict (json)
                      │             outcomes: clean | revise
                      └─ implement  when review=revise: agent applies findings → implement.source (tree)
report   when review=clean or exhausted(round): diff -ruN prepare.source → final source
         → report.patch (file), report.summary (json)
```

- **`prepare`** copies `project.capture` into a tree slot. The project's `[capture]` include list names the source paths (`crates/`, `scripts/`, `docs/`, `Cargo.toml`, `Cargo.lock`, `lints/`, `rust-toolchain.toml`). It excludes `target/` and `apps/`. `.git/` is never captured, which is why the diff is computed inside the Ritual from the captured input rather than with `git diff`.
- **`build`** compiles the workspace and its tests offline (see risk 4.3). It writes `{ok, errors}` and is claimed, so a failed build is data for the reviewer rather than a failure leaf. If carrying the build tree to `test` as a slot is too large (risk 4.2), `test` builds for itself and `build` becomes a fast `cargo check`; the step 0 spike decides.
- **`test`** and **`lint`** read the same round's tree (and build output), so the scheduler can run them in parallel. Each writes a claimed `{ok, failures}` report. Scope per round is `scripts/smoke.sh`'s targets first, not the full gate (decision 3.4).
- **`review`** runs the agent with a fixed review prompt over the tree and the three reports. It writes `{verdict: "clean"|"revise", findings: [{file, line, summary}]}`; the outcomes are selected from `verdict`. A failed build, test or lint forces `revise` (the prompt says so, and `report` records it).
- **`implement`** is continuation-only, like `bounded-review`'s `fold`. The agent applies the findings (and the failing reports) to a writable copy of the round's tree and exposes the result as the next round's `source`. It never runs anything but the agent.
- **`report`** is the loop's exit, on `clean` or on exhaustion. It produces the patch and a summary naming the rounds used and the final build, test and lint state.

Runtimes:

| Runtime | `source` | `capabilities` | `secrets` | Used by |
| --- | --- | --- | --- | --- |
| `toolchain` | `{ nix = "./runtime#toolchain" }` | none | none | `prepare`, `build`, `test`, `lint`, `report` |
| `agent` | `{ nix = "./runtime#agent" }` | `network` | `{ ref = "nvidia", env = "NVIDIA_API_KEY" }` | `review`, `implement` |

A sandboxed Waking sees only the userspace its Runtime supplies, never the host's own `/bin`, `~/.cargo` or `~/.local` (owner discussion, 2026-12-02: a sourceless Runtime projects nothing, so the examples that relied on one ran only `--unsandboxed`). Both Runtimes therefore come from one flake in `rituals/review-fix/runtime/`, pinned by its `flake.lock`, a nixpkgs revision whose `rustc` matches the workspace's stable toolchain (1.99.1 at 478c8314). `toolchain` is bash, coreutils, rustc, cargo, rustfmt, clippy, gcc, git and pkg-config. `agent` is bash, coreutils, git, cacert and the agent CLI, and deliberately no toolchain. The flake is part of the Runtime definition's identity, so a bumped lock is a new Runtime.

**Agent CLI.** goose (`goose run -t`, Rust, about 29 MB to start; `--max-turns`, `--provider` and `--model` on the command line, so they are part of the recorded contract), against NVIDIA's hosted OpenAI-compatible models for testing (owner, 2026-12-02: free models, training on the data is acceptable for basic testing). It needs a writable `HOME` for its session state, set through the Runtime's `env`. codex (`codex exec`, also Rust) is the fallback, and Claude Code can return for real runs. The agent command is an invocation argument, so switching is one line.

An invocation argument `agent` (`"goose"` by default, or `"stub-clean"`, `"stub-revise-then-clean"`, `"stub-always-revise"`) swaps the model call for a scripted stand-in. That lets every control path be exercised without spending tokens or depending on model behaviour (step 1).

**Not in this plan: resource requests per Summon.** Packing mixed workloads needs enforced per-Waking CPU and memory ceilings (not in today's `EffectiveResourceCeilings` vocabulary; likely delegated cgroups v2) and host admission (roadmap: "Execution-machine admission limits and Servitor scheduling"). This Ritual is a motivating workload for that design, as CI scheduling is. Until it exists, Summons run as the scheduler admits them.

## 3. Owner decisions (defaults proposed)

1. **Location.** Proposed: `rituals/review-fix/` in this repository, with its own `giwri.toml`, the Ritual, the prompts and the stubs. Its README marks it as a dogfood workflow, not an example: it is not hermetic and it needs host tools and an API key. The capture root has to be a GIWRI checkout, so the run uses a `giwri.toml` at the root of the checkout under review. That file is either committed (it marks the repository as a GIWRI project) or written by the launcher script into a throwaway worktree. Proposed: the launcher script, so `main` does not gain a root `giwri.toml` until we want one.
2. **Output.** Proposed: a patch and a tree only, never written back into the checkout. Applying the patch stays a human step. A preservation-first Publish into a branch is the obvious next plan once this one has evidence.
3. **Agent credentials.** A sandboxed Waking cannot see the host's agent logins. Decided (owner, 2026-12-02): an NVIDIA API key for testing, delivered as the `nvidia` secret (`giwri awaken … --secret nvidia=NVIDIA_API_KEY`). The model and turn budget are command-line arguments in the Ritual, so they are part of the recorded contract.
4. **Gate depth.** Proposed: `scripts/smoke.sh` per round, which is quick on a warm build. `scripts/check.sh` takes 10+ minutes cold, and it does not reuse a build tree across Wakings because each Waking gets a private view (see 3.2).

## 4. Feasibility risks that step 0 settles first

1. Whether the Nix Runtimes are usable inside the sandbox: `PATH` reaches the closure's `bin`, but `/etc` (resolv.conf, passwd, CA certificates), `HOME` and a writable cache directory may be absent. `claude` needs DNS, TLS roots and a writable config directory; `cargo` needs a writable `CARGO_HOME` and a C linker. Each gap is either supplied through the Runtime (`env`, cacert, `HOME=/tmp/...`) or recorded as a GIWRI gap.
2. A build tree per Waking: a cold workspace build per round is about 10 minutes and about 2 GiB. If no sanctioned cache exists (and the private view gives none), `build` is cold on every round. That is recorded as evidence and as a `DEFERRED.md` candidate. It is not to be worked around with a raw host-path bind, which `docs/waking-host-filesystem-boundary.md` forbids.
3. An offline Cargo registry in a Waking with no network. The fallback is `cargo vendor` into the captured tree (the `vendor/` path added to the include list), or `network` on `gate` as well. Proposed: vendor, so the gate stays offline.
4. Capture size and time for the GIWRI source tree, about 4,000 files without `target/`.

## 5. Implementation checklist

### Step 0: feasibility spike (throwaway, no committed Ritual)

- [x] 0.1 Confirm the installed package: `0.1.0+git19e6dea4`; `examples/hermetic-hello`, `feature-loop` and `bounded-review` run sandboxed against `/usr/bin/giwri` (2026-12-02, after #169 and #170).
- [x] 0.2 Write the spike flake (`toolchain`, `agent`) and a one-Summon probe Ritual on `toolchain` that prints `id`, `HOME`, `PATH`, `command -v sh cargo rustc cc git`, the root and `/etc` listings and resolv.conf, then compiles and runs a hello-world with `rustc`. Record what a sandboxed Waking can see (risk 4.1). First attempt (2026-12-02) found a GIWRI defect: the Nix adapter passes `nix build --out-link /proc/self/fd/3/...`, which the exec'd `nix` cannot resolve (`nix_installable_unrealized`), the sibling of #169. Fixed in its own PR before this item can complete. Fixed by #173; completed 2026-12-04 on the installed package built from main `f0038479` (after #180, #181, #182): the probe ran sandboxed in 7.9 s wall. The Waking is uid/gid 1000 `giwri`, `HOME=/home/giwri`, `PATH` is the closure's `bin` only, `sh`, `cargo` (1.99.0), `rustc`, `cc` and `git` resolve, and `rustc` built and ran a hello-world. `/etc` is the generated template (passwd, group, localhost-only hosts, `hosts: files dns`), with no `resolv.conf` because the probe Runtime has no `network`. Risk 4.1 is settled for `toolchain`: nothing needed supplying through `env`.
- [x] 0.3 Write a one-Summon Ritual on the `agent` Runtime that runs `goose run -t 'reply with OK'` against NVIDIA's endpoint using the `nvidia` secret. Record whether network (DNS, TLS roots), secret delivery and a writable `HOME` work end to end. Passed 2026-12-04 on main `f0038479`: goose 1.60.2 (nixpkgs `goose-cli`, replacing `claude-code` in the spike flake) replied `OK` in a 6.1 s Waking. What it took, in order:
  - **Network and secret:** worked unaided. The generated `resolv.conf` named 1.1.1.1 and 8.8.8.8, DNS and TLS connect to `integrate.api.nvidia.com` succeeded, and the `nvidia` secret arrived as `OPENAI_API_KEY` (goose's `openai` provider with `OPENAI_HOST`/`OPENAI_BASE_PATH` pointed at NVIDIA, `GOOSE_DISABLE_KEYRING=1`). `HOME=/home/giwri` sufficed for goose's session state; no `env` override was needed.
  - **TLS roots:** the first run failed with reqwest's opaque `builder error`. The closure carries `cacert`, but nothing puts it where TLS clients look: there is no `/etc/ssl/certs`, and `SSL_CERT_FILE` is unset. Exporting `SSL_CERT_FILE` to the closure's own `etc/ssl/certs/ca-bundle.crt` fixed it. This is consistent with the 2026-12-03 law (the CA store is the realization's job, and GIWRI copies no host trust state), but every Nix Runtime that speaks TLS will hit it. The Ritual's flake should set it (a wrapper, or a `profile` the command sources); whether the Nix provider should export it when the closure carries `cacert` is a question for the owner, recorded in section 6.
  - **Model:** `meta/llama-3.3-70b-instruct` reached end of life on NVIDIA on 2026-08-26 (HTTP 410). The probe used `nvidia/nemotron-3.5-lightning-30b-a3b`. The review and implement model is an invocation-time choice; candidates on the endpoint include `moonshotai/kimi-k3.1-pro`, `mistralai/mistral-large-4-1t-a52b` and `nvidia/nemotron-3-ultra-550b-a55b`.
- [x] 0.4 Run `cargo build -p giwri-domain --offline` in a Waking over a captured tree (risks 4.2 and 4.3). Record the wall time and whether a vendor directory is needed. Done 2026-12-04; see section 6, findings 3 to 5.
- [x] 0.5 Write up the findings in this plan (section 6). Every GIWRI defect found gets a `DEFERRED.md` entry or a proposed fix plan. Stop and bring the findings to the owner if 0.2 or 0.3 fail; the fallback Runtime is an owner decision.

### Step 1: tests first (stub agent, red)

- [ ] 1.1 Add `rituals/review-fix/` with `giwri.toml`, the Ritual, prompts and the stub scripts. `giwri check --strict` passes, and every unhandled leaf is acknowledged deliberately.
- [ ] 1.2 Add a `rituals/review-fix/test.sh` driver. It runs the Ritual over a small fixture project (a few-file Rust crate) with each stub and asserts on `giwri why` output and the report slots:
  - `stub-clean`: one round, no `implement` Waking, empty patch, `report` admitted by `clean`.
  - `stub-revise-then-clean`: two rounds, `implement` ran once, the patch contains the stub's edit, and round 2's `build`, `test` and `lint` saw the implemented tree.
  - `stub-always-revise` with `max_rounds = 2`: exhausted, `report` admitted by exhaustion, and the summary says unresolved.
  - A failing test or lint on round 1 forces `revise` regardless of what the stub says, and its report reaches round 2's `implement` as an input.
  - `test` and `lint` of one round both run after `build` and neither names the other (they are parallel in the graph).
  - The `agent` Runtime's Wakings cannot run `cargo` or `rustc` (no toolchain in the closure), and the `toolchain` Runtime's Wakings see no `NVIDIA_API_KEY` and have no network.
  - A malformed verdict JSON from the stub is a `slot_adapter_failed` failure leaf, not a silent `clean`.
- [ ] 1.3 Run the driver and confirm that each case fails for the expected reason before the Ritual is complete.

### Step 2: build the Ritual (green)

- [ ] 2.1 `prepare`, the `round` loop state, `build`, `test` and `lint` with claimed reports, and `report` with the patch and summary.
- [ ] 2.2 `review` and `implement` on the `agent` Runtime, with stub dispatch on the `agent` argument.
- [ ] 2.3 A launcher `rituals/review-fix/run.sh <branch>`. It makes a throwaway worktree of the branch, writes the root `giwri.toml` there (decision 3.1), runs `giwri awaken`, and copies `report.patch` and the summary out.
- [ ] 2.4 The step 1 driver passes on every case.

### Step 3: real runs (evidence)

- [ ] 3.1 Run it with `agent = "claude"` on a merged PR's pre-fix commit whose manual review findings are known (for example #166's first push). Compare its findings and fixes with the manual round.
- [ ] 3.2 Run it on a branch with a deliberately planted defect (a failing test, an `unwrap` on input), confirming `test` goes red, then green after `implement`.
- [ ] 3.3 For each run, record wall time per Summon, rounds used, token spend (from the agent's own output) and `giwri why` answers in section 6, together with every point where GIWRI made the run harder than a shell script would have.

### Step 4: validation and write-up

- [ ] 4.1 `rituals/review-fix/test.sh` passes; `giwri check --strict` passes; `scripts/check.sh` passes on the branch (the plan changes no Rust code, but the repository gate covers `docs/` and `scripts/`).
- [ ] 4.2 `DEFERRED.md` entries for every gap left open. A list of follow-up plans (Publish back to a branch, cron launch, Expansion over findings once it exists) goes to the owner. Run `cargo clean` and remove the worktree.

## 6. Findings

### Step 0 (2026-12-04, installed package from main `f0038479`)

0.2 and 0.3 passed, so the fallback-Runtime question does not arise. The findings below are what a real workload hit.

1. **TLS roots in a Nix Runtime.** The closure carries `cacert`, but nothing exposes it where TLS clients look: no `/etc/ssl/certs`, and `SSL_CERT_FILE` unset. reqwest fails with an opaque `builder error`. The workaround is to set `SSL_CERT_FILE` to the closure's own bundle; the Ritual's flake will do that. **Owner question:** should the Nix provider export `SSL_CERT_FILE` (and `NIX_SSL_CERT_FILE`) when the closure carries a CA bundle? This would still be the realization's trust store, not the host's.
2. **Model end of life.** `meta/llama-3.3-70b-instruct` returns HTTP 410 on NVIDIA's endpoint (end of life 2026-08-26). The model is an invocation argument, so this is a default to choose, not a defect.
3. **Offline build works with a vendor directory.** Risk 4.3: `cargo vendor --locked --versioned-dirs` takes 18 s and produces 346 MiB in 16,118 files, against 465 files of GIWRI source. With `.cargo/config.toml` replacing crates-io and both captured, `cargo build -p giwri-domain --offline --locked` succeeds in the sandboxed `toolchain` Waking: 74 s, 23 crates, 82 MiB and 525 entries of target in `/tmp`.
4. **Capture dominates for small builds.** Risk 4.4: of the 198.5 s awaken, about 98 s is the Capture of the 16.6k-file tree (about 178 s on the first, cold run), 3.7 s is Nix resolution, about 17 s is building the Waking's input view, and 79 s is the Waking itself. The vendor directory is 97% of the files. Capture happens once per invocation (in `prepare`), not per round, so this is a per-run cost.
5. **Scratch bound versus a workspace build.** Risk 4.2: the engine-provided scratch is a fixed 1 GiB and 65,536 entries (engine policy, `DEFAULT_SCRATCH_BYTES`). A full workspace debug build is about 2 GiB and does not fit in `/tmp`. **Owner question, needed before step 2's `build`:** where does a round's build tree live? The options:
   - a declared writable output binding, so the build tree is a slot carried to `test`, which risk 4.2 already worried about for size;
   - a narrower per-round scope that fits in 1 GiB (the `smoke.sh` targets, decision 3.4);
   - an authored scratch ceiling, which is explicitly not in V1 (`waking-resource-ceiling-semantics.md`).
6. **A flake inside a git checkout must be tracked.** An untracked `./runtime#toolchain` in a git worktree is refused by Nix ("not tracked by Git"). GIWRI records it as `nix_installable_unrealized`, but the recorded `provenance.detail` is truncated inside the echoed `nix build` command line, so Nix's own reason never reaches the operator. **GIWRI defect:** the refusal detail should carry the provider's stderr, not the argv. The workaround is `path:./runtime#…` or a committed flake; the launcher's committed `rituals/review-fix/runtime/` avoids it.
7. **Noise.** Capture warns `capture_unmapped` for every dot-directory at the checkout root (`.agents`, `.claude`, `.codex`, `.githooks`, …). The launcher's `giwri.toml` should exclude them explicitly.
