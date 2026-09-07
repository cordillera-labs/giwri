# Engineering constraints and local gates

GIWRI is small enough to establish structural discipline before legacy exceptions exist. The repository therefore treats some repository rules as executable constraints rather than prose conventions.

The goal is not to maximize the number of lints. A check earns its place when it names a concrete failure mode, can be enforced with acceptably low ambiguity, and gives an actionable failure.

These **repository rules** are deliberately narrower than GIWRI's architecture-conformance obligations. A repository rule recognizes a forbidden source/repository shape mechanically; its challenge test proves the rule still recognizes representative valid and forbidden fixtures. An **architecture test** instead exercises implementation behavior against a normative semantic claim, possibly through restart, real-kernel, provider, or durability evidence. The two may appear in the same aggregate quality gate, but they are not the same kind of proof.

The current inventory and evidence taxonomy for architecture tests lives in [`architecture-test-contract-assessment.md`](architecture-test-contract-assessment.md).

## Repository rules are code when they can be precise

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

The current rule is enforced by `scripts/rules-check.sh`.

## Filesystem layout is progressive disclosure

The repository tree is part of GIWRI's architectural interface. A contributor or
agent should be able to narrow the context it needs by traversing the filesystem,
rather than by opening monolithic files or searching a flat namespace.

Directory depth should correspond approximately to conceptual depth. Top-level
modules should name major responsibilities. When one of those responsibilities
grows, keep its primary module as the readable surface and disclose subordinate
responsibilities beneath it:

```text
src/
  ritual.rs
  ritual/
    parsing.rs
    validation.rs
    normalization.rs
    tests.rs
```

The decomposition must carry information. Splitting a large file into
`waking_part1.rs`, `waking_part2.rs`, or `waking_misc.rs` changes file size
without improving architectural navigation. Likewise, introducing directories
only to satisfy a line-count target is not a successful repartitioning.

This principle applies to tests as well as production code: the path to the
evidence for a responsibility should usually begin at the same conceptual
boundary as the responsibility itself. It is currently design guidance rather
than a blocking architecture rule; a mechanical ratchet should wait for a
measured baseline and a rule that can distinguish meaningful disclosure from
arbitrary fragmentation.

## Typed lints: the dylint seed corpus

Rules that need type information live one tier above the textual rules
check, in the dylint library `lints/giwri_lints`, run by `scripts/dylint.sh`
and enforced in CI beside clippy. Running it needs `pkg-config` and the OpenSSL
development headers on the host, because building dylint's rustc driver reaches
`openssl-sys`; `scripts/dylint.sh` checks for both first and names what to
install, rather than letting the absence surface as build-script output. The
Cordillera Labs dev bootstrap installs them. Each lint is the mechanized residue of a
review finding and cites its motivating incident in its own documentation. The
corpus: `discarded_storage_result` (a storage, effect, or verification outcome
discarded with `let _ =`; PR #40 finding CWD-F1); `env_empty_fallback` (absent
environment variables collapsing into empty strings); `effect_result_swallowed`
(a storage or effect `Result` swallowed into a fallback by `unwrap_or_default`
/`unwrap_or`, or dropped by a bare `.ok()` statement; the swallow sibling of the
first rule); and `dropped_verification_report` (a verification report computed
as a bare statement and never consulted). The last three are ported from the
corpbook ESLint corpus. A sanctioned exception is
spelled beside the code it excuses —
`#[cfg_attr(dylint_lib = "giwri_lints", allow(<lint>))]` with a justification
comment — inert under ordinary builds and greppable. New lints follow the same
loop the rules check uses: incident, rule citing the incident, valid
and forbidden fixtures under `lints/giwri_lints/ui/`.

## Supply-chain gate

Dependency additions are reviewed mechanically rather than by an honour-system
sentence. `deny.toml` at the repository root drives `cargo deny check` (locally
and in CI, beside clippy and dylint): it fails on RustSec advisories and yanked
crates, restricts licenses to an explicit allow-list, bans external wildcard
version requirements and unknown sources, and warns on duplicate versions. A new
or changed dependency that trips any of these is a deliberate decision — widen
the allow-list, or record an exception — not a silent inclusion. This mechanizes
the PR #40 dependency-surface review findings (the `[New Dependency]` notes).

