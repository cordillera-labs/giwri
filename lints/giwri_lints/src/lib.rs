//! GIWRI repository-specific lints.
//!
//! Each lint here is the mechanized residue of a review finding: a defect a
//! reviewer actually found, restated as a rule the compiler can hold, with the
//! motivating incident cited on the lint. This library sits one tier above
//! `scripts/rules-check.sh`: rules land here exactly when they need
//! type information that a textual check cannot see.
//!
//! Sanctioned exceptions are spelled beside the code they excuse:
//!
//! ```text
//! #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
//! ```
//!
//! which is inert under ordinary builds and greppable, so every deliberate
//! discard carries its justification where a reviewer will read it.

#![feature(rustc_private)]
#![warn(unused_extern_crates)]

extern crate rustc_ast;
extern crate rustc_hir;
extern crate rustc_lint;
extern crate rustc_middle;
extern crate rustc_session;
extern crate rustc_span;

use clippy_utils::diagnostics::span_lint_and_help;
use rustc_ast::LitKind;
use rustc_hir::def::{DefKind, Res};
use rustc_hir::{Expr, ExprKind, Item, ItemKind, LetStmt, Node, PatKind, Stmt, StmtKind};
use rustc_lint::{LateContext, LateLintPass, LintStore};
use rustc_middle::ty::Ty;
use rustc_session::declare_lint_pass;
use rustc_span::def_id::DefId;
use rustc_span::sym;

