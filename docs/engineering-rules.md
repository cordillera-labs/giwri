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
first rule); `dropped_verification_report` (a verification report computed
as a bare statement and never consulted); `secret_value_hygiene` (a secret
value type that derives `Clone` or stores a growable string buffer; PR #45
finding SEC-S1); `command_started_outside_threshold` (a `std::process::Command`
started with `spawn`/`status`/`output`, replacing this process's image with
`exec`, or given a group with `process_group`, outside `giwri-threshold`); and
`raw_process_syscall_outside_threshold` (a direct `nix` process-lifecycle call —
`kill`, `killpg`, `waitid`, `waitpid`, `wait`, or the `execv` family — outside
it). `env_empty_fallback`, `effect_result_swallowed`, and
`dropped_verification_report` are ported from the corpbook ESLint corpus. A sanctioned exception is
spelled beside the code it excuses —
`#[cfg_attr(dylint_lib = "giwri_lints", allow(<lint>))]` with a justification
comment — inert under ordinary builds and greppable. New lints follow the same
loop the rules check uses: incident, rule citing the incident, valid
and forbidden fixtures under `lints/giwri_lints/ui/`.

That list is prose and drifts; the registered list in
`lints/giwri_lints/src/lib.rs` is the inventory CI actually runs, and is
authoritative when the two disagree. The same holds for the rationale: each
lint's own documentation carries the full evidence package the rule-creation
requirements above ask for — the motivating incident, the closure argument for
its match set, the fixtures, the repository hits, and the cost — and is
authoritative when this document and that documentation disagree.

The two boundary rules join the corpus with the OS-boundary crate and are
described further below. Both exempt test targets, which is a scope statement
rather than a ratchet in disguise. Neither exempts macro-expanded code, and
`command_started_outside_threshold` reads an operation spelled as an associated
function — `Command::spawn(&mut command)` — or handed to an adapter as a value —
`map(Command::spawn)` — as the same operation as the method call it compiles to;
the syscall rule matches resolved free functions, which have no method spelling,
though the point-free one reaches them too. A boundary a `macro_rules!` wrapper
or a transcription can step over is not a boundary; the other expression- and
statement-level lints in the library do stop at expansion, because they are
rules about how a line was written rather than about which crate may touch the
kernel.

## The operating-system boundary has one home

`giwri-threshold` owns the mechanism of touching the operating system: the start
that waits out an `ETXTBSY` from an image somebody is still writing, the group
end that reaches a descendant the child forked away, and the non-reaping
question that keeps the identifier valid long enough for that end to be safe.
Every production execution of a `std::process::Command` goes through it. The
crate owns *how*; when a ceiling fires, whether a group is the right unit, and
what a breach is worth stay with the engine and the sandbox.

The filesystem is the crate's second subject, and the same subject underneath.
A path re-resolved between the question "what is there?" and the action "put
this here" can be redirected by a symbolic link swapped in during the gap,
exactly as an identifier reaped between the check and the signal can be reused
by an unrelated process; both are answered by holding a descriptor and acting
through the one that is held. So `giwri_threshold::anchored_walk` owns the
descriptor-anchored walk — an anchor opened once, every name resolved against it
by one component with `openat(O_NOFOLLOW | O_DIRECTORY)`, creation written
through the descriptor a descent produced, and nothing ever resolved twice.
Capture and Publish reach it from `giwri-engine`, and the sandbox helper reaches
it from the other side of the dependency edge, which is the whole reason it
lives here rather than in either.

What the walk does *not* own is which paths a caller may touch, what a collision
means, or what gets recorded: those stay in `giwri-engine`, with
`ReservedNamePolicy`, which knows what `.giwri` means to a project, and
`EnginePrivateLocation`, which knows which half of a path is somebody's claim
and which half is nobody's. The test that decides where an item belongs is one
question — does it know anything about GIWRI, or only about the kernel?

Group leadership is a parameter of starting rather than a property of it,
because `docs/execution-sandbox-isolation.md` records that GIWRI's two sandbox
backends end a Waking by different mechanisms on purpose. Only a
leadership-requesting start returns a `GroupLeader`, which can name a group; a
start that declines leadership hands back a `GroupMember`, which has no group to
name — which is what the helper's second stage and its payload need, since both
must stay reachable by the signal the engine's ceiling sends. Declining is
literal there: the declining start performs no process-group operation at all,
because inside a new PID namespace even restating the caller's own group is
refused with `EPERM` and would fail the helper's re-exec. The residue that
would otherwise follow — `process_group` is a builder setter with no way to
clear it, so a `Command` that asked once carries the request into every later
start — is answered by ownership instead: the leadership-requesting start
consumes its `Command`, so a value that asked cannot be started again as a
member.

Neither start hands back a `std::process::Child`. A `Child` carries `kill`,
`wait` and `try_wait` — a signal from a caller with no supervision duty, and two
collections that free the identifier a later signal might still be addressed to
— so returning one from the function the lint recommends would give away,
undiagnosed, both halves of the defect the crate exists to retire. Each handle
names the operations its own caller legitimately has instead.

Collecting the child is a consuming operation, and that is the whole of what
keeps the group end safe. A group can only be named through the leader that
leads it, and the leader ceases to exist at the moment the child is collected —
so a `SIGKILL` addressed to an identifier the kernel is already free to have
reissued is a use of a moved value, refused by the compiler, rather than an
ordering rule a reader has to know. The earlier shape handed out the child and
derived the group from a shared borrow, which rejected only the interleaved
form; the sequential reap-then-signal form borrowed twice in succession and
compiled, and that is precisely the defect #95 had to fix by hand.

### Why a lint rather than a ratchet or a review habit

The invariant was already written down, in prose, and was re-implemented anyway
twenty-four minutes later by #95 — the fix for the very defect class the prose
described. The duplication ratchet could not see it either: the two bodies are
semantically identical and differ only in path qualification, which is exactly
the difference a clone detector cannot be asked to notice. So prose was tried
and failed inside half an hour, and the ratchet is structurally blind to this
shape; what is left is a rule the compiler holds.

It is not a ratchet in the sense this document prefers, and it is exempt from
that preference for the only reason that is a good one: there is nothing to burn
down. Every production site moved in the change that introduced the rules.

The incident in full, the burn-down arithmetic, and the disposition of the
repository's remaining sanctioned hits are on the lint declarations in
`lints/giwri_lints/src/lib.rs`, which is where they stay accurate.

