# Plan: Say When an Interrupted Step Cannot Be Resumed

**Date:** 2026-12-30
**Status:** In Progress
**Scope:** What the first run with live agents found. A step that reaches the network cannot be replayed after an interruption unless its author says so, and nothing says that before the run is lost; the refusal then claims that nothing ran; and the documents do not say that a cohort outcome ignores failed members.

**Consumes:** `agent-plans/2026-12-28-runtime-expansion-and-gather.md`
**Does not implement:** a command that reconciles a blocked Activation; any change to what `ambiguous_retry` means, to its derived default, or to what a resume accepts; keeping the output of a step no slot claims.

## 1. What is wrong

- A command whose Runtime grants `network` has the effective `ambiguous_retry` `unsafe`. Interrupted, it holds the run, and no command releases it. The default is right; its silence is not.
- Every refusal of a resume, a report, or a `why` over a recorded run says "GraphInstance admission did not complete, so no entry ran". That is true of `invoke` only.
- A Gather that counts only `changes` resolves as approved when a reviewer crashes.

## 2. Decisions

- **A report, not a refusal.** `unstated_ambiguous_retry`: a command Summon that declares no `ambiguous_retry` and whose effective value is `unsafe`. Stating either value removes it, since `"unsafe"` is then the author's decision. It is acknowledged with `true` like every report that occurs once per node.
- **The machine code stays.** Refusals over a recorded run keep `graph_instance_admission`; only the text changes, to the reason itself.
- **The refusal names the way on.** A blocked resume names the Summon, says to start a new run, and names the declaration that would have allowed the replay.

## 3. Implementation

### Step 1: Tests first

- [x] The report occurs for a networked Summon that states nothing, through its own or the default Runtime, and not for one that states either value, an offline one, or a boundary Summon
- [x] It is acknowledged by its node, and it has a stable code
- [x] A refused resume says neither that admission failed nor that nothing ran, and a blocked one names the Summon and the declaration
- [x] A refused `invoke` still says that no entry ran

### Step 2: Grammar and diagnostics

- [x] `unstated_ambiguous_retry` in the acknowledgement vocabulary, the report kinds, and the topology diagnostics

### Step 3: Refusals over a recorded run

- [x] A separate error kind for them, used by resume, `report`, `show`, and `why`

### Step 4: Examples and documents

- [x] The networked examples state `ambiguous_retry`
- [x] `docs/authored-surface-schema.md`: the report, the author's rule for a networked step, and counting failed members; `docs/effect-ambiguity-and-retry-semantics.md`: AR-02 names the report

### Step 5: Validation

- [x] The live-run Ritual is reported by `giwri check` and, interrupted, is refused in the new words
- [ ] Architecture checks, formatting, pedantic Clippy with warnings denied, workspace tests, and `scripts/coverage.sh`