dylint_linting::dylint_library!();

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `let _ = <expr>;` where the discarded value is a storage or
    /// effect outcome — a `Result` whose error type is `giwri_store`'s
    /// `StoreError` or `std::io::Error` — or a verification report that was
    /// constructed and never consulted.
    ///
    /// ### Why is this bad?
    ///
    /// A discarded storage `Result` turns "the write failed" into "nothing
    /// happened", and a discarded I/O `Result` on an output stream lets a
    /// truncated stream report success. PR #40 review finding CWD-F1 found
    /// exactly this: `--events` NDJSON writes discarded through `let _ =`,
    /// so a consumer could not distinguish a complete stream from one cut
    /// off by a broken pipe.
    ///
    /// ### Known problems
    ///
    /// `drop(expr)` is deliberately not flagged: it is the repository's
    /// explicit, documented opportunistic-discard idiom.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let _ = store.preserve(domain, bytes);
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// store.preserve(domain, bytes)?;
    /// // or, with the justification stated:
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(discarded_storage_result))]
    /// let _ = store.preserve(domain, bytes); // justification: ...
    /// ```
    pub DISCARDED_STORAGE_RESULT,
    Deny,
    "a storage, effect, or verification outcome discarded with `let _ =`"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a `SecretValue` or `DeliveredSecret` type when it derives `Clone`,
    /// or directly stores a growable `String` or `OsString`, however that type
    /// is spelled.
    ///
    /// ### Why is this bad?
    ///
    /// PR #45 review finding SEC-S1 found `SecretValue(String)` with a
    /// derived `Clone`: copies became invisible at call sites and the
    /// growable buffer could abandon plaintext during reallocation. Secret
    /// values must use an exact-capacity, zeroize-on-drop buffer instead.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// #[derive(Clone)]
    /// struct SecretValue(String);
    /// ```
    ///
    /// Use instead an explicitly non-`Clone` wrapper over a fixed-capacity
    /// zeroizing buffer. A reviewed exception spells itself beside the type:
    ///
    /// ```rust,ignore
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(secret_value_hygiene))]
    /// struct SecretDelivery { /* documented exceptional carrier */ }
    /// ```
    pub SECRET_VALUE_HYGIENE,
    Deny,
    "a secret value type that derives Clone or stores a growable string buffer"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags `std::env::var(..)` / `var_os(..)` results resolved with
    /// `unwrap_or_default()` or `unwrap_or(<empty string>)`.
    ///
    /// ### Why is this bad?
    ///
    /// Absent configuration silently becomes present-and-empty, so a missing
    /// variable flows onward as a real — empty — value instead of being
    /// handled as absent. (Ported from the corpbook ESLint rule
    /// `no-empty-string-env-fallback`.)
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let key = std::env::var("GIWRI_SANDBOX_HELPER").unwrap_or_default();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let key = std::env::var("GIWRI_SANDBOX_HELPER").ok();
    /// ```
    pub ENV_EMPTY_FALLBACK,
    Deny,
    "an environment variable read whose absence collapses into an empty string"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a storage or effect `Result` whose failure is silently swallowed:
    /// `.unwrap_or_default()` or `.unwrap_or(<value>)` substitutes a fallback
    /// for a failed operation, and a `.ok()` used as a bare statement drops the
    /// outcome entirely.
    ///
    /// ### Why is this bad?
    ///
    /// A storage or I/O failure turned into a default value, or dropped, is the
    /// silent-catch defect: the operation failed and nothing downstream can
    /// tell. It is the swallow sibling of `discarded_storage_result`, which
    /// catches only the `let _ =` spelling. (Ported from the corpbook ESLint
    /// rule `no-silent-catch-around-data-access`.)
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let held = store.contains(&digest).unwrap_or_default();
    /// store.remove(&id).ok();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let held = store.contains(&digest)?;
    /// // or, with the justification stated:
    /// #[cfg_attr(dylint_lib = "giwri_lints", allow(effect_result_swallowed))]
    /// let held = store.contains(&digest).unwrap_or_default(); // justification: ...
    /// ```
    pub EFFECT_RESULT_SWALLOWED,
    Deny,
    "a storage or effect Result whose failure is swallowed into a fallback or dropped"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a call returning a verification report — `giwri_store`'s
    /// `VerificationReport`, `giwri_history`'s `HistoryVerificationReport`, or
    /// `giwri_lore`'s `StoreAudit` — used as a bare statement, so its findings
    /// are computed and thrown away.
    ///
    /// ### Why is this bad?
    ///
    /// Verification exists to be consulted. A report produced and dropped is an
    /// exhaustive integrity walk whose result nobody reads. (Ported from the
    /// corpbook ESLint rule `require-postgrest-error-check`.) Distinct from
    /// `discarded_storage_result`'s `let _ =` case and from rustc's own
    /// `unused_must_use`: these report types are not `#[must_use]`.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// store.verify();
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let audit = store.verify();
    /// assert!(audit.is_clean());
    /// ```
    pub DROPPED_VERIFICATION_REPORT,
    Deny,
    "a verification report computed and dropped without being consulted"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a `std::process::Command` being started — `spawn`, `status`,
    /// `output`, or the Unix `exec` that replaces this process's image — or
    /// being given a process group with `process_group`, anywhere outside
    /// `giwri-threshold`, the crate that owns the operating-system boundary.
    /// The five are every way `std` has of starting a process from a
    /// `Command`; [`instead_of_command_start`] says how that set is closed and
    /// what would have to change for it to grow. Test targets are outside the
    /// rule's scope; see "Known problems".
    ///
    /// ### Why is this bad?
    ///
    /// Starting a process correctly here is not one call. It is a call plus the
    /// rules that make it safe: waiting out the `ETXTBSY` the kernel returns
    /// for an image somebody is still writing, and deciding — rather than
    /// assuming — whether the child leads a group of its own, because a child
    /// that must stay reachable by its supervisor's signal is broken by being
    /// moved out of that supervisor's group.
    ///
    /// GIWRI has five recorded defects of that shape, each found separately in
    /// a different crate. The clearest is #92: the stage-1 sandbox helper
    /// refused a payload with `ETXTBSY` because the wait-out it needed was
    /// private to another crate, while the engine's own tooling had
    /// independently grown a second copy of that same wait-out. A rule that
    /// says "start it through the one crate that knows the rules" is the only
    /// form of this that a compiler can hold.
    ///
    /// ### Known problems
    ///
    /// Test targets are exempt, which is a scope statement rather than a
    /// concession: a test that starts `/bin/true` to discover whether this host
    /// can do something at all must *not* route through the boundary crate,
    /// because then it would be asserting about that crate instead of about the
    /// kernel. `docs/engineering-rules.md` records the reasoning.
    ///
    /// The call is classified by the method rustc resolved, so a domain type
    /// of GIWRI's own with a `status` or an `output` method is untouched.
    /// `NixStatus` is the live example: `hermetic_store_resolution.rs` calls
    /// `.status()` on one in production, and a rule matching on the method name
    /// alone would refuse shipped code that has nothing to do with a process.
    /// The same holds for an extension trait of a caller's own implemented for
    /// `Command` itself, where even the receiver's type would not tell the two
    /// apart.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let child = Command::new(tool).spawn()?;
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// let child = giwri_threshold::process::start(&mut command)?;
    /// // or, when the child must lead a group the caller will end:
    /// let leader = giwri_threshold::process::start_leading_group(command)?;
    /// ```
    /// ### Why this is mechanically recognizable
    ///
    /// The condition is one resolved `DefId`: an owner that is
    /// `std::process::Command` or the trait it implements, and an item name
    /// from a closed set of five. Nothing about it depends on how the author
    /// spelled the type, imported it, or aliased it, and the ambiguity the
    /// names carry on their own — `status` and `output` are ordinary English —
    /// is removed entirely by asking who owns the item rather than what it is
    /// called. There is no heuristic here and no judgement about intent, and
    /// no path through the rule that consults a textual name attached to
    /// anything but a resolved definition.
    ///
    /// All three spellings of every operation are the same rule, and the same
    /// code. `command.spawn()` is a method call, `Command::spawn(&mut command)`
    /// is a call of an associated function, and `map(Command::spawn)` names the
    /// operation without calling it here at all; the first two compile to the
    /// same call, and the arms differ only in where the callee's `DefId` is
    /// read from — rustc's recorded method resolution for the first, the callee
    /// path for the second, the path's own resolution for the third. A rule
    /// that saw only the first would be evaded by a transcription any author
    /// could make without knowing they had evaded anything, and the third is
    /// the one an author reaches for with the least thought of all: handing an
    /// associated function to an iterator adapter is ordinary Rust. An indirect
    /// call through the resulting value resolves to the local rather than to
    /// what it holds, so the reference is where the definition is nameable and
    /// the reference is what is reported.
    ///
    /// Reading the resolved method rather than the receiver's written type is
    /// what makes the rule hold in both directions. Rust dereferences a
    /// receiver on the way to a method, so `Box<Command>` and
    /// `MutexGuard<Command>` reach `Command::spawn` while being no kind of
    /// `Command` themselves; and a caller's own extension trait implemented for
    /// `Command` has a receiver that *is* a `Command` while resolving to a
    /// method that touches no process. The receiver's type is wrong about both.
    /// The resolved method is wrong about neither.
    ///
    /// Expanded code is checked too, and the diagnostic is placed at the call
    /// site. See [`RAW_PROCESS_SYSCALL_OUTSIDE_THRESHOLD`] for why.
    ///
    /// ### Fixtures
    ///
    /// `ui/command_started_outside_threshold.rs` is the forbidden case: all
    /// five operations flagged in both spellings, macro expansions flagged at
    /// their call sites, a `Box<Command>` receiver flagged through the
    /// dereference rustc inserts, and the point-free spellings — an operation
    /// handed to `Iterator::map`, and one bound to a `fn` pointer and called
    /// through the local afterwards. Against those it holds three cases that must
    /// *not* be flagged, one for each way a name could be mistaken for an
    /// operation: a domain type whose `status` and `output` belong to it, a
    /// free function named `status` taking a `Command`, and an extension trait
    /// of the file's own with a `status` implemented for `Command` itself. The
    /// last is the sharpest, because its receiver really is a `Command`; the
    /// fixture ascribes the result to `u8`, so it would not compile if the
    /// standard-library method had been the one resolved.
    ///
    /// `ui/giwri_threshold.rs` is the valid case for the location exemption — a
    /// dylint ui fixture's crate name is its file stem, so that file compiles
    /// as the boundary crate and the identical code is silent.
    /// `ui/command_started_in_a_test_target.rs` is the valid case for the test
    /// exemption, taken with a `--test` header. All three carry the same
    /// boundary-crossing lines — every operation in both spellings, the macro
    /// expansions, and the dereferenced receiver, in the same order — so an
    /// exemption cannot quietly become narrower than the rule it exempts. What
    /// the exempt two leave out is only what is about resolving a name rather
    /// than about location: the three must-not-flag cases.
    ///
    /// ### Repository hits, and why no ratchet
    ///
    /// Zero, on the revision that introduced the rule. `docs/engineering-rules.md`
    /// prefers a ratchet whenever legacy violations already exist, and this rule
    /// is exempt from that preference for the only reason that is a good one:
    /// there is nothing to ratchet. Every production site was migrated in the
    /// same change, and the run that proves it is `scripts/dylint.sh` over the
    /// whole workspace, which reported exactly one hit — the sandbox helper's
    /// namespace-wide `kill`, which states its justification beside itself.
    ///
    /// ### Cost
    ///
    /// A parent lookup per call, method-call and path expression, and a
    /// `def_path_str` on the ones that lookup does not claim — on a pass that
    /// is already resolving types for three other lints. Both halves of the
    /// parent lookup are themselves `def_path_str` comparisons, so the steady
    /// state is two path strings per resolved callee rather than one; that is
    /// compile-time cost on `scripts/dylint.sh` runs and nothing else, and it
    /// is stated here so the next reader deciding whether a sixth check is
    /// affordable is deciding from what the code does. Maintenance is the
    /// closed set of operation names in [`instead_of_command_start`], which
    /// documents what would have to happen for it to grow: `std` would have to
    /// add a sixth way to start a process from a `Command`, and it has added
    /// none in a decade.
    pub COMMAND_STARTED_OUTSIDE_THRESHOLD,
    Deny,
    "a process is started, or given a group, outside the crate that owns the operating-system boundary"
}

