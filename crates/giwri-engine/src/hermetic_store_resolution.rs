//! Turning one authored Nix installable into an exact realized output path,
//! the runtime closure Nix states for it, and the provenance that explains
//! both.
//!
//! This is the whole of what M2.3 N2 adds behind
//! [`crate::runtime_realization::RuntimeProvider`]. Everything above it is
//! M2.1's — the durable `RuntimeResolution` that authorizes this work, the
//! result that records it, and the Waking that points at that result.
//! Everything below it belongs to Nix: no evaluator, no lock semantics, no
//! store graph traversal, and no derivation format is written here.
//!
//! # The commands, and nothing else
//!
//! `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md` froze the V1 command
//! surface, and `agent-plans/2026-12-04-nix-runtime-definitions.md` widened it
//! by exactly what a package-set source needs. [`Realizing`] composes it:
//!
//! ```text
//! nix-prefetch-url --unpack --name nixpkgs-<rev> --type sha256 <archive url>   (package set, first use)
//! nix --extra-experimental-features 'nix-command flakes' build --out-link <root> \
//!     --print-out-paths --no-write-lock-file --option sandbox true -- <installable>
//! nix --extra-experimental-features nix-command build --out-link <root> \
//!     --print-out-paths --option sandbox true --file <file GIWRI wrote>    (package set)
//! nix-store --query --requisites <realized output>
//! nix --extra-experimental-features nix-command config show system
//! nix --version
//! ```
//!
//! The prefetch establishes a nixpkgs pin no history recorded yet. A build
//! realizes; `--file` is only ever followed by a file this engine rendered
//! from its own template, so no authored string reaches it. The store query
//! is Nix's own answer to what the runtime closure is — GIWRI never traverses
//! references, never parses a NAR, and never recomputes the store graph. The
//! last two are provenance, asked only once a realization exists, so a host
//! with no Nix pays for nothing.
//!
//! # What holds the realization still while GIWRI records it
//!
//! N0 froze the first command with `--no-link`, on the reading that a
//! workflow checkout must not acquire a `result` symlink as a side effect of
//! running. That half is right and is kept. What it also forfeited was the
//! *garbage-collection root* that link is, and Nix's store is not a place a
//! realization simply stays: `nix-collect-garbage`, or a host with
//! `nix.gc.automatic`, deletes any store path no root names. Between this
//! module's four invocations, and again between the last of them and N3's
//! projection, an unrooted realization is collectable — so a collection in
//! that window turns a successful build into a [`CLOSURE_UNSTATED`] refusal,
//! or hands the sandbox a closure member that no longer exists.
//!
//! So the link is not forfeited; it is moved somewhere it belongs. Every
//! realization is built with `--out-link` into engine-private storage, at a
//! path the caller keys by the durable operation that authorized it, and the
//! author's checkout still acquires nothing. Nix registers that link as an
//! indirect root — measured on a single-user 2.35.2 installation on
//! 2026-09-02: `nix-store --gc --print-roots` named the engine-held link, a
//! matching entry appeared under `/nix/var/nix/gcroots/auto`, re-realizing the
//! same installable to the same link left exactly one root rather than
//! accumulating them, and deleting the link made the output rootless again.
//! A root names a closure, not a path, so rooting the output roots every
//! member N3 goes on to project.
//!
//! The root is released only when an operator asks for it, by name, through
//! `giwri reclaim runtime-cache apply` — see
//! [`crate::runtime_cache_reclamation`]. The owner settled the question on
//! 2026-09-03: reconstructibility is **reference-level**, so a released root
//! leaves its `RuntimeResolutionResult` exactly as it was — still explaining
//! every Waking that used it, still naming the output path realized — and the
//! next ordinary authoritative operation re-realizes and roots it again
//! through these same four commands, with no reconciliation step. What that
//! release may never do is unpin content a live Waking depends on, which is
//! why it is computed from the recorded history rather than from this
//! module's own view of a directory.
//!
//! GIWRI supplies every option itself, and the authored installable arrives as
//! one argument after `--`. Nothing here ever passes `--impure`, `--expr`,
//! `--file`, `--update-input`, `--refresh`, or a substituter override: those
//! provider modes are uncharacterized, they stay refused, and the way they
//! stay refused is that no code path can spell them. The realization
//! invocation also states the build-isolation setting itself rather than
//! inheriting whatever the account's configuration says —
//! [`BUILD_ISOLATION_SETTING`] carries the whole of that argument, including
//! what it does not buy. `--no-write-lock-file` is
//! GIWRI's own, and it is why resolving a Runtime never rewrites the author's
//! lock file as a side effect of running a workflow.
//!
//! # What lockedness verification actually costs, measured
//!
//! The N0 spike's settled decision 1 keeps the authored grammar carry-only and
//! leaves lockedness to the resolution attempt. Measured against Nix 2.35.2 on
//! 2026-09-02, that attempt is *quieter* than the decision assumed: a flake
//! whose input is unlocked does not fail under `--no-write-lock-file`. Nix
//! resolves the input, refuses to write the lock — the tree is not mutated,
//! which is the half of the claim that holds exactly — and warns:
//!
//! ```text
//! warning: not writing modified lock file of flake 'path:…'
//! ```
//!
//! So this module claims no lockedness classification, and no code here reads
//! that warning to invent one. What it claims instead is the thing that is
//! true either way and is what a historical Waking actually needs: the exact
//! realized output path this resolution obtained. A locked source resolves to
//! the same output path again; an unlocked one may resolve to another, and
//! then there are two results, each retained, each explaining the Wakings that
//! used it. That is `docs/runtime-environment-and-secret-semantics.md`'s
//! per-Waking law doing the work a syntactic lock check was never going to do.
//!
//! # A refusal detail is GIWRI's own words
//!
//! A refusal becomes a `ProviderRefusal`, and a `ProviderRefusal` becomes a
//! failed `RuntimeResolutionResult` that is retained for as long as the
//! history that names it — so whatever a refusal detail says is durable, and
//! `docs/runtime-environment-and-secret-semantics.md` §4.2's law that a
//! provider credential reaches no durable record is a law about this text.
//!
//! Nix's own diagnostics cannot satisfy it. A private substituter is reached
//! with a credential a host states for itself, hosts commonly state one inline
//! in the cache URL, and an ordinary authentication or network failure echoes
//! that URL back on standard error. A redactor over the tool's text would be
//! GIWRI guessing at the shapes a credential can take in prose it does not
//! author; every detail composed here is therefore GIWRI's own — the
//! refusal code, the exit status, and the argument vector this module built,
//! which carries the authored installable and nothing else. Nix's text is not
//! shortened or scrubbed on the way to a record: `crate::hermetic_store_tooling`
//! never reads it at all, so there is no code path that could spell it into
//! one. What an operator does with `nix_installable_unrealized` is run the
//! rendered command, which is exact.
//!
//! # An interrupted tool decided nothing, and neither did an overdue one
//!
//! Every invocation goes through [`ask`], which keeps five answers apart: the
//! tooling could not be run, the tool ran and refused, the tool was terminated
//! by a signal, the tool was still running at the transport's wall-clock
//! ceiling and was ended there, and the tool said more than the transport
//! accepts and was ended there. The last three are [`INTERRUPTED`], [`OVERDUE`]
//! and [`OVERSAID`] rather than an ordinary failure, because none of those
//! realizations finished: the first was ended by somebody else, the other two
//! by this engine declining to wait past `crate::hermetic_store_tooling`'s
//! stated ceilings. An oversaid invocation is never accepted as a short
//! answer: what it printed is a statement cut off partway, and this module
//! refuses it rather than parsing it. N0 measured the recovery
//! for the first: an ordinary replay of the identical locked installable
//! converged on the identical output path with no reconciliation step, and an
//! overdue invocation replays by the same ordinary path. Either way it is
//! provider-resolution ambiguity — Summon `ambiguous_retry` has no
//! jurisdiction over it, and cannot acquire one, because no Waking exists for
//! a resolution with no successful result.
//!
//! # What this slice deliberately does not do
//!
//! N2 realizes and records; it does not project. Projecting each closure
//! member at its native absolute path — a directory or file bound read-only, a
//! link reproduced as itself — is N3's, it happens where every other
//! realization's userspace is stated — `hermetic_provider`'s
//! `RuntimeRealization::userspace` — and settled decision 2 fixes its shape
//! (per member, never a whole-store bind). So [`RealizedEnvironment::closure`]
//! is shaped for that consumer and stays executor-local physical input rather
//! than durable identity: the durable result records its *size*, never its
//! members. Environment
//! composition and network/secret conformance are N4's for the same reason:
//! contributing a `PATH` into a userspace nothing has projected yet would be a
//! statement this slice cannot make truthfully.

use crate::engine_private_location::EnginePrivateLocation;
use crate::hermetic_resolution::Unrealized;
use crate::hermetic_store_expression::{archive_url, source_name};
use crate::hermetic_store_tooling::{LocatedNix, NixInvocation, NixStatus, NixTool, NixTooling};
use giwri_grammar::NixpkgsRevision;
use giwri_threshold::anchored_walk::{Directory, NodeState};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// No Nix could be located, or the located tool would not run. Distinct from a
/// tool that ran and refused, which is an answer about the installable.
pub(crate) const TOOLING_UNAVAILABLE: &str = "nix_tooling_unavailable";

/// Nix ran and did not realize the installable.
///
/// Evaluation, substitution, and build failures deliberately reach one code:
/// Nix reports them through one exit status, and a vocabulary promising to
/// tell them apart would be promising something the tool does not supply. The
/// detail is GIWRI's own — the invocation it built and the status it read —
/// for the reason the module's "a refusal detail is GIWRI's own words"
/// section states.
pub(crate) const UNREALIZED: &str = "nix_installable_unrealized";

/// A tool was terminated by a signal. It refused nothing; its work is
/// unfinished.
pub(crate) const INTERRUPTED: &str = "nix_realization_interrupted";

/// A tool was still running at the transport's ceiling and was ended there. It
/// refused nothing either, and it was GIWRI that ended it.
///
/// Distinct from [`INTERRUPTED`] on purpose: a signal is somebody else's
/// decision about this executor, while an overdue invocation is this engine
/// declining to wait forever, and the two ask an operator to look at different
/// things.
pub(crate) const OVERDUE: &str = "nix_realization_overdue";

