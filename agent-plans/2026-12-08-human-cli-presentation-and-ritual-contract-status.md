# Plan: Human-facing CLI presentation and Ritual contract status

**Date:** 2026-12-08
**Status:** Implementation complete; repository-wide coverage remains incomplete
**Scope:** Make GIWRI's human-facing workflow and project-state output easy to scan, self-describing, and actionable, while versioning the resolved-project context added to machine-readable output and preserving the established command behavior for project discovery and recent activity.
**Consumes:** `agent-plans/2026-12-07-project-overview-and-discovery.md`, `agent-plans/2026-12-07-self-describing-workflow-help.md`, `agent-plans/2026-12-05-alcove-first-slice.md`, `docs/ritual-composition-and-alcoves.md` §11, `docs/workflow-definition-lineage.md`, and the existing CLI command and protocol contracts.
**Does not implement:** Changes to Ritual composition or execution semantics, automatic approval/reconciliation of contract mismatches, a new contract identity or digest, ANSI styling in JSON, new durable records, pause-at-Summon-boundary controls, transcript retention/resumption, or compatibility aliases for `awaken`.

## Existing surface to preserve

The project overview and recent-activity plan is implemented: `status` summarizes the resolved root, Capture health, recent GraphInstances, and Ritual documents; `capture status` shows the detailed Capture mapping; `list runs|rituals` provides inventories; bare `invoke` and `report` provide useful identifiers; and project resolution walks upward when `--project` is omitted. The public command is `invoke`, and help explains the Capture/Waking/Publish workflow. Preserve explicit `--project` precedence. The current overview prints the resolved root in `status`; this plan tests and completes the earlier request that every project-state command operating on a root found by upward discovery identifies that root. Cover the shared project-command families (`status`, `capture status`, `list`, `report`, bare `invoke`, `ritual status`, and other commands that resolve project state). Do not imply that an explicit `--project` path was discovered.

The Alcove design records an outstanding `ritual status` view of the contract a parent Scion provides and the contract an imported Ritual fill restates. The human report should explain which parent Ritual, Alcove, and fill are involved, whether the contracts match, and which contract members differ. `AlcoveContract` is structured data; GIWRI has whole-definition and composition identities, but no canonical contract-only digest. Compare structured contract members directly and show existing definition/revision/composition identifiers with precise labels. Do not invent a new digest or pass an opaque identity off as a contract digest. The bounded first view is status on the parent document, whose fill bindings are available; do not add a reverse-use index to find every parent that imports a fill.

## Step 1: tests first (red)

- [x] Add CLI behavior tests for the established discovery surface: upward root resolution and resolved-root identification across project-state command families when discovery supplies the root; explicit `--project` precedence; `status` versus `capture status`; recent run and Ritual identifiers; bare `invoke`/`report`; and actionable next-step hints. Pin useful IDs as correctly typed and usable with the suggested follow-up commands. Assert machine context includes the absolute root and whether it was explicit or discovered.
- [x] Add terminal-renderer tests for automatic color only on a capable interactive terminal, `NO_COLOR`, `TERM=dumb`, redirected stdout, Unicode symbols, and the ASCII fallback. Pass terminal capability from the real CLI boundary rather than trying to infer it from generic writers. Prove JSON output contains no terminal control sequences and matches the new versioned envelope shape.
- [x] Add `ritual status` tests for a parent Alcove whose fill contract matches, a changed parent contract, untracked/unselected/rival Scions, missing or malformed fill documents, and multiple differing members. Assert parent/Alcove/fill paths, correctly labeled existing definition identities, and member-level explanations. Show the tests fail before implementation.

## Step 2: define and implement human terminal rendering

- [x] Define one shared presentation policy for human workflow output: color is automatic only on a capable interactive terminal; `NO_COLOR`, `TERM=dumb`, redirected output, and JSON produce no ANSI styling. Detect terminal capability at the process boundary and pass it to renderers. Do not add a `--color` override in this slice unless implementation evidence shows automatic mode cannot meet a concrete use case.
- [x] Use restrained Unicode markers and color consistently for status, warnings, failures, sections, and identifiers. Choose Unicode only when output is interactive and a UTF-8 terminal is indicated; otherwise use an ASCII fallback. Keep labels and wording sufficient to understand output without color.
- [x] Apply the renderer to the project overview and workflow/status outputs covered by Step 1. Surface relevant identifiers and concise, command-specific next steps where the command state makes them useful. Preserve complete copyable IDs and make wrapping safe. Avoid generic hints that do not apply to the observed state.
- [x] Add resolved project context to machine envelopes for project-state commands: the absolute project root and a `discovered`/`explicit` resolution source. Include it on success and on errors reached after root resolution; errors before resolution carry no project context. Bump the machine protocol version and update all pinned envelope-shape tests/consumers. Keep terminal styling out of JSON.

