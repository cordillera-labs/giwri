# Plan: Say which steps reused an earlier result

**Date:** 2026-12-31
**Status:** Complete
**Scope:** How `report`, `invoke`, `resume`, `show` and their `--json` say that a step was answered from an earlier run instead of being run. Read-only presentation of facts that are already recorded: no record, digest, reuse rule or authored surface changes.
**Consumes:** `docs/cli-presentation-and-machine-contract.md`, `2026-12-29-run-verdicts-and-step-output.md`
**Does not implement:** saying which input changed when a step did run again; any change to what is reused; `status` and `list runs`; the desktop application.

## Why

`reuse = "exact"` lets a step be answered from an earlier result, with no process. That is the main reason to run checks through GIWRI, and `giwri report` does not show it. A reused Clippy and one that ran for a minute both read:

```text
+ clippy
```

The fact is recorded, and `giwri why activation <id>` states it, but only one step at a time and only by identity. GIWRI's trial on its own checks needs a script that asks `show` and then `why` for each of its nine steps to count them.

`giwri show` has a related gap. For a reused step that has no slots, such as a check, it says only `It kept no output.`, not that nothing ran.

## Decisions

1. **The word is "reused", never "skipped".** `docs/control-execution-semantics.md` says there is no `skipped` Activation: a Summon that is never admitted has none. A reused step was admitted and has a result.
2. **The tree notes it on the step's line**, dimmed, where `3 tries` goes. The symbol stays `✓`, because the step resolved:

   ```text
   ✓ sources
   ✓ clippy  reused
   ```

   Members of an expansion that were reused fold apart from those that ran, by the rule that already folds members that ended alike.
3. **One line counts them** after the tree in `report`, and after the verdict in `invoke` and `resume`: `3 of 9 steps reused earlier results`. It is absent when none did. It is not part of the verdict, which says how a run ended and which `status` and `list runs` share. The total is every settled Activation, so each loop visit and each expansion member counts once.
4. **`show` says it in the heading**, and gives the command that shows the step that did the work: ``See the step that made it with `giwri show graph_instance:… activation:…` ``. The identity names one step exactly, where a name could mean another visit or member. A source is always a step that really ran, never another reused one, and the engine refuses to record a reuse whose source the history does not hold.
5. **`--json` gains optional fields, each absent when nothing was reused:**
   - `reused_from`, the source `ActivationResolution`, on the overlay's Activation and on `show`'s step;
   - `reused`, `{ "steps": 3, "of": 9 }`, in `report`'s and `invoke`'s `outcome` and in each branch of the overlay.

   Adding an optional field changes neither the protocol version nor the overlay schema number, as when `attempts` and `went_wrong` were added.
6. **It is read from the resolution's recorded basis**, the same fact `why activation` reads. It is never inferred from a missing attempt, since a Capture or Publish step has none either.

## Implementation checklist

### 1. Tests first

- [x] Tree: a reused step says `reused`; one that ran, a Capture, a Publish, and a step still in progress do not; a reused step with outcomes keeps them. In Unicode, ASCII and color.
- [x] Tree: an expansion with some members reused shows two lines, each with its count and keys.
- [x] Count: absent at zero; right with one, with loop visits and expansion members, and for each branch of a run with several.
- [x] `invoke` and `resume` print the count, and `status` and `list runs` stay exactly as they are.
- [x] `show`: a reused step says so, with its values. The command it prints works.
- [x] `--json`: the new fields appear for a reused step, are absent otherwise, and older payloads without them still read.
- [x] Agreement: for each step of a real run with reuse, `report`, `show` and `why activation` say the same.

### 2. The fact

- [x] Carry the substitution's source from the recovered branch to the overlay's Activation, read in one place.
- [x] Derive the counts from it for the overlay's branches and the outcome.

### 3. The words

- [x] The tree's note, and the count in `report`, `invoke` and `resume`.
- [x] `show`'s heading and command.

### 4. Documents and the trial

- [x] Update `docs/cli-presentation-and-machine-contract.md`, and give the reused line one sentence in `docs/using-giwri.md`.
- [x] Add it to `CHANGELOG.md` under the next version. It needs no change to recorded history.
- [x] Note in the trial's plan that `scripts/checks-trial.py` can get every step from one `giwri show --latest --json` once a published release has this. The trial pins 0.3.1, so the script stays as it is until then.

### 5. Validation

- [x] Architecture checks, formatting, pedantic Clippy, the complete workspace tests, and `scripts/coverage.sh`.
- [x] Run a Ritual twice with the built CLI and read the second report.
