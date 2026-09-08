# Plan: spike — can a dylint ui fixture exercise a local-crate-name exemption?

**Date:** 2026-09-08
**Status:** Complete
**Scope:** A bounded measurement, not a feature. It settles one factual question about `dylint_testing::ui_test` so that `agent-plans/2026-09-08-os-boundary-crate.md` phase 4 can name a mechanism instead of leaving one open. No production code changed; the throwaway lint and fixtures used to obtain the result were deleted before this file was committed.

## Question

The OS-boundary plan adds a lint that fires on a `std::process::Command` start method everywhere *except* inside the one crate that owns the boundary. The natural implementation of "except inside that crate" is a check on the crate being compiled — `cx.tcx.crate_name(rustc_hir::def_id::LOCAL_CRATE)` — rather than the definition-crate check `is_item` already performs on resolved `DefId`s. The repository's coverage discipline admits no unexercised branch, so the exemption arm needs a ui fixture that actually takes it. Can a `dylint_testing::ui_test` fixture be given a chosen crate name at all, such that a `LOCAL_CRATE` name check fires inside it?

## Answer

**Yes — by two independent mechanisms, both verified green.** A ui fixture's crate name is its file stem, so a fixture named `giwri_threshold.rs` compiles as crate `giwri_threshold`; and a `// compile-flags: --crate-name=<name>` header directive is honoured and reaches the lint, so a fixture may carry any crate name regardless of its filename. The attribute form is not required.

## What was run

Worktree, on `main` at `aa0ffd0`:

```
git -C /home/sonic/Projects/Alex/giwri worktree add -b spike/dylint-local-crate-exemption \
    /home/sonic/Projects/Alex/giwri-spike-dylint main
```

A throwaway lint `SPIKE_LOCAL_CRATE` was added to `lints/giwri_lints/src/lib.rs`, registered alongside the five real ones, with the whole of its body being the question:

```rust
fn check_expr_post(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
    if cx.tcx.crate_name(rustc_hir::def_id::LOCAL_CRATE).as_str() == "giwri_threshold" {
        return;
    }
    if let ExprKind::Lit(lit) = &expr.kind
        && let LitKind::Int(v, _) = lit.node
        && v.get() == 4242
    { /* span_lint_and_help(..., "spike: literal 4242 outside giwri_threshold", ...) */ }
}
```

Three fixtures, each containing exactly `fn main() { let _ = 4242; }`:

| fixture | crate name it should get | expected |
| --- | --- | --- |
| `ui/spike_control.rs` | `spike_control` | positive control — must fire |
| `ui/giwri_threshold.rs` | `giwri_threshold`, from the file stem | must be exempt (empty `.stderr`) |
| `ui/spike_flag.rs`, first line `// compile-flags: --crate-name=giwri_threshold` | `giwri_threshold`, from the flag | must be exempt (empty `.stderr`) |

`cargo test -- --test-threads=1 --nocapture` in `lints/giwri_lints`, first run with all three `.stderr` files empty:

```
running 8 tests
test [ui] ui/env_empty_fallback.rs ... ok
test [ui] ui/discarded_storage_result.rs ... ok
test [ui] ui/giwri_threshold.rs ... ok
test [ui] ui/effect_result_swallowed.rs ... ok
test [ui] ui/dropped_verification_report.rs ... ok
test [ui] ui/secret_value_hygiene.rs ... ok
...
test [ui] ui/spike_control.rs ... FAILED
test [ui] ui/spike_flag.rs ... ok

test result: FAILED. 7 passed; 1 failed
```

`spike_control.rs` failed exactly as intended — its empty expectation did not match the diagnostic it produced:

```
normalized stderr:
error: spike: literal 4242 outside giwri_threshold
  --> $DIR/spike_control.rs:2:13
   |
LL |     let _ = 4242;
   |             ^^^^
   |
   = help: spike
   = note: `#[deny(spike_local_crate)]` on by default
```

That is the discriminator. The lint demonstrably fires on this expression in a crate not named `giwri_threshold`; both `giwri_threshold.rs` and `spike_flag.rs` contain the identical expression and produced *no* diagnostic, so in both the `LOCAL_CRATE` name check matched. Had the file stem not set the crate name, or had `compile-flags` been ignored, those two fixtures would have failed the same way `spike_control.rs` did.

The invoked driver command line, from the failure report, confirms compiletest passes no `--crate-name` of its own for an ordinary fixture:

```
command: "/home/sonic/.dylint_drivers/nightly-2026-05-28-x86_64-unknown-linux-gnu/dylint-driver" \
  "ui/spike_control.rs" "-L" "/tmp" "--target=x86_64-unknown-linux-gnu" "--error-format" "json" \
  "-C" "prefer-dynamic" "-o" "/tmp/spike_control.stage-id" "-A" "unused" "--emit=metadata" \
  "-Zui-testing" "-L" "/tmp/spike_control.stage-id.aux"