rustc_session::declare_lint! {
    /// ### What it does
    ///
    /// Flags a direct call to one of `nix`'s process-lifecycle entry points —
    /// `kill`, `killpg`, `waitid`, `waitpid`, `wait`, or the `execv` family —
    /// outside `giwri-threshold`. Test targets are exempt, as for
    /// [`COMMAND_STARTED_OUTSIDE_THRESHOLD`]. [`instead_of_raw_syscall`] holds
    /// the set and the argument for where it stops.
    ///
    /// ### Why is this bad?
    ///
    /// These are the other half of the short process lifecycle, and they are
    /// the half that has already been got wrong. #95 fixed a `SIGKILL`
    /// addressed to a group derived from a process identifier `try_wait` had
    /// already collected — an identifier the kernel was free to have handed to
    /// an unrelated process — and it fixed it by writing a second copy of the
    /// non-reaping `waitid` question that the engine already had. Twenty-four
    /// minutes after the document describing that defect class merged.
    ///
    /// Neither leg of [`COMMAND_STARTED_OUTSIDE_THRESHOLD`] would have seen
    /// that, because a third copy of the question is a `waitid` on a raw
    /// identifier with no `Command` anywhere near it. This is the leg that
    /// closes it.
    ///
    /// ### Known problems
    ///
    /// A group kill is not distinguishable from any other signal by shape: the
    /// negation that makes an identifier a group is evaded by binding it to a
    /// local, and the sandbox helper's `kill(-1)` — every process in its own
    /// PID namespace — is a production counter-example that is not a group kill
    /// at all. So the rule is the blunt one, every `kill` outside the crate,
    /// and that call states its exception beside itself.
    ///
    /// The same helper's `waitpid(-1)` states one too, and for the same reason
    /// rather than by analogy: an init's duty is to collect whatever is
    /// reparented onto it, which is a set of children it holds no handle to and
    /// could not name, so no `reap` in the boundary crate could express it.
    ///
    /// `nix::unistd::fork` is out of scope. It is an `unsafe fn` and the
    /// workspace `forbid`s unsafe code, which is an earlier guard and a
    /// stronger one — `forbid` cannot be lifted by the `allow` a `Deny` lint
    /// can. [`instead_of_raw_syscall`] carries the full argument.
    ///
    /// The paths are matched against a definition path string, and the fixtures
    /// resolve `nix` from the pinned nightly's sysroot rather than from the
    /// workspace's own pin — the two have already drifted, 0.30 against 0.31.
    /// So a `nix` upgrade that *moved* one of these definitions could stop the
    /// rule matching production code while the fixtures went on passing, and
    /// nothing here would say so. That hole is closed elsewhere rather than
    /// here: the set lives in `lints/process-lifecycle-syscalls.rs`, and
    /// `giwri-threshold` expands the same file into imports compiled against
    /// the workspace's own `nix`, so a definition that moved fails that crate's
    /// build and names the path. What no mechanism catches is an *addition* — a
    /// lifecycle entry point `nix` grows that nobody adds to the file — and
    /// that stays a reading whenever `nix` is bumped.
    ///
    /// The exemption for the boundary crate is a crate-name comparison, and a
    /// crate name is something a package author chooses. Any workspace member
    /// could set `[lib] name = "giwri_threshold"` and suspend both rules for
    /// all of its code. That is a deliberate manifest edit rather than a slip,
    /// and blanket in-source suppression is already an accepted pattern with no
    /// gate against it, so the rules are not held out as adversarial controls;
    /// the difference that remains is visibility, since a manifest line is not
    /// in the file a reviewer of the affected code is reading. See
    /// [`boundary_rules_suspended`].
    ///
    /// The `giwri_threshold::process` items named in the help text are literal
    /// strings. This crate is excluded from the root workspace and does not
    /// depend on `giwri-threshold` in any form, so nothing fails if one of them
    /// is renamed: the workspace builds, this crate builds, and the fixtures
    /// record the stale string faithfully. The names are collected in the two
    /// `instead_of_*` functions so a rename has one place to chase.
    ///
    /// ### Why expansion is not an exemption
    ///
    /// The other lints in this library return on `from_expansion`, because they
    /// are rules about how a human wrote a line and generated code is rightly
    /// outside them. The two boundary rules are not rules about writing: they
    /// are rules about which crate is allowed to touch the operating system,
    /// and a `macro_rules!` wrapper reaches the kernel exactly as the bare call
    /// does. A rule that stopped at the expansion boundary would hold only
    /// until somebody wrote the wrapper — and writing the wrapper is the
    /// obvious move when the rule is in the way. So these two run on expanded
    /// code, and report at `source_callsite`: an expression's own span points
    /// inside the macro definition, which may be in another crate and is in any
    /// case not the line the author has to change.
    ///
    /// ### Example
    ///
    /// ```rust,ignore
    /// let _ = kill(Pid::from_raw(-group), Signal::SIGKILL);
    /// ```
    ///
    /// Use instead:
    ///
    /// ```rust,ignore
    /// leader.group().end();
    /// ```
    /// ### Why this is mechanically recognizable
    ///
    /// A resolved callee `DefId` compared against a closed set of definition
    /// paths. Where the first rule has to resist ambiguous method names, this
    /// one has none to resist: nothing else in the workspace is called
    /// `nix::sys::signal::kill`. Unlike that rule, these are free functions
    /// with no method spelling, so the associated-function/method equivalence
    /// has no content here — what they do share is the point-free spelling,
    /// which the same third arm reaches for both.
    ///
    /// ### Fixtures
    ///
    /// The same three files as [`COMMAND_STARTED_OUTSIDE_THRESHOLD`], each of
    /// which exercises both rules, in both the direct and the macro-expanded
    /// form. They call the real `nix` rather than a
    /// stand-in auxiliary: `rustc-dev` ships `nix` in the sysroot, so an
    /// auxiliary of that name would be ambiguous against it — and matching the
    /// crate the rule is actually about is the better test anyway.
    ///
    /// ### Repository hits, and why no ratchet
    ///
    /// Two, and both are sanctioned rather than owed. They are the same site
    /// and the same argument: the sandbox helper's `kill(-1)` and its
    /// `waitpid(-1)`, made as PID 1 of the payload's own namespace, each
    /// carrying a `#[cfg_attr(dylint_lib = "giwri_lints", allow(..))]` and the
    /// reason no boundary primitive could express it — a namespace-wide signal
    /// reaches strictly more than a group end, and an init collects children it
    /// never held a handle to. The second surfaced when the set was widened to
    /// the reaping calls, which is the widening working: before it, one raw
    /// lifecycle syscall in that loop was judged by the rule and its immediate
    /// neighbour was invisible to it.
    ///
    /// A ratchet freezes violations that ought eventually to go; these never
    /// will, so a baseline holding them would be a debt nobody could pay and
    /// the "permanently ignored wall of warnings" `docs/engineering-rules.md`
    /// forbids.
    ///
    /// ### Cost
    ///
    /// One `def_path_str` on call and path expressions whose callee resolves,
    /// which the pass already computes for the environment-read and
    /// path-normalization rules, and then a scan of the table generated from
    /// `lints/process-lifecycle-syscalls.rs` for a string equal to it. The scan
    /// is linear where the arms it replaced were a match, which is the price of
    /// the set being data one other crate can compile: a handful of string
    /// comparisons on the small residue of expressions that get this far is not
    /// a cost worth a second spelling of the list. The count is deliberately not
    /// written here — the file is where the set is, and a number repeated
    /// outside it goes stale the first time the set moves.
    ///
    /// Maintenance is `lints/process-lifecycle-syscalls.rs`, which is read
    /// whenever the workspace's `nix` pin moves. A move or a withdrawal is
    /// caught for us — `giwri-threshold` compiles that file's paths against the
    /// workspace's `nix`, as `Known problems` records. An addition is not, and
    /// is what the reading is for.
    pub RAW_PROCESS_SYSCALL_OUTSIDE_THRESHOLD,
    Deny,
    "a process-lifecycle syscall is made outside the crate that owns the operating-system boundary"
}

