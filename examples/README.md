# Runnable examples

Each directory holds complete Ritual documents and a README explaining what
it demonstrates, how to run it, and which questions to ask the recorded history
afterward. Every example is written on the consumer-declared `0.6.0` surface:
a Summon declares what it reads and when it runs, and no Summon names its
successors. The walkthroughs that share project state are ordered;
`bounded-review`, `feature-loop` and `parallel-tests` are standalone.

| Example | Demonstrates |
|---|---|
| [`real-codex/`](real-codex/) | Implementation loop driven by Codex or Claude Code, with formatting, Clippy and tests in a fail-fast group, a review that can send the change back, and an accepted change merged into the project; and a separate Codex review loop |
| [`bounded-review/`](bounded-review/) | An invocation-bounded review loop: loop state selected by the engine, parallel branches joined by their consumer, a gate's outcome labels admitting the next visit or the exit, a continuation-only Summon, and a handled exhaustion |
| [`composed-feature-loop/`](composed-feature-loop/) | One Ritual from three files: a parent with `build` and `test` Alcoves, filled through `giwri.toml` by two imported Rituals that also run on their own, with runs pinned to the fill texts |
| [`feature-loop/`](feature-loop/) | Three nested loops with fresh budgets per outer round, a fail-fast test group, code reviews fanned out over a collection and gathered with count outcomes, previous-visit inputs, and handled and unhandled exhaustion |
| [`parallel-tests/`](parallel-tests/) | A CI-shaped run: every test suite as its own step, several at once, gathered into one pass or fail |
| [`hermetic-hello/`](hermetic-hello/) | An OCI-realized Runtime executing under the real sandbox, with retained provenance |
| [`secret-delivery/`](secret-delivery/) | A declared payload secret resolved through engine-private authority, and the truthful refusal when none is configured |
| [`least-authority/`](least-authority/) | Three Runtimes with three authority envelopes: each Summon receives only what its own Runtime declares |
| [`boundary-summons/`](boundary-summons/) | The mutable/immutable boundary: instance `project.capture` feeds ordinary work, a later explicit Capture re-observes mutable state, a Vigil checks the selected immutable artifact, and Publish is a no-Waking sink |

The Boundary Summons example is intentionally causal rather than merely a
syntax sampler. The graph distinguishes the GraphInstance admission snapshot
from a later explicit Capture, keeps the build artifact immutable through the
Vigil, and orders Publish after that check without turning mutable filesystem
state into an implicit data dependency. That later Capture's slot is
deliberately never consumed as data — a causal-only checkpoint, in contrast to
the dual-input Vigil in the `ci-pipeline` example in
`docs/authored-surface-schema.md`, which consumes both of its immutable
inputs.

## Prerequisites

- `giwri` installed from the Debian package (which also installs the sandbox
  helper and its AppArmor profile), or a workspace build with the helper
  reachable. Verify the host can sandbox at all before starting:

  ```sh
  giwri invoke --help   # the binary is installed
  ```

- Network access to the Runtime provider for the first run: most examples
  use `docker.io`, while `real-codex` uses Nix and requires network access
  for the agents and Rust dependencies. Realizations are cached under the
  project's engine root.

The small standalone examples ship a `giwri.toml` and are initialized
projects of their own. `real-codex` instead runs from the initialized project
you want it to work on, such as the GIWRI checkout. Use `giwri init` once at
that project root and review its Capture grant before running. GIWRI captures
the project and materializes private views for its Wakings; a separate
checkout or project is not needed to isolate their filesystem changes. The
nearest initialized project root is resolved upward, and its `.giwri/` holds
execution history and Waking scratch.

No example is a tracked Ritual, so each run answers the history-association
question with `--unlinked`. Run interactively without it, `giwri invoke` asks.
To link runs to a revision history, `giwri ritual track ritual.toml --name <alias>`
and declare the binding it prints in `giwri.toml`; later runs of a semantically
identical file then link automatically.

## Checking before running

`giwri check ritual.toml` lists what each example leaves unhandled — a
Summon failure no Summon of the Ritual repairs, an exhaustion no Summon
claims — and
every example acknowledges those reports in its `[ritual.acknowledge]`
table, so `giwri check --strict ritual.toml` passes (it exits 3 on any
report that is not acknowledged).

## Asking about what happened

Every example ends with recorded history, and the point of GIWRI is that the
history answers questions:

```sh
giwri --json invoke ritual.toml --unlinked        # the outcome names every leaf and the fact it is a leaf of
giwri why activation 'activation:<uuid>'         # how it was admitted, what it read, which Waking resolved it
giwri report --latest                             # the recorded outcome of the run just invoked
giwri show --latest                               # every step of it, and what each kept
giwri show --latest <step>                        # one step's slots, standard output and error
giwri graph 'graph_instance:<uuid>'               # the run overlaid on the definition it pinned
giwri graph 'definition-text:b3:<hex>'            # that definition's static topology, from the store
giwri why graph-instance 'graph_instance:<uuid>'  # every Activation and Waking of the run
giwri why waking 'waking:<uuid>'                 # everything one attempt's records say
giwri why runtime-resolution <record-id>          # what one provider operation recorded
```

An interrupted run is not quiescent until `giwri resume` finishes it: its
outcome lists a settled fact that a waiting Summon may still consume as
`unclaimed`, not as a leaf, and classifies it once nothing more can run.