/// A tool said more than the transport accepts and was ended there. It refused
/// nothing either, and it was GIWRI that stopped listening.
///
/// Distinct from [`OVERDUE`] for the reason that one is distinct from
/// [`INTERRUPTED`]: an operator reading this looks at what the located tool
/// printed, which is a different question from what it was waiting on. What
/// this code never means is a shortened answer — a statement cut off partway
/// is refused here rather than parsed.
pub(crate) const OVERSAID: &str = "nix_realization_oversaid";

/// Nix realized something other than exactly one output.
pub(crate) const AMBIGUOUS_OUTPUT: &str = "nix_output_ambiguous";

/// The realized output is not one this provider can accept: not a store path,
/// or not an executable environment.
pub(crate) const UNUSABLE_OUTPUT: &str = "nix_output_unusable";

/// Nix would not state the runtime closure of what it realized.
pub(crate) const CLOSURE_UNSTATED: &str = "nix_closure_unstated";

/// Nix would not state the platform or version that explains what it realized.
pub(crate) const PROVENANCE_UNSTATED: &str = "nix_provenance_unstated";

/// The declared Runtime named no source for this provider to realize.
pub(crate) const SOURCELESS: &str = "nix_source_absent";

/// GIWRI could not establish the engine-held garbage-collection root a
/// realization is built into.
///
/// Refused *before* Nix is asked for anything: a realization built with
/// nowhere to be rooted is one the store may collect while the engine is
/// still recording it, and building it anyway would trade a stated refusal
/// for an unexplained later disappearance.
pub(crate) const UNROOTED: &str = "nix_realization_unrooted";

/// A package set's nixpkgs archive could not be pinned: `nix-prefetch-url`
/// refused, or printed something other than one `sha256` GIWRI can render.
pub(crate) const UNFETCHABLE: &str = "nix_source_unfetchable";

/// A pin some earlier result recorded for this nixpkgs revision is not a
/// `sha256` GIWRI can render. Merged-in history is untrusted input that is
/// about to become code, so it is held to the same check a fresh pin is.
pub(crate) const PIN_MALFORMED: &str = "nix_source_pin_malformed";

/// Earlier results recorded two or more different pins for one nixpkgs
/// revision. GIWRI does not choose between them — not by recency, not by
/// count — and refuses until the definition names another revision.
pub(crate) const PIN_DIVERGENT: &str = "nix_source_pin_divergent";

/// The history a package set's pin is read from, or the store its rendered
/// expression is preserved into, could not answer.
pub(crate) const UNRECORDABLE: &str = "nix_source_unrecordable";

/// The rendered expression could not be written where Nix is handed it.
pub(crate) const INPUT_UNWRITABLE: &str = "nix_source_unwritable";

/// Where an ordinary Nix installation keeps realized outputs.
///
/// Nix states its system and its version but has no setting that states this
/// (measured: `nix config show` carries no `store-dir` on 2.35.2), so it is a
/// stated constant rather than a provider answer, and a build with a
/// non-default store directory is outside the V1 contract. It is a field on
/// the provider rather than a literal in this path so the realization contract
/// can be measured on a host that has no Nix at all.
pub(crate) const NIX_STORE_DIRECTORY: &str = "/nix/store";

/// Where an ordinary installation keeps the configuration a daemon obeys.
///
/// The client's own command line cannot reach a daemon's build boundary, so
/// this is the file [`attest_build_isolation`] reads. Stated as a constant and
/// injectable, so the attestation is measured on a scripted directory rather
/// than on whatever the machine running the tests happens to carry.
pub(crate) const NIX_CONFIGURATION_DIRECTORY: &str = "/etc/nix";

/// The configuration file that installation reads first.
const NIX_CONFIGURATION_FILE: &str = "nix.conf";

/// The drop-in directory read after it, whose members end in this.
const NIX_CONFIGURATION_DROP_INS: &str = "nix.conf.d";

/// The extension a drop-in must carry to be read.
const DROP_IN_EXTENSION: &str = "conf";

/// The two settings values that mean the build boundary is off, or partly off.
///
/// `relaxed` is not "on with a caveat": it lets a fixed-output derivation and
/// anything declaring `__noChroot` build with no boundary at all, which is
/// exactly the authority this engine's records claim was not granted.
const ISOLATION_REFUSED: [&str; 2] = ["false", "relaxed"];

/// The realization was refused because the installation's own configuration
/// states the build boundary off, and the client cannot turn it back on.
pub(crate) const ISOLATION_DISABLED: &str = "nix_build_isolation_disabled";

/// The realization was refused because a configuration file that *is there*
/// could not be read, so what it states about the build boundary is unknown.
pub(crate) const CONFIGURATION_UNREADABLE: &str = "nix_configuration_unreadable";

/// The realization was refused because the configuration reaches for another
/// file this attestation does not follow, so the effective setting is not in
/// front of it.
pub(crate) const CONFIGURATION_UNATTESTABLE: &str = "nix_configuration_unattestable";

/// The directives that pull another file into a configuration: the ordinary
/// one, and the one whose failure to resolve is tolerated.
///
/// Both are refused, and the tolerant spelling no less than the other: what
/// makes a file unattestable here is that a setting may arrive from somewhere
/// this parser is not looking, and `!include` reaching a file that does exist
/// carries a setting exactly as `include` does.
const INCLUSION_DIRECTIVES: [&str; 2] = ["include", "!include"];

/// The realization was refused because a path the provider named is not the
/// real directory in the store that its spelling claims — a symbolic link, or
/// something that is not a directory at all.
pub(crate) const STORE_PATH_UNREAL: &str = "nix_store_path_unreal";

/// The subdirectory that makes a realized output an executable *environment*
/// rather than an arbitrary package.
///
/// N0's V1 source restriction: the output is Nix-produced, so GIWRI can later
/// contribute its `bin` to `PATH` without manufacturing an FHS tree or
/// guessing where dependencies live.
const EXECUTABLE_DIRECTORY: &str = "bin";

/// What one authoritative resolution obtained, in provider vocabulary.
///
/// [`Self::output`] is both the realized location and the strong
/// provider-native identity: N0 measured one locked installable realizing to a
/// byte-identical output path across two independent stores, so it names
/// content rather than a place. [`Self::closure`] is physical projection input
/// for N3 and is never durable identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RealizedEnvironment {
    /// The single realized output path.
    pub(crate) output: PathBuf,
    /// The runtime closure Nix stated for that output, in the order Nix
    /// stated it. Executor-local physical input; only its size is recorded.
    pub(crate) closure: Vec<PathBuf>,
    /// The system string Nix states for itself, verbatim.
    pub(crate) system: String,
    /// The version string Nix states for itself, verbatim.
    pub(crate) version: String,
    /// Which search layer located the tooling that answered.
    pub(crate) origin: &'static str,
}

/// What one realization hands `nix build` to evaluate.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Evaluated<'a> {
    /// An authored installable, carried as one argument after `--`.
    Installable(&'a str),
    /// A file this engine wrote from a preserved object: `path` is what Nix is
    /// handed, and `spelled` is the project-relative spelling a refusal states
    /// so an operator can hand Nix the same file from the project root.
    File {
        /// The file Nix evaluates.
        path: &'a Path,
        /// The same file, as the project root names it.
        spelled: &'a str,
    },
}

impl Evaluated<'_> {
    /// The experimental features this form needs, stated by GIWRI on every
    /// invocation rather than left to whatever the account's configuration
    /// enables: the new command line needs `nix-command`, and an installable
    /// may be a flake reference, which needs `flakes` too. A rendered file is
    /// evaluated without flakes at all, which is the point of rendering one.
    const fn features(self) -> &'static str {
        match self {
            Self::Installable(_) => INSTALLABLE_FEATURES,
            Self::File { .. } => COMMAND_FEATURES,
        }
    }

    /// What a refusal states as the evaluated thing.
    fn spelled_text(self) -> String {
        match self {
            Self::Installable(installable) => installable.to_owned(),
            Self::File { spelled, .. } => spelled.to_owned(),
        }
    }
}

/// The option that states a feature set for one invocation.
const FEATURES_OPTION: &str = "--extra-experimental-features";

/// What every invocation of the new command line needs.
const COMMAND_FEATURES: &str = "nix-command";

/// What an authored installable may need: it may be a flake reference.
const INSTALLABLE_FEATURES: &str = "nix-command flakes";

/// Realizes `installable` through `tooling`, and states what was obtained.
///
/// Called only from a provider holding a `ProviderAuthority`, and therefore
/// only after the durable `RuntimeResolution` exists: not one evaluation,
/// substitution, or build can precede it.
///
/// The installable form in one call, which is how this module's own
/// specimens drive it; a provider composes [`begin`] and [`Realizing::build`]
/// itself, because a package set asks the located installation something in
/// between.
#[cfg(test)]
pub(crate) fn realize(
    tooling: &dyn NixTooling,
    store: &Path,
    roots: &EnginePrivateLocation,
    configuration: &Path,
    held_as: &str,
    installable: &str,
    project_root: &Path,
) -> Result<RealizedEnvironment, Unrealized> {
    begin(tooling, store, roots, configuration, held_as, project_root)?
        .build(Evaluated::Installable(installable))
}

/// One realization under way: attested, held against reclamation, rooted, and
/// asking one located installation everything it asks.
///
/// Split from [`Realizing::build`] so a provider that must ask the same
/// installation something *before* it can say what to build — a package set's
/// first nixpkgs pin — asks it here, after every guard [`begin`] establishes
/// and before anything is built.
pub(crate) struct Realizing<'t> {
    /// Held for the whole realization, shared with every other provider write
    /// and exclusive of reclamation. Never read: holding it is its purpose.
    _against_reclamation: posix::fcntl::Flock<std::fs::File>,
    root: PathBuf,
    nix: Box<dyn LocatedNix + 't>,
    store: &'t Path,
}