declare_lint_pass!(GiwriLints => [
    DISCARDED_STORAGE_RESULT,
    ENV_EMPTY_FALLBACK,
    EFFECT_RESULT_SWALLOWED,
    DROPPED_VERIFICATION_REPORT,
    SECRET_VALUE_HYGIENE,
    COMMAND_STARTED_OUTSIDE_THRESHOLD,
    RAW_PROCESS_SYSCALL_OUTSIDE_THRESHOLD,
]);

#[unsafe(no_mangle)]
pub fn register_lints(sess: &rustc_session::Session, lint_store: &mut LintStore) {
    dylint_linting::init_config(sess);
    lint_store.register_lints(&[
        DISCARDED_STORAGE_RESULT,
        ENV_EMPTY_FALLBACK,
        EFFECT_RESULT_SWALLOWED,
        DROPPED_VERIFICATION_REPORT,
        SECRET_VALUE_HYGIENE,
        COMMAND_STARTED_OUTSIDE_THRESHOLD,
        RAW_PROCESS_SYSCALL_OUTSIDE_THRESHOLD,
    ]);
    lint_store.register_late_pass(|_| Box::new(GiwriLints));
}

/// The name the boundary crate compiles under.
///
/// The package is `giwri-threshold` and the crate is `giwri_threshold`: cargo
/// spells a package with hyphens and rustc spells a crate with underscores, and
/// the thing compared here is what `crate_name` returns, which is the second.
const THRESHOLD_CRATE: &str = "giwri_threshold";

/// Whether the boundary rules are suspended for the compilation in progress.
///
/// Two reasons, and they are different predicates rather than one written
/// twice. Inside the boundary crate itself, the rules are the code, so a lint
/// against them would forbid the implementation. And in a test target the rule
/// does not apply at all: a witness that starts `/bin/true` to find out what
/// this host can do must reach the kernel directly, or it is asserting about
/// GIWRI's own wrapper rather than about the operating system.
///
/// The test exemption costs less than it looks like. `--all-targets` compiles a
/// library twice — once ordinarily and once as a test harness — so production
/// code inside a crate that also has unit tests is still seen by the ordinary
/// compilation. What the exemption gives up is only the code that exists
/// nowhere else: `#[cfg(test)]` modules and `tests/` targets.
///
/// # Why a name is enough to identify the boundary crate, and where that stops
///
/// The comparison is against [`THRESHOLD_CRATE`] and nothing else: no
/// source-root path, no manifest check, no marker item. That is what lets
/// `ui/giwri_threshold.rs` exercise the exemption at all, a fixture's crate
/// name being its file stem.
///
/// It also means the privileged identity is adoptable. A workspace member that
/// set `[lib] name = "giwri_threshold"` would suspend both rules for all of its
/// code, and `crates/giwri-threshold/Cargo.toml` does not even pin `[lib] name`
/// — it inherits it from the package name — so the name is not asserted
/// anywhere a reviewer would look. Cargo warns about the resulting
/// output-filename collision, but warns is all it does.
///
/// This is recorded rather than closed, because closing it would not buy what
/// it appears to. These rules catch accidental crossings; an author willing to
/// edit a manifest is equally able to write an inner
/// `#![cfg_attr(dylint_lib = "giwri_lints", allow(..))]`, which the repository
/// already accepts elsewhere. The difference that survives is visibility — an
/// inner attribute sits at the top of the file a reader is reading, and a
/// `[lib] name` line sits in a manifest they never open — and the reader who
/// needs to know that is reading this.
fn boundary_rules_suspended(cx: &LateContext<'_>) -> bool {
    cx.tcx.sess.opts.test
        || cx.tcx.crate_name(rustc_hir::def_id::LOCAL_CRATE).as_str() == THRESHOLD_CRATE
}

