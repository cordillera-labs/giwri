# Using GIWRI

How to run a Ritual in your own project, look at what it did, and get the result
out. The [examples](../examples/README.md) are the quickest way to see each
feature; [the authored surface](authored-surface-schema.md) defines every key.

## The words

| Word | Meaning |
|---|---|
| Ritual | a workflow, one TOML file |
| Summon | a step in it |
| Waking | one attempt at running a step |
| Capture | the saved copy of your project a run starts from |
| Publish | writing a result back to ordinary files |

## Set up a project

```sh
giwri init              # once, in the project root: writes giwri.toml
giwri capture status    # what a run would copy, and what it leaves out
```

A new project captures nothing. Add the paths your Ritual needs to
`capture.include` in `giwri.toml`, and leave out credentials and build caches.

## A complete Ritual

This one runs `implement.sh` and then `test.sh` from your project, up to five
times, until the tests pass. Each round continues from the files the last one left.

```toml
giwri_schema = "0.6.0"

[ritual]
name = "fix-until-green"
entries = ["implement"]
default-runtime = "tools"

[ritual.runtime.tools]
source = { oci = "docker.io/library/busybox:latest" }

[ritual.argument.attempts]
kind = "json"
shape = { type = "integer", min = 1, max = 10 }
default = 5

[ritual.summon.implement]
command = ["sh", "/work/implement.sh"]
max_visits = { from = "invocation.attempts" }
again = { producer = "test", outcome = "fail" }     # come back when the tests fail
state.work = { kind = "tree", initial = "project.capture", previous = "implement.work" }
input = [{ from = "implement.state.work", target = "/work", access = "read" }]
binding = [{ kind = "edit", path = "/work" }]
slots.work = { path = "/work", kind = "tree" }

[ritual.summon.test]
command = ["sh", "/work/test.sh"]
input = [{ from = "implement.work", target = "/work", access = "read" }]
outcomes.pass = { exit = 0 }
outcomes.fail = { exit = 1 }
```

A step runs when what it reads is ready, so nothing lists the order. It sees the
files under its declared paths and the image named by its Runtime. It has no
network unless the Runtime says `capabilities = ["network"]`.

## Run it

```sh
giwri check path/to/ritual.toml                 # mistakes, and failures nothing handles
giwri invoke path/to/ritual.toml --unlinked     # run it
giwri invoke path/to/ritual.toml --unlinked --argument attempts=3 --max-in-flight 8
```

- `--max-in-flight` is how many steps may run at once, up to 64. The default is 2.
- `--unlinked` skips [definition history](definition-revision-store.md). To keep
  the history of a Ritual's text, use `giwri ritual track <path> --name <alias>`
  and add the lines it prints to `giwri.toml`.
- `invoke` exits 0 when every branch ended well and 1 when one did not. `--json`
  prints a versioned machine report ([contract](cli-presentation-and-machine-contract.md)).
- `giwri list rituals` finds the Rituals in a project.

## Resume a stopped run

```sh
giwri status                                # says which runs were interrupted
giwri report --latest --verbose             # names the execution_continuation to resume
giwri resume 'execution_continuation:<uuid>'
```

Finished steps are not run again. A step with network access that was
interrupted blocks this unless it says `ambiguous_retry = "safe"`, because GIWRI
cannot know what it already did outside. `giwri check` reports steps that do not say.

## See what happened

```sh
giwri report --latest            # the run as a tree
giwri show --latest <step>       # what one step printed and produced
giwri why activation <id>        # why a step ran and what it read
giwri list runs
```

A step with `reuse = "exact"` that was answered from an earlier result says
`reused` in the tree.

[Debugging a run](../examples/README.md#debugging-a-run-feature-loop) works
through a larger one.

## Compare two states of the project

```sh
giwri capture                    # prints a tree identity
# change something
giwri capture
giwri diff <before-tree> <after-tree>
```

This does not use Git. It works while the captured content is still kept, and it
says so when it leaves out paths or text.

## Get the result out

A run never writes to your project by itself. A Ritual can end with a
[Publish step](boundary-summon-semantics.md), or you can publish a result by
hand: see `giwri publish --help`.

## Give a step more shared memory

A step gets 64 MiB of shared memory at `/dev/shm`. If one that uses it fails with
"no space left on device" or a bus error, ask for more:

```toml
shared_memory = "1GiB"
```

## Keep scratch files for debugging

Scratch files are deleted when a step ends. With `--retain-scratch-on-limit`,
`invoke` and `resume` keep them when a step is stopped for using too much
space, and print where they are and how to delete them.
