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

A run's history is associated with each bound Ritual's Grimoire, so track the
three Rituals first. Each `track` reports the stanza to add to `giwri.toml`;
put the reported Grimoires into the shipped stanzas, keeping the parent's
`fill`.

```sh
giwri ritual track rituals/build.ritual.toml --name build
giwri ritual track rituals/test.ritual.toml --name test
giwri ritual track rituals/sdlc.ritual.toml --name sdlc
```

A parent is tracked and recorded where nothing fills it: it passes only the
checks it can pass alone, against each Alcove's contract. It can be checked
as a whole, run, or graphed only with its fills bound.

Then, with the installed `giwri` and the normal sandbox:

```sh
giwri check --strict --project giwri.toml rituals/sdlc.ritual.toml
giwri --json awaken rituals/sdlc.ritual.toml
```

With the defaults:

| Attempt | What runs |
| --- | --- |
| 1 | The build fails, so `implement` runs again; `test` never runs |
| 2 | The build passes; the integration suite fails, the group stops, and `test: fail` |
| 3 | Everything passes, and `deliver` is the run's one `success` leaf |

A fill also runs on its own. Its contract inputs then read the captured
project:

```sh
giwri --json awaken rituals/build.ritual.toml
```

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
