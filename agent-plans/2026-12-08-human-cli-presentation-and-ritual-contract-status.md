# Plan: Human-facing CLI presentation and Ritual contract status

**Date:** 2026-12-08
**Status:** In Progress
**Scope:** Make GIWRI's human-facing workflow and project-state output easy to scan, self-describing, and actionable, while versioning the resolved-project context added to machine-readable output and preserving the established command behavior for project discovery and recent activity.
**Consumes:** `agent-plans/2026-12-07-project-overview-and-discovery.md`, `agent-plans/2026-12-07-self-describing-workflow-help.md`, `agent-plans/2026-12-05-alcove-first-slice.md`, `docs/ritual-composition-and-alcoves.md` §11, `docs/workflow-definition-lineage.md`, and the existing CLI command and protocol contracts.
**Does not implement:** Changes to Ritual composition or execution semantics, automatic approval/reconciliation of contract mismatches, a new contract identity or digest, ANSI styling in JSON, new durable records, pause-at-Summon-boundary controls, transcript retention/resumption, or compatibility aliases for `awaken`.

## Existing surface to preserve

The project overview and recent-activity plan is implemented: `status` summarizes the resolved root, Capture health, recent GraphInstances, and Ritual documents; `capture status` shows the detailed Capture mapping; `list runs|rituals` provides inventories; bare `invoke` and `report` provide useful identifiers; and project resolution walks upward when `--project` is omitted. The public command is `invoke`, and help explains the Capture/Waking/Publish workflow. Preserve explicit `--project` precedence. The current overview prints the resolved root in `status`; this plan tests and completes the earlier request that every project-state command operating on a root found by upward discovery identifies that root. Cover the shared project-command families (`status`, `capture status`, `list`, `report`, bare `invoke`, `ritual status`, and other commands that resolve project state). Do not imply that an explicit `--project` path was discovered.

The Alcove design records an outstanding `ritual status` view of the contract a parent Scion provides and the contract an imported Ritual fill restates. The human report should explain which parent Ritual, Alcove, and fill are involved, whether the contracts match, and which contract members differ. `AlcoveContract` is structured data; GIWRI has whole-definition and composition identities, but no canonical contract-only digest. Compare structured contract members directly and show existing definition/revision/composition identifiers with precise labels. Do not invent a new digest or pass an opaque identity off as a contract digest. The bounded first view is status on the parent document, whose fill bindings are available; do not add a reverse-use index to find every parent that imports a fill.

## Step 1: tests first (red)

- [ ] Add CLI behavior tests for the established discovery surface: upward root resolution and resolved-root identification across project-state command families when discovery supplies the root; explicit `--project` precedence; `status` versus `capture status`; recent run and Ritual identifiers; bare `invoke`/`report`; and actionable next-step hints. Pin useful IDs as correctly typed and usable with the suggested follow-up commands. Assert machine context includes the absolute root and whether it was explicit or discovered.
- [x] Add terminal-renderer tests for automatic color only on a capable interactive terminal, `NO_COLOR`, `TERM=dumb`, redirected stdout, Unicode symbols, and the ASCII fallback. Pass terminal capability from the real CLI boundary rather than trying to infer it from generic writers. Prove JSON output contains no terminal control sequences and matches the new versioned envelope shape.
- [ ] Add `ritual status` tests for a parent Alcove whose fill contract matches, a changed parent contract, untracked/unselected/rival Scions, missing or malformed fill documents, and multiple differing members. Assert parent/Alcove/fill paths, correctly labeled existing definition identities, and member-level explanations. Show the tests fail before implementation.

## Step 2: define and implement human terminal rendering

- [x] Define one shared presentation policy for human workflow output: color is automatic only on a capable interactive terminal; `NO_COLOR`, `TERM=dumb`, redirected output, and JSON produce no ANSI styling. Detect terminal capability at the process boundary and pass it to renderers. Do not add a `--color` override in this slice unless implementation evidence shows automatic mode cannot meet a concrete use case.
- [ ] Use restrained Unicode markers and color consistently for status, warnings, failures, sections, and identifiers. Choose Unicode only when output is interactive and a UTF-8 terminal is indicated; otherwise use an ASCII fallback. Keep labels and wording sufficient to understand output without color.
- [ ] Apply the renderer to the project overview and workflow/status outputs covered by Step 1. Surface relevant identifiers and concise, command-specific next steps where the command state makes them useful. Preserve complete copyable IDs and make wrapping safe. Avoid generic hints that do not apply to the observed state.
- [x] Add resolved project context to machine envelopes for project-state commands: the absolute project root and a `discovered`/`explicit` resolution source. Include it on success and on errors reached after root resolution; errors before resolution carry no project context. Bump the machine protocol version and update all pinned envelope-shape tests/consumers. Keep terminal styling out of JSON.

## Step 3: explain Alcove contract relationships in `ritual status`

- [x] Trace how both sides parse and normalize `AlcoveContract`; compare its structured members directly, and label any existing whole-definition or composition identities by their actual scope. Reuse existing identity logic without creating a parallel contract encoder.
- [x] Extend the status payload with the parent Scion's Alcove contract and each fill's restated structured contract. Render the parent Scion, Alcove, imported Ritual path, fill, match state, relevant existing definition identities, and concise member-level differences for mismatches.
- [x] Keep status read-only. Preserve existing composition refusal for mismatches and existing behavior for imported revisions pinned by recorded history; do not resolve new revisions or alter composition identity.
- [ ] State that the comparison describes current working definitions/configuration. Handle untracked, unselected, rival, missing, and malformed state as distinct per-fill findings/refusals instead of guessing that a contract matches or silently dropping a fill; continue reporting other fills when one is unavailable. Historical runs remain pinned to their recorded composition.
- [x] Add examples/help explaining how to interpret a mismatch and the relevant next step, including the affected Ritual path.

## Step 4: documentation and command guidance

- [ ] Update CLI help and the getting-started guidance so a human can discover the project root, inspect project health and recent activity, inspect detailed Capture mapping, select a Ritual, inspect an invocation, and understand contract mismatch status.
- [x] Document color and Unicode behavior, `NO_COLOR`, `TERM=dumb`, redirected output, the resolved-project JSON context and protocol version, and the ASCII fallback in the CLI contract documentation.
- [x] Reconcile the completed/overlapping items in `2026-12-07-project-overview-and-discovery.md` and `2026-12-07-self-describing-workflow-help.md`; keep one source of truth for remaining work and validation status.
- [x] Record pause-at-Summon-boundary control and transcript retention/resumption as separate lifecycle follow-up work; neither belongs in this presentation slice.

## Step 5: validation

- [ ] Run focused CLI, renderer, and Ritual contract tests; confirm captured identifiers and suggested commands are valid against fixtures.
- [ ] Run repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite, and `scripts/coverage.sh`; fix failures before marking this plan complete.

## Decisions from the owner

1. **Contract identity:** Compare structured contract members and show existing definition/revision/composition IDs, labeled by their actual scope. Do not add a contract-only fingerprint.
2. **Resolved-root context:** Include the resolved root and whether it was discovered or explicitly supplied in machine output for project-state commands. Version the changed machine protocol.

## Presentation policy proposed for implementation

Use automatic color only on capable interactive terminals, honor `NO_COLOR` and `TERM=dumb`, keep JSON and redirected output free of ANSI styling, and use Unicode for interactive UTF-8 terminals with an ASCII fallback elsewhere. Do not add `--color` or a style option in this slice. Show fill status from the parent Ritual view only; no reverse-use index is in scope.