### Why test targets are exempt

The rule does not apply to a witness. The invariant is about what GIWRI
*ships*, and a test that reaches the kernel directly — the `/bin/true`
capability probe in `crates/giwri-sandbox/tests/resource_ceiling_mechanisms.rs`
is the clearest — is exercising the boundary rather than crossing it carelessly.
Annotating twenty-two such sites with an `allow` would encode a false premise,
and a ratchet whose baseline could never reach zero is the permanently ignored
wall this document forbids. Exempting test targets states the rule's real scope
in one place instead of twenty-two.

The exemption also costs less than it looks like: `--all-targets` compiles a
library twice, once ordinarily and once as a test harness, so production code in
a crate that also has unit tests is still seen by the ordinary compilation.

The boundary-crate exemption is a separate predicate implemented separately, and
each has its own ui fixture. Both dispositions, and the limits of identifying
the boundary crate by name, are argued on `boundary_rules_suspended` in
`lints/giwri_lints/src/lib.rs`.

Identifying the boundary crate by name is what lets a ui fixture exercise that
exemption at all, a fixture's crate name being its file stem, and it means the
privileged identity is adoptable: a member that set `[lib] name =
"giwri_threshold"` would suspend both rules over its own code. That is not made
impossible — an author who means to opt out can write the inner `allow` the
repository already accepts — but it is made loud. `crates/giwri-threshold`
states the name rather than inheriting it, and `scripts/rules-check.sh` refuses
it to every other member.

### What the lint still does not reach

The syscall rule matches a closed set of resolved definition paths in `nix`, not
the modules that contain them, so a mechanism written against `libc` directly
resolves to neither rule. The set is closed by reading rather than by
construction: `nix` could grow a lifecycle entry point nobody adds to
`lints/process-lifecycle-syscalls.rs`, and nothing would say so. What that file
does close is the other direction — `giwri-threshold` compiles its paths against
the workspace's own `nix`, so a definition that moved or was withdrawn fails a
build instead of silently ceasing to match, which the lint's ui fixtures cannot
notice because they resolve `nix` from the pinned nightly's sysroot. A `fork`/`exec` pair assembled by hand is out of reach
for the same reason on the `libc` side, and on the `nix` side because
`nix::unistd::fork` is an `unsafe fn` that `unsafe_code = "forbid"` already
refuses outright — a stronger guard than a lint, which is why the syscall rule
deliberately does not name it.

`std::process::Child`'s own lifecycle methods are not reached either, and do not
need to be: `giwri-threshold` hands back handles of its own — a `GroupLeader` or
a `GroupMember` — rather than a raw `Child`, so the operations no caller should
have are not in the vocabulary a caller is given. That is a type boundary rather
than a lint, and it is the stronger of the two.

What is left is guarded by review and by the crate existing — the weaker guard,
recorded here so that a later reader knows it is the guard rather than assuming
the lint covers the class.

### Crate layering

Four crates carry a written charter, and each may name only the GIWRI crates that charter allows. `scripts/rules-check.sh` holds the workspace to the table, delegating the manifest parsing to `scripts/crate-dependency-check.py`.

| crate | may name | charter |
|---|---|---|
| `giwri-threshold` | nothing | the operating-system boundary, beside `giwri-domain` rather than beneath it |
| `giwri-domain` | nothing | the recorded nouns, the invariants that hold them true, and the canonical bytes they are identified by |
| `giwri-grammar` | `giwri-domain` | the two authored files as text, the relations over their tables, and the reserved vocabulary |
| `giwri-ritual` | `giwri-domain`, `giwri-grammar` | what a parsed Ritual means: its graph, its plan, its boundary, its document identity |

The threshold row is the oldest and its reasoning is the model for the rest.


`giwri-threshold` sits beneath every consumer that reaches the operating
system — Capture, Publish, and the sandbox helper all depend on it — which
makes it the crate a GIWRI type is always within one manifest line of. That
position is exactly what the module-naming rule above calls a dumping
ground: the lower a crate sits, the less friction there is for an author who
needs some GIWRI vocabulary to just add the dependency rather than move the
code that actually needs it down to where `giwri-threshold` already lives.
The crate's documentation states its own answer to that pressure — "beside
`giwri-domain`, not beneath it" — and `scripts/rules-check.sh` holds the
workspace to it: no dependency table in `crates/giwri-threshold/Cargo.toml`,
including a target-gated one or `dev-dependencies`, may name a package whose
name starts with `giwri-` or `giwri_`. A test that needs GIWRI vocabulary is a
test whose subject belongs in the crate that owns the vocabulary, not a
reason to weaken the boundary crate's own dependency table.

The rule reads what a dependency declaration actually resolves to, not merely
the key it is declared under: a member-level `package = "..."` rename is
resolved, and so is a `{ workspace = true }` entry, by following it into the
workspace root manifest's own `[workspace.dependencies]` table (a member-level
`package` on the inheriting entry still overrides the workspace-level one,
matching Cargo's own precedence). A rule that stopped at the member manifest's
own table would be walked past by exactly the same idiomatic renaming the
platform-crate alias below already uses for `nix`/`posix`.

**[Revised 2026-09-17]** The ban was scoped to `giwri-threshold` alone when it
was written, on the reasoning that `giwri-domain`'s comparable property — no
I/O at all — was already enforced by `scripts/portable-check.sh` compiling it
for a foreign target: a crate that does not touch the operating system fails to
build for a target with no matching filesystem or process model the moment it
depends on one that does. (See
`agent-plans/2026-09-09-anchored-walk-to-threshold.md`, decision D11, for the
scoping decision as originally made.) That argument covers purity and nothing
else, and the 2026-09-17 crate split needs the part it does not cover.
`giwri-grammar` is itself pure — no `std::fs`, `std::io`, `std::process` or
`std::net` anywhere in it — so `giwri-domain` depending on `giwri-grammar`
would cross-compile perfectly cleanly and the foreign-target check would pass.
Only a manifest check can refuse it, which is why the rule is now a table.

Four rows is still the scope, deliberately: the three crates
`docs/technical-spec.md` charters and the one that already carried a ban.
Whether `giwri-store`, `giwri-history` or `giwri-engine` should carry a row is
a later plan's question, because their charters are not written yet, and a
layering rule over a crate whose responsibility nobody has stated would be a
guess enforced as a law.