`lints/giwri_lints` is excluded from the root workspace (its own
`[workspace]`, pinned to a separate nightly toolchain) and so is invisible to
the root `cargo deny check`, yet CI builds it and it carries its own
dependency graph — including a git dependency on rust-clippy's
`clippy_utils` at a pinned revision, needed for dylint to reach internal
clippy APIs. `lints/giwri_lints/deny.toml` gates that graph separately,
mirroring the root policy's advisories/bans/licenses/sources shape and
diverging only where that graph actually requires it (the pinned
rust-clippy git source under `[sources]`, and the small set of additional
licenses that graph carries); the quality CI job runs
`cargo deny --manifest-path lints/giwri_lints/Cargo.toml check` beside the
root gate.

`tools/complexity` is outside the root workspace for the same reason and is
gated the same way. It is a report-only development tool, which does not make
its dependency graph exempt: CI builds and runs it, so `tools/complexity/deny.toml`
holds it to the root policy's shape with an allow-list narrowed to the licenses
that graph actually carries, and the quality job runs
`cargo deny --manifest-path tools/complexity/Cargo.toml check` beside the other
two. The rule this states, once, for any future out-of-workspace member: a
dependency graph the repository builds is a dependency graph it answers for, and
excluding a crate from the root workspace excludes it from the root gate rather
than from the policy.

The permissive licenses those dependencies carry impose one obligation:
attribution. `scripts/attributions.sh` (cargo-about, config in
`packaging/about/`) generates `THIRD-PARTY-LICENSES.txt` — every shipped crate
and its license text — from the same accepted-license set as `deny.toml`. The
packaging CI job regenerates it fresh and the `.deb` installs it under
`usr/share/doc/giwri/`, so a distributed build carries its attributions. The
accepted-license set in `packaging/about/about.toml` is kept in lockstep with
`deny.toml`'s `allow` (plus the `OR`-alternatives cargo-about needs to resolve
dual-licensed crates — every identifier in `about.toml` must be either in
`deny.toml`'s `allow` list or an OR-alternative of a license that is, as
`about.toml` documents inline).

## The banned VCS persistence verb has one narrow exemption

`scripts/rules-check.sh` rejects the traditional VCS persistence verb (spelled out in the script) wherever it appears, case-insensitively, in GIWRI prose, identifiers, comments, and docs. Some third-party storage backends (for example redb and rusqlite) spell their own transaction-finalization API with that verb, and code calling into those APIs legitimately needs to write the identifier.

The exemption is deliberately narrow and purely mechanical: a line is exempt only when the verb appears as `.<verb>(` — a method call syntactically bound to some receiver — or as the verb's uppercase SQL-keyword form inside a double-quoted string literal. Both shapes are recognizable without judging intent.

This does **not** exempt any path, file, or crate wholesale. `crates/**/*.rs` remains fully in scope; an ordinary GIWRI comment written in prose using the banned verb still fails the check on the same line, even in a file that also contains an exempt third-party call elsewhere. The exemption only ever suppresses the specific line whose shape matches one of the two patterns above.

## The authored grammar has one home

`scripts/rules-check.sh` rejects a `TableReader::optional`/`required` call whose argument is a string literal anywhere under `crates/giwri-definition/src/` outside `grammar/`: an authored key spelled at the read site is a second definition of that key, and the one nobody thinks to update when the surface moves. The scan follows a call that `rustfmt` wrapped, so a literal on the line beneath `.required(` is caught the same as one beside it. It likewise rejects the project manifest's file name spelled in code anywhere under `crates/*/src/` outside `grammar/`, since that name is a document fact whose one home is `grammar::documents::PROJECT_MANIFEST`; prose may still name it, so comments are masked before that scan — both `//` lines, recognized only at line start or after whitespace so a `https://` scheme inside a string literal is still code, and `/* ... */` spans, across lines. Both rules walk the same file set through one helper and differ only in their content filter.

Both rules read a file's **production region** — every line above its first *top-level* `#[cfg(test)]` — because GIWRI's unit tests live in the same file as what they exercise and a fixture is authored prose, not a second definition. A file with no test module is production throughout, except one that is nothing but a test module (`tests.rs`, or anything under a `tests/` directory).

## Checks need evidence that they bite

A gate that has only ever been observed green has weak evidence behind it. When practical, every repository-specific check should have a representative valid fixture and a representative forbidden fixture. The invalid case should verify the expected diagnosis, not only a nonzero exit code.

A repository-rule guard that silently stops recognizing its target is worse than no guard because it creates false confidence.

This is the first layer of **Rule Witness Analysis**: preserve evidence that the rule can still detect a representative violation, then distinguish that synthetic challenge evidence from violations encountered in real proposed code.

The planned repository-facing interface is:

