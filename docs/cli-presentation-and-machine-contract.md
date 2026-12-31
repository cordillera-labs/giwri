# CLI presentation and machine output

GIWRI's human reports keep their labels meaningful without color. Terminal
color and Unicode markers are presentation aids: color is appropriate only on
an interactive terminal that supports it, and Unicode markers are used only
when the terminal reports UTF-8 support. `NO_COLOR`, `TERM=dumb`, redirected
output, and `--json` disable terminal styling; non-UTF-8 or redirected output
uses plain ASCII text.

`giwri report <graph-instance>` draws the run as a tree of its loops, their
visits, and the Activations and groups inside them, from the same runtime
overlay that `giwri graph <graph-instance>` serializes. A finished visit folds
to one line naming the facts that sent its loop round again, consecutive visits
with the same reason share a line, and only the latest visit of a loop is open.
Below the tree, every leaf that is not a success is named. `--verbose` adds the
leaves, unclaimed facts and claimants with their record identities, which
`--json` always carries.

`giwri report --latest` reports the project's most recent run without its ID:
it is the run that `giwri list runs` lists first, and its output, with or
without `--verbose` and with `--json`, is exactly what `giwri report <that-id>`
prints. `--latest` and an ID are mutually exclusive. `--verbose` needs a run,
an ID or `--latest`; without one it is a usage error (exit status 2). A project
with no recorded run is refused with exit status 1 and the `no_recorded_run`
error code, and nothing is created. Bare `giwri report` lists recent runs.

## How a run ended

`invoke`, `resume`, `report`, `status` and `list runs` say how a run ended in
the same words, which one function writes:

| Words | Symbol | Meaning |
|---|---|---|
| `succeeded` | `✓` | every end is a success, and nothing went wrong |
| `finished: 2 of 3 review failed` | `✗` | every end is a success, and the Ritual handled something that went wrong |
| `partly succeeded: 1 of 2 ends; build failed (exit 2)` | `✗` | some ends are successes and some are not |
| `failed: 0 of 1 end succeeded; build failed (exit 2)` | `✗` | no end is a success |
| `still open: …` | `●` | work remains, or a held step awaits reconciliation |
| `unfinished: …` | `?` | it has no end, and nothing is left to run |

In the tree's headline and in run lists, an open or unfinished run keeps its
shorter words (`in progress`, `running or interrupted`, `unfinished`).

*Went wrong* is a recorded fact about the run's final state: a step that ended
other than `resolved`, or a loop that ended exhausted, in the last visit of
each loop around it; and every end that is not a success, wherever it is. A
failure that a later visit followed is not named. Neither is a member that a
fail-fast stop cancelled. A declared outcome never counts, whatever its author
called it: a review that answers `reject` did its work. The words name three
such things and count the rest. The members of one expansion are one of them.

`--json` carries the same facts as `went_wrong`, in `report`'s and `invoke`'s
`outcome` and in each branch of the overlay. It is absent when nothing went
wrong:

```json
{
  "steps": [{ "node": "review", "scope": "", "disposition": "execution_failed",
              "exit_code": 2, "members": ["div.py", "mul.py"], "population": 3 }],
  "loops": [{ "entry": "fix", "scope": "fix#3", "budget": 3 }]
}
```

`invoke` and `resume` exit 0 when every end is a success and 1 otherwise, so a
run that finished exits 0. With `--strict`, a run that finished exits 3.

When something went wrong, `invoke`, `resume` and `report` print the command
that shows the first such step: ``See what it produced with `giwri show
graph_instance:… 'review[div.py]'` ``.

## What a step produced

`giwri show <graph-instance> <step>` prints how one step ended and what it
kept: its slots, and its standard output and error. `giwri show
<graph-instance>` lists every step that ran, with the names and sizes of what
each kept. `--latest` takes the place of the run in both: `giwri show --latest
<step>`. Bare `giwri show` lists recent runs.

A step is named as the tree names it. `fix` is its latest visit, `fix#1` and
`prep#1/fix#1` a particular one, `fix#1/test` a step inside a visit, and
`review[div.py]` one member by its key. The identity of its `Activation` also
names it. A name that several members share lists them.

`--slot <name>`, `--stdout` and `--stderr` write exactly that value's bytes and
nothing else, so they can be piped. For a directory, which includes a Gather's
`population`, the selector takes a path inside it: `--slot
population/0001/value`. `--try <n>` chooses an earlier try of a retried step.
`--json` gives identities, sizes and, for one step, the files of each
directory. It is refused with a selector.

`show` prints only what the history kept, and creates, repairs and changes
nothing. An output that is not there says why: the step wrote nothing to the
stream, or resolved and no slot claimed the stream, or did not make the slot;
or the bytes are no longer in the project's store. A long stream may have kept only its two ends. Then the
report says so between them, and a selector writes both ends and a note on
standard error.