`scripts/rules-check.test.sh` fixtures cover a direct dependency, a
`dev-dependency`, a renamed dependency inside a target-gated table, and a
`{ workspace = true }` dependency resolved through a workspace-level alias —
each naming a GIWRI crate and each rejected. They cover each of the other three
rows accepting its permitted set and refusing the crate above it, and a crate
the table does not name going unchecked. They also cover a
`giwri-threshold` manifest that is not valid TOML at all, which the checker
reports as its own violation rather than reading as "no violations found"
because nothing else could be evaluated, and an unexpected failure in the
checker itself, which the surrounding script treats as a hard failure of the
whole check rather than folding into a swallowed exit code.

Each row carries its own diagnostic sentence, so a contributor who trips one
reads the charter they crossed rather than a generic layering message; the
threshold row's sentence is unchanged from when the rule was that crate's
alone. The current rule is enforced by `scripts/rules-check.sh`, which
delegates the manifest parsing to `scripts/crate-dependency-check.py`.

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

`apps/giwri-desktop/src-tauri`, the desktop application's Tauri host crate, is
the third such member and the largest: joining the root workspace would put the
whole Tauri dependency graph under the root's clippy, tests, 100% coverage gate,
dylint, portable check, packaging build, and `cargo deny`, and would make every
one of those jobs need the WebKitGTK development libraries. It is a satellite
workspace with its own `deny.toml`, narrowed to the licenses that graph actually
carries, and `scripts/desktop-check.sh` (locally and in CI's `desktop` job) runs
`cargo deny --manifest-path apps/giwri-desktop/src-tauri/Cargo.toml check`
beside the other three. Its **node** dependencies are answered for separately,
by `scripts/node-supply-chain.sh` (see the duplication section's account of the
closed npm exemption): the rule above is about dependency graphs, not about
which package manager resolves them.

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


### Routine advisory remediation

`.github/workflows/security-bump-dependencies.yml` audits both the locked pnpm
workspace and each of the **four** independently gated Cargo workspaces
(root, Tauri host, dylint, complexity) daily and on operator dispatch. It
opens or updates one review PR rather than merging dependency changes. pnpm
repairs are restricted to findings from the live high/critical advisory audit;
Cargo repairs target exact vulnerable, unsound, or yanked versions from a
structured RustSec report using conservative per-package `cargo update`
operations. The scripts never edit `deny.toml`, add advisory ignores, broaden
Cargo manifest ranges, or run a whole-graph dependency upgrade.

Every proposed graph is re-audited; pnpm requires a frozen lockfile install and
each Cargo workspace must satisfy its existing complete `cargo-deny` policy
and locked metadata resolution. An unreachable advisory source, malformed
report, or missing lockfile is a failure, never an assumed clean bill of
health. The job may propose partial safe repairs but fails visibly when
advisories remain. Its self-contained mocked tests run in repository preflight;
a green mock is evidence for control flow, not a replacement for the real
advisory and CI gates. The scheduled workflow activates only after it lands on
`main`.


## The banned VCS persistence verb has one narrow exemption

`scripts/rules-check.sh` rejects the traditional VCS persistence verb (spelled out in the script) wherever it appears, case-insensitively, in GIWRI prose, identifiers, comments, and docs. Some third-party storage backends (for example redb and rusqlite) spell their own transaction-finalization API with that verb, and code calling into those APIs legitimately needs to write the identifier.

The exemption is deliberately narrow and purely mechanical: a line is exempt only when the verb appears as `.<verb>(` — a method call syntactically bound to some receiver — or as the verb's uppercase SQL-keyword form inside a double-quoted string literal. Both shapes are recognizable without judging intent.

This does **not** exempt any path, file, or crate wholesale. `crates/**/*.rs` remains fully in scope; an ordinary GIWRI comment written in prose using the banned verb still fails the check on the same line, even in a file that also contains an exempt third-party call elsewhere. The exemption only ever suppresses the specific line whose shape matches one of the two patterns above.

## The authored grammar has one home

`scripts/rules-check.sh` rejects a `TableReader::optional`/`required` call whose argument is a string literal anywhere under `crates/giwri-grammar/src/` outside `vocabulary/`: an authored key spelled at the read site is a second definition of that key, and the one nobody thinks to update when the surface moves. The scan follows a call that `rustfmt` wrapped, so a literal on the line beneath `.required(` is caught the same as one beside it. It likewise rejects the project manifest's file name spelled in code anywhere under `crates/*/src/` outside `vocabulary/`, since that name is a document fact whose one home is `vocabulary::documents::PROJECT_MANIFEST`; prose may still name it, so comments are masked before that scan — both `//` lines, recognized only at line start or after whitespace so a `https://` scheme inside a string literal is still code, and `/* ... */` spans, across lines. Both rules walk the same file set through one helper and differ only in their content filter.

Both rules read a file's **production region** — every line above its first *top-level* `#[cfg(test)]` — because GIWRI's unit tests live in the same file as what they exercise and a fixture is authored prose, not a second definition. A file with no test module is production throughout, except one that is nothing but a test module (`tests.rs`, or anything under a `tests/` directory).

## The authored schema version is written once

`schema_version!()` in `crates/giwri-grammar/src/vocabulary/documents.rs` is the one place the authored `giwri_schema` version is written; `SCHEMA_VERSION` is its value and `schema_line!()` the whole `giwri_schema = "<version>"` line. Rust fixtures that need a valid document spell the line through those macros, so a version change does not touch them. `scripts/rules-check.sh` runs `scripts/schema-literals.py check`, which refuses a tracked `*.rs` string literal that spells the current version on a `giwri_schema` line, outside `scripts/schema-literals.keep`. The keep list names the literals whose version is the point: byte-for-byte copies of the schema doc's examples and layout goldens, each with its reason. `scripts/schema-literals.py convert` rewrites offending literals to the macros; every rewrite is checked to preserve the literal's value, and a second run changes nothing. Literals declaring another version are refusal tests and are left alone. TOML and JSON fixtures, shipped examples and the docs stay literal.

**A future breaking bump** (pre-1.0, a minor) is done in three steps, not by tooling:

1. Change `schema_version!()`, and add the new row to `SCHEMA_TABLE` and to the table in `docs/authored-surface-schema.md`.
2. `git grep -l '0\.6\.0' -- examples docs crates | xargs sed -i 's/0\.6\.0/0.7.0/g'` with the real versions, then review the diff and revert what is history: the schema-table rows and their notes, and tests whose subject is a particular version.
3. Hand-fix or re-bless the goldens (the graph goldens are hand-checked; `GIWRI_BLESS_GOLDENS=1` re-blesses the feature-loop overlay), edit the version in `spikes/admission-model/src/record.rs` and rerun `scripts/record-admission-expectations.sh`, then run the full gate.

**A branch that predates the conversion** rebases as usual (`git rebase origin/main`, keeping its own semantic edits and never resolving with `checkout --theirs`), then runs `python3 -I scripts/schema-literals.py convert`, `… check`, and `cargo fmt --all`.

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

`scripts/coverage.sh` puts the tests' own files in memory when `/dev/shm` can
hold them and run programs from them, because the library tests sync to disk thousands of times and a
runner with slow storage took forty minutes over them. `scripts/test-tmpdir.sh`
decides, and says why when it leaves them on disk; the same tests and the same
gate run either way. An already set `TMPDIR` is respected. The ordinary
`cargo test` run stays on disk, so the suite also runs against a real
filesystem.

### Local smoke verification is a deliberately smaller contract

`bash ./scripts/smoke.sh` is a **manual, optional, warm-build iteration gate**.
It selects existing grammar, durable-registry and real-CLI integration tests:
authored-surface refusal, durable reopening, Capture/Publish overwrite refusal,
mixed terminal-outcome classification, and `giwri why` over recorded history.
The script reports time per selected target and total wall time, and refuses
zero-test matches, ignored-only matches, and missing test output. Its target is
under one minute **when compiled artifacts are warm**, a target to measure,
not a guarantee; the initial compilation may be substantially slower.

`scripts/smoke.test.sh` mocks only the Cargo command to witness selection
and false-green refusal without a Rust build. The CI `smoke` job runs the same **real test selection** after
`quality-preflight` and before the four expensive code jobs:
`quality-checks`, `test`, `desktop`, and `coverage-library`. Those jobs
require successful real smoke tests for code changes. The full workspace suite
runs **once**, in `test`; `quality-checks` holds the existing Clippy, portable
compile, dylint, supply-chain and complexity steps.

The existing required **`quality`** status is a short final aggregator, not
a second build: it waits for preflight, smoke, quality-checks, full tests,
desktop and coverage, then uses `scripts/ci-quality-gate.sh` to require
success for every applicable job. It runs with `if: !cancelled()`, so a red or
unexpectedly skipped upstream gate causes **red `quality`**, not a missing or
green status. This preserves the original branch-protection protection even
if `test` is not itself listed in the required checks; the result of the
dedicated `test` job is now a mandatory input to `quality`.
Docs-only changes run repository-rule preflight and explicitly require that
smoke and expensive jobs were skipped; they still publish the `quality`
verdict. `package-deb` retains its main/release/dispatch guard and explicit
full-quality, test and coverage dependencies.

`scripts/ci-smoke-graph.test.py` rejects missing graph edges and a duplicate
full test suite; `scripts/ci-quality-gate.test.sh` challenges success/failure,
skips, missing results and the docs-only path. Both run in preflight and
`scripts/check.sh`. This resolves the original staged CI job-split workaround
without requiring a branch-protection change or serializing static checks after
full tests.

**Runner labels and non-root.** Each self-hosted runner label means only
what it says. Capacity is a ladder of **cumulative threshold labels**: CPU
`cpu-2 cpu-4 cpu-8 cpu-16` and memory `mem-1g mem-2g mem-4g mem-8g
mem-16g mem-32g`, powers of two. There is no `cpu-1`: every runner has a
core, so a job that needs one names no CPU label. A runner carries *every*
rung it meets (an 8-core / 11G host carries `cpu-2 cpu-4 cpu-8 mem-1g mem-2g
mem-4g mem-8g`), and a job lists only its minimums, because `runs-on` matches a
runner holding every listed label and has no "at least" form. `smoke`,
`test` and `coverage-library` require `cpu-4` and `mem-8g` (provisional
numbers; change them in `ci.yml` and in `scripts/ci-smoke-graph.test.py`'s
`capacity` together). That is why truenas-dind (2 CPU / 3G, so `cpu-2 mem-2g`
at most) can never draw them: a full workspace build runs out of memory there.
`kernel-sandbox` means only that the host grants the user namespaces,
Landlock and seccomp the sandbox suites need under `GIWRI_REQUIRE_SANDBOX=1`;
it says nothing about capacity. `smoke` and `test` require it;
`coverage-library` (`--lib`, no real sandbox) does not. `fast-sync` means only
that the storage jobs run on completes disk syncs quickly; `coverage-library`
requires it, because its tests sync thousands of times and took forty minutes
against seven on a runner without it. Non-root is **not** a
label: the workspace's permission-denied witnesses (chmod-000/0555
refusal tests) need a uid that mode bits bind, and the jobs establish that
themselves by running every toolchain, build and test command through
`scripts/ci-drop-root.sh`. On a non-root runner it execs the command
unchanged; on a root runner (for example a rootless-podman container) it runs
the command as a non-root build user with its own `HOME`, `CARGO_HOME` and
`RUSTUP_HOME`, after handing it the checkout, and it refuses, naming the
witnesses, if it cannot drop or still finds itself uid 0. It never runs the
command as root. `scripts/ci-drop-root.test.sh` witnesses that contract with
the root paths stubbed (and, with `GIWRI_TEST_DOCKER=1`, once as real uid 0 in
a throwaway container); `scripts/ci-smoke-graph.test.py` requires the labels
and the wrapped commands. The checkout stays the build user's after the job,
and a persistent runner reuses it, so every job runs
`scripts/ci-trust-checkout.sh` right after `actions/checkout`: as root over a
checkout root does not own, it adds that one checkout to the system git
`safe.directory` list, once, so root's git does not refuse it as "dubious
ownership" (`scripts/ci-trust-checkout.test.sh` witnesses it). Both witness
harnesses stub `id`, which cannot change `$EUID`, so they refuse to run as
root; CI runs them through `scripts/ci-drop-root.sh` like the jobs it wraps.

