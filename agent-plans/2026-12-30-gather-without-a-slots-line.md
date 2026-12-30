# Plan: A Gather Declares No Slots

**Date:** 2026-12-30
**Status:** Not Started
**Scope:** The authored form of a Gather. `slots.population = { kind = "collection" }` is required today, can be written only one way, and names the wrong kind for what a consumer reads. The line goes; what a Gather records and delivers does not change.

**Consumes:** `agent-plans/2026-12-28-runtime-expansion-and-gather.md`, `docs/gather-projection-and-materialization-semantics.md`
**Does not implement:** any other Gather output or richer projection; a change to the `collection` slot kind of a Summon; checking the elements of a collection where it is produced; reading history recorded under another `giwri_schema`.

## 1. What is wrong

```toml
[ritual.gather.all-reviews]
expansion   = "reviews"
member-slot = "review"
slots.population = { kind = "collection" }   # every Gather, exactly this
```

- The line decides nothing. A Gather without it is refused, and so is any other name or kind.
- The kind is untrue. A Summon's `collection` is one JSON array, delivered as a JSON file, and an Expansion can map it. A population is delivered as a directory (`index.json` and one numbered folder per member), and an Expansion refuses it.
- The refusal for `kind = "tree"` says that materializing a Gather is undefined. It has been defined since 2026-12-28.

After this plan a Gather is its `expansion`, its `member-slot`, and optional `outcomes`. Consumers still read `<gather>.population`.

## 2. Decisions

### 2.1 The schema version (owner decision O1)

`docs/authored-surface-schema.md` moves the version for a breaking change, and a build reads only its own version. That includes the definition text pinned in every recorded run. Tried on 2026-12-30: a build identical but for accepting `0.7.0` was pointed at a project whose runs were recorded under `0.6.0`.

| Command | Result for a `0.6.0` run |
|---|---|
| `status`, `list runs` | `recorded history could not be read` |
| `report`, `show` | refused: `unsupported schema version '0.6.0'` |
| `store stats`, a new `invoke` | work |

The loss covers every earlier run, with or without a Gather. `v0.1.0`, released 2026-12-25, writes `0.6.0`.

| Option | What happens | Trade |
|---|---|---|
| **A (recommended)** | Stay at `0.6.0`. An authored document that has the line is refused and told to delete it. Pinned and recorded text that has it still reads. | No history is lost and only Rituals with a Gather are edited. It is an exception to the version rule, because an author must edit a document that validated before. |
| B | Move to `0.7.0` (Ritual domain `0.5.0`). | Follows the rule as written. Every Ritual and `giwri.toml` changes its version line, and every existing run needs the old binary to be read. |

A is defensible because the document's meaning does not change, and no released build could run a Gather. `slot_at_fresh_directory` set the precedent on 2026-12-29: a rule that holds an author and not recorded text. The exception is written into the schema document, limited to a line that carried no choice.

The checklist below is for A. Choosing B replaces 2.2 and Step 3, and adds the version edits across fixtures, goldens, examples, and documents.

### 2.2 One meaning, one identity

- The normalized Gather record keeps its `slots` member as a constant. Every normalized-definition digest, golden, and recorded identity stays byte-identical, and a Ritual with the line and the same Ritual without it are the same definition. Only their `DefinitionText` digests differ.
- The parser accepts `slots` only as exactly `{ population = { kind = "collection" } }`. Anything else there is refused in authored and pinned text alike.
- The authoring rule is `gather_slots_declared`, located at the Gather's `slots`: "a Gather always has one output, 'population'; delete this line". It joins `Composition::check_authoring`, so `check`, `validate`, `graph`, `invoke`, and `ritual record` apply it, and in a fill it names the fill.

### 2.3 What a population is called

The documents describe a population as its own value: engine-produced, read only at a view `target`, delivered as the directory `mapped-expansion-runtime-semantics.md` fixes. They stop calling it a collection. The places that refuse a population today (`env`, `stdin`, an Expansion's `collection`, a Publish source, loop `state`) still refuse it, and any message that calls it a collection is corrected.

## 3. Implementation checklist

### Step 1: Tests first

- [ ] A Gather with no `slots` parses, validates, and runs, and its consumer reads the same directory
- [ ] The same Ritual with and without the line has one normalized-definition digest, and every committed digest and golden passes unedited
- [ ] An authored line is refused with its code, location, and instruction by each command 2.2 names, in a root document and in a fill
- [ ] A run pinned with the line reads in `report`, `show`, `why`, and `status`, and an interrupted one resumes
- [ ] A recorded Ritual revision that has the line still verifies
- [ ] `slots` with another name, another kind, a path, an unknown key, or nothing in it is refused, authored and pinned
- [ ] A population is still refused at `env`, `stdin`, an Expansion's `collection`, a Publish source, and loop `state`, and no message calls it a collection

### Step 2: Grammar and normalization

- [ ] `slots` is optional on a Gather, and the parsed Gather records only whether it was written
- [ ] The three refusals about Gather slot names, kinds, and absence become one, and the wording that says materialization is undefined goes
- [ ] Readers of a Gather's slot table (normalization, admission results, composition checks, `why`) use the one engine-defined output
- [ ] The normalized record keeps its constant member, and a comment says why

### Step 3: The authoring rule

- [ ] `gather_slots_declared`, its machine code, and its place in `check_authoring`

### Step 4: Fixtures, examples, and documents

- [ ] Remove the line from `examples/feature-loop`, the CLI fixtures, and inline test Rituals, except where the line is the point
- [ ] Change the generator in `spikes/admission-model` and regenerate its expectations; only authored text may differ
- [ ] `docs/authored-surface-schema.md`: the Gather section, the worked example and its byte-for-byte copy, and the O1 exception beside the version rule
- [ ] `docs/gather-projection-and-materialization-semantics.md`, `docs/mapped-expansion-runtime-semantics.md`, and `docs/gather-population-record-encoding.md`: the authored form and what a population is called
- [ ] `docs/semantic-value-and-slot-model.md`: a population is not a `collection`
- [ ] `DEFERRED.md`: checking a collection's elements where it is produced, so that a bad list fails its producer and not the Expansion

### Step 5: Validation

- [ ] Author and run one Ritual through the sandboxed CLI without the line, and read a run recorded before the change
- [ ] Architecture checks, formatting, pedantic Clippy with warnings denied, workspace tests, and `scripts/coverage.sh`
- [ ] Update the description of #229, which carries this change