/// Establishes every guard a realization stands on, in order, and locates the
/// installation it will ask.
///
/// # Errors
///
/// As [`realize`], for everything before the build.
pub(crate) fn begin<'t>(
    tooling: &'t dyn NixTooling,
    store: &'t Path,
    roots: &EnginePrivateLocation,
    configuration: &Path,
    held_as: &str,
    project_root: &Path,
) -> Result<Realizing<'t>, Unrealized> {
    // Before anything is located, asked, or built: a realization this engine
    // would go on to record as isolated, on an installation whose own
    // configuration says builds are not, is a record that is not true.
    attest_build_isolation(configuration)?;

    // Held for the whole realization, shared with every other provider write
    // and exclusive of reclamation: the link this build is about to write is
    // exactly what an eligible-looking entry being moved aside would take with
    // it. See `crate::runtime_cache_reclamation::RECLAMATION_LOCK`.
    let against_reclamation = crate::runtime_cache_reclamation::hold_for_provider_write(
        &roots.enclosing(),
    )
    .map_err(|error| {
        Unrealized::new(
            UNROOTED,
            format!(
                "{} is not a place this engine can hold a garbage-collection root while a \
                 concurrent reclamation is excluded from it: {error}",
                roots.path().display()
            ),
        )
    })?;

    // The engine-held root comes first: nothing is built until there is
    // somewhere for what it builds to be rooted.
    let root = held(roots, held_as)?;

    // Located once, and every command below is asked of this one
    // installation: the origin recorded is the origin of the Nix that
    // answered, not of whichever one a second search would have found.
    // And asked from the project root: an authored relative installable is
    // relative to it, never to the directory `giwri` was invoked from.
    let nix = tooling
        .locate(project_root)
        .map_err(|unavailable| Unrealized::new(TOOLING_UNAVAILABLE, unavailable.detail()))?;
    Ok(Realizing {
        _against_reclamation: against_reclamation,
        root,
        nix,
        store,
    })
}

impl Realizing<'_> {
    /// The one line `nix-prefetch-url` printed for the archive at `url`.
    ///
    /// Only the shape is checked here — one line, nothing else — because what
    /// the line must *be* is the pin validator's question, asked of a fresh
    /// line and a recorded one alike.
    ///
    /// # Errors
    ///
    /// Returns [`UNFETCHABLE`] when the tool refused or printed anything other
    /// than one line, and the shared codes when it could not run or decided
    /// nothing.
    pub(crate) fn prefetched(&self, revision: &NixpkgsRevision) -> Result<String, Unrealized> {
        let said = ask(self.nix.as_ref(), &prefetch(revision), UNFETCHABLE)?;
        match lines(&said.0).as_slice() {
            [only] => Ok((*only).to_owned()),
            printed => Err(Unrealized::new(
                UNFETCHABLE,
                format!(
                    "`{}` printed {} lines, and a nixpkgs pin is exactly one",
                    prefetch(revision),
                    printed.len()
                ),
            )),
        }
    }

    /// Builds `evaluated` into the held root, and states what was obtained.
    ///
    /// # Errors
    ///
    /// As [`realize`], for the build and everything after it. A build that
    /// refused or decided nothing states its refusal in pieces — the status,
    /// GIWRI's own options, and what was evaluated — so a caller can compose
    /// the exact command an operator reruns without a held-root path in it.
    pub(crate) fn build(self, evaluated: Evaluated<'_>) -> Result<RealizedEnvironment, Unrealized> {
        let nix = self.nix.as_ref();
        let origin = nix.origin();

        let built = match asked(nix, &build(&self.root, evaluated), UNREALIZED) {
            Ok(said) => said,
            Err(Unanswered::Unavailable(unrealized)) => return Err(unrealized),
            Err(Unanswered::Ended { code, status }) => {
                return Err(Unrealized::stating(
                    code,
                    vec![
                        ("status".to_owned(), status),
                        ("invocation".to_owned(), rerun_options(evaluated)),
                        ("installable".to_owned(), evaluated.spelled_text()),
                    ],
                ));
            }
        };
        let output = sole_output(&built.0)?;
        accept(self.store, &output)?;

        let stated = ask(nix, &requisites(&output), CLOSURE_UNSTATED)?;
        let closure = closure(self.store, &output, &stated.0)?;

        let system = ask(nix, &system(), PROVENANCE_UNSTATED)?;
        let version = ask(nix, &version(), PROVENANCE_UNSTATED)?;

        Ok(RealizedEnvironment {
            output,
            closure,
            system: sole_statement(&system.0, "system")?,
            version: sole_statement(&version.0, "version")?,
            origin,
        })
    }
}

/// Refuses when the installation's own configuration states the build boundary
/// off or relaxed.
///
/// # Why the client's own option is not enough
///
/// [`BUILD_ISOLATION_SETTING`] is passed on every realization's command line,
/// which is the last layer of the provider's own configuration ordering and
/// therefore outranks every file. On a single-user installation that settles
/// it. On a multi-user one it does not: the build happens in a daemon that
/// applies *its* configuration, and a client not trusted with the setting is
/// warned and ignored. A successful result would then be recorded as an
/// isolated realization that was not one.
///
/// The engine cannot tell the two apart. Neither the search layer that located
/// the tooling nor any command this module is characterized to run reports
/// whether the store it is talking to is a daemon: `store` defaults to `auto`,
/// which is a *rule* for choosing at connect time and not the choice. So every
/// installation is attested as though it were the daemon case, which is the
/// fail-closed reading and the one the owner settled on. The cost is a refusal
/// on a single-user installation whose file says `sandbox = false` even though
/// the command line would have overruled it — and that refusal names the file
/// and the setting, so the remedy is one line away.
///
/// # Which files, and which value wins
///
/// Nix's manual for the version this module was measured against (2.35,
/// `command-ref/conf-file`) lists the files it reads: the system-wide
/// `nix.conf` in the configuration directory, then `NIX_USER_CONF_FILES`, then
/// `NIX_CONFIG` — and states the precedence as "Settings are applied on top of
/// one another, so later settings overwrite earlier entries." The user-level
/// layers are deliberately not read here: this attestation is about what the
/// *daemon* obeys, and a daemon obeys the system-wide layer.
///
/// That manual documents no `nix.conf.d`, and the drop-in directory is read
/// anyway. Distributions and vendored installers ship one, an operator who has
/// written a drop-in has stated something, and reading a file that is not there
/// costs nothing. What upstream does not document is the *order*, so GIWRI
/// states its own and says that it is its own: the base file first, then the
/// drop-ins in lexicographic order, last stated value winning — which is what
/// every other drop-in convention on the platform means by a `.d` directory,
/// and which is the fail-closed direction for the case that actually occurs, a
/// drop-in added to turn something off.
///
/// # Errors
///
/// Returns [`ISOLATION_DISABLED`] naming the file and the setting when the
/// configuration states the boundary off or relaxed. A configuration that
/// states nothing is not a refusal: the setting's documented default is `true`
/// on Linux, and an absent statement is the default standing.
///
/// Returns [`CONFIGURATION_UNREADABLE`] naming the file or directory when a
/// configuration layer exists and cannot be read, and
/// [`CONFIGURATION_UNATTESTABLE`] naming the directive and the file when one
/// reaches into another file. Both are the same refusal in different clothes:
/// the attestation could not see the configuration it is attesting, and an
/// attestation that says `Ok` when it has seen nothing is worth nothing.
///
/// # Why an include is refused rather than followed
///
/// Nix's configuration can pull in another file with `include` or `!include`,
/// and a `sandbox = false` one include away is as effective as one stated
/// outright. Following the chain is the obvious answer and is deliberately not
/// the one taken. Doing it correctly means resolving paths relative to the
/// including file, bounding recursion, detecting cycles, and deciding what an
/// unreadable or absent included file means — which is a second, larger
/// reimplementation of somebody else's configuration format on top of the small
/// one [`last_stated`] already admits to being, and every gap in *it* would be
/// another silent false attestation of exactly this kind.
///
/// So the directive is read as what it honestly is: a statement that the
/// effective configuration is not in front of this parser. That is
/// unattestable, and unattestable fails closed. The remedy is one line and is
/// named in the refusal — state the setting in the attested file itself, where
/// the last statement wins anyway.
fn attest_build_isolation(configuration: &Path) -> Result<(), Unrealized> {
    let mut stated: Option<(PathBuf, String)> = None;
    for file in configuration_files(configuration)? {
        // A file that is not there states nothing, and that is the ordinary
        // case: a host with no Nix installed at all has no `/etc/nix`, and
        // refusing every realization over a file that was never going to
        // matter would be refusing the absence of a problem.
        //
        // A file that *is* there and cannot be read is the opposite. This
        // attestation exists for the daemon case — where the build obeys a
        // configuration the client cannot override — and a system file the
        // daemon reads as root and this process cannot read is precisely where
        // a `sandbox = false` would sit unseen. Treating that like absence
        // returned `Ok` for the one arrangement the check was written against,
        // and the realization was then recorded as isolated on the strength of
        // having looked at nothing. So it fails closed, and names the file, so
        // the remedy is visible.
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(Unrealized::new(
                    CONFIGURATION_UNREADABLE,
                    format!(
                        "{} is there and could not be read, so whether it states \
                         {BUILD_ISOLATION_SETTING} off is unknown and this engine will not \
                         record a realization as isolated on a configuration it could not \
                         inspect: {error}",
                        file.display()
                    ),
                ));
            }
        };
        if let Some(directive) = reaches_elsewhere(&text) {
            return Err(Unrealized::new(
                CONFIGURATION_UNATTESTABLE,
                format!(
                    "{} states `{directive}`, and this engine does not follow a configuration \
                     into another file, so it cannot say what {BUILD_ISOLATION_SETTING} \
                     effectively is; state {BUILD_ISOLATION_SETTING} = true in {} itself, or \
                     remove the directive",
                    file.display(),
                    file.display()
                ),
            ));
        }
        if let Some(value) = last_stated(&text, BUILD_ISOLATION_SETTING) {
            stated = Some((file, value));
        }
    }
    let Some((file, value)) = stated else {
        return Ok(());
    };
    if !ISOLATION_REFUSED.contains(&value.as_str()) {
        return Ok(());
    }
    Err(Unrealized::new(
        ISOLATION_DISABLED,
        format!(
            "{} states {BUILD_ISOLATION_SETTING} = {value}, and a client cannot turn a build \
             boundary back on that the installation's own configuration turned off, so this \
             engine will not record a realization as isolated that may not have been; set \
             {BUILD_ISOLATION_SETTING} = true there, or remove the setting",
            file.display()
        ),
    ))
}

