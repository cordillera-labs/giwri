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
//! # The four commands, and nothing else
//!
//! `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md` froze the V1 command
//! surface, and [`realize`] composes exactly it:
//!
//! ```text
//! nix build --out-link <engine-held root> --print-out-paths --no-write-lock-file -- <installable>
//! nix-store --query --requisites <realized output>
//! nix config show system
//! nix --version
//! ```
//!
//! The first realizes. The second is Nix's own answer to what the runtime
//! closure is — GIWRI never traverses references, never parses a NAR, and
//! never recomputes the store graph. The last two are provenance, asked only
//! once a realization exists, so a host with no Nix pays for nothing.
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
//! N2 realizes and records; it does not project. Binding each closure member
//! read-only at its native absolute path is N3's, it happens where every other
//! realization's userspace is stated — `hermetic_provider`'s
//! `RuntimeRealization::userspace` — and settled decision 2 fixes its shape
//! (per member, never a whole-store bind). So [`RealizedEnvironment::closure`]
//! is shaped for that consumer and stays executor-local physical input rather
//! than durable identity: the durable result records its *size*, never its
//! members. Environment
//! composition and network/secret conformance are N4's for the same reason:
//! contributing a `PATH` into a userspace nothing has projected yet would be a
//! statement this slice cannot make truthfully.

use crate::hermetic_resolution::Unrealized;
use crate::hermetic_store_tooling::{LocatedNix, NixInvocation, NixStatus, NixTool, NixTooling};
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

/// Where an ordinary Nix installation keeps realized outputs.
///
/// Nix states its system and its version but has no setting that states this
/// (measured: `nix config show` carries no `store-dir` on 2.35.2), so it is a
/// stated constant rather than a provider answer, and a build with a
/// non-default store directory is outside the V1 contract. It is a field on
/// the provider rather than a literal in this path so the realization contract
/// can be measured on a host that has no Nix at all.
pub(crate) const NIX_STORE_DIRECTORY: &str = "/nix/store";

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