```text
giwri-dev rules check
giwri-dev rules challenge [RULE]
giwri-dev rules report
```

See [`developer-tooling.md`](developer-tooling.md) for the `giwri-dev` boundary and intended command surface. The deeper research methodology for longitudinal rule evidence belongs to Necro Engineering rather than GIWRI's product ontology.

## Test integrity: coverage is necessary, not sufficient

GIWRI's instrumented coverage gate currently measures workspace **library targets**.
It requires 100% function coverage, zero uncovered lines in the LCOV export, and
at least 99% region coverage; the one-point region allowance is a documented LLVM
instrumentation artifact in `scripts/coverage.sh`, not permission to leave known
behavior untested. Binary, kernel-policy, and package/integration behavior is
covered by explicit conformance and integration tests rather than being silently
conflated with the `--lib` coverage number. Execution coverage still does not
establish that an assertion can detect a defect.

Tests should therefore:

- assert behavior or an invariant rather than restating a declaration that changes with the implementation;
- establish relevant preconditions for absence assertions when they could otherwise pass because the subject never existed or the path never ran;
- fail loudly on setup faults rather than converting them into apparently clean tests;
- avoid early-return patterns that can report success without reaching the behavior under test;
- verify important regressions red against representative broken behavior when practical.

This is ordinary test integrity, not experiment-specific GIWRI semantics. More sophisticated mutation-witness analysis belongs to workflows and research tooling built on top of GIWRI.

### Test topology follows ownership

Test organization should make the repository easier to navigate, not merely move
test text away from implementation text.

**Unit tests** own private invariants and remain children of the module they test.
When the test body is substantial, prefer an external child module over a large
inline `#[cfg(test)] mod tests { ... }` block:

```text
src/
  ritual.rs
  ritual/
    tests.rs
```

with `#[cfg(test)] mod tests;` in `ritual.rs`. The child test module retains
access to its parent's private items through Rust's normal module privacy while
the primary implementation file remains readable. Tiny tests may stay inline
when extraction would add more navigation than it removes; large inline test
blocks are migration debt rather than the preferred steady state.

**Crate integration tests** belong to the crate whose public contract they prove.
Use Cargo's native `crates/<crate>/tests/` boundary and name integration test
crates by the contract under test rather than collecting unrelated behavior in a
single `integration.rs`:

```text
tests/
  ritual_contract.rs
  ritual_contract/
    fixtures.rs
    roundtrip.rs
    invalid_documents.rs
```

Each top-level file under `tests/` is already a separate Cargo integration test
crate. Module-specific integration evidence should stay at that granularity.

A **workspace-level system-test crate** is justified only when the behavior under
test is genuinely assembled across package boundaries — for example a
definition-to-execution-to-store-to-sandbox path. It is not the default home for
ordinary integration tests, and it must not become a giant miscellaneous test
crate that collapses the filesystem's information hierarchy.

Shared fixtures and harness code should likewise live at the narrowest coherent
responsibility boundary. A test should reveal what subsystem owns its evidence
from its path before a reader has to open the file.

Normal test execution and coverage are independent gates. CI and
`scripts/check.sh` run `cargo test --workspace --all-features` so unit,
integration, and doctest targets actually execute; `scripts/coverage.sh` then
measures the narrower instrumented library-coverage contract described above.

## Silence is not success

A successful check, a skipped check, and a check that never ran are distinct states. Local tooling and CI should make that distinction visible.

Diagnostics should identify the violated path/object/invariant whenever practical. `architecture violation` is weaker than `crates/giwri-core/src/utils.rs: generic module name 'utils' is forbidden`.

Host requirements are stated up front by the check that has them, not discovered
by the failures they cause. Node is named by `scripts/bootstrap-dev.sh` and the
duplication check's preflight; Git is held to a floor (currently 2.43, the
provenance observer's `ATTRIBUTE_SOURCE_SINCE`) by `scripts/require-git-floor.sh`,
run by `bootstrap-dev.sh`, `scripts/coverage.sh`, `scripts/check.sh`, and CI's
`test` and `coverage` jobs before any build. The
engine records no provenance from an older Git by design, and the provenance
tests hold the observer to answering about a real repository, so an older host
fails fourteen tests after a full instrumented build; refusing in seconds with
the floor and its reason is the legible form of that fact. A runner that does not
meet a named requirement is unsuitable for that job, and the preflight says so
where the job's log begins.

## Pre-record is a seatbelt; CI is authority