Smoke **does not** replace the root and satellite workspace tests, kernel/
crash conformance, LLVM coverage, license/security audits, or CI's merge gates.
Nor does it implement the deferred affected-crate incremental CI classifier.

## Silence is not success

A successful check, a skipped check, and a check that never ran are distinct states. Local tooling and CI should make that distinction visible.

Diagnostics should identify the violated path/object/invariant whenever practical. `architecture violation` is weaker than `crates/giwri-domain/src/utils.rs: generic module name 'utils' is forbidden`.

Host requirements are stated up front by the check that has them, not discovered
by the failures they cause. Node and pnpm are named by
`scripts/bootstrap-dev.sh` and by the duplication, node supply-chain, and
desktop checks' preflights; the WebKitGTK development libraries the desktop
application links against are named by `scripts/bootstrap-dev.sh` and by
`scripts/desktop-check.sh`'s preflight, with the exact `apt install` line,
because the alternative is discovering them inside `webkit2gtk-sys`'s build
script after a long install and build; Git is held to a floor (currently 2.43, the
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

The hook is the fast head of the gate, by construction rather than by assertion: `.githooks/pre-commit` runs `scripts/pre-commit.sh` — the repository rules, the duplication check with its witness, and `cargo fmt --all --check` — and `scripts/check.sh` runs that same script first and then everything that needs a build (clippy, tests, coverage). A hook that costs the full gate is a hook nobody installs; this one runs no cargo build. Measured on the workspace at `7247f20` (2026-09-07, four cores): alias witness 1.0 s, rules witness 1.8 s, rules check 2.3 s, duplication witness 13.2 s (it runs the pinned scanner some fifteen times over planted trees, the one place the scanner's own behaviour is pinned), duplication check 4.4 s (scan 0.5 s, judge 3.5 s), `cargo fmt --check` 1.6 s — about 25 s when every stage runs. `check.sh` warns when `core.hooksPath` is not `.githooks` (`scripts/bootstrap-dev.sh` sets it), so a checkout without the seatbelt says so where the gate begins. An untriaged production clone, an empty or stale `clone-accepted:` marker, or a rule violation refuses the change with the site printed; `--no-verify` remains the documented bypass, and CI is unchanged as the authority.

The **checks** in that list are unconditional; the **witness harnesses** are not. A harness exists because a guard that silently stops recognizing its target is worse than no guard, and that risk arrives only when the guard itself is edited — so the hook runs a harness when its subject has changed, and everything else runs every time. `scripts/lib/pre-commit-witnesses.sh` is the mapping, a pure function of the changed paths that `scripts/pre-commit.test.sh` drives directly; editing the hook body or the mapping obliges all of them, since neither has a subject narrower than "the selection is still right". A change touching no checker pays about 8 s instead of 25 s. This narrows what a revision waits for, not what the repository is held to: `scripts/check.sh` passes `--all`, and CI runs every harness unconditionally, so nothing reaches `main` on the strength of a skipped witness.

Two of those harnesses arrived with the desktop application: `scripts/node-supply-chain.test.sh` and `scripts/desktop-check.test.sh`. Both are in the `--all` set and in the path mapping, so a change to the node graph's manifest, lockfile, or either gate runs the one that witnesses it. `node-supply-chain.test.sh` judges the real installed graph's licenses (the only graph its allow-list describes), so it needs the workspace installed first, and it leaves the one registry round trip, the advisory audit, to the gate that follows it; `desktop-check.test.sh` drives only the host-library preflight, with `pkg-config` shadowed, and builds nothing. In CI they run in the `desktop` job, immediately before the checks they witness, rather than in the quality job's Repository-rules step: nothing is gained by running them twice per change.

The hook also drops git's own environment before running anything. Git exports `GIT_DIR` and `GIT_INDEX_FILE` to its hooks — relative in a normal clone, but **absolute in a linked worktree** — and they outrank `git -C` on every nested invocation. The witness harnesses build scratch repositories and run `git add` inside them, so an inherited `GIT_INDEX_FILE` sends those writes into the developer's real index instead of the fixture's, after which the harness passes, the hook passes, and git records a tree nobody wrote. `scripts/pre-commit.sh` therefore unsets them at its head, and `scripts/pre-commit.test.sh` witnesses the property by running the hook with the absolute pair pointed at a scratch index and asserting that index is untouched. Anything else the hook grows must stay equally free of the invoking repository's environment.

That witness runs `scripts/pre-commit.sh --witness rules-check.test.sh`, which runs exactly the named harness and nothing else. `rules-check.test.sh` is the only harness that runs nested git and so the only one that can exhibit the defect; a wider run would prove nothing further and would charge `check.sh` a second pass of the hook's whole body. Keeping it narrow also keeps the assertion about isolation alone, so an unrelated formatting diff or duplication verdict cannot surface under an isolation failure's name — and the run's output is reported when it fails, rather than discarded.

The hook refuses an argument it does not recognize. Tolerating one would silently mean "the default", and the default obliges `pre-commit.test.sh` whenever the hook body has changed — which runs the hook again with the same tolerated argument, without bound. A `--witness` typo produced exactly that recursion before the check existed.

Expensive or nonlocal checks should not be incorrectly narrowed merely to make a hook faster. The duplication check needs both sides of a clone rather than only the staged side, so the hook scans the whole working tree, not the index: a partially staged change is judged against files it does not include, which is the loud direction.

### A docs-only revision narrows what it is subject to, never what code is subject to

CI's `classify` job runs `scripts/ci-classify.sh` before the Rust jobs and answers `docs_only=true` or `docs_only=false`. The pattern list a change must fall entirely within to answer `true` -- `docs/**/*.md`, `agent-plans/**/*.md`, or a top-level `*.md` -- is declared once, in `scripts/lib/docs-paths.sh`, and not restated here; see it, and the plan behind it (`agent-plans/2026-09-05-ci-docs-only-fast-path-and-job-split.md`, rule 2), for the exact globs. That file is the single home for the question, shared with `scripts/rules-check.sh`, whose prose scan takes its pathspecs from the same place: the two cannot drift on which markdown files are documentation, and the one deliberate difference between them -- `agent-plans/**` is prose to the classifier and deliberately unscanned by the rules -- is stated there rather than inferred from two divergent copies. A change to that file is itself a change to the fast path, so the classifier refuses it rather than classifying it, as it does for its own source and witness. One exclusion is load-bearing enough to name: a docs path that is the argument of an `include_str!`/`include_bytes!` in any tracked `*.rs` file is code, not docs, no matter which pattern its path matches -- the workspace compiles that file in and can fail to build over it. The script derives this exclusion mechanically, by scanning every tracked `*.rs` file for the macro, rather than maintaining a list someone has to remember to update when a new coupling appears.

A change touching both docs and code is a code change; the fast path answers `true` only when *every* changed path is a docs path by the rule above. That is a statement about which checks a docs-only change's inputs can affect, not a narrowing of any check's authority: every gate that inspects code keeps inspecting every code change it always has, on every ref that is not a docs-only revision.

A job skipped by an `if:` guard reports as skipped, which is the visible, distinct-from-passed state this section's opening paragraph asks for -- not silence, and not a lowered bar. The classifier itself fails safe: an unresolvable base revision, an unrecognized event, or a diff the script cannot compute all answer `docs_only=false`, and a `classify` job that fails outright (a bad SHA, a checkout error, a defect in the script) sends every Rust job to the full gate rather than skip it, because a skipped job that ought to have run would satisfy a required check on a revision that was never actually inspected.

For a code change, CI runs repository rules, the duplication witness and ratchet, and formatting in `quality-preflight`, followed by real smoke tests. After successful smoke, `quality-checks`, `test`, `desktop`, and `coverage-library` can run independently in parallel; failures withhold the next stage instead of burning runner time. The required `quality` aggregator then reports the outcomes of all applicable jobs, including the full suite once in `test`. Docs-only revisions run only preflight and the final status aggregator.

A second narrowing is deliberately excluded from this classification: which crates a code change's `test` job actually needs to re-run. Affected-crate incremental testing is a real further reduction of wasted work, but the workspace-wide coverage gate cannot be run over a subset without changing what it asserts, so it is deferred (see `DEFERRED.md`) rather than folded into this classifier.

### A superseded run releases its runner instead of finishing anyway

The workflow's `concurrency` group is keyed by ref *and* event class, so a re-push to a pull-request branch cancels the run it superseded -- a run that no longer describes the tip of the branch is not worth finishing. `main`, a `release/**` branch, a `v*` tag, and a `workflow_dispatch` are exempt from cancellation: each of those runs is either the sole authority for what a ref actually is (`main`) or may be mid-upload of a release artifact, and losing that work to a second push would be a regression, not a speedup. The event class is the second half of that guarantee: GitHub decides cancellation from the arriving run's `cancel-in-progress`, never from the value of the run already holding the group, so a dispatched run is protected from another event only by not sharing a group with it -- `cancel-in-progress` alone cannot say "cancellable by my own kind, not by yours".

### The all-repository gate includes the desktop leg, deliberately

`scripts/check.sh` ends with `bash ./scripts/desktop-check.sh`, which is exactly
what CI's `desktop` job runs: the pinned pnpm install, `svelte-check`, the lint,
the production web build, `scripts/node-supply-chain.sh`, and then the Tauri
host crate's `cargo fmt`, clippy, tests, and `cargo deny` behind a pkg-config
preflight for the WebKitGTK libraries.

This is a choice, not an oversight. Making the Tauri crate a satellite workspace
keeps its dependency graph out of the root `cargo ... --workspace` commands,
coverage, dylint, the portable check, packaging, and the root `cargo deny` —
that isolation is about Cargo's workspace commands. It is not an exemption from
the repository's top-level quality gate: once GIWRI has a first-class desktop
application, the all-repository gate should fail when that application cannot
pass its own checks. The cost is a host requirement, which is why
`scripts/bootstrap-dev.sh` names Node 22, pnpm, and the WebKitGTK development
packages, and why the preflight refuses a host that lacks them with the exact
`apt install` line rather than through a build-script error. A host that
intentionally works only on the root Rust workspace can still run the individual
root Cargo and script gates directly; the canonical all-repository gate includes
desktop.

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

Duplication is **gated** — blocking in CI and in the pre-commit hook since
2026-09-07, under the evidence package at the end of this section.
`scripts/duplication.sh` runs jscpd 5 (its Rust engine) over `crates/` at
8 lines / 60 tokens in mild mode, and `scripts/duplication-judge.py` judges the
resulting report against **a per-occurrence obligation and two aggregate lines**.
What fails the check is a production clone nobody decided about: an occurrence
with no `clone-accepted:` marker beside it (below), a marker with no reason, or
a marker whose clone is gone. The aggregate ceiling fails the check too. The
baseline in `scripts/duplication-baseline.json` is the other aggregate line:
any rise in absolute production duplicate lines **fails** even far under the
ceiling, so copy-paste creep has to be a sequence of deliberate decisions rather
than something nobody ever said yes to. The fix is not always extraction — two
sites that read alike today may diverge tomorrow, and a check that forces
premature abstraction is worse than the duplication it removes — so a rise whose
every occurrence carries its reason is accepted by recording it with
`scripts/duplication.sh --update` in the same change. A warning-only rise was
tried first and drifted from 348 to 445 lines between 2026-09-29 and 2026-11-29
with nobody deciding to record it, which is why a rise now fails (owner,
2026-11-29). A rise of the percentage alone, with no new duplicate line (the
production denominator shrank), is still only warned about. A fall asks to be
locked in.
The ratchet turns one way: `--update` refuses to re-record a number the check
does not accept, and refuses while any occurrence is untriaged or any marker is
empty or stale, because a baseline names a state the check accepts. This is the
freeze-new-violations, burn-the-baseline-down shape the ratchet paragraph above
prescribes. The ceiling binds whether or not a baseline exists; an absent
baseline disables the ratchet and never the ceiling.

**Three-way triage precedes a marker.** For each *distinct clone pair*, the
engineer must recommend **refactor**, **extract to a named responsibility module**,
or **accept** before writing any `clone-accepted:` comment. A local refactor
is preferable when the sites duplicate behavior but do not establish a new
responsibility. Extraction is preferable when repeated logic is an independent
invariant shared by existing modules (and the proposed module has a clear
charter); neither change may alter persisted record schemas, replay authority,
or family-specific error semantics by accident. Acceptance is for intentionally
parallel interfaces, family-owned record layouts, and other situations where
sharing code would obscure an essential distinction. The accompanying reason
must defend *why a common implementation is worse*, not merely observe that
the two sites are different.

The scanner detects duplication; it **cannot choose this disposition**. A
green judge means marked clones received reasons, not that those reasons were
correct. For a substantial change, keep a pair-by-pair ledger of the chosen
disposition, owner, risk, and implementation status. Do not label
refactor-pending or extraction-pending sites accepted merely to satisfy the
gate. PR #152's ledger at
`agent-plans/2026-10-09-pr-152-duplication-triage.md` is the first concrete
example of this process.

**A marker beside every production clone occurrence.** A clone is not a defect;
every production clone must have a reason to exist on record, and the reason
lives in the source beside the code — the same greppable, justified, in-place
shape the dylint corpus uses for its allow attributes — with no clone identity
and no acceptance store, so it moves, merges, and dies with the code it explains:

```rust
// clone-accepted: protocol boilerplate; one adapter per transport reads straighter than a generic one
```

- **Lexeme.** A raw source line matching `^\s*//\s*clone-accepted:(.*)$`; the
  reason (group 1, trimmed) is mandatory. `///` and `//!` lines and a trailing
  `code; // clone-accepted: …` are not markers. The judge reads markers from
  the raw lines, not from its comment-stripped projection, which would erase
  them; the projection is what the anchor is computed over.
- **Anchor: a marker covers the scope it heads.** Its range runs from the marker
  line through the closing brace of the first `{` at or after it, at any
  distance — above the function, `impl`, or block, anywhere in its
  doc/attribute block. An occurrence is **covered when its reported span
  intersects a marker's range** (spans are rounded outward to whole lines and
  can start above the marker, so containment would miss them). Boundaries: a
  marker above a brace-less item covers through the *next* brace scope's close;
  a marker followed by no `{` in the file covers nothing and is stale; there is
  no file-level marker — a whole file that is parallel by design goes in the
  `ignore` array, whose files the judge does not read for markers. A marker
  placed well above the span it covers (34 of the 60 adoption occurrences were)
  must name the *inner* shape it justifies, not the item.
- **Which occurrences are obliged.** Every occurrence — both sides — of every
  production record (at least one non-test side, the classifier below). A mixed
  record obliges its test-gated side too, in the shape
  `// clone-accepted: mirrors <file>::<item>; <why the mirror is kept literal>`.
  Test-only records are aggregate mass and never need a marker.
- **The marker is scanned text, and the scan is told to look through it.**
  jscpd matches comment lines in mild mode, so `duplication.sh` passes
  `--ignore-pattern '(?m)^\s*//\s*clone-accepted:.*'`, chosen against three
  measured properties of the option that each fail *silently*: the regex is
  applied to the whole file text (a bare `^` anchors to the file start),
  lookaround is unsupported, and the value is comma-separated (a `{0,8}`
  quantifier splits into two dead patterns). The harness pins all three on
  token counts. The residual is one line per marker that falls inside a
  *sibling* occurrence's overlapping span: markers never create, destroy, or
  split a record, and never extend the span of the occurrence they cover.
- **Verdicts.** `untriaged` — a production occurrence no marker covers, printed
  as `file:start-end` with its line count, the other side(s) and whether each is
  covered, and the span's first code line; `empty` — a marker with no reason,
  which covers nothing; `stale` — a marker covering no occurrence of any record,
  printed with its text: the claim that a clone exists here is false, usually
  because the other copy was extracted, and deleting the line is the fix. Any of
  the three is exit 1 with the triage instructions inline. Covered occurrences
  are one summary line.
- **Concurrent branches.** Two branches marking their own clones merge as
  source with no shared record. The one coupled case — branch A extracts copy
  1 and deletes copy 2's now-stale marker while branch B keeps or multiplies
  copy 2 — merges without conflict to a tree in which copy 2 is unmarked, and
  `main` goes red from two green branches. That red is correct (an undecided
  clone really exists) and the fix is one line at one printed site.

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

Working with it: run `scripts/duplication.sh` (the pre-commit hook and
`scripts/check.sh` both run it). For each occurrence the check prints, one of:
extract the shared part, if an abstraction really is clearer; add
`// clone-accepted: <why this copy is the better design>` above the enclosing
function or impl — "parallel by design" alone is not a reason: the marker says
what it is parallel to and why that is deliberate, or which abstraction was
considered and what it would obscure; or, for a whole file that is parallel by
design, add the path to the `ignore` array in `scripts/duplication.sh` with its
justification beside it. A cross-crate clone is a dependency-direction decision,
not triage: it is marked with the shared shape and the dependency question,
prefixed `owner-decision:`, and left for the owner. When an aggregate rise is
the right call, record it deliberately with `scripts/duplication.sh --update`
and include `scripts/duplication-baseline.json` in the change, so the next rise
is measured from there. **Raising the ceiling to make a run pass defeats the
point of having one**, and is not an exit from any of the above.

The scan's sensitivity flags live in `scripts/duplication.sh` and nowhere else.
They match the corpbook repository's jscpd settings deliberately, so the two
repositories' numbers stay comparable; that comparability is a manual invariant
to hold when touching them, not a checked one.

jscpd was this repository's first npm dependency, and for a while it was the
only one: a minimal `package.json` and lockfile at the repository root,
installed with `--ignore-scripts`, invoking the local binary. A bare
`npx --yes jscpd@X` was, and remains, refused — it resolves its transitive tree
and platform binary from the network at check time with no integrity record.
That arrangement carried an explicit, justified exemption from the supply-chain
section above, on the evidence that the npm graph carried no analogue of
`cargo deny`, that the graph was tiny (jscpd plus one platform binary), and that
**the lockfile was the integrity boundary**. The exemption was written with its
own expiry: revisit it when the graph grows, adopt pnpm and a workspace at that
point, fold this check's dependency into it, and give the grown graph a
supply-chain gate analogous to `cargo deny` rather than extending the exemption.

That moment arrived with `apps/giwri-desktop` (the Svelte + Tauri desktop
application), and the exemption is closed rather than extended. The node graph
is now one pnpm workspace — `pnpm-workspace.yaml` at the root, the root
`package.json` pinning an exact `packageManager`, `pnpm-lock.yaml` as the
integrity boundary, and every gate installing with
`pnpm install --frozen-lockfile --ignore-scripts`. jscpd is a member of it:
`scripts/lib/duplication-scan.sh` reads jscpd's **exact** pin from the root
`package.json` (a range is refused, because a range would let a routine install
change the scanner and therefore the duplication numbers silently) and installs
the locked tree with pnpm when what is in place diverges. The grown graph's gate
is `scripts/node-supply-chain.sh`: it asserts the packageManager pin and the
lockfile, refuses any license not on an allow-list that holds exactly what the
installed graph carries, and fails on a high or critical `pnpm audit` advisory
— with an unreachable registry a refusal rather than a pass, since an advisory
gate that could not ask is not one that passed. It runs in CI's `desktop` job
and from `scripts/check.sh` (through `scripts/desktop-check.sh`), with its own
witness (`scripts/node-supply-chain.test.sh`) immediately before it. Node and
pnpm are host requirements named by `scripts/bootstrap-dev.sh` and by each
check's own preflight, rather than something CI discovers is missing.

The CI step blocks, with its witness test (`scripts/duplication.test.sh`) run
immediately before it, the way the repository rules check's pair runs, and the
hook runs the same pair. The evidence package the section above requires of a
blocking rule, from measured numbers:

1. **Failure class observed in the field.** The report-only ratchet was not
   read. From the 2026-09-05 overnight dispatch, PR #73 (STDIO adapters) took
   production duplicate lines 388 → 405 and PR #75 (exact-reuse substitution)
   405 → 423; both gates printed `WARNING: absolute production duplicate lines
   rose … Under the 1.5% ceiling, so this does not fail.`, exited 0, and no
   author, reviewer, or coordinator acted on it. A warning at the end of a
   fifteen-minute gate listing the *largest* pairs rather than the *new* ones
   gave an agent nothing to act on.
2. **Why the condition is mechanically recognizable.** The predicate is "a
   reported production occurrence whose span intersects no marker's scope
   range": one line regex plus the judge's existing brace scan over the
   scanner's own output, with the boundaries stated above (a brace-less item's
   range runs to the next scope's close; no file-level marker; a sibling's
   marker inside an overlapping span adds one line; a pair exactly at the
   8-line floor could be carried in by a marker line — never observed live) and
   the classifier's loud-side default.