/// What to do instead, when `path` is one of the raw lifecycle syscalls.
///
/// # The set, and why it stops where it does
///
/// The mechanism `giwri-threshold` owns is the short process lifecycle —
/// signalling, asking, collecting — and every `nix` entry point into those
/// three is here, rather than the subset an author happened to reach for first:
///
/// - **Signalling.** `kill` and `killpg`. A group kill cannot be told from any
///   other signal by shape, so `kill` is matched bluntly; `killpg` needs no
///   shape argument at all, being a group signal by name, and it is the one
///   call an author blocked by the `kill` arm reaches by changing a single
///   identifier.
/// - **Asking.** `waitid`, which is the non-reaping question the boundary crate
///   wraps.
/// - **Collecting.** `waitpid` and `wait`. These are the sharpest omission the
///   narrower set had, because the incident behind this rule turns on exactly
///   them: #95 was a `SIGKILL` addressed to a group derived from an identifier
///   a reaping wait had already collected, and reaping is the step that makes
///   an identifier reusable. A rule covering the safe question while leaving
///   the dangerous collections invisible would be guarding the wrong half.
/// - **Replacing this process's image.** The `execv` family. This is the same
///   crossing [`COMMAND_STARTED_OUTSIDE_THRESHOLD`] already refuses as
///   `CommandExt::exec`, spelled through `nix`, and it is safe code an author
///   blocked by that arm can reach without writing anything unusual. The
///   guidance is the same refusal, for the same reason: a process that replaces
///   its own image has nothing left to supervise it.
///
/// `nix::unistd::fork` is deliberately **not** here, and its absence is not an
/// oversight. It is an `unsafe fn`, and the workspace sets
/// `unsafe_code = "forbid"` in `[workspace.lints.rust]` — a guard that is both
/// earlier than this one and stronger, since `forbid` cannot be lifted by an
/// `allow` the way a `Deny` lint can. A rule here would add a second, weaker
/// statement of something already held, and its fixture would have to write the
/// very `unsafe` block the workspace exists to refuse. The same reasoning
/// covers a raw `fork`/`exec` pair: the `fork` half cannot be written at all,
/// which is why `docs/engineering-rules.md` now records the residual as `libc`
/// rather than as anything reachable through `nix`.
fn instead_of_raw_syscall(path: &str) -> Option<&'static str> {
    RAW_PROCESS_LIFECYCLE_SYSCALLS
        .iter()
        .find(|(named, _)| *named == path)
        .map(|(_, instead)| *instead)
}

const END_A_GROUP: &str = "end a group through `giwri_threshold::process::GroupLeader::group`";

const ASK_WHETHER_A_CHILD_ENDED: &str =
    "ask whether a child ended through `giwri_threshold::process::GroupLeader::has_ended`";

const COLLECT_A_CHILD: &str = "collect a child through `giwri_threshold::process::GroupLeader::reap` or \
     `GroupMember::reap`; a bare wait reaps, and a reaped identifier is one the \
     kernel may hand to somebody else";

const REPLACE_THIS_IMAGE: &str = "`giwri-threshold` owns no image replacement, because a process that replaces its \
     own image has nothing left to supervise it: start a child with \
     `giwri_threshold::process::start` instead";

/// Every path [`instead_of_raw_syscall`] refuses, against the guidance for it.
///
/// Expanded from `lints/process-lifecycle-syscalls.rs`, which is the one place
/// the set is written down and which `giwri-threshold` expands a second time
/// into imports — so a `nix` release that moved one of these definitions fails
/// that crate's build rather than passing silently here. The file says why at
/// length; the short version is that these fixtures resolve `nix` from the
/// sysroot and so cannot themselves notice.
macro_rules! giwri_process_lifecycle_syscalls {
    ($($group:ident { $($krate:ident $(:: $segment:ident)+ ),+ $(,)? })+) => {
        const RAW_PROCESS_LIFECYCLE_SYSCALLS: &[(&str, &str)] = &[
            $($((
                concat!(stringify!($krate) $(, "::", stringify!($segment))+),
                $group,
            ),)+)+
        ];
    };
}

include!("../../process-lifecycle-syscalls.rs");

/// What to do instead, when `operation` is one of the `Command` verbs that
/// start a process or arrange its group.
///
/// # The set, and why it is closed
///
/// Everything `std` offers for turning a configured `Command` into a running
/// process is here, and the enumeration is checkable rather than hopeful:
///
/// - `std::process::Command` starts a process three ways, and only three —
///   [`spawn`](std::process::Command::spawn) (a handle),
///   [`status`](std::process::Command::status) (a handle, waited on) and
///   [`output`](std::process::Command::output) (a handle, waited on, with its
///   streams captured). Every other inherent method on the type configures the
///   command and returns `&mut Self`; none of them reaches the kernel.
/// - `std::os::unix::process::CommandExt` adds two that matter here:
///   [`exec`](std::os::unix::process::CommandExt::exec), which replaces this
///   process's image, and
///   [`process_group`](std::os::unix::process::CommandExt::process_group),
///   which is configuration but is the configuration this boundary exists to
///   own. Its remaining methods — `uid`, `gid`, `groups`, `pre_exec`,
///   `arg0` — configure the child that one of the five above will start.
///
/// So the set grows only if `std` grows a new way to start a process, which it
/// has not done in a decade. A reader checking this set should read
/// `Command`'s inherent methods and `CommandExt`'s, and ask of each whether it
/// reaches the kernel or only records intent; the five here are the ones that
/// reach it. Adding a sixth is a line in this function, a line in each of the
/// three fixtures, and a blessed `.stderr`.
///
/// # Why `exec` is refused rather than redirected
///
/// The other four name a counterpart in `giwri-threshold`. `exec` has none,
/// and the absence is structural rather than an omission to be filled in
/// later: every operation the boundary crate offers returns a handle to a
/// child the caller then supervises, and a successful `exec` returns nothing
/// to anybody, because the caller has ceased to exist. A boundary whose whole
/// subject is supervising what it started cannot wrap an operation that
/// abolishes the supervisor. So the diagnostic says the boundary owns no such
/// crossing and names what the author should do about it, rather than pointing
/// at a function that would not do the job.
fn instead_of_command_start(operation: &str) -> Option<&'static str> {
    match operation {
        "spawn" => Some(
            "start it with `giwri_threshold::process::start`, or with \
             `start_leading_group` when the caller will end its group",
        ),
        "status" | "output" => Some("run it with `giwri_threshold::process::collect_output`"),
        "process_group" => Some(
            "ask for leadership at the start, with \
             `giwri_threshold::process::start_leading_group`",
        ),
        "exec" => Some(
            "`giwri-threshold` owns no image replacement, because a process \
             that replaces its own image has nothing left to supervise it: \
             start a child with `giwri_threshold::process::start` instead, or \
             take the crossing to `giwri-threshold` and give it a supervised \
             meaning there",
        ),
        _ => None,
    }
}

