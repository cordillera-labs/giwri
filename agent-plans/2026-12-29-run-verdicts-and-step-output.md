# Plan: Honest Run Verdicts and Readable Step Output

**Date:** 2026-12-29
**Status:** Complete
**Scope:** How the CLI says a run ended, and how a person or an agent reads what one step produced. Both are read-only presentation of history that is already recorded: no record, digest, admission rule, or leaf classification changes.

**Consumes:** `agent-plans/2026-12-28-runtime-expansion-and-gather.md`, `docs/cli-presentation-and-machine-contract.md`
**Does not implement:** any authored-surface change; a new leaf class; editing or re-running a step; showing output while the step runs; the smaller findings of the same trials (naming a duplicated Expansion key, the wording for interrupted runs, `resume` taking a run's identity).

## 1. What the trials found

Six agents, three Haiku and three Sonnet, authored or diagnosed Rituals through the sandboxed CLI on 2026-12-29.

- **The headline misleads.** All 15 runs that the four authoring agents made said `ritual succeeded … 0 failures; 0 exhausted` and exited 0. In two, every review had failed. In two, the fix loop had used its last round with files still rejected.
- **Output is hard to reach.** Reading one step's file took `report`, `why activation`, `why waking`, `publish <digest> --to`, then `cat`. Two of the three Haiku agents never read any output with a `giwri` command; the third searched `.giwri/store/objects` by hand. One could not see the 53 bytes of standard error (`can't create review.json: Is a directory`) that explained its every failure.
- `why` says `nonzero_exit` without saying which exit code.

The headline counts **leaves**, the facts nothing claimed. A Gather claims its members' failures, and `when = { exhausted = "fix" }` claims the exhaustion, so neither is a leaf. The classification is right: the Ritual did handle them. The sentence is wrong, because a reader takes "succeeded" to mean that nothing went wrong.

## 2. The verdict

### 2.1 Rule

`succeeded` is said only when every leaf is a success **and** nothing in the run's final state went wrong. Otherwise a run whose leaves all succeeded says `finished`, and then what went wrong:

```text
ritual finished: 3 of 3 review-file failed
ritual finished: fix ran out of rounds (3 of 3)
ritual finished: 1 of 4 review-file failed; fix ran out of rounds (3 of 3)
ritual succeeded
ritual failed: 0 of 1 end succeeded; build failed (exit 2)
```

"Went wrong" is read from recorded facts only, never from an authored outcome name, as `docs/cli-presentation-and-machine-contract.md` already requires:

- an Activation or Expansion site that ended with a disposition other than `resolved`, or a loop that ended exhausted;
- **in the last visit of every loop around it.** A test suite that crashed on attempt 1 and passed on attempt 3 is a retry that worked, and is not mentioned;
- not a member that a fail-fast stop cancelled: the group's own result says why.

A review that answers `reject` is a valid answer. The headline does not mention it, and the tree shows it.

### 2.2 Where it appears

One function decides the verdict, and `invoke`, `resume`, `report`, `status`, and `list runs` all use it. Today `report.rs` and `run_tree.rs` each word it. The tree marks `finished` with `✗`/`x`, so a list of runs shows which to open. "1 successes" goes away.

`--json` keeps every member it has and gains `outcome.went_wrong`: the failed steps, each with its scope, disposition, exit code, and the count of members, and the exhausted loops with their budgets. It is present only when it is not empty, so protocol version 2 stands. (The proposal called it `handled`. It also names what failed in a run that did not succeed, so `went_wrong` is the true name. The overlay's branches carry it too.)

### 2.3 Exit status (owner decision O1: **A**, 2026-12-29)

| Option | `finished` exits | Trade |
|---|---|---|
| **A (recommended)** | 0, or 3 under a new `invoke --strict` and `resume --strict` | A Ritual that handles a failure on purpose still passes in CI, and a caller that wants to know asks. `check --strict` already uses 3 this way. |
| B | 3 always | Nobody can miss it, but `escalate`-style Rituals would never exit 0 again. |
| C | 0 always | Simplest, but scripts must read `--json`. |

## 3. `giwri show`

```text
giwri show <graph-instance> [<step>] [--slot <name> | --stdout | --stderr] [--try <n>]
giwri show --latest [<step>] …
```

- **No step:** every step that ran, one line each: visit path, member key, disposition, exit code, and the names and sizes of what it kept.
- **A step:** the same facts for that step, followed by its text outputs. Each small file slot and each kept stream is printed under a heading. A tree or a population is listed by path and size.
- **A selector:** exactly that value's bytes on standard output and nothing else, so it can be piped. For a tree or a population, the selector takes a path inside it: `--slot population/0001/value`.

**Naming a step.** The spelling the tree already prints: `implement` is its latest visit, `implement#3` and `prep#1/implement#3` a particular one, and `review-file[div.py]` one member by its key. A name that matches several members lists them. A name that matches nothing is refused with the names that exist.

**What it may show.** Only what the history kept. A stream no slot claimed and nothing kept says so, with the reason `why` already gives. A step whose Runtime declares secrets keeps no streams by default, and `show` does not change that. An output whose bytes are gone says they are no longer in the project's store: no record distinguishes a release from a loss.

**Printing safely.** The headed view caps each value at 64 KiB, says what it left out, and escapes control characters, so a step cannot drive the reader's terminal. The selector form writes the exact bytes. A value that is not UTF-8 gives its size and digest in the headed view.

**Reading while a run is active.** `show` uses `RegistrySnapshot`, as `why` does, and creates and repairs nothing.

**Where people find it.** A run that did not simply succeed ends with the command for the first thing that went wrong: `giwri show graph_instance:… review-file[div.py]`. `why` prints the exit code, and points to `show`.

**Owner decision O2 (2026-12-29):** a new command, `show`. `giwri report <run> <step>` would add no command, but `report` is about the shape of a run and never prints payload bytes.

## 4. Implementation checklist

### 1. Tests first

- [x] Verdict: all members failed and claimed by a Gather; some failed; an exhausted loop that was claimed; both; each says `finished` and names them
- [x] Verdict: a failure in an earlier visit of a loop, or of an outer loop, that a later visit repaired says `succeeded`; a cancelled fail-fast member is not named
- [x] Verdict: renaming every authored outcome changes no verdict
- [x] Verdict: `invoke`, `resume`, `report`, `status`, and `list runs` agree on one history; several branches keep one verdict each
- [x] Exit status per O1, and `outcome.went_wrong` present and absent
- [x] `show`: each naming form, an ambiguous name, an unknown name, an unknown slot, `--try` out of range
- [x] `show`: file, json, collection, tree, population, claimed and unclaimed streams; discarded, released, and missing values each say which
- [x] `show`: control characters are escaped in the headed view and exact with a selector; the cap says what it left out; non-UTF-8 content
- [x] `show`: answers while a run holds the registry, and changes no file
- [x] `why`: the exit code beside `nonzero_exit`

### 2. The verdict

- [x] One verdict function over the runtime overlay, with the last-visit rule
- [x] Both renderers and the lists use it; the old sentences go
- [x] `outcome.went_wrong`, and exit status per O1

### 3. `giwri show`

- [x] Step naming over a recorded run, shared with the tree's spelling
- [x] The three views, and the reader over the content store
- [x] The pointer after a run that did not simply succeed, and the exit code in `why`

### 4. Documents

- [x] `docs/cli-presentation-and-machine-contract.md`: the verdict, `went_wrong`, exit status, `show`
- [x] The expected output in the examples' READMEs

### 5. Validation

- [x] Repeat the two failed trial runs: the headline names the failures, and one `show` prints the 53 bytes
- [x] Architecture checks, formatting, pedantic Clippy, workspace tests, coverage, `cargo clean`

## 5. Owner decisions

Both recommendations were accepted on 2026-12-29, and execution authorized.

- **O1:** a `finished` run exits 0, and `--strict` gives 3.
- **O2:** `giwri show` is a new command.