`why activation` takes an outcome leaf's `activation:<uuid>` as printed (a
bare UUID is still accepted), and it and `why waking` print every identity
typed, so the Waking and GraphInstance they name paste straight into the
next question. There is no
event stream, so the `--json` outcome's leaves and `why activation` are the
way in. Nothing in these reports is
reconstructed from the live run: it is all read back from the durable
records.

## Debugging a run: `feature-loop`

Four questions take you from "what happened" to "why", each answered from
the run's records under the definition it pinned. The outputs below are from
a real run of `feature-loop` with its defaults, with each identity's UUID
shortened to `…`.

**1. What happened?** `giwri report --latest` (or
`giwri report 'graph_instance:…'` for an earlier run) draws the run as a tree
of its loops and their visits. With `--verbose` it also names the leaves, and
every claimant the frontier closed with its first failed check:

```text
  leaf execution_continuation:…: branch succeeded
    success leaf 'deliver' at root: activation:…
    closed claimant 'split' (when) at prep#1/implement#1
      alternative 0: the condition on 'test_shards' is false: it settled 'resolved' with outcomes [fail]
```

**2. Why did a Summon run, or not, in each visit?**
`giwri why summon split --instance 'graph_instance:…'` lists every
scope it was admitted in, with the recorded admission, and every scope it was
not, with its claimant class and the check that failed:

```text
summon 'split' of graph instance graph_instance:…
branch execution_continuation:…: quiescent
  split at prep#1/implement#1: not admitted (when), closed
    condition_false: the condition on 'test_shards' is false: it settled 'resolved' with outcomes [fail]
  split at prep#1/implement#2: admitted (when), settled resolved as activation:…
    admitted (when) in prep#1/implement#2 by AdmissionDecision admission_decision:…
      alternative: 'test_shards' outcome in [pass]
      anchored on group_result:… (test_shards)
      ...
```

`code_reviews`, the expansion, and `code_review`, its template, answer the
same question; the template lists one admission per member.

**3. Where did its inputs come from?** `giwri why activation 'activation:…'
--trace` follows each pin back through its producer, and through a group's
or Gather's result to the members it counted, and from a member's item to the
expansion and the collection it was mapped from, down to invocation values, the admission
Capture, state seeds and visit counters. Each fact appears once:

```text
  code_review["core"] at prep#1/implement#3: activation:… (continuation execution_continuation:…)
    input 0 expansion.item: given expansion_instance:… (code_reviews at prep#1/implement#3), from expansion_item
    input 1 implement.work: same_visit activation:… (implement at prep#1/implement#3)
  code_reviews at prep#1/implement#3: expansion_instance:… (continuation execution_continuation:…)
    input 0 split.groups: collection activation:… (split at prep#1/implement#3)
  implement at prep#1/implement#3: activation:… (continuation execution_continuation:…)
    input 0 implement.state.work (state, previous): previous_visit activation:… (implement at prep#1/implement#2)
    input 2 test_shards.disposition: previous_visit group_result:… (test_shards at prep#1/implement#2)
    input 7 implement.iteration.number: visit_number, from visit_counter
  ...
  implement at prep#1/implement#1: activation:… (continuation execution_continuation:…)
    input 0 implement.state.work (state, initial): given, from state_seed project.capture
  ...
  prep at prep#1: activation:… (continuation execution_continuation:…)
    input 0 prep.state.feedback (state, initial): given, from state_seed invocation.brief
```

**4. What used a result?** `giwri why fact 'gather_resolution:…'` (or
`'activation:….notes'` for one slot) lists what consumers recorded about it.
No fact names its consumers; the answer is read off their admissions, so on a
branch that is still running it is the use *so far*
(`so far: branch not quiescent`), with the claimants that could still claim
it:

```text
fact gather_resolution:… (code_review_results at prep#1/implement#2) in graph instance graph_instance:…
branch execution_continuation:…: quiescent
  used by activation:… (implement at prep#1/implement#3, anchor)
  used by activation:… (implement at prep#1/implement#3, evidence 0)
  used by activation:… (implement at prep#1/implement#3, input 6 code_review_results.population)
```

`why exhaustion`, `why group-result` and `why group-stop` take the typed
identities the overlay (`giwri graph 'graph_instance:…'`) prints. With
`--argument impl_rounds=1`, `why exhaustion` says:

```text
  loop 'implement' exhausted at prep#1/implement#1 (budget 1)
  decision point group_result:… (test_shards)
  visit prep#1/implement#2 refused: visit_budget: the next visit would pass the loop's budget of 1
  claimed by activation:… (escalate at root, anchor)
```

and `why group-stop` on attempt 1's fail-fast stop:

```text
  group 'test_shards' stopped at prep#1/implement#1
  stopped by activation:… (integration_tests at prep#1/implement#1): resolved [fail]
  cancelled activation:… (unit_tests at prep#1/implement#1)
  settled activation:… (e2e_tests at prep#1/implement#1): resolved [pass]
  led to GroupResult group_result:… [fail]
```

`giwri graph ritual.toml --summon split` is the static counterpart:
what the Summon needs, what needs it, each case's potential claimants, and
its loops and groups. Every question takes `--json` for its versioned
protocol document, and refuses an identity of another family with
`id_kind_mismatch`.