3. **Valid and forbidden fixtures.** The harness's *synthetic challenge
   witnesses* are hand-authored reports over planted items: coverage (doc-block
   marker with the span at the fn's `)`; a marker 28 lines up; two overlapping
   occurrences under one marker; marker on item A with the clone in item B →
   untriaged and stale; a marker inside a body before an `if`; a brace-less
   `const` with no later scope → stale; `const` then `fn` → covered; the
   `capture.rs` 11-line signature; whole-line rounding one line above the
   marker; ignored paths; a judge-only `IGNORE` occurrence), stability (an
   unmarked third copy, a partial third copy, a sibling edit, a 30-line move, a
   rename), the three verdict texts, the mixed record, the covered summary,
   test-only records, ceiling precedence and `--update`'s refusals, and the two
   concurrent-branch cases; plus one real scan under the pinned scanner that
   asserts token counts for the marker, `///`, trailing, and three
   silently-failing patterns, the mid-span non-split, the sub-threshold pair,
   and the three-copy chain. The *field witnesses* are #73 and #75 above.
4. **Current repository hits.** At the adoption branch point (`7247f20`,
   2026-09-07): 33 production records, 60 distinct production occurrences.
   Triaged for real, one decision per record
   (`agent-plans/2026-09-06-clone-triage-table.md`): 5 records / 9 occurrences
   extracted within their crate (one serde string-deserialize macro in
   `giwri-core`, one `converges()` in `giwri-store`, one command-field refusal
   in `giwri-definition`), 24 records / 43 occurrences marked (3 of them
   test-gated `mirrors` sides), 0 ignored paths, 4 cross-crate records / 8
   occurrences marked `owner-decision:` (`giwri-cli`↔`giwri-exec` error
   messages, `giwri-exec`↔`giwri-sandbox` zeroizing secret constructor,
   `giwri-history`↔`giwri-lore` record-body cursor ×2). Three numbers —
   production duplicate lines / production denominator / percentage: baseline
   before, 423 / 78 873 / 0.54 %; after the extractions, 370 / 79 327 /
   0.47 %; after the 48 markers, 375 / 79 372 / 0.47 %. The marker-induced
   delta is +5 lines and +45 denominator lines (the other 3 markers sit in
   test-gated code) with nothing duplicated more, so the marking revision
   re-recorded the baseline; the extraction delta (−53) is reported separately.
   The first pass covered 51 of 51 remaining occurrences; a second run wrote
   nothing.