/// Flags `expr` if it crosses the operating-system boundary outside the crate
/// that owns the crossing.
///
/// One classification, reached two ways. `command.spawn()` is an
/// [`ExprKind::MethodCall`] and `Command::spawn(&mut command)` is an
/// [`ExprKind::Call`]; they compile to the same call, and a rule that saw only
/// the first would be evaded by a transcription any author could make without
/// knowing they had evaded anything. So the two arms of the match below differ
/// in one thing only — how the callee's [`DefId`] is obtained — and everything
/// after that is shared, which is what keeps the two spellings from drifting
/// apart.
///
/// The classification is the resolved callee and nothing else: who owns it
/// ([`is_owned_by_command`]) and what it is called
/// ([`instead_of_command_start`]). Deciding from the *receiver's* written type
/// instead is wrong in both directions, and the fixtures hold both. A
/// `Box<Command>` or a `MutexGuard<Command>` is not a `Command` and rustc
/// dereferences it anyway, so a receiver test lets a real crossing through; and
/// an extension trait of the caller's own with a method named `status`,
/// implemented for `Command` itself, has a receiver that *is* a `Command`
/// while resolving to a method that touches no process at all, so a receiver
/// test convicts code that crosses nothing. Method resolution has already
/// answered the question both tests were approximating, and the answer is the
/// `DefId`.
///
/// The diagnostic is placed at the call site rather than at the expression's
/// own span. In ordinary code they are the same span. In expanded code the
/// expression's span points inside a macro definition, which may be in another
/// crate and is in any case not the line the author has to change; the call
/// site is.
fn check_process_boundary<'tcx>(cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
    if boundary_rules_suspended(cx) {
        return;
    }
    let resolved = match &expr.kind {
        // A path call: an associated function spelled as one, or a raw
        // syscall, whose callee is a path the lint resolves itself.
        ExprKind::Call(callee, _) => callee_def_id(cx, callee),
        // A method call: rustc has already resolved it, through however many
        // dereferences the receiver needed, and this is where it recorded the
        // answer.
        ExprKind::MethodCall(..) => cx.typeck_results().type_dependent_def_id(expr.hir_id),
        // The operation named as a value rather than called here:
        // `.map(Command::spawn)`, or a `fn` binding called later through a
        // local. The crossing happens all the same, and this is the only place
        // the definition is still nameable — an indirect call's callee resolves
        // to the local, not to what the local holds.
        ExprKind::Path(qpath) if !is_callee_of_parent(cx, expr) => {
            match cx.qpath_res(qpath, expr.hir_id) {
                Res::Def(DefKind::Fn | DefKind::AssocFn, did) => Some(did),
                _ => None,
            }
        }
        _ => return,
    };
    let Some(did) = resolved else {
        return;
    };
    let at = expr.span.source_callsite();
    // A `Command` operation is tested for first, because its test is a parent
    // lookup where the syscall test is a path string. The two sets do not
    // overlap: the syscalls are free functions in `nix` and no method of any
    // type resolves to one, so the order is a cost decision and not a
    // precedence.
    let (lint, message, instead) = if is_owned_by_command(cx, did)
        && let Some(instead) = instead_of_command_start(cx.tcx.item_name(did).as_str())
    {
        (
            COMMAND_STARTED_OUTSIDE_THRESHOLD,
            COMMAND_START_MESSAGE,
            instead,
        )
    } else if let Some(instead) = instead_of_raw_syscall(cx.tcx.def_path_str(did).as_str()) {
        // Matched on the resolved callee rather than on anything about the
        // argument, because what makes a signal a group signal — a negated
        // identifier — is a shape, and a shape is evaded by binding the
        // negation to a local.
        (
            RAW_PROCESS_SYSCALL_OUTSIDE_THRESHOLD,
            "a process-lifecycle syscall is made outside `giwri-threshold`",
            instead,
        )
    } else {
        return;
    };
    span_lint_and_help(cx, lint, at, message, None, instead);
}

/// The one sentence every spelling of a forbidden crossing is reported with.
///
/// Worded to cover all five operations rather than only the four that start
/// something: `CommandExt::process_group` is configuration, and a primary line
/// telling an author their code started a process when it did not is a
/// diagnostic they have to reconcile before they can act on the help text. This
/// is the lint declaration's own sentence, verbatim.
const COMMAND_START_MESSAGE: &str = "a process is started, or given a group, outside `giwri-threshold`, the crate that owns \
     the operating-system boundary";

/// Whether `did` is an operation `std::process::Command` owns.
///
/// This is the whole of the ownership question, for both spellings, and it is
/// asked of the resolved callee rather than of the receiver. Two shapes make
/// that necessary and neither is exotic: a free
/// `fn status(command: &mut Command, ..)` — the wrapper this rule invites an
/// author to write — and an extension trait of the caller's own with a method
/// named `status` implemented for `Command`. Both have a `Command` in the
/// receiver position; neither performs the operation whose name they borrow.
/// Judging them by that name would deny code that crosses no boundary, with no
/// escape but an `allow`.
///
/// Ownership is read from the callee's parent. An inherent operation's parent
/// is an `impl` whose self type is the one under test; a trait operation's is
/// the trait itself, which is how `CommandExt::process_group` is reached, since
/// it has no inherent impl to be found in. Spelling it as the trait rather than
/// as its implementing type is deliberate: `CommandExt` is implemented for
/// `Command` alone, and the path is what the author wrote.
fn is_owned_by_command(cx: &LateContext<'_>, did: DefId) -> bool {
    let Some(owner) = cx.tcx.opt_parent(did) else {
        return false;
    };
    match cx.tcx.def_kind(owner) {
        // Normalization is skipped rather than forgotten: what is being asked
        // is whether the impl's self type is one named ADT, and an alias that
        // needed normalizing to become `Command` could not be the self type of
        // the impl `Command` declares for itself.
        DefKind::Impl { .. } => is_process_command(
            cx,
            cx.tcx
                .type_of(owner)
                .instantiate_identity()
                .skip_normalization(),
        ),
        DefKind::Trait => cx.tcx.def_path_str(owner) == "std::os::unix::process::CommandExt",
        _ => false,
    }
}

