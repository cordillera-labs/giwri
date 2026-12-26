# Plan: Real Codex rituals for GIWRI

**Date:** 2026-12-07
**Status:** In Progress
**Scope:** Dogfood two bounded, agent-driven rituals against a captured GIWRI project: implementation with a real build/test gate, and code review with a feedback loop.
**Does not implement:** A dedicated agent Summon, new execution or credential semantics, automatic destructive publishing, or a claim that agent review proves correctness.

Use `codex exec` as an ordinary command with a network-enabled Runtime and GIWRI's declared secret delivery. Supply credentials at invocation, never in the Ritual, captured project, or retained reports. Establish the usable Codex authentication format and runtime closure through an actual sandboxed probe, without printing secrets. Work on immutable project captures and deliver artifacts through GIWRI's existing boundary; do not overwrite the checkout automatically. Account for the fact that captured trees may not contain Git metadata when choosing how to supply review changes and baseline.

## Step 1: Establish behavior and tests first

- [x] Define reproducible tests and fixtures for the authored graphs: a passing build/test admits delivery, a failed test feeds the next attempt, exhaustion is not success, review feedback reaches the next round, and agent or contract failures cannot be mistaken for approval. Exercise the actual test command and graph, using a deterministic stand-in for Codex to make failure paths repeatable.
- [x] Run those checks before implementation and confirm they fail for the intended missing behavior. The gate tests were written and observed failing before their gate implementation; graph tests subsequently exposed and corrected the stand-ins' read-only copy behavior.
- [x] Probe the real sandboxed Codex invocation, authentication, network, project Capture, runtime tools, writable workspace, and sufficient scratch; document any blockers rather than reporting a simulated run as real. The minimal Nix/Codex probe resolved in a Linux namespace sandbox on 2026-12-07; the full Rust toolchain and build scratch still require the end-to-end run.

## Step 2: Implement the rituals

- [x] Implement a bounded Codex implementation loop that carries the work tree and test feedback between visits. Run the real build/test gate on the resulting tree and admit delivery only on success; preserve explicit failure and exhaustion outcomes.
- [x] Implement a bounded code review loop with explicit input describing the change and baseline, structured findings/decision, and feedback to the next iteration. Keep agent decisions distinct from mechanically enforced gates.
- [x] Document setup, secret injection, exact commands, outputs, limitations, and how to retrieve artifacts. Make each ritual usable against GIWRI without exposing credentials in captured artifacts.

## Step 3: Validate

- [x] Run the deterministic graph checks, including strict ritual validation and failure/exhaustion cases, and fix failures. Seven tests passed with the real sandbox and deterministic command stand-ins; strict validation accepted both graphs.
- [ ] Run both rituals with actual Codex against an appropriately scoped GIWRI change; record the real commands and observed results, including the actual test gate. If a prerequisite is unavailable, state precisely what was and was not run.
- [ ] If Rust implementation changes become necessary, run the repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite as appropriate, and `scripts/coverage.sh`; otherwise run the checks appropriate to the authored artifacts and documentation.

## Evidence (2026-12-07)

- Installed the CLI built from fetched `origin/main` at `0f8279a3` in `~/.local/bin`; the user installed the root-owned development helper with `scripts/install-dev-helper.sh`.
- A Nix/Codex probe with a file-delivered ChatGPT credential resolved under `linux-namespaces` with one success. A separate Nix Rust-toolchain probe resolved under the same sandbox. Neither probe retained the credential as an output.
- Both authored Rituals pass `giwri check --strict`. `GIWRI_GRAPH_TESTS=1 python3 -m unittest discover -s examples/real-codex/tests` passed all seven tests, including actual sandbox execution with deterministic payloads and four unit cases for the gate. The rerun staged graph projects under the disk-backed checkout.
- Real review: a clean Capture of `0f8279a3` plus `git diff HEAD^ HEAD -- crates/giwri-cli/src/awaken_command.rs`, invoked with `rounds=2`, settled `review` as `done` on visit 1 and the create-only delivery as resolved, with one success and no failures. This run did not exercise a real agent-requested revision. Project and evidence live in `/tmp/giwri-dogfood-kaKlsZ`; GraphInstance `graph_instance:01a25245-4691-7f63-b8fc-f3dea1778d70`.
- The first preflight was interrupted after discovering that `/tmp` is a 5.9 GiB tmpfs. The preflight and approved capture-diff run were restarted in separate disk-backed projects under `~/.cache`; Waking scratch is under each project’s `.giwri`, not host `/tmp`. The full workspace build/test preflight and the capture-diff implementation dogfood remain outstanding.

