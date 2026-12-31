# GIWRI — Goblin Loop Engine

*Pronounced “Geary.”*

> *“Nothing is dead. It is merely cached incorrectly.”*
> — Skivrik Gravegrin, Senior Dependency Necromancer

GIWRI runs agent workflows, and anything else you can start from a shell, as
declared graphs with loops. Every step works in its own sandbox on its own copy
of your files, and everything a run did is recorded on disk.

- **Loops that end.** Go around `implement → test → review` until it passes or
  the budget runs out.
- **Your working tree is safe.** A step sees only the files and network access
  it declares. Nothing reaches your project until something publishes it.
- **Fan out and gather.** Run one step per item of a list, several at once,
  then decide on all the results together.
- **Stop and resume.** A killed run continues from the steps that finished. A
  step that declares itself deterministic is skipped when its inputs have not
  changed.
- **Ask why.** See what ran, what it read, why it ran, and what differs between
  two saved states of the project.
- **Local.** One Rust program on your machine. No server, no database to run.

## What it looks like

```toml
[ritual.summon.implement]
command = ["sh", "/work/implement.sh"]              # an agent, a script, anything
max_visits = { from = "invocation.attempts" }
again = { producer = "test", outcome = "fail" }     # try again when the tests fail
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

A workflow is a **Ritual** and a step is a **Summon**. The
[complete file](docs/using-giwri.md#a-complete-ritual) has a dozen more lines.
This is a run of it:

```text
implement  3 of 5
|- 1-2  <- test: fail
`- 3
  |- + implement
  `- + test: pass
```

## Try it

You need x86-64 Linux; the package is built for Ubuntu 24.04 or newer. Download
the `.deb` from [Releases](https://github.com/cordillera-labs/giwri/releases/latest), then:

```sh
sudo apt install ./giwri_*_amd64.deb
git clone https://github.com/cordillera-labs/giwri
cd giwri/examples/parallel-tests
giwri invoke ritual.toml --unlinked --max-in-flight 5
giwri report --latest
```

## Where to go next

- [Using GIWRI](docs/using-giwri.md) in your own project
- [Examples](examples/README.md), including [Codex and Claude Code loops](examples/real-codex/README.md)
- [Every key a Ritual can use](docs/authored-surface-schema.md)
- [All documentation](docs/README.md), the [roadmap](docs/roadmap.md) and the [changelog](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md)
- [The lore](docs/lore.md): Necroburough, Skivrik, and the thing under the boiler room

## Status

Early alpha. Commands, file formats and recorded history can still change, so
keep nothing in GIWRI that you cannot lose, and do not rely on its sandbox to
contain hostile code.

It is also the test subject for [Necro Engineering](https://github.com/cordillera-labs/necro-engineering):
deliberately destroying parts of a codebase to rebuild them better.

[Apache 2.0](LICENSE)