## Step 3: explain Alcove contract relationships in `ritual status`

- [x] Trace how both sides parse and normalize `AlcoveContract`; compare its structured members directly, and label any existing whole-definition or composition identities by their actual scope. Reuse existing identity logic without creating a parallel contract encoder.
- [x] Extend the status payload with the parent Scion's Alcove contract and each fill's restated structured contract. Render the parent Scion, Alcove, imported Ritual path, fill, match state, relevant existing definition identities, and concise member-level differences for mismatches.
- [x] Keep status read-only. Preserve existing composition refusal for mismatches and existing behavior for imported revisions pinned by recorded history; do not resolve new revisions or alter composition identity.
- [x] State that the comparison describes current working definitions/configuration. Handle untracked, unselected, rival, missing, and malformed state as distinct per-fill findings/refusals instead of guessing that a contract matches or silently dropping a fill; continue reporting other fills when one is unavailable. Historical runs remain pinned to their recorded composition.
- [x] Add examples/help explaining how to interpret a mismatch and the relevant next step, including the affected Ritual path.

## Step 4: documentation and command guidance

- [x] Update CLI help and the getting-started guidance so a human can discover the project root, inspect project health and recent activity, inspect detailed Capture mapping, select a Ritual, inspect an invocation, and understand contract mismatch status.
- [x] Document color and Unicode behavior, `NO_COLOR`, `TERM=dumb`, redirected output, the resolved-project JSON context and protocol version, and the ASCII fallback in the CLI contract documentation.
- [x] Reconcile the completed/overlapping items in `2026-12-07-project-overview-and-discovery.md` and `2026-12-07-self-describing-workflow-help.md`; keep one source of truth for remaining work and validation status.
- [x] Record pause-at-Summon-boundary control and transcript retention/resumption as separate lifecycle follow-up work; neither belongs in this presentation slice.

## Step 5: validation

- [x] Run focused CLI, renderer, and Ritual contract tests; confirm captured identifiers and suggested commands are valid against fixtures.
- [ ] Pass repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`; fix attributable failures before marking the plan complete.

### First-attempt validation record (2026-12-13)

- `cargo fmt --all --check` passed.
- The focused `ritual_command::tests::current_parent_status_compares_selected_fill_definitions` test passed after correcting a test expectation: an unselected Alcove has no fill history to classify (`history_state: null`).
- `cargo test --workspace --all-features` did not pass: `giwri-cli` reported 192 failures and 474 passes. The first reported execution failure says the sandbox helper is unavailable (`sandbox unavailable (helper-missing)`); many execution-dependent tests consequently failed. This is an environment limitation, not evidence that the required suite passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` failed on three existing warnings in `awaken_command::consumer.rs` (`filter_map_bool_then`, twice) and `awaken_command.rs` (`too_many_arguments`). These are outside this presentation plan's scope.
- `scripts/pre-commit.sh --all` could not start its witness enumeration because `/dev/fd/63` is unavailable in this host's shell environment.
- The architecture rules check requires Git metadata, but this workspace snapshot has no `.git` directory. `scripts/duplication.sh` is unavailable because Node.js >= 22 and pnpm are absent. `scripts/coverage.sh` could not start instrumentation because `llvm-tools-preview` is missing; after installing it, the script will also require the missing Git metadata for its Git-floor check.

The implementation attempt's initial host lacked Git metadata and coverage tooling. Later validation in the project checkout supersedes those environment-specific results; see the host validation record below.

### Current-attempt validation record (2026-12-13)

