# composed-feature-loop

One Ritual made from three files. The parent, `rituals/sdlc.ritual.toml`,
implements until a build and three test suites pass. It does not say how to
build or how to test: each of those is an **Alcove**, a typed empty place the
parent declares by its contract alone. `giwri.toml` names the Ritual that
fills each Alcove, and a run composes the three into one graph.

This is a new Ritual in the feature loop's shape, not a mechanical split of
[`feature-loop/`](../feature-loop/). It keeps the implementation loop and the
fail-fast test group, and leaves out planning, review and the outer feature
round, so that the composition is what you read.

| File | What it is |
| --- | --- |
| `rituals/sdlc.ritual.toml` | The parent: the `implement` loop, the `build` and `test` Alcoves, and the exits |
| `rituals/build.ritual.toml` | Fills `build`: one `compile` Summon. On its own it builds the captured project |
| `rituals/test.ritual.toml` | Fills `test`: three suites in a fail-fast group. On its own it tests the captured project |
| `rituals/inline.ritual.toml` | The composition written out by hand, as a regression oracle |
| `giwri.toml` | The project: each Ritual bound, and `fill = { build = "build", test = "test" }` on the parent |

## What the composer does

- A fill's constructs are named under its Alcove: `compile` becomes
  `build/compile`, and the group becomes `test/suites`.
- The parent depends only on the contract. `build.artifacts` names the fill
  slot the contract maps it to (`build/compile.dist`), and
  `{ producer = "build", outcome = "fail" }`, `build.disposition` and an
  `after` name the contract's result producer.
- A fill reads `contract.<input>`, which becomes what the parent bound the
  Alcove input to. `test`'s `artifacts` input is bound to `build.artifacts`,
  so the suites read the build's output.
- Each fill keeps its own Runtime and diagnostic capture: the parent's
  default never reaches a fill's Summon.
- The Alcove's `when` (`test` waits for `build: pass`) reaches each of the
  fill's entries.
- A fill acknowledges its result producer's outcomes for when it runs on its
  own. Composed, the parent decides those, so the entries are dropped. The
  parent acknowledges `implement`'s timing-dependent reads of the test
  reports through the Alcove (`test.unit_report`), checked against the
  contract.

`inline.ritual.toml` is what the composer produces from these files. A test
checks that composing the three files yields exactly its parse, and another
that awakening either one records the same visits. The second is the
evidence; the first pins the composer's spelling.

## Running it

The shipped `giwri.toml` binds each Ritual to its path and names no
Grimoire, so nothing needs tracking first. With the installed `giwri` and the
normal sandbox:

```sh
giwri check --strict --project giwri.toml rituals/sdlc.ritual.toml
giwri --json awaken rituals/sdlc.ritual.toml --unlinked
```

Each untracked binding gets one warning that `giwri ritual track` starts its
history. The run is unlinked, like any run of a Ritual that has no history,
and no history is created for it.

With the defaults:

| Attempt | What runs |
| --- | --- |
| 1 | The build fails, so `implement` runs again; `test` never runs |
| 2 | The build passes; the integration suite fails, the group stops, and `test: fail` |
| 3 | Everything passes, and `deliver` is the run's one `success` leaf |

A fill also runs on its own. Its contract inputs then read the captured
project:

```sh
giwri --json awaken rituals/build.ritual.toml --unlinked
```

## Keeping history

Tracking is optional. To link runs to recorded revisions, track a Ritual and
add the `grimoire` (and, if you want a maintained continuation,
`default_bloodline`) that `track` reports to its existing binding. `track`
prints the stanza and never edits `giwri.toml`. Keep the parent's `fill`
when you add them.

```sh
giwri ritual track rituals/build.ritual.toml --name build
giwri ritual track rituals/test.ritual.toml --name test
giwri ritual track rituals/sdlc.ritual.toml --name sdlc
```

A tracked Ritual's run is associated with its one matching revision, so
`--unlinked` is no longer needed. `ritual status`, `record` and `snapshot`
refuse an untracked binding and tell you to run `track`.

A parent is tracked and recorded where nothing fills it: it passes only the
checks it can pass alone, against each Alcove's contract. It can be checked
as a whole, run, or graphed only with its fills bound.

## Pinned texts

A composed run pins its parent text and every fill text, and the identity of
the graph they compose to. Resuming it, reporting on it or graphing it reads
those texts, never the files: after editing or deleting a fill, or changing
`fill`, an existing run continues exactly as it began. Only a new run sees
the change.

`giwri graph <graph-instance>` renders a composed run as text. The JSON
topology and overlay documents of a composed definition are refused for now:
they are keyed by the parent's definition alone, which different fills
compose differently.