/// The system-wide configuration files, in the order they are applied.
///
/// The base file first, then the drop-ins in lexicographic order — see
/// [`attest_build_isolation`] for whose ordering that is. A drop-in directory
/// that is not there contributes nothing, which is the same answer as one that
/// is empty and is the ordinary case on a host that ships no drop-ins.
///
/// A drop-in directory that *is* there and will not list is a different answer
/// and is refused, for [`attest_build_isolation`]'s reason: a directory this
/// process cannot read is where a disabling drop-in the daemon reads perfectly
/// well would sit, and answering "empty" for it is answering for files nobody
/// looked at. A listing that opens and then fails part-way through is refused
/// by the same rule and for the same reason: the entries it did not reach are
/// exactly the ones nobody looked at, and dropping them would answer "these are
/// all the drop-ins" about a directory that was never read to its end.
///
/// # Errors
///
/// Returns [`CONFIGURATION_UNREADABLE`] naming the directory.
fn configuration_files(configuration: &Path) -> Result<Vec<PathBuf>, Unrealized> {
    let mut files = vec![configuration.join(NIX_CONFIGURATION_FILE)];
    let directory = configuration.join(NIX_CONFIGURATION_DROP_INS);
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => {
            return Err(Unrealized::new(
                CONFIGURATION_UNREADABLE,
                format!(
                    "{} is there and could not be listed, so whether a drop-in states \
                     {BUILD_ISOLATION_SETTING} off is unknown and this engine will not record a \
                     realization as isolated on a configuration it could not inspect: {error}",
                    directory.display()
                ),
            ));
        }
    };
    let listed = entries
        .map(listed_path)
        .collect::<Result<Vec<PathBuf>, std::io::Error>>()
        .map_err(|error| {
            Unrealized::new(
                CONFIGURATION_UNREADABLE,
                format!(
                    "{} is there and could not be listed to its end, so whether a drop-in states                      {BUILD_ISOLATION_SETTING} off is unknown and this engine will not record a                      realization as isolated on a configuration it could not inspect: {error}",
                    directory.display()
                ),
            )
        })?;
    let mut drop_ins: Vec<PathBuf> = listed
        .into_iter()
        .filter(|path| {
            path.extension()
                .is_some_and(|last| last == DROP_IN_EXTENSION)
        })
        .collect();
    drop_ins.sort();
    files.extend(drop_ins);
    Ok(files)
}

/// One listed entry's path, or why the listing could not be read that far.
///
/// A listing answers per entry, and an entry it cannot answer is a fault this
/// attestation has to surface rather than a name to skip past. The substitution
/// below is how a specimen reaches that arm: a directory listing can be made to
/// fail mid-iteration by a kernel this suite cannot arrange, so the *answer* is
/// substituted at the one point that reads it — the same shape, and the same
/// reasoning, as `giwri_threshold::anchored_walk`'s tamper cells.
fn listed_path(entry: std::io::Result<std::fs::DirEntry>) -> std::io::Result<PathBuf> {
    #[cfg(test)]
    if ENTRY_UNLISTABLE.get() {
        return Err(std::io::Error::other("the listing stopped part-way"));
    }
    entry.map(|entry| entry.path())
}