/// Whether `ty` is `std::process::Command`, however the author spelled it.
///
/// Asked only of an `impl`'s self type, by [`is_owned_by_command`], and never
/// of a receiver: a receiver's written type is not what a method call resolved
/// through. Resolved rather than matched on text, because the whole reason
/// this is a lint and not a `scripts/rules-check.sh` grep is that `status` and
/// `output` are ordinary English words that GIWRI's own domain types use.
/// `NixStatus::status` is the live example, in production.
fn is_process_command(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    ty.peel_refs()
        .ty_adt_def()
        .is_some_and(|adt| cx.tcx.def_path_str(adt.did()) == "std::process::Command")
}

/// Whether `did` is the item `name` defined in the crate `krate`.
fn is_item(cx: &LateContext<'_>, did: DefId, krate: &str, name: &str) -> bool {
    cx.tcx.crate_name(did.krate).as_str() == krate && cx.tcx.item_name(did).as_str() == name
}

/// Whether `ty` is an error type whose discard hides a failed effect.
fn is_effect_error(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    is_item(cx, adt.did(), "giwri_store", "StoreError")
        || cx.tcx.def_path_str(adt.did()) == "std::io::Error"
}

/// Whether `expr` is a path-normalization call — `std::path::absolute` or
/// `std::fs::canonicalize` — whose `Result` idiomatically falls back to its
/// input. `path.unwrap_or(original)` on one of these is normalize-or-use-as-is,
/// not a swallowed data-access failure, so it is excluded from the swallow lint.
fn is_path_normalization(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if let ExprKind::Call(callee, _) = &expr.kind
        && let Some(did) = callee_def_id(cx, callee)
    {
        let path = cx.tcx.def_path_str(did);
        return path == "std::path::absolute" || path == "std::fs::canonicalize";
    }
    false
}

/// Whether `ty` is a `Result` whose error is a storage or effect failure.
fn is_effect_result(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    if let Some(adt) = ty.ty_adt_def()
        && cx.tcx.is_diagnostic_item(sym::Result, adt.did())
        && let rustc_middle::ty::TyKind::Adt(_, args) = ty.kind()
    {
        return is_effect_error(cx, args.type_at(1));
    }
    false
}

/// Whether `ty` is a verification report whose construction promises a
/// consultation.
fn is_verification_report(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    [
        ("giwri_store", "VerificationReport"),
        ("giwri_history", "HistoryVerificationReport"),
        ("giwri_lore", "StoreAudit"),
    ]
    .iter()
    .any(|(krate, name)| is_item(cx, adt.did(), krate, name))
}

/// Whether discarding a value of `ty` is this lint's business.
fn is_discard_flagged(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    if let Some(adt) = ty.ty_adt_def() {
        if cx.tcx.is_diagnostic_item(sym::Result, adt.did()) {
            if let rustc_middle::ty::TyKind::Adt(_, args) = ty.kind() {
                return is_effect_error(cx, args.type_at(1));
            }
        }
    }
    is_verification_report(cx, ty)
}

/// Whether `expr` is the callee of the call it sits in.
///
/// A call's callee is itself a path expression, so the point-free arm would
/// otherwise report every ordinary call a second time — once for the call and
/// once for the path inside it. The [`ExprKind::Call`] arm is the one that
/// owns that case, because it is the one whose span is the call.
fn is_callee_of_parent(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    matches!(
        cx.tcx.parent_hir_node(expr.hir_id),
        Node::Expr(Expr {
            kind: ExprKind::Call(callee, _),
            ..
        }) if callee.hir_id == expr.hir_id
    )
}

/// The `DefId` a plain callee path resolves to, when it is one.
fn callee_def_id(cx: &LateContext<'_>, callee: &Expr<'_>) -> Option<DefId> {
    if let ExprKind::Path(qpath) = &callee.kind
        && let Res::Def(_, did) = cx.qpath_res(qpath, callee.hir_id)
    {
        return Some(did);
    }
    None
}

/// Whether `expr` is a direct `std::env::var` / `std::env::var_os` call.
fn is_env_read(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    if let ExprKind::Call(callee, _) = &expr.kind
        && let Some(did) = callee_def_id(cx, callee)
    {
        let path = cx.tcx.def_path_str(did);
        return path == "std::env::var" || path == "std::env::var_os";
    }
    false
}

/// Whether `ty` is `String` or `OsString` — the two string types whose
/// `Default` is the empty string.
fn is_owned_string_ty(cx: &LateContext<'_>, ty: Ty<'_>) -> bool {
    let Some(adt) = ty.ty_adt_def() else {
        return false;
    };
    let path = cx.tcx.def_path_str(adt.did());
    path == "std::string::String" || path == "std::ffi::OsString"
}

/// Whether `did` is the `Default::default` associated function — either the
/// trait method itself or a resolved impl of it.
fn is_default_default(cx: &LateContext<'_>, did: DefId) -> bool {
    if cx.tcx.is_diagnostic_item(sym::default_fn, did) {
        return true;
    }
    cx.tcx.item_name(did).as_str() == "default"
        && cx
            .tcx
            .trait_of_assoc(did)
            .is_some_and(|t| cx.tcx.is_diagnostic_item(sym::Default, t))
}

