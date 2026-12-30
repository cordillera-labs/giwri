# parallel-tests

Runs every script in `tests/` as its own sandboxed step, several at once, and
fails the run if any of them fails. It is the shape of a CI job whose suites do
not depend on each other.

```sh
cd examples/parallel-tests
giwri invoke ritual.toml --unlinked --max-in-flight 5
```

`--max-in-flight` is how many steps run at once, from 1 to 64. **It defaults to
2**, so raise it to match your machine.

1. `list` writes a JSON array with one object per suite.
2. The `suites` Expansion runs `run_suite` once per object. The list is
   recorded first, so a resumed run covers the same suites and repeats none
   that finished.
3. The `results` Gather waits for all of them. A suite that crashed or timed
   out counts as a failure, because its outcome says so.
4. `report_failure` runs only when something failed. It prints which suites,
   and exits 1, so `giwri invoke` exits 1 too.

## When a suite fails

Add `exit 1` to one of the scripts and run it again:

```sh
giwri report --latest                 # which suites passed, failed or crashed
giwri show --latest report_failure    # every suite's outcome, as JSON
```

## Using it for a real project

- Set `source` to an image with your toolchain. A step sees that image and what
  it declares, and nothing else of the host.
- Add your sources to `capture.include` in `giwri.toml`.
- Build once in a step before `run_suite` and have the suites read its output,
  so they do not each compile the project.
- Steps have no network. A suite that needs it needs a Runtime with
  `capabilities = ["network"]`, and should state `ambiguous_retry`.