The initial dogfood and review used separate project copies. That did not exercise GIWRI as intended: the checkout is now initialized as the project, with its explicit Capture grant, and a direct Capture succeeded with zero warnings. Future dogfood runs must use the checkout's project and GIWRI's private execution views. The earlier runs are retained as evidence of the discovery, not presented as the final self-hosting run.

The owner clarified that a Waking must not receive writable mid-execution steering: changes of instructions or feedback belong in a subsequent Waking's declared, pinned inputs. Read-only observation and stopping a run are distinct from steering; stopping must retain the truthful interruption and any effect ambiguity. These rituals supply the task and retry feedback through GIWRI inputs and expose no steering interface. Their retained artifacts do not include a full Codex transcript, so they do not establish a complete account of the agent's internal actions.

## Evidence (2026-12-24)

- The real build and test gate had never passed: with Nix's `bash` as `/bin/sh`, 97 `giwri-cli` tests failed. With `dash`, `/var/tmp`, `util-linux`, the default identity instead of root, and two tests skipped by name, the full gate passed and delivered twice. The Codex step was replaced by a plain copy of the project, so a run with actual Codex remains outstanding.

- 2026-12-25: the implementation Ritual takes a `harness` argument, `codex` or `claude`, and runs only the chosen branch. The graph tests cover retry, exhaustion and agent failure for both with stand-in commands. The real Claude step, given an invalid token, reached the API, was refused with a 401, and ended as a failure with nothing delivered. The review Ritual remains Codex only.
- 2026-12-25: a run with real Claude completed (`graph_instance:01a2b078-50e4-7001-8911-3b7bcf172b1d`, `giwri` 0.1.0). Asked for one clearer Publish message and a test for it, `claude-haiku-5-5` made exactly that change in 43 s on its first attempt; the gate passed 3,763 tests in 5 min 15 s, compiling only `giwri-engine`; and the tree was delivered. No retry was needed, so feedback to a real Claude is still untried. Two earlier runs of the same task failed at the gate for reasons of its own: the scratch watchdog stopped it when a test closed a directory, and then leftovers the tests had closed could not be collected. The gate now keeps test files out of scratch and removes them.

## Interrupted work (2026-12-07)

At the owner's request, both active Codex invocations and the Luna probe were interrupted; no boundary-pause command is available. The main run was invoked from the GIWRI checkout, with its history in `.giwri/`; the earlier run was rooted at `/home/sonic/.cache/giwri-feature-BKqH2H`. Both were using a prior pinned Ritual definition. Their command JSON files were empty when interrupted; no continuation ID or safe resumption was established, and network-effect ambiguity must be assessed through GIWRI's recovery semantics. Do not assume the agent work or in-flight session transcript survived.

A two-Waking Codex session probe succeeded: the first exposed its `sessions` directory as a tree, the second received it as a pinned input and resumed the session, correctly recalling `starling`; auth remained in private scratch. The implementation Ritual has been updated to retain the session tree and JSON event stream, and its deterministic retry test passed. The review-loop transcript/resume changes are **not implemented**: its newly strengthened deterministic test is expected to fail until session carry-forward is added. The Luna probe was interrupted, so `gpt-6-luna` availability is unverified and the Rituals do not yet default to it. Do not claim those items complete.

GIWRI currently holds an exclusive redb registry handle for the duration of an invocation; while it is held, `giwri why` from another process fails. This blocks the expected read-only live monitoring. The owner wants read-only observation and a controlled stop without writable mid-Waking steering, preferably pause at a Summon boundary. No boundary-pause CLI was found.