/// Realizes `installable` through `tooling`, and states what was obtained.
///
/// Called only from a provider holding a `ProviderAuthority`, and therefore
/// only after the durable `RuntimeResolution` exists: not one evaluation,
/// substitution, or build can precede it.
pub(crate) fn realize(
    tooling: &dyn NixTooling,
    store: &Path,
    roots: &Path,
    held_as: &str,
    installable: &str,
) -> Result<RealizedEnvironment, Unrealized> {
    // The engine-held root comes first: nothing is built until there is
    // somewhere for what it builds to be rooted.
    let root = held(roots, held_as)?;

    // Located once, and every command below is asked of this one
    // installation: the origin recorded is the origin of the Nix that
    // answered, not of whichever one a second search would have found.
    let located = tooling
        .locate()
        .map_err(|unavailable| Unrealized::new(TOOLING_UNAVAILABLE, unavailable.detail()))?;
    let nix = located.as_ref();
    let origin = nix.origin();

    let built = ask(nix, &build(&root, installable), UNREALIZED)?;
    let output = sole_output(&built.0)?;
    accept(store, &output)?;

    let stated = ask(nix, &requisites(&output), CLOSURE_UNSTATED)?;
    let closure = closure(store, &output, &stated.0)?;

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

/// Where this realization's engine-held root goes, established before Nix is
/// asked to build into it.
///
/// `held_as` is the caller's key for one realization — the durable operation
/// that authorized it — so a second authoritative realization gets its own
/// root rather than displacing an earlier one whose result still stands, and
/// a replay of the same one writes the same link again.
fn held(roots: &Path, held_as: &str) -> Result<PathBuf, Unrealized> {
    std::fs::create_dir_all(roots).map_err(|error| {
        Unrealized::new(
            UNROOTED,
            format!(
                "{} is not a place this engine can hold a garbage-collection root: {error}",
                roots.display()
            ),
        )
    })?;
    Ok(roots.join(held_as))
}

/// The realization invocation: every option GIWRI's own, the authored
/// installable one argument after `--`.
///
/// `--out-link` rather than `--no-link`, and `root` is engine-private
/// storage rather than the author's checkout: the link is the garbage-
/// collection root that keeps what was just realized — and its whole closure —
/// from being collected out from under the records being written about it.
fn build(root: &Path, installable: &str) -> NixInvocation {
    NixInvocation::of(
        NixTool::Nix,
        &[
            "build",
            "--out-link",
            &root.display().to_string(),
            "--print-out-paths",
            "--no-write-lock-file",
            "--option",
            BUILD_ISOLATION_SETTING,
            "true",
            "--",
            installable,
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
    NixInvocation::of(NixTool::Nix, &["config", "show", "system"])
}

/// Nix's own statement of which Nix answered.
fn version() -> NixInvocation {
    NixInvocation::of(NixTool::Nix, &["--version"])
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
    let answered = tooling.invoke(invocation).map_err(|unavailable| {
        Unrealized::new(
            TOOLING_UNAVAILABLE,
            format!("`{invocation}`: {}", unavailable.detail()),
        )
    })?;
    match answered.status() {
        NixStatus::Succeeded => Ok(Said(answered.stdout().to_owned())),
        NixStatus::Interrupted => Err(Unrealized::new(
            INTERRUPTED,
            format!("`{invocation}` was terminated by a signal and decided nothing"),
        )),
        NixStatus::Overdue(ceiling) => Err(Unrealized::new(
            OVERDUE,
            format!(
                "`{invocation}` was still running after {} seconds and was ended, so it decided \
                 nothing",
                ceiling.as_secs()
            ),
        )),
        NixStatus::Oversaid(ceiling) => Err(Unrealized::new(
            OVERSAID,
            format!(
                "`{invocation}` printed more than the {ceiling} bytes this transport accepts and \
                 was ended, so what it said is incomplete and it decided nothing"
            ),
        )),
        NixStatus::Failed(code) => Err(Unrealized::new(
            refused,
            format!("`{invocation}` exited {code}"),
        )),
    }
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
    path.strip_prefix(store).is_ok_and(|relative| {
        let mut components = relative.components();
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
    })
}

/// Refuses a realized output this provider cannot accept.
fn accept(store: &Path, output: &Path) -> Result<(), Unrealized> {
    if !is_store_member(store, output) {
        return Err(Unrealized::new(
            UNUSABLE_OUTPUT,
            format!(
                "the realization printed {}, which does not name a member of {}",
                output.display(),
                store.display()
            ),
        ));
    }
    if !output.join(EXECUTABLE_DIRECTORY).is_dir() {
        return Err(Unrealized::new(
            UNUSABLE_OUTPUT,
            format!(
                "{} has no {EXECUTABLE_DIRECTORY}/, so it is not the executable environment a \
                 Nix Runtime source names",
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

    /// What a caller keys one realization's engine-held root by. The engine
    /// keys it by the durable operation that authorized the realization; a
    /// unit test only needs one.
    const HELD_AS: &str = "01998a0a-0000-7000-8000-00000000000a";

    /// Every command line this module can build, so the frozen V1 surface is
    /// checked as text rather than trusted to review.
    #[test]
    fn the_command_surface_is_the_one_the_spike_froze() {
        assert_eq!(
            build(
                Path::new("/engine/runtime/nix-roots/held"),
                "./runtime#offline"
            )
            .to_string(),
            "nix build --out-link /engine/runtime/nix-roots/held --print-out-paths \
             --no-write-lock-file --option sandbox true -- ./runtime#offline"
        );
        assert_eq!(
            requisites(Path::new("/nix/store/aaa-env")).to_string(),
            "nix-store --query --requisites /nix/store/aaa-env"
        );
        assert_eq!(system().to_string(), "nix config show system");
        assert_eq!(version().to_string(), "nix --version");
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

        let store = Path::new(NIX_STORE_DIRECTORY);
        let output = Path::new("/nix/store/aaa-env");
        assert_eq!(
            closure(store, output, "/nix/store/b-lib\n/nix/store/aaa-env\n").expect("a closure"),
            vec![PathBuf::from("/nix/store/b-lib"), output.to_path_buf()]
        );
        assert_eq!(
            closure(store, output, "/nix/store/b-lib\n/etc/passwd\n")
                .expect_err("that is not a store path")
                .code(),
            CLOSURE_UNSTATED
        );
        assert_eq!(
            closure(store, output, "/nix/store/b-lib\n")
                .expect_err("that is not this output's closure")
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

        let realized = realize(&nix, nix.store(), nix.roots(), HELD_AS, "./runtime#solo")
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
            &occupied.join("beneath"),
            HELD_AS,
            "./runtime#anything",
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

    /// A realized output that is not an executable environment is refused,
    /// rather than realized approximately.
    #[test]
    fn an_output_that_is_not_an_executable_environment_is_refused() {
        let nix = ScriptedNix::start();
        let bare = nix.store().join("bbb-package");
        std::fs::create_dir_all(&bare).expect("a realized output");

        nix.realizing_exactly(&bare.display().to_string());
        let refusal = realize(&nix, nix.store(), nix.roots(), HELD_AS, "./runtime#bare")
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
            nix.roots(),
            HELD_AS,
            "./runtime#elsewhere",
        )
        .expect_err("that is not a store path");
        assert_eq!(elsewhere.code(), UNUSABLE_OUTPUT);
        assert!(
            elsewhere.detail().contains("does not name a member"),
            "a refusal states which store the output was not a member of"
        );
    }
}
