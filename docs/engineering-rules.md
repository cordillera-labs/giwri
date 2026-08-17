# Engineering constraints and local gates

GIWRI is small enough to establish structural discipline before legacy exceptions exist. The repository therefore treats some architecture rules as executable constraints rather than prose conventions.

The goal is not to maximize the number of lints. A check earns its place when it names a concrete failure mode, can be enforced with acceptably low ambiguity, and gives an actionable failure.

## Architecture rules are code when they can be precise

If a repository invariant can be recognized mechanically without guessing about intent, GIWRI should prefer a checked rule over an honor-system sentence in a style guide. A narrow rule that reliably rejects one dangerous shape is better than a broad heuristic presented as architectural truth.

**Blocking rules** describe shapes the repository has decided are invalid. They should start as errors when the tree is clean. **Heuristics** identify code worth inspection but can produce legitimate hits. They should begin as measurements or warnings, with thresholds chosen from observed project data rather than aesthetics.

If a useful blocking rule arrives after legacy violations already exist, prefer a ratchet: freeze new violations, burn the baseline down, then remove the baseline. Do not create a permanently ignored wall of warnings.

## Module names declare responsibility

Every module name should communicate why its contents belong together.

The following exact module/file/directory names are forbidden beneath Rust `src/` trees:

```text
util
utils
helper
helpers
```

That includes forms such as `utils.rs`, `helpers/mod.rs`, and `utils.test.rs`.

These names define code by the fact that somebody found it useful rather than by a coherent responsibility. They create low-friction dumping grounds, attract unrelated dependencies, and become difficult to decompose precisely because callers from many domains accumulate around them.

Prefer purpose names such as `formatters`, `time`, `paths`, `digests`, `identities`, `serialization`, `diagnostics`, or `process` when those are the actual responsibilities.

Names such as `common`, `shared`, or `misc` may deserve scrutiny for the same reason, but they are not currently forbidden. A future ban should be justified by an observed failure mode rather than by expanding a naming blacklist reflexively.

The current rule is enforced by `scripts/architecture-check.sh`.

## Checks need evidence that they bite

A gate that has only ever been observed green has weak evidence behind it. When practical, every repository-specific check should have a representative valid fixture and a representative forbidden fixture. The invalid case should verify the expected diagnosis, not only a nonzero exit code.

An architecture guard that silently stops recognizing its target is worse than no guard because it creates false confidence.

## Test integrity: coverage is necessary, not sufficient

GIWRI requires 100% line, function, and region coverage for executable Rust, but execution coverage does not establish that an assertion can detect a defect.

Tests should therefore:

- assert behavior or an invariant rather than restating a declaration that changes with the implementation;
- establish relevant preconditions for absence assertions when they could otherwise pass because the subject never existed or the path never ran;
- fail loudly on setup faults rather than converting them into apparently clean tests;
- avoid early-return patterns that can report success without reaching the behavior under test;
- verify important regressions red against representative broken behavior when practical.

This is ordinary test integrity, not experiment-specific GIWRI semantics. More sophisticated mutation-witness analysis belongs to workflows and research tooling built on top of GIWRI.

## Silence is not success

A successful check, a skipped check, and a check that never ran are distinct states. Local tooling and CI should make that distinction visible.

Diagnostics should identify the violated path/object/invariant whenever practical. `architecture violation` is weaker than `crates/giwri-core/src/utils.rs: generic module name 'utils' is forbidden`.

## Pre-commit is a seatbelt; CI is authority

The repository hook exists for short feedback loops. It is bypassable and therefore cannot be the merge authority. `./scripts/check.sh` is the local aggregate check; CI independently enforces merge invariants.

Expensive or nonlocal checks should not be incorrectly narrowed merely to make a hook faster. A future duplication check, for example, generally needs both sides of a clone rather than only the staged side.

## Future ratchets

Potential later measured checks include duplication, cyclomatic/cognitive complexity, module size, dependency direction, dependency centrality, and architectural carrying cost. Their thresholds are deliberately not specified before GIWRI has enough code to measure.

When persisted schema/store migrations arrive, transformations that claim reversibility or state preservation should be exercised against representative non-empty fixtures and compared after round trips. Destructive transformations should be explicit rather than smuggled into ordinary shape changes.

Custom checks themselves also accumulate maintenance cost. If the rule set becomes substantial, GIWRI should eventually measure rule firings, false positives, runtime cost, and age rather than assuming every historical safeguard deserves immortality.

> **What evidence says this still deserves to exist?**