// Whether a directory listing answers its entries as a listing that failed
// part-way through. Test-only, and no production path reads it.
#[cfg(test)]
thread_local! {
    /// Raised for as long as a specimen wants the listing to stop answering.
    pub(crate) static ENTRY_UNLISTABLE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// The first directive in one configuration file's text that pulls in another
/// file, spelled as it was written.
///
/// The same small grammar [`last_stated`] reads: a `#` begins a comment, so a
/// commented-out directive is not one, and what remains is a directive when its
/// first word is one of [`INCLUSION_DIRECTIVES`]. The word has to *be* the
/// first word rather than merely begin the line, so a setting whose name starts
/// with those letters is not mistaken for one.
fn reaches_elsewhere(text: &str) -> Option<&str> {
    text.lines().find_map(|line| {
        let statement = line.split('#').next().unwrap_or(line).trim();
        let word = statement.split_whitespace().next()?;
        INCLUSION_DIRECTIVES.contains(&word).then_some(statement)
    })
}

/// The last value `setting` is given in one configuration file's text, when it
/// is given one.
///
/// The grammar read here is the small part of the file format this question
/// needs: a `#` begins a comment, a statement is `name = value`, and a later
/// statement of one name replaces an earlier one. Nothing else is interpreted —
/// no `extra-` accumulation among it — because nothing else can turn a boolean
/// off, and a parser that guessed at more of somebody else's format would be
/// claiming to understand a file it only needs one line of.
///
/// The one construct that *can* turn the setting off from outside this grammar
/// is a directive pulling in another file, and it does not reach here: it is
/// found by [`reaches_elsewhere`] and refused before this is asked, because a
/// value this could not have seen is not a value it should be answering `None`
/// about.
fn last_stated(text: &str, setting: &str) -> Option<String> {
    let mut stated = None;
    for line in text.lines() {
        let statement = line.split('#').next().unwrap_or(line);
        let Some((name, value)) = statement.split_once('=') else {
            continue;
        };
        if name.trim() == setting {
            stated = Some(value.trim().to_owned());
        }
    }
    stated
}

/// Where this realization's engine-held root goes, established before Nix is
/// asked to build into it.
///
/// `held_as` is the caller's key for one realization — the durable operation
/// that authorized it — so a second authoritative realization gets its own
/// root rather than displacing an earlier one whose result still stands, and
/// a replay of the same one writes the same link again.
/// The creation is anchored rather than done with `create_dir_all` over the
/// joined pathname. `create_dir_all` resolves every component the ordinary way,
/// so a symbolic link standing at `.giwri` — or at any component of the
/// engine-composed remainder below it — redirected the whole of this adapter's
/// held-root storage, and the `--out-link` that follows then wrote a
/// garbage-collection root into a directory somebody else chose. See
/// [`EnginePrivateLocation`].
///
/// And the name handed back is the one `nix` can resolve. `nix build` is a
/// separately executed program that writes the out-link itself, and beneath
/// an anchored project `roots` is spelled through the anchor's
/// `/proc/self/fd/<n>`, which that program resolves against its own descriptor
/// table — every Nix-sourced Waking in a held project failed exactly so. The
/// directory the anchored creation arrived at is therefore named by the
/// kernel's current name for it, confirmed to still resolve to it
/// ([`giwri_threshold::anchored_walk::AnchoredDirectory::exported_path`]), the
/// same export the OCI provider makes for the sandbox helper.
fn held(roots: &EnginePrivateLocation, held_as: &str) -> Result<PathBuf, Unrealized> {
    roots
        .create()
        .and_then(|created| created.exported_path())
        .map(|exported| exported.join(held_as))
        .map_err(|error| {
            Unrealized::new(
                UNROOTED,
                format!(
                    "{} is not a place this engine can hold a garbage-collection root: {error}",
                    roots.path().display()
                ),
            )
        })
}

/// The realization invocation: every option GIWRI's own, and what is evaluated
/// last — an authored installable as one argument after `--`, or a file this
/// engine wrote, named by `--file`.
///
/// `--out-link` rather than `--no-link`, and `root` is engine-private
/// storage rather than the author's checkout: the link is the garbage-
/// collection root that keeps what was just realized — and its whole closure —
/// from being collected out from under the records being written about it.
fn build(root: &Path, evaluated: Evaluated<'_>) -> NixInvocation {
    let arguments = build_arguments(Some(root), evaluated);
    NixInvocation::of(
        NixTool::Nix,
        &arguments.iter().map(String::as_str).collect::<Vec<_>>(),
    )
}

/// The realization's arguments, rooted at `root` — or, with no root, as an
/// operator reruns them: `--no-link`, because the engine's held root is the
/// engine's and a rerun has no business writing it.
fn build_arguments(root: Option<&Path>, evaluated: Evaluated<'_>) -> Vec<String> {
    let mut arguments: Vec<String> = vec![
        FEATURES_OPTION.to_owned(),
        evaluated.features().to_owned(),
        "build".to_owned(),
    ];
    match root {
        Some(root) => {
            arguments.push("--out-link".to_owned());
            arguments.push(root.display().to_string());
        }
        None => arguments.push("--no-link".to_owned()),
    }
    arguments.push("--print-out-paths".to_owned());
    if let Evaluated::Installable(_) = evaluated {
        // GIWRI's own, and why resolving a Runtime never rewrites the
        // author's lock file as a side effect of running a workflow.
        arguments.push("--no-write-lock-file".to_owned());
    }
    arguments.extend(
        ["--option", BUILD_ISOLATION_SETTING, "true"]
            .iter()
            .map(|argument| (*argument).to_owned()),
    );
    match evaluated {
        Evaluated::Installable(installable) => {
            arguments.push("--".to_owned());
            arguments.push(installable.to_owned());
        }
        Evaluated::File { path, .. } => {
            arguments.push("--file".to_owned());
            arguments.push(path.display().to_string());
        }
    }
    arguments
}

/// GIWRI's options for the realization, as an operator types them: the tool,
/// every option, and `--no-link` where the held root was — everything but the
/// evaluated thing, which a refusal states as its own piece.
///
/// Bounded by construction: every word is this module's own, so the text is
/// far below what a durable provider fact carries whatever was authored.
pub(crate) fn rerun_options(evaluated: Evaluated<'_>) -> String {
    let mut arguments = build_arguments(None, evaluated);
    arguments.pop();
    std::iter::once(NixTool::Nix.file_name().to_owned())
        .chain(arguments.iter().map(|argument| shell_word(argument)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `word` as one shell word: as it is when it needs no quoting, and single
/// quoted otherwise.
pub(crate) fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'_' | b'.' | b'/' | b':' | b'=' | b'@' | b'+' | b','
                )
        });
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The one question a package set asks before its first realization: the
/// content hash of a pinned nixpkgs archive, in the form `fetchTarball` takes.
fn prefetch(revision: &NixpkgsRevision) -> NixInvocation {
    NixInvocation::of(
        NixTool::NixPrefetchUrl,
        &[
            "--unpack",
            "--name",
            source_name(revision).as_str(),
            "--type",
            "sha256",
            archive_url(revision).as_str(),
        ],
    )
}

/// The one provider setting GIWRI states for itself rather than reading it out
/// of whatever configuration the account happens to carry.
///
/// The module that builds the child environment passes `HOME` on deliberately
/// — see `crate::hermetic_store_tooling`'s "never the ambient environment" —
/// because the account's own configuration file is where a host states which
/// experimental features its installation has, and a realization run without
/// it refuses outright on the measured host. That is a considered trust, and
/// it is kept. What it may not extend to is the setting that decides whether a
/// realization is isolated at all: a configuration file GIWRI does not own
/// could otherwise turn the build boundary off, and every record this module
/// writes would go on describing an isolated realization that was not one.
///
/// A command-line option is the answer rather than an environment channel
/// because of where each one sits in the provider's own layering: the
/// system-wide file, then the account's, then the inline environment
/// configuration, then the command line, which is applied last and therefore
/// outranks all three. That ordering is the provider's documented one; it is
/// not re-measured here, because this host carries no installation to measure
/// it on, and the conformance suite that runs against a real installation is
/// where a claim about a real provider belongs.
///
/// What this does not buy is stated as plainly. On a multi-user installation
/// the daemon owns this setting and ignores a client that is not trusted with
/// it, warning and continuing: there GIWRI can neither weaken the boundary nor
/// strengthen one the daemon's own configuration left off, and the account
/// file cannot weaken it either. On a single-user installation, which is where
/// the account file *was* authoritative, the option now decides. And on a host
/// whose kernel cannot isolate a build at all, a realization that would have
/// quietly proceeded unisolated now fails — which is the intended direction:
/// the boundary this engine records is either real or it is refused.
///
/// The daemon case is therefore not left as a caveat in prose. Because the
/// option cannot reach a daemon, and because nothing this module is
/// characterized to ask can tell a daemon-backed store from a direct one, every
/// realization is *attested* against the installation's own system-wide
/// configuration before anything is located or built:
/// [`attest_build_isolation`] refuses when that configuration states this
/// setting off or relaxed, naming the file and the setting. So a realization
/// this engine records as isolated rested either on the forced option, or on a
/// daemon whose own configuration was read and found not to have turned the
/// boundary off — and the provenance says so.
///
/// "Was read" is meant strictly, and is the whole strength of the claim. A
/// configuration layer that exists and cannot be read, and one that reaches
/// into a file this attestation does not follow, are both refusals rather than
/// silence — see [`attest_build_isolation`] for each. An attestation is only
/// worth what it looked at, so the cases where it looked at nothing are the
/// cases it must not pass.
const BUILD_ISOLATION_SETTING: &str = "sandbox";

/// Nix's own runtime-closure query.
fn requisites(output: &Path) -> NixInvocation {
    NixInvocation::of(
        NixTool::NixStore,
        &["--query", "--requisites", &output.display().to_string()],
    )
}

/// Nix's own statement of the platform it realizes for. Settled decision 3:
/// recorded verbatim, never inferred from the host.
fn system() -> NixInvocation {
    NixInvocation::of(
        NixTool::Nix,
        &[
            FEATURES_OPTION,
            COMMAND_FEATURES,
            "config",
            "show",
            "system",
        ],
    )
}

/// Nix's own statement of which Nix answered.
fn version() -> NixInvocation {
    NixInvocation::of(
        NixTool::Nix,
        &[FEATURES_OPTION, COMMAND_FEATURES, "--version"],
    )
}

/// One tool's standard output, once the three ways an invocation can fail to
/// produce one are told apart.
struct Said(String);

/// Runs `invocation` and hands back what it printed, or the refusal it became.
///
/// `refused` is the code a non-zero exit reaches. Unavailability and
/// termination by a signal reach their own codes for every invocation, because
/// neither is a statement about the installable.
///
/// Every detail composed here is text this module wrote: the invocation GIWRI
/// built, the status it read, and nothing the tool authored.
fn ask(
    tooling: &dyn LocatedNix,
    invocation: &NixInvocation,
    refused: &'static str,
) -> Result<Said, Unrealized> {
    asked(tooling, invocation, refused).map_err(|unanswered| match unanswered {
        Unanswered::Unavailable(unrealized) => unrealized,
        Unanswered::Ended { code, status } => {
            Unrealized::new(code, format!("`{invocation}` {status}"))
        }
    })
}

/// Why an invocation produced no answer this module can read.
enum Unanswered {
    /// The tooling could not be run at all.
    Unavailable(Unrealized),
    /// The tool ran and ended without an answer: `status` says how, in this
    /// module's words, and `code` is what that ending is refused as.
    Ended { code: &'static str, status: String },
}

/// [`ask`], with the ending kept apart from the invocation, so the
/// realization's own refusal can state the two as separate pieces.
fn asked(
    tooling: &dyn LocatedNix,
    invocation: &NixInvocation,
    refused: &'static str,
) -> Result<Said, Unanswered> {
    let answered = tooling.invoke(invocation).map_err(|unavailable| {
        Unanswered::Unavailable(Unrealized::new(
            TOOLING_UNAVAILABLE,
            format!("`{invocation}`: {}", unavailable.detail()),
        ))
    })?;
    let (code, status) = match answered.status() {
        NixStatus::Succeeded => return Ok(Said(answered.stdout().to_owned())),
        NixStatus::Interrupted => (
            INTERRUPTED,
            "was terminated by a signal and decided nothing".to_owned(),
        ),
        NixStatus::Overdue(ceiling) => (
            OVERDUE,
            format!(
                "was still running after {} seconds and was ended, so it decided nothing",
                ceiling.as_secs()
            ),
        ),
        NixStatus::Oversaid(ceiling) => (
            OVERSAID,
            format!(
                "printed more than the {ceiling} bytes this transport accepts and was ended, so \
                 what it said is incomplete and it decided nothing"
            ),
        ),
        NixStatus::Failed(code) => (refused, format!("exited {code}")),
    };
    Err(Unanswered::Ended { code, status })
}

/// Every non-empty line of a tool's standard output, trimmed.
fn lines(said: &str) -> Vec<&str> {
    said.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

/// The one output path `nix build --print-out-paths` printed.
///
/// Exactly one. An installable that realizes several outputs, or none, is not
/// one executable environment, and choosing among them would be GIWRI
/// deciding something the author did not say.
fn sole_output(said: &str) -> Result<PathBuf, Unrealized> {
    let printed = lines(said);
    match printed.as_slice() {
        [only] => Ok(PathBuf::from(only)),
        _ => Err(Unrealized::new(
            AMBIGUOUS_OUTPUT,
            format!(
                "the realization printed {} output paths; a Nix Runtime source names one \
                 executable environment",
                printed.len()
            ),
        )),
    }
}

/// The one line a provenance query stated.
fn sole_statement(said: &str, about: &str) -> Result<String, Unrealized> {
    let printed = lines(said);
    match printed.as_slice() {
        [only] => Ok((*only).to_owned()),
        _ => Err(Unrealized::new(
            PROVENANCE_UNSTATED,
            format!(
                "Nix stated {} lines about its {about}, and a durable result records what the \
                 provider said or nothing at all",
                printed.len()
            ),
        )),
    }
}

/// Whether `path` names one member directly beneath `store`.
///
/// A store path is `<store>/<one component>`. Anything deeper is a file
/// *inside* a member, anything shallower is not a member, and a traversal
/// component means the text is not a store path at all however it prints.
fn is_store_member(store: &Path, path: &Path) -> bool {
    store_member_name(store, path).is_some()
}

/// The single component `path` names beneath `store`, when it names one.
///
/// The same question [`is_store_member`] asks, answered with the name rather
/// than with a yes — because every caller that wants the yes then wants to look
/// the name up through a descriptor held on the store itself, and re-deriving
/// it from the pathname afterwards would be resolving the same text twice.
fn store_member_name<'path>(store: &Path, path: &'path Path) -> Option<&'path OsStr> {
    let relative = path.strip_prefix(store).ok()?;
    let mut components = relative.components();
    let Some(Component::Normal(name)) = components.next() else {
        return None;
    };
    components.next().is_none().then_some(name)
}

/// The store itself, held open, so that every name checked below is checked
/// against the directory this realization is really talking about.
///
/// # Errors
///
/// Returns [`STORE_PATH_UNREAL`] when the store cannot be opened at all.
fn held_store(store: &Path) -> Result<Directory, Unrealized> {
    Directory::open(store).map_err(|error| {
        Unrealized::new(
            STORE_PATH_UNREAL,
            format!(
                "{} could not be opened, so no path this realization printed could be checked \
                 against it: {error}",
                store.display()
            ),
        )
    })
}

/// Whether `name` is a real directory in `held` — a link is not.
///
/// # Why the lexical check is not the whole check
///
/// Every acceptance below used to be a comparison of *text*: a path printed by
/// the provider was a store member if it spelled one. Text is not what a
/// projection binds and not what a `PATH` lookup reads. A symbolic link
/// standing at a store name spells a store member exactly and resolves
/// anywhere, so a provider answer naming one — or an output whose `bin` is one
/// — put content from outside the store boundary into the environment a Waking
/// then runs inside, with the boundary's own check having agreed it was inside.
///
/// So the name is looked up with no-follow metadata through a descriptor held
/// on the store, which answers about the entry rather than about whatever it
/// points at, and about *this* store rather than whatever the pathname would
/// resolve to now. A link is refused, and so is anything that is not a
/// directory: the realized output and its executable environment's `bin` are
/// both directories or they are not what the provider said they were. The
/// rest of the closure is asked the wider question [`projectable_member`]
/// asks, because a closure member may honestly be a file or a link.
fn real_directory(held: &Directory, name: &OsStr) -> bool {
    held.observe(name)
        .is_ok_and(|state| state == NodeState::Directory)
}

/// Whether `name` in `held` is a closure member a projection can carry: a
/// directory or a regular file, bound read-only, or a link, reproduced as
/// itself. Asked no-follow through the held store, as [`real_directory`] is.
fn projectable_member(held: &Directory, name: &OsStr) -> bool {
    held.observe(name).is_ok_and(|state| {
        matches!(
            state,
            NodeState::Directory | NodeState::File | NodeState::Symlink
        )
    })
}

/// Refuses a realized output this provider cannot accept.
fn accept(store: &Path, output: &Path) -> Result<(), Unrealized> {
    let Some(name) = store_member_name(store, output) else {
        return Err(Unrealized::new(
            UNUSABLE_OUTPUT,
            format!(
                "the realization printed {}, which does not name a member of {}",
                output.display(),
                store.display()
            ),
        ));
    };
    let held = held_store(store)?;
    if !real_directory(&held, name) {
        return Err(Unrealized::new(
            STORE_PATH_UNREAL,
            format!(
                "{} spells a member of {} but is not a directory there — a link standing at a \
                 store name resolves outside the store this engine agreed to run inside",
                output.display(),
                store.display()
            ),
        ));
    }
    // Descended rather than joined, so `bin` is looked up inside the member
    // that was just proved rather than beneath a pathname that could mean
    // something else by now.
    let member = held.descend(name).map_err(|error| {
        Unrealized::new(
            STORE_PATH_UNREAL,
            format!("{} could not be opened: {error}", output.display()),
        )
    })?;
    if !real_directory(&member, OsStr::new(EXECUTABLE_DIRECTORY)) {
        return Err(Unrealized::new(
            UNUSABLE_OUTPUT,
            format!(
                "{} has no {EXECUTABLE_DIRECTORY}/ directory of its own, so it is not the \
                 executable environment a Nix Runtime source names",
                output.display()
            ),
        ));
    }
    Ok(())
}

/// The runtime closure Nix stated, checked only for being answerable as one.
///
/// GIWRI does not decide what belongs in a closure — that is exactly the
/// question `nix-store --query --requisites` owns. What it does establish is
/// that the answer is a closure *of this output*: every member is a store
/// path, and the output itself is among them, which is what Nix's own
/// requisites query states (measured 2026-09-02). An answer failing either is
/// one this adapter misread, and misreading it silently would put an
/// unexplained path set in front of N3's projection.
fn closure(store: &Path, output: &Path, said: &str) -> Result<Vec<PathBuf>, Unrealized> {
    let stated: Vec<PathBuf> = lines(said).into_iter().map(PathBuf::from).collect();
    if let Some(foreign) = stated.iter().find(|member| !is_store_member(store, member)) {
        return Err(Unrealized::new(
            CLOSURE_UNSTATED,
            format!(
                "the stated closure names {}, which is not a member of {}",
                foreign.display(),
                store.display()
            ),
        ));
    }
    // Every member, and not only the output: N3 projects the closure member by
    // member, so each must be something a projection can carry as itself. A
    // real closure holds all three kinds — measured on a nixpkgs toolchain,
    // `*-wrapper-*-man` outputs are links to sibling members and `*-strip.sh`
    // is a regular file — and a projection binds a directory or a file and
    // *reproduces* a link rather than following it, so a link member arrives
    // in the private root as the link it is and resolves there, never on this
    // host. What no projection carries is a special file or a name with
    // nothing at it.
    let held = held_store(store)?;
    if let Some(unreal) = stated.iter().find(|member| {
        !store_member_name(store, member).is_some_and(|name| projectable_member(&held, name))
    }) {
        return Err(Unrealized::new(
            STORE_PATH_UNREAL,
            format!(
                "the stated closure names {}, which spells a member of {} but is not a \
                 directory, a regular file, or a link there",
                unreal.display(),
                store.display()
            ),
        ));
    }
    if !stated.iter().any(|member| member == output) {
        return Err(Unrealized::new(
            CLOSURE_UNSTATED,
            format!(
                "the stated closure of {} does not contain it, so it is not that output's \
                 closure",
                output.display()
            ),
        ));
    }
    Ok(stated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hermetic_store_fixture::ScriptedNix;
    use std::os::unix::fs::PermissionsExt as _;

    /// What a caller keys one realization's engine-held root by. The engine
    /// keys it by the durable operation that authorized the realization; a
    /// unit test only needs one.
    const HELD_AS: &str = "01998a0a-0000-7000-8000-00000000000a";

    /// Every command line this module can build, so the frozen surface is
    /// checked as text rather than trusted to review.
    ///
    /// The spike's four commands gain exactly the feature flag GIWRI now
    /// states for itself, and nothing else. A package set adds its own build
    /// line — `--file` naming a file this engine wrote, with no `--` and no
    /// installable — and the one prefetch question.
    #[test]
    fn the_command_surface_is_the_frozen_one_with_the_features_stated() {
        let root = Path::new("/engine/runtime/nix-roots/held");
        assert_eq!(
            build(root, Evaluated::Installable("./runtime#offline")).arguments(),
            [
                "--extra-experimental-features",
                "nix-command flakes",
                "build",
                "--out-link",
                "/engine/runtime/nix-roots/held",
                "--print-out-paths",
                "--no-write-lock-file",
                "--option",
                "sandbox",
                "true",
                "--",
                "./runtime#offline",
            ]
        );
        let file = Evaluated::File {
            path: Path::new("/project/.giwri/runtime/nix-inputs/aa.nix"),
            spelled: ".giwri/runtime/nix-inputs/aa.nix",
        };
        let package_set = build(root, file);
        assert_eq!(
            package_set.to_string(),
            "nix --extra-experimental-features nix-command build --out-link \
             /engine/runtime/nix-roots/held --print-out-paths --option sandbox true --file \
             /project/.giwri/runtime/nix-inputs/aa.nix"
        );
        for forbidden in ["--", "--impure", "--expr", "--no-write-lock-file"] {
            assert!(
                !package_set
                    .arguments()
                    .iter()
                    .any(|argument| argument == forbidden),
                "{forbidden} is unspellable for a package set"
            );
        }
        assert_eq!(
            requisites(Path::new("/nix/store/aaa-env")).to_string(),
            "nix-store --query --requisites /nix/store/aaa-env"
        );
        assert_eq!(
            system().to_string(),
            "nix --extra-experimental-features nix-command config show system"
        );
        assert_eq!(
            version().to_string(),
            "nix --extra-experimental-features nix-command --version"
        );
        let revision = NixpkgsRevision::parse(&"a".repeat(40)).expect("a revision");
        assert_eq!(
            prefetch(&revision).to_string(),
            format!(
                "nix-prefetch-url --unpack --name nixpkgs-{rev} --type sha256 \
                 https://github.com/NixOS/nixpkgs/archive/{rev}.tar.gz",
                rev = "a".repeat(40)
            ),
            "the prefetch names the store path the rendered expression fetches"
        );
    }

    /// A rerun is GIWRI's options with `--no-link` where the held root was,
    /// quoted as one shell word each, and without the evaluated thing — which
    /// a refusal states as its own piece.
    #[test]
    fn the_rerun_options_carry_no_held_root_and_quote_what_needs_it() {
        assert_eq!(
            rerun_options(Evaluated::Installable("./runtime#offline")),
            "nix --extra-experimental-features 'nix-command flakes' build --no-link \
             --print-out-paths --no-write-lock-file --option sandbox true --"
        );
        assert_eq!(
            rerun_options(Evaluated::File {
                path: Path::new("/held/x.nix"),
                spelled: "x.nix",
            }),
            "nix --extra-experimental-features nix-command build --no-link --print-out-paths \
             --option sandbox true --file"
        );
        assert_eq!(shell_word("plain/path-1.nix"), "plain/path-1.nix");
        assert_eq!(shell_word("two words"), "'two words'");
        assert_eq!(shell_word("it's"), "'it'\\''s'");
        assert_eq!(shell_word(""), "''");
        assert_eq!(shell_word("./runtime#offline"), "'./runtime#offline'");
    }

    /// A store path is a member of the store, and nothing else is — however it
    /// prints.
    #[test]
    fn only_a_direct_member_of_the_store_is_a_store_path() {
        let store = Path::new(NIX_STORE_DIRECTORY);
        assert!(is_store_member(store, Path::new("/nix/store/aaa-env")));
        assert!(!is_store_member(store, Path::new("/nix/store")));
        assert!(!is_store_member(
            store,
            Path::new("/nix/store/aaa-env/bin/tool")
        ));
        assert!(!is_store_member(store, Path::new("/nix/store/../etc")));
        assert!(!is_store_member(store, Path::new("/usr/bin/tool")));
        assert!(!is_store_member(store, Path::new("relative")));
    }

    /// The parsers state what they read, and refuse what they cannot read,
    /// rather than guessing at either.
    #[test]
    fn the_parsers_refuse_what_they_cannot_read() {
        assert_eq!(
            sole_output("  /nix/store/aaa-env \n\n").expect("one path"),
            PathBuf::from("/nix/store/aaa-env")
        );
        for printed in ["", "/nix/store/a-env\n/nix/store/b-env"] {
            assert_eq!(
                sole_output(printed).expect_err("not one output").code(),
                AMBIGUOUS_OUTPUT
            );
        }

        assert_eq!(
            sole_statement("x86_64-linux\n", "system").expect("one statement"),
            "x86_64-linux"
        );
        assert_eq!(
            sole_statement("", "system")
                .expect_err("nothing was stated")
                .code(),
            PROVENANCE_UNSTATED
        );

        // The scripted store rather than `/nix/store`: what the closure check
        // asks is no longer answerable from the text alone — every member is
        // looked up through a descriptor held on the store — so the store the
        // question is asked of has to be one this test made.
        let scripted = ScriptedNix::start();
        let store = scripted.store();
        let output = store.join("aaa-env");
        let library = store.join("b-lib");
        for member in [&output, &library] {
            std::fs::create_dir_all(member).expect("a member standing in the store");
        }
        let stated = format!("{}\n{}\n", library.display(), output.display());
        assert_eq!(
            closure(store, &output, &stated).expect("a closure"),
            vec![library.clone(), output.clone()]
        );
        assert_eq!(
            closure(
                store,
                &output,
                &format!("{}\n/etc/passwd\n", library.display())
            )
            .expect_err("that is not a store path")
            .code(),
            CLOSURE_UNSTATED
        );
        assert_eq!(
            closure(store, &output, &format!("{}\n", library.display()))
                .expect_err("that is not this output's closure")
                .code(),
            CLOSURE_UNSTATED
        );
    }

    /// The realization this attestation guards, so a specimen states only the
    /// configuration it is about.
    fn attesting(nix: &ScriptedNix) -> Result<(), Unrealized> {
        realize(
            nix,
            nix.store(),
            &EnginePrivateLocation::named(nix.roots()),
            nix.configuration(),
            HELD_AS,
            "./runtime#anything",
            nix.project(),
        )
        .map(|_| ())
    }

    /// A configuration layer that exists and cannot be read refuses the
    /// realization instead of being read as silence.
    ///
    /// Both layers are exercised, and both are made unreadable by standing
    /// something of the wrong kind at the name rather than by permissions: a
    /// directory where the base file goes, and a file where the drop-in
    /// directory goes. That reaches the same branch a root-owned unreadable
    /// file reaches on a real host, without a specimen that passes or fails
    /// depending on who is running it.
    #[test]
    fn a_configuration_layer_that_cannot_be_read_refuses_the_realization() {
        let nix = ScriptedNix::start();
        std::fs::create_dir_all(nix.configuration().join(NIX_CONFIGURATION_FILE))
            .expect("something that is not a readable file stands at the base file's name");

        let refusal = attesting(&nix).expect_err("what it states is unknown");
        assert_eq!(refusal.code(), CONFIGURATION_UNREADABLE);
        let detail = refusal.detail();
        assert!(
            detail.contains(NIX_CONFIGURATION_FILE),
            "the refusal names the file: {detail}"
        );
        assert_eq!(nix.located(), 0, "and nothing was located or built");

        let nix = ScriptedNix::start();
        nix.stating(NIX_CONFIGURATION_FILE, "");
        std::fs::write(
            nix.configuration().join(NIX_CONFIGURATION_DROP_INS),
            b"not a directory",
        )
        .expect("something that is not a directory stands at the drop-in directory's name");

        let refusal = attesting(&nix).expect_err("what the drop-ins state is unknown");
        assert_eq!(refusal.code(), CONFIGURATION_UNREADABLE);
        let detail = refusal.detail();
        assert!(
            detail.contains(NIX_CONFIGURATION_DROP_INS),
            "the refusal names the directory: {detail}"
        );
    }

    /// A drop-in directory that opens and then stops answering part-way
    /// through its listing is refused, exactly as one that would not open.
    ///
    /// The two failures are one fact: the entries nobody reached are the ones a
    /// disabling drop-in would sit in. Dropping them would answer "these are
    /// all the drop-ins" about a directory that was never read to its end,
    /// which is the fail-open this attestation exists to refuse.
    #[test]
    fn a_drop_in_listing_that_stops_part_way_refuses_the_realization() {
        let nix = ScriptedNix::start();
        nix.stating(NIX_CONFIGURATION_FILE, "");
        nix.stating(
            &format!("{NIX_CONFIGURATION_DROP_INS}/10-anything.conf"),
            "",
        );

        ENTRY_UNLISTABLE.set(true);
        let refused = attesting(&nix);
        ENTRY_UNLISTABLE.set(false);

        let refusal = refused.expect_err("the drop-ins were not read to their end");
        assert_eq!(refusal.code(), CONFIGURATION_UNREADABLE);
        let detail = refusal.detail();
        assert!(
            detail.contains(NIX_CONFIGURATION_DROP_INS),
            "the refusal names the directory: {detail}"
        );
        assert!(
            detail.contains("to its end"),
            "and says the listing stopped rather than that it never opened: {detail}"
        );
        assert_eq!(nix.located(), 0, "and nothing was located or built");
    }

    /// A configuration that reaches into another file is unattestable, and a
    /// commented-out directive is not a directive.
    #[test]
    fn a_configuration_that_reaches_into_another_file_is_unattestable() {
        for directive in INCLUSION_DIRECTIVES {
            let nix = ScriptedNix::start();
            nix.stating(
                NIX_CONFIGURATION_FILE,
                &format!(
                    "{BUILD_ISOLATION_SETTING} = true
{directive} /etc/nix/elsewhere.conf
"
                ),
            );

            let refusal = attesting(&nix).expect_err("the effective setting is not in front of it");
            assert_eq!(refusal.code(), CONFIGURATION_UNATTESTABLE);
            let detail = refusal.detail();
            assert!(
                detail.contains(directive) && detail.contains(NIX_CONFIGURATION_FILE),
                "the refusal names the directive and the file it is in: {detail}"
            );
            assert!(
                detail.contains(BUILD_ISOLATION_SETTING),
                "and the one line that would settle it: {detail}"
            );
            assert_eq!(nix.located(), 0, "and nothing was located or built");
        }

        // A directive inside a comment states nothing, and a setting whose name
        // merely begins with those letters is not one either.
        let nix = ScriptedNix::start();
        nix.stating(
            NIX_CONFIGURATION_FILE,
            &format!(
                "# include /etc/nix/elsewhere.conf
included-something = yes
                 {BUILD_ISOLATION_SETTING} = true
"
            ),
        );
        nix.realizing("aaa-env", 0);
        assert!(
            attesting(&nix).is_ok(),
            "a commented-out directive is not one"
        );
    }

    /// A store that cannot be opened, and a member that cannot be entered, are
    /// refusals of their own rather than acceptances by default.
    ///
    /// Both sit behind the lexical check, which agrees with each of them: the
    /// text spells a store member perfectly. What the descriptor-anchored
    /// lookup adds is that a name it cannot ask about is a name it does not
    /// vouch for.
    #[test]
    fn a_store_or_a_member_that_cannot_be_opened_is_refused() {
        let absent = Path::new("/nonexistent-store");
        let refusal = accept(absent, &absent.join("aaa-env"))
            .expect_err("nothing about that path can be checked");
        assert_eq!(refusal.code(), STORE_PATH_UNREAL);
        let detail = refusal.detail();
        assert!(
            detail.contains("could not be opened"),
            "the refusal says the store itself is the problem: {detail}"
        );

        let scripted = ScriptedNix::start();
        let store = scripted.store();
        let shut = store.join("ccc-env");
        std::fs::create_dir_all(&shut).expect("a real member");
        // A directory the parent can describe and this process cannot enter:
        // `observe` answers from the parent and says "directory", and the
        // descend that follows is refused.
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000))
            .expect("the member is ours to shut");

        let refusal = accept(store, &shut).expect_err("its bin cannot be looked for");
        std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755))
            .expect("and ours to open again, so the fixture can be cleaned up");
        assert_eq!(refusal.code(), STORE_PATH_UNREAL);
    }

    /// A realized output that is a link is refused, and so is one whose `bin`
    /// is a link; a closure *member* that is a link is not.
    ///
    /// The lexical check agrees with all three — they spell store members
    /// exactly. The output is what this engine reads `bin` out of on the host
    /// and what a `PATH` is composed from, so the object it is matters, and the
    /// object is somewhere else. A closure member is only ever projected, and a
    /// projection reproduces a link rather than following it: it reaches the
    /// private root pointing where it pointed, and resolves there, where
    /// nothing from outside the projected closure exists to resolve to.
    #[test]
    fn a_store_path_that_is_a_link_is_refused() {
        let scripted = ScriptedNix::start();
        let store = scripted.store();
        let outside = scripted.roots().join("outside");
        std::fs::create_dir_all(outside.join(EXECUTABLE_DIRECTORY))
            .expect("a directory outside the store");
        std::fs::create_dir_all(store).expect("the store");

        let aimed = store.join("aaa-env");
        std::os::unix::fs::symlink(&outside, &aimed).expect("a link wearing a store name");
        let refusal = accept(store, &aimed).expect_err("a link is not a store member");
        assert_eq!(refusal.code(), STORE_PATH_UNREAL);
        let detail = refusal.detail();
        assert!(
            detail.contains("resolves outside the store"),
            "the refusal says what is wrong with it: {detail}"
        );

        // A real member whose `bin` is a link out of the store is refused too,
        // and as the environment failure it is.
        let real = store.join("bbb-env");
        std::fs::create_dir_all(&real).expect("a real member");
        std::os::unix::fs::symlink(
            outside.join(EXECUTABLE_DIRECTORY),
            real.join(EXECUTABLE_DIRECTORY),
        )
        .expect("a link wearing the executable directory's name");
        assert_eq!(
            accept(store, &real)
                .expect_err("a linked bin is not an executable environment")
                .code(),
            UNUSABLE_OUTPUT
        );

        // And a closure member, which N3 projects one by one — as a link,
        // reproduced verbatim inside the private root, so the host directory it
        // names here is not what it reaches there.
        let stated = format!("{}\n{}\n", aimed.display(), real.display());
        assert_eq!(
            closure(store, &real, &stated).expect("a linked member is projected as a link"),
            vec![aimed, real]
        );
    }

    /// A real closure's members are not all directories, and each kind it
    /// holds is accepted as itself.
    ///
    /// Measured on a real nixpkgs toolchain closure (2026-12-02): of 131
    /// members, `*-wrapper-*-man` outputs were symbolic links to sibling
    /// members, and `*-strip.sh` was a regular file. Every one is a direct
    /// child of the store, which is what makes it a member; what kind of
    /// object it is decides only how it is projected — bound, or reproduced as
    /// the link it is. What is still refused is what no projection can carry:
    /// a special file, a name with nothing at it, and text that is not a
    /// direct child of the store at all.
    #[test]
    fn a_closure_of_directories_files_and_links_is_accepted_as_it_stands() {
        let scripted = ScriptedNix::start();
        let store = scripted.store();
        let output = store.join("aaa-toolchain");
        std::fs::create_dir_all(output.join(EXECUTABLE_DIRECTORY)).expect("the output");
        let manual = store.join("bbb-rustc-man");
        std::fs::create_dir_all(&manual).expect("a directory member");
        let wrapper = store.join("ccc-rustc-wrapper-man");
        std::os::unix::fs::symlink(&manual, &wrapper).expect("a link member");
        let script = store.join("ddd-strip.sh");
        std::fs::write(&script, "#!/bin/sh\n").expect("a file member");

        let members = [manual, wrapper, script, output.clone()];
        let stated = format!(
            "{}\n{}\n{}\n{}\n",
            members[0].display(),
            members[1].display(),
            members[2].display(),
            members[3].display()
        );
        assert_eq!(
            closure(store, &output, &stated).expect("a real closure's shape"),
            members.to_vec()
        );

        let socket = store.join("eee-socket");
        let _listening = std::os::unix::net::UnixListener::bind(&socket).expect("a special file");
        let absent = store.join("fff-absent");
        let nested = output.join(EXECUTABLE_DIRECTORY);
        for unreal in [&socket, &absent] {
            let refusal = closure(
                store,
                &output,
                &format!("{}\n{}\n", unreal.display(), output.display()),
            )
            .expect_err("nothing a projection can carry");
            assert_eq!(refusal.code(), STORE_PATH_UNREAL);
        }
        assert_eq!(
            closure(
                store,
                &output,
                &format!("{}\n{}\n", nested.display(), output.display())
            )
            .expect_err("inside a member, not one")
            .code(),
            CLOSURE_UNSTATED
        );
    }

    /// A realization whose stated runtime closure is only the output itself
    /// is an ordinary realization: how short a closure is remains Nix's
    /// answer, not a shape this adapter expects.
    #[test]
    fn an_output_whose_stated_closure_is_only_itself_realizes() {
        let nix = ScriptedNix::start();
        let output = nix.store().join("solo-env");
        std::fs::create_dir_all(output.join("bin")).expect("a realized environment");
        nix.realizing_exactly(&format!("{}\n", output.display()));

        let realized = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::named(nix.roots()),
            nix.configuration(),
            HELD_AS,
            "./runtime#solo",
            nix.project(),
        )
        .expect("it realizes");
        assert_eq!(realized.output, output);
        assert_eq!(realized.closure, vec![output]);
        assert_eq!(
            realized.system,
            crate::hermetic_store_fixture::FIXTURE_SYSTEM
        );
        assert_eq!(realized.origin, "stated");
    }

    /// A realization with nowhere to be rooted is refused before Nix is asked
    /// for anything. Building first and discovering afterwards that the result
    /// cannot be held would trade a stated refusal for a store path that
    /// disappears later with no record of why.
    #[test]
    fn a_realization_with_nowhere_to_be_rooted_is_refused_before_anything_is_built() {
        let nix = ScriptedNix::start();
        let occupied = nix.roots().join("a-file-where-a-directory-would-go");
        std::fs::write(&occupied, b"not a directory").expect("a writable fixture");

        let refusal = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::named(occupied.join("beneath")),
            nix.configuration(),
            HELD_AS,
            "./runtime#anything",
            nix.project(),
        )
        .expect_err("no root can be held beneath a file");
        assert_eq!(refusal.code(), UNROOTED);
        let detail = refusal.detail().to_owned();
        assert!(
            detail.contains("garbage-collection root"),
            "a refusal states what could not be held: {detail}"
        );
        assert_eq!(nix.located(), 0, "no installation was even located");
        assert_eq!(nix.invoked(), 0, "nothing was asked of Nix");
    }

    /// An installation whose own configuration turns the build boundary off is
    /// refused, before anything is located or built.
    ///
    /// The forced command-line option settles the setting wherever the client
    /// is the builder and cannot settle it at all where a daemon is, and the
    /// engine cannot tell which it is talking to — so it attests either way.
    #[test]
    fn a_configuration_that_disables_the_build_boundary_refuses_the_realization() {
        for stated in ["false", "relaxed"] {
            let nix = ScriptedNix::start();
            nix.stating(
                "nix.conf",
                &format!("{BUILD_ISOLATION_SETTING} = {stated}\n"),
            );

            let refusal = realize(
                &nix,
                nix.store(),
                &EnginePrivateLocation::named(nix.roots()),
                nix.configuration(),
                HELD_AS,
                "./runtime#anything",
                nix.project(),
            )
            .expect_err("a boundary this engine cannot turn back on is not one it records");
            assert_eq!(refusal.code(), ISOLATION_DISABLED);
            let detail = refusal.detail();
            assert!(
                detail.contains(NIX_CONFIGURATION_FILE),
                "a refusal names the file an operator has to change: {detail}"
            );
            assert!(
                detail.contains(BUILD_ISOLATION_SETTING) && detail.contains(stated),
                "and the setting it has to change there: {detail}"
            );
            assert_eq!(nix.located(), 0, "no installation was even located");
            assert_eq!(nix.invoked(), 0, "nothing was asked of Nix");
        }
    }

    /// A configuration that states the boundary on, states nothing about it,
    /// or only mentions it in prose the format does not read as a statement,
    /// proceeds.
    #[test]
    fn a_configuration_that_does_not_disable_the_boundary_proceeds() {
        let stating = |text: Option<&str>| {
            let nix = ScriptedNix::start();
            if let Some(text) = text {
                nix.stating(NIX_CONFIGURATION_FILE, text);
            }
            let output = nix.realizing("aaa-env", 0);
            let realized = realize(
                &nix,
                nix.store(),
                &EnginePrivateLocation::named(nix.roots()),
                nix.configuration(),
                HELD_AS,
                "./runtime#solo",
                nix.project(),
            )
            .expect("an attested installation realizes");
            assert_eq!(realized.output, output);
        };

        // The default standing, which on Linux is the boundary on.
        stating(None);
        stating(Some(&format!("{BUILD_ISOLATION_SETTING} = true\n")));
        // A commented-out disablement is not a disablement, and neither is a
        // different setting whose *value* happens to be the word.
        stating(Some(&format!(
            "# {BUILD_ISOLATION_SETTING} = false\nbuilders = false\n"
        )));
        // The last statement in a file wins, which is the format's own rule.
        stating(Some(&format!(
            "{BUILD_ISOLATION_SETTING} = false\n{BUILD_ISOLATION_SETTING} = true\n"
        )));
    }

    /// Drop-ins are read after the base file and among themselves in
    /// lexicographic order, last stated winning — GIWRI's own stated ordering,
    /// because upstream documents no `nix.conf.d` at all.
    #[test]
    fn a_drop_in_overrides_the_base_file_and_a_later_drop_in_overrides_an_earlier() {
        let refused = |files: &[(&str, &str)]| {
            let nix = ScriptedNix::start();
            for (named, text) in files {
                nix.stating(named, text);
            }
            nix.realizing("aaa-env", 0);
            realize(
                &nix,
                nix.store(),
                &EnginePrivateLocation::named(nix.roots()),
                nix.configuration(),
                HELD_AS,
                "./runtime#solo",
                nix.project(),
            )
            .err()
            .map(|refusal| refusal.code().to_owned())
        };
        let on = format!("{BUILD_ISOLATION_SETTING} = true\n");
        let off = format!("{BUILD_ISOLATION_SETTING} = false\n");

        assert_eq!(
            refused(&[
                (NIX_CONFIGURATION_FILE, on.as_str()),
                ("nix.conf.d/10-off.conf", off.as_str()),
            ])
            .as_deref(),
            Some(ISOLATION_DISABLED),
            "a drop-in is applied after the base file"
        );
        assert_eq!(
            refused(&[
                (NIX_CONFIGURATION_FILE, off.as_str()),
                ("nix.conf.d/10-on.conf", on.as_str()),
            ]),
            None,
            "and a drop-in that turns it back on is applied after it too"
        );
        assert_eq!(
            refused(&[
                ("nix.conf.d/10-off.conf", off.as_str()),
                ("nix.conf.d/20-on.conf", on.as_str()),
            ]),
            None,
            "between drop-ins the later name wins"
        );
        assert_eq!(
            refused(&[
                ("nix.conf.d/10-on.conf", on.as_str()),
                ("nix.conf.d/20-off.conf", off.as_str()),
            ])
            .as_deref(),
            Some(ISOLATION_DISABLED),
            "in both directions"
        );
        assert_eq!(
            refused(&[("nix.conf.d/off.txt", off.as_str())]),
            None,
            "and a file that is not a `.conf` is not a drop-in"
        );
    }

    /// The held-root creation is anchored, so a symbolic link standing at a
    /// component of the engine-composed remainder is refused before Nix is
    /// asked for anything.
    ///
    /// `create_dir_all` over the joined pathname was the earlier shape: it
    /// resolved `.giwri` the ordinary way, and the `--out-link` that follows
    /// then wrote a garbage-collection root into whatever directory the link
    /// chose.
    #[test]
    fn a_symlinked_component_beneath_the_engine_root_refuses_the_held_root() {
        let nix = ScriptedNix::start();
        let workspace = tempfile::tempdir().expect("a workspace");
        let victim = workspace.path().join("victim");
        std::fs::create_dir(&victim).expect("the victim directory");
        std::os::unix::fs::symlink(&victim, workspace.path().join(".giwri"))
            .expect("a writable workspace");

        let refusal = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::beneath(workspace.path(), ".giwri/runtime/nix-held-roots"),
            nix.configuration(),
            HELD_AS,
            "./runtime#anything",
            nix.project(),
        )
        .expect_err("a link is not the engine's own storage");
        assert_eq!(refusal.code(), UNROOTED);
        assert!(
            !victim.join("runtime").exists(),
            "nothing was created inside the link's target"
        );
        assert_eq!(nix.located(), 0, "no installation was even located");
        assert_eq!(nix.invoked(), 0, "nothing was asked of Nix");

        // The lock stands one component above the held roots, so a host where
        // *that* directory is fine and the held roots themselves are not
        // reaches the root refusal rather than the lock's. Both are `UNROOTED`
        // and both name the place, which is what an operator acts on.
        let beside = nix.roots().join("beside");
        std::fs::create_dir(&beside).expect("a writable fixture");
        std::fs::write(beside.join("held"), b"not a directory").expect("a writable fixture");
        let refusal = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::beneath(nix.roots(), "beside/held"),
            nix.configuration(),
            HELD_AS,
            "./runtime#anything",
            nix.project(),
        )
        .expect_err("no root can be held where a file already stands");
        assert_eq!(refusal.code(), UNROOTED);
        let detail = refusal.detail().to_owned();
        assert!(
            detail.contains("garbage-collection root"),
            "a refusal states what could not be held: {detail}"
        );
    }

    /// A realized output that is not an executable environment is refused,
    /// rather than realized approximately.
    #[test]
    fn an_output_that_is_not_an_executable_environment_is_refused() {
        let nix = ScriptedNix::start();
        let bare = nix.store().join("bbb-package");
        std::fs::create_dir_all(&bare).expect("a realized output");

        nix.realizing_exactly(&bare.display().to_string());
        let refusal = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::named(nix.roots()),
            nix.configuration(),
            HELD_AS,
            "./runtime#bare",
            nix.project(),
        )
        .expect_err("it has no bin/");
        assert_eq!(refusal.code(), UNUSABLE_OUTPUT);
        assert!(
            refusal.detail().contains("bin/"),
            "a refusal states which shape the output failed to have"
        );

        nix.realizing_exactly("/etc/passwd");
        let elsewhere = realize(
            &nix,
            nix.store(),
            &EnginePrivateLocation::named(nix.roots()),
            nix.configuration(),
            HELD_AS,
            "./runtime#elsewhere",
            nix.project(),
        )
        .expect_err("that is not a store path");
        assert_eq!(elsewhere.code(), UNUSABLE_OUTPUT);
        assert!(
            elsewhere.detail().contains("does not name a member"),
            "a refusal states which store the output was not a member of"
        );
    }
}