- `cargo fmt --all --check` passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passed after replacing two `filter_map(bool::then)` patterns and adding narrowly scoped, reasoned allowances at the invocation-policy boundary and comprehensive per-fill fixture.
- Focused tests passed: `ritual_command::tests::current_parent_status_compares_selected_fill_definitions`, `execute::tests::runs_and_rituals_are_listed_wherever_an_author_asks_for_them`, both `execute::tests::human_renderer_*` tests, `cli::tests::project_and_ritual_status_help_explain_the_next_inspection_steps`, and `ritual_command::tests::omitting_the_project_root_means_the_nearest_initialized_ancestor`.
- Red-green evidence for per-fill history classification: temporarily mapping `RitualStatus::RivalScions` to `selected` made `current_parent_status_compares_selected_fill_definitions` fail (`left: Some("selected")`, `right: Some("rival")`); restoring the `rival` mapping made the focused test pass.
- `cargo test --workspace --all-features` failed in `giwri-cli`: 493 passed, 175 failed. The presentation, help, project-context, and Ritual status tests listed above passed; failures are in broader execution/history/runtime dependent cases. The supplied feedback records the host's missing sandbox helper; this complete run does not establish a passing workspace gate.
- The supplied `/tmp/feedback.txt` invocation input reports a separate run with 560 passed and 108 failed. Its failures include executions ending `execution_failed` where fixtures expect resolved processes, and a host capability fixture explicitly requiring root-owned `/proc/version`, `/usr/bin/env`, or `/etc/shells`; this confirms host execution capabilities differ from the suite's assumptions.
- `bash scripts/rules-check.sh` failed because the snapshot has no Git repository metadata. Direct script invocation is also incompatible with the host's missing `/usr/bin/env`; invoking through `bash` bypassed only that interpreter issue, not the missing Git requirement.
- `bash scripts/coverage.sh` failed because `llvm-tools-preview` is unavailable. Coverage is therefore not established.
- Required validation item remains incomplete. Do not mark this plan complete until the architecture, workspace-test, and available coverage requirements pass in a provisioned checkout.

### Host validation (2026-12-13)

- `bash scripts/rules-check.sh` passed with this checkout's Git metadata.
- `cargo fmt --all --check` passed.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` passed after moving the project-context cleanup guard to module scope and simplifying a nested test condition.
- `cargo test --workspace --all-features` passed, including all CLI unit and integration tests, the 378 Ritual tests, and doctests.
- After the coverage follow-up tests, all 671 `giwri-cli` library tests passed under LLVM instrumentation. The CLI package measured 99.17% regions, 99.90% functions, and 99.83% lines.
- `bash scripts/coverage.sh` ran the instrumented library suites, including 378 Ritual tests, but the workspace thresholds remain unmet: 98.85% regions against 99%, 99.95% functions against 100%, and 99.85% LLVM-reported line coverage. The script did not lower any threshold. Its uncovered-line report lists 104 individual lines; the line gate follows the earlier function/region check and was not reached.
- Compared with the preceding full-workspace coverage run (98.76% regions, 99.92% functions, 99.77% lines), this follow-up raised workspace regions by 0.09 percentage points, functions by 0.03 points, and lines by 0.08 points. The remaining gaps are spread across CLI, engine, grammar, Ritual, sandbox, and threshold crates, mostly outside this plan's implementation.
- Corrected a stale Waking cleanup test expectation exposed by the full suite. Scratch watchdog cleanup restores owner permissions before deleting the execution tree, so cleanup is recorded as `Removed` even when the watchdog could not enter the closed scratch directory.

The implementation and requested behavior are complete. The plan remains In Progress until its repository-wide coverage gate passes; the shortfall is not reported as a passing check.

## Decisions from the owner

1. **Contract identity:** Compare structured contract members and show existing definition/revision/composition IDs, labeled by their actual scope. Do not add a contract-only fingerprint.
2. **Resolved-root context:** Include the resolved root and whether it was discovered or explicitly supplied in machine output for project-state commands. Version the changed machine protocol.

## Presentation policy proposed for implementation

Use automatic color only on capable interactive terminals, honor `NO_COLOR` and `TERM=dumb`, keep JSON and redirected output free of ANSI styling, and use Unicode for interactive UTF-8 terminals with an ASCII fallback elsewhere. Do not add `--color` or a style option in this slice. Show fill status from the parent Ritual view only; no reverse-use index is in scope.