/// Whether `expr` spells an empty string: `""`, `String::new()`,
/// `OsString::new()`, `String::from("")`, `Default::default()` at a
/// `String`/`OsString` type, or a conversion method on an empty literal.
fn is_empty_string_value(cx: &LateContext<'_>, expr: &Expr<'_>) -> bool {
    match &expr.kind {
        ExprKind::Lit(lit) => matches!(lit.node, LitKind::Str(text, _) if text.as_str().is_empty()),
        ExprKind::MethodCall(_, receiver, [], _) => is_empty_string_value(cx, receiver),
        ExprKind::Call(callee, args) => {
            let Some(did) = callee_def_id(cx, callee) else {
                return false;
            };
            let path = cx.tcx.def_path_str(did);
            match path.as_str() {
                "std::string::String::new" | "std::ffi::OsString::new" => true,
                // `Default::default()` is a zero-argument call, so it needs the
                // type to say which `Default` it is: only `String`/`OsString`
                // default to the empty string. Review finding TOOL-F3.
                _ if args.is_empty() => {
                    is_default_default(cx, did)
                        && is_owned_string_ty(cx, cx.typeck_results().expr_ty(expr))
                }
                _ if args.len() == 1 => is_empty_string_value(cx, &args[0]),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether `name` is the repository's narrow plaintext-secret wrapper
/// vocabulary rather than merely secret-related metadata.
fn is_secret_value_type(name: &str) -> bool {
    name.ends_with("SecretValue") || name == "DeliveredSecret"
}

impl<'tcx> LateLintPass<'tcx> for GiwriLints {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        if let ItemKind::Struct(_, _, variant) = item.kind
            && is_secret_value_type(cx.tcx.item_name(item.owner_id.def_id).as_str())
            // The field's resolved type, not the spelling the author chose
            // for it. A snippet comparison against "String" reads a type
            // alias, a fully-qualified `std::string::String`, or a `use`
            // rename as something else and lets the growable buffer through
            // — review finding SHL-F1. `is_owned_string_ty` is the same
            // resolution the Clone arm below and `is_empty_string_value`
            // already use.
            && variant.fields().iter().any(|field| {
                is_owned_string_ty(
                    cx,
                    cx.tcx
                        .type_of(field.def_id)
                        .instantiate_identity()
                        .skip_norm_wip(),
                )
            })
        {
            span_lint_and_help(
                cx,
                SECRET_VALUE_HYGIENE,
                item.span,
                "a secret value type stores a growable string buffer",
                None,
                "use a non-Clone exact-capacity zeroizing buffer, or state a reviewed exception beside the type",
            );
        }

        let ItemKind::Impl(implementation) = item.kind else {
            return;
        };
        let Some(trait_ref) = implementation.of_trait else {
            return;
        };
        let Some(trait_id) = trait_ref.trait_ref.trait_def_id() else {
            return;
        };
        if cx.tcx.item_name(trait_id).as_str() != "Clone" {
            return;
        }
        let self_type = cx
            .tcx
            .type_of(item.owner_id)
            .instantiate_identity()
            .skip_norm_wip();
        let Some(secret) = self_type.ty_adt_def() else {
            return;
        };
        if is_secret_value_type(cx.tcx.item_name(secret.did()).as_str()) {
            span_lint_and_help(
                cx,
                SECRET_VALUE_HYGIENE,
                cx.tcx.def_span(secret.did()),
                "a secret value type derives Clone",
                None,
                "use a non-Clone exact-capacity zeroizing buffer, or state a reviewed exception beside the type",
            );
        }
    }

    fn check_local(&mut self, cx: &LateContext<'tcx>, local: &'tcx LetStmt<'tcx>) {
        if !matches!(local.pat.kind, PatKind::Wild) {
            return;
        }
        let Some(init) = local.init else {
            return;
        };
        if local.span.from_expansion() {
            return;
        }
        let ty = cx.typeck_results().expr_ty(init);
        if is_discard_flagged(cx, ty) {
            span_lint_and_help(
                cx,
                DISCARDED_STORAGE_RESULT,
                local.span,
                "a storage, effect, or verification outcome is discarded with `let _ =`",
                None,
                "propagate or consult it; a deliberate discard states its justification beside \
                 `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(discarded_storage_result))]`",
            );
        }
    }

    fn check_expr(&mut self, cx: &LateContext<'tcx>, expr: &'tcx Expr<'tcx>) {
        // The boundary rules run first, and they run on expanded code too.
        // Everything below this call is a rule about how a human wrote a line,
        // and generated code is rightly outside it; the boundary rules are not
        // rules about writing, they are rules about which crate is allowed to
        // touch the operating system. A `macro_rules!` wrapper around
        // `command.spawn()` reaches the kernel exactly as the bare call does,
        // so a rule that stopped at the expansion boundary would hold only
        // until somebody wrote the wrapper — and writing the wrapper is the
        // obvious move when the rule is in the way.
        check_process_boundary(cx, expr);

        if expr.span.from_expansion() {
            return;
        }

        let ExprKind::MethodCall(segment, receiver, args, _) = &expr.kind else {
            return;
        };

        if is_env_read(cx, receiver) {
            let empty = match (segment.ident.as_str(), args) {
                ("unwrap_or_default", []) => true,
                ("unwrap_or", [fallback]) => is_empty_string_value(cx, fallback),
                _ => false,
            };
            if empty {
                span_lint_and_help(
                    cx,
                    ENV_EMPTY_FALLBACK,
                    expr.span,
                    "an absent environment variable silently becomes an empty string",
                    None,
                    "handle absence explicitly (`.ok()` and match, or a stated non-empty default)",
                );
            }
        }

        // A storage or effect Result whose failure is swallowed into a fallback.
        let receiver_ty = cx.typeck_results().expr_ty(receiver);
        if is_effect_result(cx, receiver_ty) && !is_path_normalization(cx, receiver) {
            let swallows = matches!(segment.ident.as_str(), "unwrap_or_default")
                || (segment.ident.as_str() == "unwrap_or" && args.len() == 1);
            if swallows {
                span_lint_and_help(
                    cx,
                    EFFECT_RESULT_SWALLOWED,
                    expr.span,
                    "a storage or effect failure is silently swallowed into a fallback",
                    None,
                    "propagate the failure, or state why a fallback is correct beside \
                     `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(effect_result_swallowed))]`",
                );
            }
        }
    }

    fn check_stmt(&mut self, cx: &LateContext<'tcx>, stmt: &'tcx Stmt<'tcx>) {
        let StmtKind::Semi(expr) = &stmt.kind else {
            return;
        };
        if expr.span.from_expansion() {
            return;
        }

        // A `.ok()` on a storage or effect Result used as a bare statement
        // drops the outcome: the Option it makes is thrown away unread.
        if let ExprKind::MethodCall(segment, receiver, [], _) = &expr.kind
            && segment.ident.as_str() == "ok"
            && is_effect_result(cx, cx.typeck_results().expr_ty(receiver))
        {
            span_lint_and_help(
                cx,
                EFFECT_RESULT_SWALLOWED,
                stmt.span,
                "a storage or effect outcome is dropped by `.ok()` as a bare statement",
                None,
                "consult or propagate it, or state why it may be dropped beside \
                 `#[cfg_attr(dylint_lib = \"giwri_lints\", allow(effect_result_swallowed))]`",
            );
        }

        // A verification report computed as a bare statement and dropped.
        if is_verification_report(cx, cx.typeck_results().expr_ty(expr)) {
            span_lint_and_help(
                cx,
                DROPPED_VERIFICATION_REPORT,
                stmt.span,
                "a verification report is computed and dropped without being consulted",
                None,
                "bind it and check its findings (`is_clean()` / the problems it lists)",
            );
        }
    }
}

#[test]
fn ui() {
    dylint_testing::ui_test(env!("CARGO_PKG_NAME"), "ui");
}