The repository hook exists for short feedback loops. It is bypassable and therefore cannot be the merge authority. `./scripts/check.sh` is the current local aggregate check; the intended long-term contributor interface is `giwri-dev check`. CI independently enforces merge invariants.

The hook is the fast head of the gate, by construction rather than by assertion: `.githooks/pre-commit` runs `scripts/pre-commit.sh` — the repository rules, the duplication check with its witness, and `cargo fmt --all --check` — and `scripts/check.sh` runs that same script first and then everything that needs a build (clippy, tests, coverage). A hook that costs the full gate is a hook nobody installs; this one runs no cargo build. Measured on the workspace at `7247f20` (2026-09-07, four cores): alias witness 1.0 s, rules witness 1.8 s, rules check 2.3 s, duplication witness 13.2 s (it runs the pinned scanner some fifteen times over planted trees, the one place the scanner's own behaviour is pinned), duplication check 4.4 s (scan 0.5 s, judge 3.5 s), `cargo fmt --check` 1.6 s — about 25 s end to end. `check.sh` warns when `core.hooksPath` is not `.githooks` (`scripts/bootstrap-dev.sh` sets it), so a checkout without the seatbelt says so where the gate begins. `--no-verify` remains the documented bypass.

Expensive or nonlocal checks should not be incorrectly narrowed merely to make a hook faster. The duplication check needs both sides of a clone rather than only the staged side, so the hook scans the whole working tree, not the index: a partially staged change is judged against files it does not include, which is the loud direction.

### A docs-only revision narrows what it is subject to, never what code is subject to

CI's `classify` job runs `scripts/ci-classify.sh` before the Rust jobs and answers `docs_only=true` or `docs_only=false`. The pattern list a change must fall entirely within to answer `true` -- `docs/**/*.md`, `agent-plans/**/*.md`, or a top-level `*.md` -- is declared once, in `scripts/lib/docs-paths.sh`, and not restated here; see it, and the plan behind it (`agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md`, rule 2), for the exact globs. That file is the single home for the question, shared with `scripts/rules-check.sh`, whose prose scan takes its pathspecs from the same place: the two cannot drift on which markdown files are documentation, and the one deliberate difference between them -- `agent-plans/**` is prose to the classifier and deliberately unscanned by the rules -- is stated there rather than inferred from two divergent copies. A change to that file is itself a change to the fast path, so the classifier refuses it rather than classifying it, as it does for its own source and witness. One exclusion is load-bearing enough to name: a docs path that is the argument of an `include_str!`/`include_bytes!` in any tracked `*.rs` file is code, not docs, no matter which pattern its path matches -- the workspace compiles that file in and can fail to build over it. The script derives this exclusion mechanically, by scanning every tracked `*.rs` file for the macro, rather than maintaining a list someone has to remember to update when a new coupling appears.

A change touching both docs and code is a code change; the fast path answers `true` only when *every* changed path is a docs path by the rule above. That is a statement about which checks a docs-only change's inputs can affect, not a narrowing of any check's authority: every gate that inspects code keeps inspecting every code change it always has, on every ref that is not a docs-only revision.

A job skipped by an `if:` guard reports as skipped, which is the visible, distinct-from-passed state this section's opening paragraph asks for -- not silence, and not a lowered bar. The classifier itself fails safe: an unresolvable base revision, an unrecognized event, or a diff the script cannot compute all answer `docs_only=false`, and a `classify` job that fails outright (a bad SHA, a checkout error, a defect in the script) sends every Rust job to the full gate rather than skip it, because a skipped job that ought to have run would satisfy a required check on a revision that was never actually inspected.

A second narrowing is deliberately excluded from this classification: which crates a code change's `test` job actually needs to re-run. Affected-crate incremental testing is a real further reduction of wasted work, but the workspace-wide coverage gate cannot be run over a subset without changing what it asserts, so it is deferred (see `DEFERRED.md`) rather than folded into this classifier.

### A superseded run releases its runner instead of finishing anyway

The workflow's `concurrency` group is keyed by ref *and* event class, so a re-push to a pull-request branch cancels the run it superseded -- a run that no longer describes the tip of the branch is not worth finishing. `main`, a `release/**` branch, a `v*` tag, and a `workflow_dispatch` are exempt from cancellation: each of those runs is either the sole authority for what a ref actually is (`main`) or may be mid-upload of a release artifact, and losing that work to a second push would be a regression, not a speedup. The event class is the second half of that guarantee: GitHub decides cancellation from the arriving run's `cancel-in-progress`, never from the value of the run already holding the group, so a dispatched run is protected from another event only by not sharing a group with it -- `cancel-in-progress` alone cannot say "cancellable by my own kind, not by yours".

### The local aggregate mirrors CI's git-floor preflight

`scripts/check.sh` runs the same `require-git-floor.sh` preflight in front of its `cargo test` invocation that CI's `test` and `coverage` jobs run in front of theirs, for the reason the "Silence is not success" section above already gives: an unsuitable host should be refused legibly in seconds, not discovered through a wall of test failures after a build. CI and the local aggregate must not diverge on which host they refuse.

## Rules are maintained software, not permanent law

Custom engineering rules can themselves become architectural sediment. This risk is especially high in agentic development: an automated review can identify a local problem, another agent can generalize it into a lint, and future agents will then optimize around that lint indefinitely.

Rule creation therefore needs the same skepticism as production code. An agent may propose a rule and produce its evidence package; permanent blocking authority should require deliberate review.

At minimum, a proposed blocking rule should make clear:

- the failure class it is intended to prevent;
- representative real examples or a convincing reason the risk is structural;
- why the condition can be recognized mechanically with acceptably low ambiguity;
- valid and forbidden fixtures;
- known false-positive boundaries;
- current repository hits;
- whether existing violations require a ratchet rather than an unconditional ban;
- expected maintenance and execution cost.

Longitudinal evidence should distinguish at least synthetic challenge witnesses, real field witnesses, relevant exposure, variances/waivers, false-positive reports, rule changes, and retirement. Zero field witnesses alone do not prove a rule useless: it may be deterring the pattern, irrelevant, or broken.

## Future ratchets

Potential later measured checks include duplication, cyclomatic/cognitive complexity, module size, dependency direction, dependency centrality, and architectural carrying cost. Their thresholds are deliberately not specified before GIWRI has enough code to measure.

Module-size measurement must distinguish implementation text from test text.
Extracting a two-thousand-line inline test module into `foo/tests.rs` is a real
navigation improvement, but it is not evidence that `foo`'s implementation
became less complex. Conversely, a size rule that counts the two together would
hide whether the implementation itself needs another meaningful disclosure
boundary. Any future module-size ratchet should report both dimensions and judge
repartitioning by responsibility, not raw file-count proliferation.

Complexity is now **measured** — as a report, not a gate — in three metrics side by side. `scripts/complexity.sh` computes **modified** and **classic** cyclomatic complexity per function with the in-repo `tools/complexity` (a small `syn` tool) and merges in **cognitive** complexity from `rust-code-analysis`; a report-only CI step (`continue-on-error`, never blocking) prints the distribution and the hotspots on every run. Report-only is not the same as silent about its own failures: the measuring tool exits non-zero when it could not read, parse, walk, or emit something, and the script surfaces that as a `WARNING` banner above the distribution so an incomplete dataset is never read as a complete one. The report itself still always exits 0. This is the "measure before setting a threshold" step the paragraph above prescribes.

Classic cyclomatic alone is a size proxy: it charges one decision per `match` arm, so a flat dispatch table (an error-code map, a `Display`, a decoder's tag `match`) scores as high as deeply nested code. **Modified** cyclomatic — McCabe's variant, the same one adopted elsewhere in the org's tooling — counts a whole `match` as a single decision, which is the difference between measuring difficulty and measuring line count (`definition_code` drops from 38 to 2). **Cognitive** complexity penalises nesting rather than counting branches. Reading the report, the two to watch are modified cyclomatic and cognitive; a function high on both (for example `parse` in `ritual.rs`) is genuinely dense, while one high on classic alone is usually reasonable dispatch. No threshold is enforced yet; adopting one is a separate decision made against the report, and would be set from the measured distribution rather than a style-guide number.

Duplication is now **measured and ratcheted** — as a report in CI, not yet a
gate. `scripts/duplication.sh` runs jscpd 5 (its Rust engine) over `crates/` at
8 lines / 60 tokens in mild mode, and `scripts/duplication-judge.py` judges the
resulting report against **two lines rather than one**. The ceiling fails the
check. The baseline in `scripts/duplication-baseline.json` is the second line: a
rise warns even far under the ceiling, so copy-paste creep has to be a sequence
of deliberate decisions rather than something nobody ever said yes to. A rise
warns rather than fails on purpose — two sites that read alike today may diverge
tomorrow, and a check that forces premature abstraction is worse than the
duplication it removes. A fall asks to be locked in. The ratchet turns one way:
`--update` refuses to re-record a number the check does not accept, because a
baseline names a state the check accepts. This is the freeze-new-violations,
burn-the-baseline-down shape the ratchet paragraph above prescribes. The ceiling
binds whether or not a baseline exists; an absent baseline disables the ratchet
and never the ceiling.

**The ceiling binds production clones, and its denominator is production lines.**
Four fifths of this workspace's duplicated mass is test-gated fixture prose,
where the parallel spelling is what makes each test readable on its own; gating
the total would either force fixture abstraction the repository does not want or
demand a line so slack it catches nothing. The total percentage, the clone count,
and the test-clone mass are always printed for the record. The denominator is
production (non-test) lines rather than every scanned line, so fixture growth
cannot quietly dilute the production number and loosen the ratchet.

The classifier that earns that split is sharper than "the first `#[cfg(test)]` in
the file", which misclassifies in both directions:

- a **test gate** is any `#[cfg(...)]` whose predicate carries a bare `test`
  token, so `#[cfg(test)]` and `#[cfg(all(test, target_os = "linux"))]` count
  alike, while `#[cfg(feature = "test-support")]` does not;
- a file's **test extent** opens at the gate attached to its test module — the
  attribute line, not the module line. A test-gated *helper item* earlier in the
  file does not reclassify the production code that follows it;
- a **whole file is test code** when a parent module declares it behind a test
  gate (`#[cfg(test)] mod runtime_fixture;` and kin, closed transitively) or it
  lives under a `tests/` tree. That list is derived from the parent
  declarations, never hand-kept;
- **loud-side default:** a clone is a test clone only when *both* sides are test
  code. One production side makes it a production clone, and a file the
  classifier cannot read counts as production — the failure mode is loud, never
  a quiet exemption.

Working with it: run `scripts/duplication.sh` (it is part of `scripts/check.sh`).
When a rise is the right call — the two sites really will diverge — record it
deliberately with `scripts/duplication.sh --update` and include
`scripts/duplication-baseline.json` in the change, so the next rise is measured
from there. When production duplication is genuinely parallel by design (a
conformance harness is the plausible case), add the path to the `ignore` array in
`scripts/duplication.sh` with its justification beside it — the same greppable,
justified, in-place shape the dylint corpus uses for its allow attributes.
**Raising the ceiling to make a run pass defeats the point of having one**, and
is not an exit from either of the two above.

The scan's sensitivity flags live in `scripts/duplication.sh` and nowhere else.
They match the corpbook repository's jscpd settings deliberately, so the two
repositories' numbers stay comparable; that comparability is a manual invariant
to hold when touching them, not a checked one.

jscpd is this repository's first npm dependency, and it arrives the way the Rust
graph's tools do: a minimal `package.json` and `package-lock.json` at the
repository root, installed with `npm ci --ignore-scripts`, invoking the local
binary. A bare `npx --yes jscpd@X` is refused — it resolves its transitive tree
and platform binary from the network at check time with no integrity record.
This is an explicit, justified exemption from the supply-chain section above: the
npm graph carries no analogue of `cargo deny`, the graph is tiny (jscpd plus one
platform binary), and **the lockfile is the integrity boundary**. Revisit it if
that graph grows — and it is expected to: a future GIWRI website will likely be
a SvelteKit application, the corpbook stack. When real node tooling arrives,
adopt pnpm and a workspace at that point (its strict layout and shared store
earn their keep on a real dependency tree, and one package manager should own
the whole graph), fold this check's dependency into it, and give the grown graph
a supply-chain gate analogous to `cargo deny` rather than extending this
exemption. Node is a host requirement named by
`scripts/bootstrap-dev.sh` and by the check's own preflight, rather than
something CI discovers is missing.

The CI step is **report-only** (`continue-on-error`), with its witness test
(`scripts/duplication.test.sh`) run immediately before it, the way the
repository rules check's pair runs. Blocking authority is a separate, deliberate
decision carrying the evidence this document requires of any rule: failure
classes observed in the field, the classifier's known false-positive boundaries,
current repository hits, the ratchet shape, and per-run cost.

When persisted schema/store migrations arrive, transformations that claim reversibility or state preservation should be exercised against representative non-empty fixtures and compared after round trips. Destructive transformations should be explicit rather than smuggled into ordinary shape changes.

Custom checks themselves also accumulate maintenance cost. If the rule set becomes substantial, GIWRI should eventually measure rule firings, false positives, runtime cost, and age rather than assuming every historical safeguard deserves immortality.

> **What evidence says this still deserves to exist?**