```

`rustc`'s own default therefore applies: the crate name is the source file stem.

Blessing `ui/spike_control.stderr` with the text above and re-running gave a fully green suite:

```
running 8 tests
test [ui] ui/env_empty_fallback.rs ... ok
test [ui] ui/dropped_verification_report.rs ... ok
test [ui] ui/giwri_threshold.rs ... ok
test [ui] ui/discarded_storage_result.rs ... ok
test [ui] ui/effect_result_swallowed.rs ... ok
test [ui] ui/secret_value_hygiene.rs ... ok
test [ui] ui/spike_control.rs ... ok
test [ui] ui/spike_flag.rs ... ok

test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.28s
EXIT=0
```

Supporting reading, consistent with the result: `dylint_testing` 6.0.4 drives `compiletest_rs` 0.11.2 in `Mode::Ui`; that version parses a `compile-flags` name-value directive (`compiletest_rs-0.11.2/src/header.rs:465`) and sets `--crate-name` itself only for the rustfix path (`src/runtest.rs:2637`, `--crate-name=fixed`), never for ui.

The pinned toolchain `nightly-2026-05-28` was already installed; nothing about this environment obstructed the measurement.

## Mechanism

Prefer the **file-stem** mechanism: name the exemption fixture after the crate, with a fixture that would otherwise trigger.

```
lints/giwri_lints/ui/giwri_threshold.rs          # crate name giwri_threshold -> exempt
lints/giwri_lints/ui/giwri_threshold.stderr      # empty
```

```rust
// ui/giwri_threshold.rs — this file compiles as crate `giwri_threshold`, so the boundary
// crate's own exemption applies and nothing here is flagged.
fn main() {
    let _ = std::process::Command::new("/bin/true").status();
}
```

It requires no directive, is self-documenting once the convention is stated in a comment, and it is the same convention rustc's own ui suite uses. Note the crate name is the *underscored* form: a crate declared `giwri-threshold` in `Cargo.toml` has `crate_name` `giwri_threshold`, and the fixture filename must match that.

The **header** mechanism is the fallback when the fixture name is wanted for something else, and it works identically:

```rust
// compile-flags: --crate-name=giwri_threshold
fn main() {
    let _ = std::process::Command::new("/bin/true").status();
}
```

Either way the exemption fixture must be its own file — a crate name is a property of the compilation, so one fixture cannot hold both the violating and the exempt case. The positive control lives in a separately-named fixture with a populated `.stderr`.

## Consequence for the plan

`agent-plans/2026-09-08-os-boundary-crate.md` phase 4's last checklist item currently ends: *"State the mechanism the in-crate fixture uses to exercise the location exemption, since every existing lint's exemption case is the attribute form rather than a location rule."* That open question is now closed and the item should say what to do rather than what to decide. Suggested replacement:

> - [ ] Test the lints as the library's existing ones are tested, covering a violation, a call inside the crate itself, and a domain type whose method shares a name with an execution verb. Exercise the location exemption with a ui fixture whose **filename is the boundary crate's underscored name** (`ui/giwri_threshold.rs`, empty `.stderr`): a dylint ui fixture's crate name is its file stem, so a `crate_name(LOCAL_CRATE)` check matches inside it. Measured on the pinned nightly, both this and the `// compile-flags: --crate-name=` header form, in `agent-plans/2026-09-08-dylint-local-crate-exemption-spike.md`. The exemption therefore stays a location rule; it does not have to fall back to the `#[cfg_attr(dylint_lib = ...)]` attribute form the five existing lints use.

Two smaller consequences worth carrying into the plan:

- Phase 2's "add no entry point that has no caller" reasoning extends to the lint: the exemption arm is a branch the coverage discipline expects exercised, and it now has a cheap way to be.
- The lint should compare against the crate name it will actually see. Write the check against the underscored symbol (`giwri_threshold`), not the hyphenated package name, and pin that in a `sym!`/`as_str()` comparison with a comment saying why the two spellings differ.

## What this spike did not settle

- **Phase 4's test-target question (checklist item on `--all-targets`).** A `LOCAL_CRATE` name check does *not* separate a crate's library from its own unit tests — both compile as the same crate name — but it also does not exempt an integration test under `tests/`, which compiles as a crate named for *its* file stem. So "exempt the boundary crate" and "exempt test targets" are different predicates, and the roughly twenty deliberate `Command` call sites in tests elsewhere in the workspace are untouched by the mechanism measured here. The candidate for that leg is a session-options check (whether `--test` was passed) rather than a crate-name check; it was out of scope and is unmeasured.
- **Whether the real lint's receiver-type resolution works**, on `Command` or on a domain type that happens to have `status`/`output`. This spike used an integer literal deliberately, so that the only thing under test was the crate-name plumbing.
- **Behaviour under `scripts/dylint.sh` against the workspace**, as opposed to under the ui harness. The exemption is the same `tcx` query in both, but that was not run.
- **`aux-build` crate naming.** Auxiliary crates were not exercised for this; the existing `ui/auxiliary/giwri_store.rs` shows the definition-crate route works there, which is a different question.