Without a selector, each line of a value is indented under its heading, at most
64 KiB of it is printed, and control and text-direction characters are spelled
out, so that a step cannot drive the reader's terminal or pass for the report.
A value that is not UTF-8 gives its size and identity.

## The tree

Each symbol and color in the tree stands for something GIWRI recorded, never
for an outcome's authored name, which is printed as written:

| Symbol | ASCII | Meaning |
|---|---|---|
| `●` | `*` | admitted and not settled, including a held step (running or interrupted) |
| `✓` | `+` | resolved, whatever outcomes it declared |
| `⊘` | `-` | cancelled |
| `✗` | `x` | any other failed disposition, or an unsuccessful end |
| `?` | `?` | a Publish whose effect is ambiguous, or an unfinished branch |
| `↻` | `<-` | the evidence on which the loop's next visit was admitted |

"In progress" says that work remains in the recorded history. It does not say
that a process is alive: an interrupted run reads the same until it is resumed.
"Running or interrupted" says the same of a held step: its records cannot tell
whether it is still running or was interrupted. A step with an external effect
is not run again automatically after an interruption.

A step that was attempted more than once says so: `try 2 of 3` while it is not
settled, and `3 tries` once it is. The first number counts recorded Wakings, so
a step that waits to try again shows the attempts it has made. The second is
the total its Summon's `retry` permits. It is left out without a policy, and
when the replay of an ambiguous last attempt goes past it. In the overlay the
Activation carries them as `attempts`, `{ "made": 2, "permitted": 3 }`, which is
absent when there was only one attempt.

A step answered from an earlier result, with no process, says `reused`. Its
symbol is the one its result gives, because a reused step was admitted and has a
result: it is never called skipped. Below the tree, one line counts them, as `3
of 9 steps reused earlier results`, and `invoke` and `resume` print the same line
after the verdict. A step here is a settled Activation, so each loop visit and
each expansion member is one. The line is absent when nothing was reused.
`giwri show <step>` says that nothing ran, and gives the command that shows the
step that made the result.

In `--json`, `outcome` and each branch of the overlay carry the count as
`reused`, `{ "steps": 3, "of": 9 }`. A run of several branches has one for each
branch and none of its own. The overlay's Activation and `show`'s step name the
`ActivationResolution` the result came from as `reused_from`. Each is absent when
nothing was reused.

`giwri status` and `giwri list runs` (and a bare `giwri report`, which lists the
same runs) show each recent run on one line, newest first: the standing that
`report` gives the run's headline, with the same symbol, words and color, then
the Ritual's name, then the run's identity. A run with several branches gives
`N branches` in place of a standing, as the headline does, since the standing
of a run with several branches is given by each branch's own section.
The standing comes from the same code that draws the headline, and an outcome's
authored name never affects it. The line is placed as drawn: a color terminal
shows its colors unchanged, and neither the Ritual's name nor the identity
restyles it. A run whose recorded history cannot be read
keeps its line, with `(recorded history could not be read)` in place of the
standing, and the list still succeeds. The history is read once for the whole
list. A project with no history lists nothing, and listing creates no state.
The `--json` output of these commands carries the identities alone and is
unchanged.

The machine-readable `--json` envelope is currently protocol version 2,
versioned by `protocol_version`.
Consumers should reject or explicitly handle versions they do not support.
JSON contains no terminal control sequences. Project-state payloads identify
the absolute resolved project root and whether it came from upward discovery
or an explicit `--project` argument. A failure before project resolution has
no resolved-project context; a failure after resolution retains it.

The top-level field is `project`, for example:

```json
{
  "protocol_version": 2,
  "project": { "root": "/work/product", "resolution": "discovered" },
  "payload": {}
}
```

Project discovery starts at the process working directory and walks upward to
the nearest initialized root. An explicit `--project` path takes precedence
and must itself be initialized. Project-state commands include `status`,
`capture status`, `list`, `report`, `show`, bare `invoke`, and `ritual status`.

`giwri ritual status <parent>` describes the current parent and imported fill
definitions. Contract members are compared structurally and differences are
reported with the affected fill path. Existing definition identities identify
whole definitions; they are not contract digests. This view is read-only and
does not change the composition refusal. Historical runs remain pinned to
their recorded composition.

Each `alcove_fills` entry names its `alcove`, the `parent` (`path`,
`normalized_definition_identity`, `contract`), and the `fill`. The fill's
`state` decides its other members; a member that does not apply is absent, not
null:

| `state` | Other members |
|---|---|
| `untracked`, `unselected` | none |
| `missing_binding` | `alias` |
| `missing`, `unavailable` | `path` |
| `malformed` | `path`, `reason` (`invalid_definition`, or `no_contract` with `normalized_definition_identity`) |
| `matches` | `path`, `normalized_definition_identity`, `contract`, `history` |
| `mismatch` | as `matches`, and `differences` |