5. **Ratchet shape.** The per-occurrence marker obligation, unconditional from
   adoption on, plus the unchanged aggregate ceiling and one-way baseline.
6. **Per-run execution cost.** The check is 4.4 s (scan 0.5 s, judge 3.5 s)
   and its witness 13.2 s, inside a hook of about 25 s when every stage runs
   (timings by stage in the seatbelt section). The witness is charged only to
   changes that touch the duplication checker itself; the check is charged to
   every one. The judge stays Python: it gained a line regex and a
   scope pass over files it already reads, and caching the stripped projection
   made the check faster with the obligation than without it.
7. **Maintenance cost.** One marker line per accepted occurrence, one deletion
   per extraction (the stale verdict names the site), and the harness's
   real-scan test as the scanner-upgrade canary: a jscpd whose
   `--ignore-pattern` semantics move breaks it on token counts.
8. **Known false-positive boundary.** The anchor boundaries in item 2, and what
   the adoption run left: 0 stale, 0 empty, 0 untriaged after one pass.

Longitudinally: **the marker corpus is the variance/waiver register**, and
`grep -rn 'clone-accepted:' crates` is the whole report (48 entries at
adoption, 8 of them `owner-decision:`); exposure is production occurrences over
production lines (51 / 79 372); a false-positive report is a `stale` or
`untriaged` finding the author believes is wrong, filed as an issue against the
rule with the printed site; a rule change is an edit to the marker lexeme, the
anchor, or the scan flags, each requiring the harness to change with it; and
the rule is narrowed or retired if the register shows markers accreting without
decisions (reasons that restate the marker) or the aggregate ratchet shows
extraction being forced where the reasons say it should not be.

When persisted schema/store migrations arrive, transformations that claim reversibility or state preservation should be exercised against representative non-empty fixtures and compared after round trips. Destructive transformations should be explicit rather than smuggled into ordinary shape changes.

Custom checks themselves also accumulate maintenance cost. If the rule set becomes substantial, GIWRI should eventually measure rule firings, false positives, runtime cost, and age rather than assuming every historical safeguard deserves immortality.

> **What evidence says this still deserves to exist?**
