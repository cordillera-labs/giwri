# Plan: Refuse a File Slot at a Fresh Directory, and Loop Correctly over No Members

**Date:** 2026-12-29
**Status:** Complete
**Scope:** Two authoring traps the agent trials of the mapped-expansion surface found: the documented examples bind a `create` scope at the path of a file they mean to write, which can never succeed; and the `feature-loop` example asks for changes forever when there is nothing to review.

**Consumes:** `agent-plans/2026-12-28-runtime-expansion-and-gather.md`
**Does not implement:** the run headline and step-output reading of `agent-plans/2026-12-29-run-verdicts-and-step-output.md`; any change to the authored grammar, to what a recorded Ritual means, or to how a recorded run is read or resumed.

## 1. What is wrong

A `create` or `scratch` binding makes a fresh **directory** at its path. `binding = [{ kind = "create", path = "/result.json" }]` with `slots.result = { path = "/result.json", kind = "file" }` therefore makes a directory named `result.json`: the payload cannot write the file, and the slot is `kind_mismatch`. Validation accepts it, and seven examples in `docs/authored-surface-schema.md` are written that way.

`feature-loop` says `approved = { all = "approve" }` and `changes = { fewer-than = "100%", of = "approve" }`. With no members the first is false and the second true, so `implement` retries until its budget is spent although no review objected.

## 2. Decisions

- **Refusal, not a report.** `slot_at_fresh_directory`, located at the slot: a `file`, `json`, or `collection` slot whose path equals, or contains, a `create` or `scratch` scope of the same Summon. A `tree` slot there is correct.
- **Authoring only.** The rule holds a Ritual read from the project's files (`check`, `validate`, `graph`, `invoke`, `ritual record`). A pinned Ritual is not held to it, so a run recorded before the rule still reads and resumes. It is not a change to what the document means, so `giwri_schema` stays `0.6.0`.
- **Count what objects.** `feature-loop` counts objecting reviews, `changes` or a failure: `approved` is fewer than one, `changes` at least one. They are exact complements at every membership, so no members approve. `outcomes.none = "vacuous"` is equally correct, but leaves `all` and `any` with a `cohort_coverage_unexamined` report.

## 3. Implementation

### Step 1: Tests first

- [x] Each of `file`, `json`, `collection`, for `create` and `scratch`, at and above the scope, is refused and located; a `tree` slot, a slot inside the scope, and an `edit` of a file are accepted
- [x] The refusal is located in the fill that wrote it, and a parent recorded with no fill is held to it
- [x] Live loading refuses it; loading the same text as pinned accepts it; `ritual record` refuses it
- [x] `feature-loop` with no groups delivers without another attempt

### Step 2: The refusal

- [x] The rule, its code, and the live callers

### Step 3: Examples and documents

- [x] The seven documented examples and the worked example bind the directory that holds the file
- [x] The binding rule, the empty-membership advice, and `feature-loop` with its README

### Step 4: Validation

- [x] Architecture checks, formatting, pedantic Clippy, workspace tests, coverage
