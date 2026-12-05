//! Where this host's Nix tooling is, and the one seam every Nix invocation
//! passes through.
//!
//! The Nix provider composes two ordinary command-line tools
//! (`agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`, "Selected V1
//! command surface"). That makes *locating* them a contract rather than an
//! implementation detail, and it makes the process boundary the place a test
//! can stand.
//!
//! # Never `PATH`
//!
//! A `nix` resolved through the ambient `PATH` is a different provider on
//! every host, in every shell, under every daemon that inherited a different
//! environment — and nothing durable would say which one answered. So this
//! module mirrors `giwri_sandbox`'s `HelperSearch`'s three-layer resolution
//! rather than searching `PATH`:
//!
//! 1. **The override**, [`NIX_PATH_VARIABLE`]. An operator who sets it has
//!    said where Nix is; being wrong about that is a configuration fault to
//!    report, never a reason to quietly run some other binary. A relative
//!    value, or an absolute one naming no file, is a typed error rather than a
//!    fall-through.
//! 2. **The installed profiles**, in order: the multi-user daemon profile,
//!    the `NixOS` system profile, and the single-user profile in the invoking
//!    account's home. The last is where the measured N0 host has it.
//! 3. Nothing else. There is no fourth layer.
//!
//! `nix-store` is taken from the same directory as the `nix` that was found,
//! never resolved separately: the two tools are halves of one installation,
//! and a `nix` from one installation paired with a `nix-store` from another
//! would make "what realized this" unanswerable.
//!
//! Which layer answered is recorded as durable provenance
//! ([`NixOrigin::keyword`]). The *path* is not: it is host-local, and a
//! durable result must mean the same thing on every executor that reads it.
//! A refusal does name the paths, because an operator who cannot see what was
//! probed has to guess.
//!
//! # And never the ambient environment
//!
//! An argument vector this crate builds decides only half of what a Nix
//! invocation does. Nix reads `NIX_CONFIG` as an inline `nix.conf`, and the
//! N2 host measured it: `NIX_CONFIG` replaces the substituters that a frozen
//! argument vector never names, and the same channel spells `sandbox = false`
//! and any experimental feature. `NIX_REMOTE` moves the store a realization
//! lands in, `NIX_PATH` moves what an impure expression resolves against, and
//! the proxy variables move where the bytes come from. An inherited
//! environment is a second command surface, unfrozen, and it would quietly
//! undo what the first one promises.
//!
//! So the child starts from nothing ([`NixEnvironment`]), and this process
//! passes on exactly [`PASSED_VARIABLES`]:
//!
//! - **`HOME`**, because Nix reads `$HOME/.config/nix/nix.conf` and that file
//!   is where a host states its own installation. On the measured host it is
//!   where `experimental-features = nix-command flakes` lives, and a `nix
//!   build` run without `HOME` refuses there outright — the flake enablement
//!   the frozen vector deliberately does not spell arrives through the
//!   account's configuration, not through an option GIWRI passes. `HOME` is
//!   also where the evaluation and fetch caches live. What passing it does
//!   *not* extend to is the setting that decides whether a realization is
//!   isolated at all: an account configuration this process does not own would
//!   otherwise be able to turn the build boundary off while every record still
//!   described an isolated realization. That one setting is stated on the
//!   realization command line, which the provider applies after every
//!   configuration file — `crate::hermetic_store_resolution`'s
//!   `BUILD_ISOLATION_SETTING` carries the argument and its cost. The rest of
//!   what the account file says is still trusted, deliberately, and this list
//!   is the statement of that trust rather than an oversight in it.
//! - **`NIX_SSL_CERT_FILE`**, because it names the certificate bundle
//!   substitution's transport trusts. The measured host resolves a bundle
//!   without it, but an installation whose only bundle is the one Nix itself
//!   installed states it in no other way. It is a transport trust root rather
//!   than a Nix behaviour: substituted content is still admitted only against
//!   its own store-path hash and signature, so a hostile value can deny a
//!   substitution but cannot change what one means.
//!
//! `PATH` is scrubbed with everything else, and the child is left with none
//! at all. That is a measured decision rather than an oversight, because Nix
//! does shell out for some inputs. Its fetchers divide in two, and the
//! 2026-09-02 host measured both under `env -i`: `github:`, `path:`, and
//! tarball inputs, and binary-cache substitution, are served in process — the
//! canonical V1 case, a locked `path:` flake over a locked `github:` nixpkgs
//! input, executed no program but `nix` itself, warm and into a fresh
//! disposable store alike. A `git+https:` or `git+ssh:` input is the other
//! kind: Nix spawns `git` for it, and `ssh` beneath that. V1's contract is
//! the first kind, which is the whole of what N0 and N2 measured.
//!
//! An external-fetcher input is therefore outside the V1 contract rather than
//! quietly broken by the scrub, and it fails the way a boundary should:
//! `error: executing "git": No such file or directory`, then `error: Failed
//! to fetch git repository '…'`, non-zero, in the evaluation phase before any
//! realization exists. Nothing is realized from a half-fetched input and
//! nothing durable claims one was. Admitting those inputs means passing a
//! GIWRI-stated `PATH`, and that is not done before they are measured: a
//! stated `PATH` is a second tool-resolution surface, and the section above
//! is about not having one of those.
//!
//! An unset `PATH` is not an absent tool, and the same host measured that
//! too: `execvp` falls back to a default search of `/bin` and `/usr/bin`, so
//! a `git+https:` input still fetched on a host that keeps `git` there. That
//! accident is exactly why the contract is stated here rather than inferred
//! from whether a fetch happens to work. The traces behind all of this are in
//! `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`, "What N3 measured
//! about the child's environment".
//!
//! `XDG_CONFIG_HOME` is scrubbed with the rest, which is the deliberate half
//! of passing `HOME`: the configuration honoured is the invoking account's own
//! `$HOME/.config/nix/`, together with the system-wide `/etc/nix/nix.conf`
//! that Nix reads from a fixed path no variable moves. A host that reaches its
//! substituters through a proxy states that today only in the scrubbed
//! variables, so substitution there fails visibly rather than reaching an
//! endpoint nothing durable records; the answer when an operator needs one is
//! a stated GIWRI-side setting, never a variable the surrounding shell
//! happened to carry.
//!
//! # One seam, and it is the process boundary
//!
//! [`NixTooling`] is the whole interface the realization path has to Nix:
//! locate an installation, then run invocations against that one installation
//! and say what the tool printed. [`HostNix`] implements it by resolving the
//! search once and spawning the executables the answer named — so one
//! realization's build, closure query, and provenance questions cannot be
//! answered by an installation other than the one whose origin that
//! realization records, whatever a profile does mid-flight. The argument
//! vector is built by
//! [`crate::hermetic_store_resolution`] and never by an implementation of this
//! trait, so a test that substitutes the transport still measures GIWRI's own
//! command surface — that no impurity or lock-mutating option is ever passed,
//! that the authored installable arrives as one argument after `--` — rather
//! than a mock's opinion of it.
//!
//! # A signal is not an exit code
//!
//! [`NixStatus`] separates "the tool failed" from "the tool was killed",
//! because N0's replay characterization turns on it: an interrupted
//! realization is provider-resolution ambiguity with its own recovery, and
//! collapsing it into an ordinary non-zero exit would lose exactly the
//! distinction that keeps it away from a Summon's `ambiguous_retry` policy.
//!
//! # And a hang is neither
//!
//! Every invocation runs under a wall-clock ceiling ([`INVOCATION_CEILING`]),
//! and reaching it kills the tool's whole process group. Without one, a
//! substituter that accepts a connection and then never answers, a fetch that
//! stalls mid-transfer, or a tool waiting on input this transport already
//! closed would hold the resolving thread for as long as the process lives:
//! no refusal, no record, and a Runtime resolution that never ends. A
//! resolution that cannot finish must still be able to *stop*, and stopping is
//! only a diagnosis if the durable result says so — so a killed-at-the-ceiling
//! invocation is [`NixStatus::Overdue`], which is its own refusal code rather
//! than a signal somebody else sent ([`NixStatus::Interrupted`]) or an exit
//! status the tool chose ([`NixStatus::Failed`]).
//!
//! The ceiling bounds hangs, not builds. A cold substitution of the measured
//! V1 environment took 12–14 seconds on the N0 host, while a local build of a
//! large environment legitimately takes minutes and can take far longer, so a
//! ceiling tight enough to be a build budget would refuse honest work. One
//! hour is past anything this provider's V1 contract asks for and short of
//! forever, which is the whole of what it is for.
//!
//! # And neither is a tool that will not stop talking
//!
//! The wall-clock ceiling bounds how long a tool may run; it says nothing
//! about how much it may say. The located executable is whatever a host
//! installed — and `GIWRI_NIX` lets an operator name one outright — so a tool
//! that prints without end would be read into this process's memory without
//! end, and would exhaust it long before an hour of clock had passed. A
//! transport that reads a stream it does not control needs a bound in bytes as
//! well as in seconds, and [`SAID_CEILING`] is it.
//!
//! Reaching it is a refusal rather than a shortened answer. The stream is read
//! through a reader that stops one byte past the ceiling, so a breach is
//! observed rather than inferred from a length that might have been the whole
//! truth, and the invocation becomes [`NixStatus::Oversaid`]. Nothing
//! downstream is ever handed a truncated statement as if it were complete: a
//! closure that stops mid-list is not a small closure, and an adapter that
//! accepted one would record a runtime environment missing members it needs.
//!
//! The breach ends the tool at once rather than leaving it to the clock. Once
//! this side stops reading, a tool still writing blocks on a pipe nothing
//! drains, and the only thing left to end it would be the wall-clock ceiling —
//! an hour spent waiting for a process already known to be unusable. So the
//! reader thread raises a flag the waiting thread watches, and the wait ends
//! the process group by the same path and for the same reason the deadline
//! does.
//!
//! # And a stream can outlive the tool that opened it
//!
//! Both ceilings watch a running tool, and neither watches a stream. The
//! invocation is given a process group of its own, so everything the tool
//! shells out to inherits the write end of the pipe this side reads, and a
//! descendant outliving its parent keeps that end open after the tool has
//! exited and been reaped. The read would then end when that descendant ends
//! and not before: the wall-clock ceiling stopped watching at the tool's exit,
//! and the byte ceiling cannot fire on a stream that has stopped arriving. A
//! transport bounded twice would be unbounded exactly where nobody was
//! looking.
//!
//! So an invocation is over when the *stream* is over, not merely when the
//! child is. A tool that has ended with the read unfinished is given
//! [`COMPLETION_GRACE`] — a descendant part-way through saying something is
//! ordinary, and cutting it off would lose what it had left to say — and the
//! group is ended after it, by the same path both ceilings use.
//!
//! Ending it says nothing about the tool. The child exited on its own before
//! any of this, so its status is the answer; a group GIWRI decided to end
//! afterwards is GIWRI's decision, and reporting it as the tool's failure
//! would attribute this transport's housekeeping to the thing it was keeping
//! house for.
//!
//! The kill is addressed to the process group rather than to the child,
//! because `nix` shells out — that is `giwri_sandbox`'s `Supervised`'s reason
//! too, and the idiom is deliberately the same one. The supervision itself is
//! not shared with it: that primitive drains a piped stream only after the
//! child ends, and states that its callers must pipe only something bounded.
//! A runtime closure is not bounded — `nix-store --query --requisites` prints
//! a line per member, and a large closure fills a pipe buffer long before the
//! tool exits — so this transport reads the stream while the tool still runs,
//! which is the one thing that primitive's shape forbids.

use giwri_sandbox::{COMPLETION_GRACE, POLL_INTERVAL, drain};
use giwri_threshold::process::{GroupLeader, ProcessGroup, start_leading_group};
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The environment variable that states where this host's `nix` is.
pub(crate) const NIX_PATH_VARIABLE: &str = "GIWRI_NIX";

/// The realization tool's file name.
const NIX_FILE_NAME: &str = "nix";

/// The store-query tool's file name.
const NIX_STORE_FILE_NAME: &str = "nix-store";

/// The source-prefetch tool's file name.
const NIX_PREFETCH_URL_FILE_NAME: &str = "nix-prefetch-url";

/// The multi-user daemon installation's profile.
const DAEMON_PROFILE: &str = "/nix/var/nix/profiles/default/bin/nix";

/// The `NixOS` system profile.
const SYSTEM_PROFILE: &str = "/run/current-system/sw/bin/nix";

/// Where a single-user installation puts the profile, beneath the invoking
/// account's home directory.
const USER_PROFILE: &str = ".nix-profile/bin/nix";

/// Which layer of the search found the tooling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NixOrigin {
    /// Stated by [`NIX_PATH_VARIABLE`].
    Stated,
    /// The multi-user daemon installation.
    Daemon,
    /// The `NixOS` system profile.
    System,
    /// A single-user installation in the invoking account's home.
    User,
}

impl NixOrigin {
    /// The stable keyword this origin is recorded as.
    pub(crate) const fn keyword(self) -> &'static str {
        match self {
            Self::Stated => "stated",
            Self::Daemon => "daemon-profile",
            Self::System => "system-profile",
            Self::User => "user-profile",
        }
    }
}

impl fmt::Display for NixOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// One Nix installation: both tools, from one directory, and how it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixInstallation {
    nix: PathBuf,
    nix_store: PathBuf,
    nix_prefetch_url: PathBuf,
    origin: NixOrigin,
}

impl NixInstallation {
    /// The executable one [`NixTool`] names.
    pub(crate) fn tool(&self, tool: NixTool) -> &Path {
        match tool {
            NixTool::Nix => &self.nix,
            NixTool::NixStore => &self.nix_store,
            NixTool::NixPrefetchUrl => &self.nix_prefetch_url,
        }
    }

    /// Which layer found it.
    pub(crate) const fn origin(&self) -> NixOrigin {
        self.origin
    }
}

impl fmt::Display for NixInstallation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.nix.display(), self.origin)
    }
}

/// Why no Nix installation could be named.
///
/// Every variant carries the paths involved: an installation fault whose paths
/// an operator cannot see is one they have to guess at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NixResolutionError {
    /// [`NIX_PATH_VARIABLE`] was set to a relative path. Refused rather than
    /// resolved against a working directory the operator did not set it in.
    StatedRelative(PathBuf),
    /// [`NIX_PATH_VARIABLE`] named an absolute path that is not a file.
    StatedAbsent(PathBuf),
    /// A `nix` was found with no `nix-store` beside it, so the installation is
    /// half of one and cannot answer the closure question at all.
    Incomplete(PathBuf),
    /// Nothing was found in any searched layer.
    NotInstalled(Vec<PathBuf>),
}

impl fmt::Display for NixResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StatedRelative(path) => write!(
                f,
                "{NIX_PATH_VARIABLE} is set to the relative path {}; state an absolute one or \
                 unset it to search the installed profiles",
                path.display()
            ),
            Self::StatedAbsent(path) => write!(
                f,
                "{NIX_PATH_VARIABLE} names {}, which is not a file; a stated tool is never \
                 silently replaced by another one",
                path.display()
            ),
            Self::Incomplete(path) => write!(
                f,
                "{} has no {NIX_STORE_FILE_NAME} beside it, so this installation cannot state a \
                 runtime closure",
                path.display()
            ),
            Self::NotInstalled(paths) => {
                f.write_str("no Nix installation was found; probed ")?;
                for (position, path) in paths.iter().enumerate() {
                    if position > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{}", path.display())?;
                }
                Ok(())
            }
        }
    }
}

/// The layers to search, in order.
///
/// Constructed from the host by [`NixSearch::of_this_process`] and by hand
/// everywhere else, which is what lets the ordering be measured against real
/// directories without a test mutating the process environment —
/// `std::env::set_var` is `unsafe` in the 2024 edition and this workspace
/// forbids `unsafe` outright.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixSearch {
    stated: Option<PathBuf>,
    installed: Vec<(NixOrigin, PathBuf)>,
}

impl NixSearch {
    /// The search with `stated` overriding, and `installed` as the ordered
    /// profile candidates.
    pub(crate) fn new(stated: Option<PathBuf>, installed: Vec<(NixOrigin, PathBuf)>) -> Self {
        Self { stated, installed }
    }

    /// The search this process is subject to: its environment, the installed
    /// profiles, and the invoking account's home.
    pub(crate) fn of_this_process() -> Self {
        Self::new(
            std::env::var_os(NIX_PATH_VARIABLE).map(PathBuf::from),
            installed_candidates(std::env::var_os("HOME").map(PathBuf::from)),
        )
    }

    /// Names the installation this host should use.
    ///
    /// The shape of the search — a stated override that must be absolute and
    /// present, then ordered candidates, then a refusal naming everything
    /// probed — is `giwri_sandbox`'s `HelperSearch::resolve`'s shape, spelled
    /// again here rather than shared. That repetition is deliberate, on the
    /// same trade `giwri_grammar`'s `MAXIMUM_INSTALLABLE` states across the
    /// same kind of edge. The two searches agree only up to the located file
    /// and then part: a helper is judged on confinability and can shadow a
    /// build-layout binary, while a `nix` is half an installation until its
    /// sibling `nix-store` is beside it. A shared probe would put a
    /// sandbox-packaging type in the path of every Nix resolution and leave
    /// each refusal speaking a vocabulary its own operator does not use.
    pub(crate) fn resolve(&self) -> Result<NixInstallation, NixResolutionError> {
        if let Some(stated) = &self.stated {
            if !stated.is_absolute() {
                return Err(NixResolutionError::StatedRelative(stated.clone()));
            }
            if !stated.is_file() {
                return Err(NixResolutionError::StatedAbsent(stated.clone()));
            }
            return complete(stated, NixOrigin::Stated);
        }
        for (origin, candidate) in &self.installed {
            if candidate.is_file() {
                return complete(candidate, *origin);
            }
        }
        Err(NixResolutionError::NotInstalled(
            self.installed
                .iter()
                .map(|(_, candidate)| candidate.clone())
                .collect(),
        ))
    }
}

/// The installation `nix` belongs to, once its sibling `nix-store` is there
/// too.
fn complete(nix: &Path, origin: NixOrigin) -> Result<NixInstallation, NixResolutionError> {
    // The sibling, spelled without a parent lookup: both tools are halves of
    // one installation, and asking for the directory only to rejoin it would
    // add a case ("a path with no parent") that no installation can be.
    let nix_store = nix.with_file_name(NIX_STORE_FILE_NAME);
    if !nix_store.is_file() {
        return Err(NixResolutionError::Incomplete(nix.to_path_buf()));
    }
    // The prefetch tool is the same installation's third half, and is not
    // required to locate it: only a package-set source asks for it, and an
    // installation without it answers that one question as unavailable.
    Ok(NixInstallation {
        nix: nix.to_path_buf(),
        nix_store,
        nix_prefetch_url: nix.with_file_name(NIX_PREFETCH_URL_FILE_NAME),
        origin,
    })
}

/// The installed profiles to probe, in order, given the invoking account's
/// home.
fn installed_candidates(home: Option<PathBuf>) -> Vec<(NixOrigin, PathBuf)> {
    let mut candidates = vec![
        (NixOrigin::Daemon, PathBuf::from(DAEMON_PROFILE)),
        (NixOrigin::System, PathBuf::from(SYSTEM_PROFILE)),
    ];
    if let Some(home) = home {
        candidates.push((NixOrigin::User, home.join(USER_PROFILE)));
    }
    candidates
}

/// Which of the two composed tools an invocation runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NixTool {
    /// `nix`: realization, and the configuration and version statements.
    Nix,
    /// `nix-store`: the runtime closure query, which is Nix's own semantic
    /// question and never GIWRI's traversal.
    NixStore,
    /// `nix-prefetch-url`: the one question a package-set source asks before
    /// its first realization — the content hash of a pinned nixpkgs archive.
    NixPrefetchUrl,
}

impl NixTool {
    /// The tool's file name, which is also how an invocation reads in a
    /// refusal.
    pub(crate) const fn file_name(self) -> &'static str {
        match self {
            Self::Nix => NIX_FILE_NAME,
            Self::NixStore => NIX_STORE_FILE_NAME,
            Self::NixPrefetchUrl => NIX_PREFETCH_URL_FILE_NAME,
        }
    }
}

/// One command line GIWRI runs, built entirely by the realization path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixInvocation {
    tool: NixTool,
    arguments: Vec<String>,
}

impl NixInvocation {
    /// The invocation of `tool` with exactly `arguments`.
    pub(crate) fn of(tool: NixTool, arguments: &[&str]) -> Self {
        Self {
            tool,
            arguments: arguments
                .iter()
                .map(|argument| (*argument).to_owned())
                .collect(),
        }
    }

    pub(crate) const fn tool(&self) -> NixTool {
        self.tool
    }

    pub(crate) fn arguments(&self) -> &[String] {
        &self.arguments
    }
}

impl fmt::Display for NixInvocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tool.file_name())?;
        for argument in &self.arguments {
            write!(f, " {argument}")?;
        }
        Ok(())
    }
}

/// How one invocation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NixStatus {
    /// The tool exited zero.
    Succeeded,
    /// The tool exited non-zero. Why it did is the tool's own to say, and it
    /// says it on a standard error this transport does not read.
    Failed(i32),
    /// The tool was terminated by a signal. It did not decide anything, so
    /// what it had done so far is unfinished rather than refused.
    Interrupted,
    /// The tool was still running at the stated ceiling and was ended, whole
    /// process group and all. It decided nothing either, and the ceiling it
    /// outlasted is carried so a refusal can name it.
    Overdue(Duration),
    /// The tool said more than the transport accepts and was ended, whole
    /// process group and all, at the byte ceiling it carries. What it had
    /// printed is not an answer: a statement cut off partway is not a shorter
    /// statement, so this is a refusal and never a success.
    Oversaid(usize),
}

/// What one invocation said — which is its exit status and its standard
/// output, and deliberately nothing else.
///
/// There is no field here for what the tool wrote on its standard error, and
/// that absence is the containment law of the section above expressed as a
/// type: a refusal detail cannot carry a substituter URL Nix echoed, because
/// this process never holds one to carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixAnswer {
    status: NixStatus,
    stdout: String,
}

impl NixAnswer {
    /// The answer `status`, with `stdout` as the tool wrote it.
    pub(crate) fn new(status: NixStatus, stdout: impl Into<String>) -> Self {
        Self {
            status,
            stdout: stdout.into(),
        }
    }

    pub(crate) const fn status(&self) -> NixStatus {
        self.status
    }

    pub(crate) fn stdout(&self) -> &str {
        &self.stdout
    }
}

/// The tooling could not be run at all: nothing was located, or the located
/// executable would not start.
///
/// Distinct from a tool that ran and refused, which is an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixUnavailable {
    detail: String,
}

impl NixUnavailable {
    pub(crate) fn new(detail: impl fmt::Display) -> Self {
        Self {
            detail: detail.to_string(),
        }
    }

    pub(crate) fn detail(&self) -> &str {
        &self.detail
    }
}

/// The one interface the realization path has to Nix.
///
/// Locating is the whole of it. A realization asks once, and everything it
/// then does — the build, the closure query, and both provenance questions —
/// it asks of the one installation that answered. That is a shape rather than
/// a convention: there is no way to invoke a tool without first holding a
/// [`LocatedNix`], so no invocation can run against an installation other than
/// the one whose origin the result records.
pub(crate) trait NixTooling: fmt::Debug + Send + Sync {
    /// Locates the installation this operation will use, once, or says why
    /// none could be located. Every invocation asked of the answer runs in
    /// `working_directory`.
    fn locate(&self, working_directory: &Path) -> Result<Box<dyn LocatedNix + '_>, NixUnavailable>;
}

/// One located Nix installation, for the length of one logical operation.
pub(crate) trait LocatedNix {
    /// How this installation was located, as the keyword a durable result
    /// records. Infallible: it is already located.
    fn origin(&self) -> &'static str;

    /// Runs `invocation` against this installation and reports what the tool
    /// said.
    fn invoke(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable>;
}

/// How long one Nix invocation may run before it is ended as hung.
///
/// A bound on hangs rather than a budget for work, argued in the module's "a
/// hang is neither" section: the measured cold substitution took seconds, an
/// honest local build takes minutes and may take many more, and an hour is
/// past both while still being an end. It is stated here rather than authored:
/// a Runtime source's realization is engine work, and there is no authored
/// surface for how long the engine may spend on it.
const INVOCATION_CEILING: Duration = Duration::from_secs(3_600);

/// How much one Nix invocation may say before it is ended as unbounded.
///
/// A bound on a stream this process does not control rather than a budget for
/// an answer, argued in the module's "will not stop talking" section. The
/// largest honest answer this provider's V1 command surface asks for is a
/// closure query, which prints one store path per line — around a hundred
/// bytes each — and tens of thousands of members is an ordinary runtime
/// closure. Sixty-four mebibytes is hundreds of thousands of members past
/// that, and is still a fraction of the memory an engine holding one string
/// can spare, which is the whole of what it is for. Like the wall-clock
/// ceiling it is stated here rather than authored: nothing about an engine's
/// own transport is an authored surface.
const SAID_CEILING: usize = 64 * 1024 * 1024;

/// The variables a Nix invocation inherits from this process, and the whole
/// of what it inherits. Each one is argued for in the module's "never the
/// ambient environment" section; everything absent from this list is scrubbed
/// on purpose.
const PASSED_VARIABLES: [&str; 2] = ["HOME", "NIX_SSL_CERT_FILE"];

/// The environment one invocation runs under: nothing, plus what this process
/// passes on deliberately.
///
/// Built from the host by [`NixEnvironment::of_this_process`] and by hand
/// everywhere else, for the same reason [`NixSearch`] is: a test measures the
/// scrub against a real child process without mutating this process's own
/// environment, which the 2024 edition makes `unsafe` and this workspace
/// forbids outright.
#[derive(Debug)]
pub(crate) struct NixEnvironment {
    passed: Vec<(String, OsString)>,
}

impl NixEnvironment {
    /// The environment passing exactly `passed`, and nothing else.
    pub(crate) const fn passing(passed: Vec<(String, OsString)>) -> Self {
        Self { passed }
    }

    /// What this process passes on: whichever of [`PASSED_VARIABLES`] it
    /// carries. A variable this process does not have is not invented.
    pub(crate) fn of_this_process() -> Self {
        Self::passing(
            PASSED_VARIABLES
                .iter()
                .filter_map(|name| std::env::var_os(name).map(|value| ((*name).to_owned(), value)))
                .collect(),
        )
    }

    /// Clears everything `command` would have inherited, then states the
    /// passed variables back.
    fn state(&self, command: &mut Command) {
        command.env_clear();
        for (name, value) in &self.passed {
            command.env(name, value);
        }
    }

    /// The names this environment passes.
    #[cfg(test)]
    fn names(&self) -> Vec<&str> {
        self.passed.iter().map(|(name, _)| name.as_str()).collect()
    }
}

/// The tooling installed on this host.
#[derive(Debug)]
pub(crate) struct HostNix {
    search: NixSearch,
    environment: NixEnvironment,
    ceiling: Duration,
    said_ceiling: usize,
}

impl HostNix {
    /// The tooling this process's own search finds, invoked under the
    /// environment this process passes on and the stated ceiling.
    pub(crate) fn of_this_process() -> Self {
        Self {
            search: NixSearch::of_this_process(),
            environment: NixEnvironment::of_this_process(),
            ceiling: INVOCATION_CEILING,
            said_ceiling: SAID_CEILING,
        }
    }

    /// The tooling `search` finds, passing nothing on, which is how a test
    /// aims the real process transport at real executables without touching
    /// this process's environment.
    #[cfg(test)]
    pub(crate) const fn searching(search: NixSearch) -> Self {
        Self {
            search,
            environment: NixEnvironment::passing(Vec::new()),
            ceiling: INVOCATION_CEILING,
            said_ceiling: SAID_CEILING,
        }
    }

    /// The same tooling, passing `environment` on to what it spawns.
    #[cfg(test)]
    pub(crate) fn passing(mut self, environment: NixEnvironment) -> Self {
        self.environment = environment;
        self
    }

    /// The same tooling under a ceiling of `ceiling` rather than the stated
    /// one.
    ///
    /// Only a test states this. The production constant is what a host runs
    /// under, and it is deliberately longer than any suite may wait — so the
    /// ceiling *mechanism* is measured against a real hung child under a
    /// ceiling of milliseconds, while the ceiling *value* stays stated in one
    /// place.
    #[cfg(test)]
    pub(crate) const fn waiting(mut self, ceiling: Duration) -> Self {
        self.ceiling = ceiling;
        self
    }

    /// The same tooling accepting `said_ceiling` bytes of standard output
    /// rather than the stated ceiling.
    ///
    /// Only a test states this, and for the reason [`HostNix::waiting`] gives:
    /// the stated ceiling is measured in mebibytes on purpose, so the breach
    /// *mechanism* is measured against a real overprinting child under a
    /// ceiling of kibibytes while the ceiling *value* stays stated in one
    /// place.
    #[cfg(test)]
    pub(crate) const fn accepting(mut self, said_ceiling: usize) -> Self {
        self.said_ceiling = said_ceiling;
        self
    }
}

impl NixTooling for HostNix {
    fn locate(&self, working_directory: &Path) -> Result<Box<dyn LocatedNix + '_>, NixUnavailable> {
        Ok(Box::new(HostInstallation {
            installation: self.search.resolve().map_err(NixUnavailable::new)?,
            working_directory: working_directory.to_path_buf(),
            environment: &self.environment,
            ceiling: self.ceiling,
            said_ceiling: self.said_ceiling,
        }))
    }
}

/// The installation one search answered with, held for as long as the
/// operation that located it — so the search runs once and its answer is what
/// every later command of that operation runs.
#[derive(Debug)]
struct HostInstallation<'tooling> {
    installation: NixInstallation,
    /// Where every invocation runs: the project root, so an authored relative
    /// installable means the project's own path and never the engine's
    /// working directory.
    working_directory: PathBuf,
    environment: &'tooling NixEnvironment,
    ceiling: Duration,
    said_ceiling: usize,
}

impl LocatedNix for HostInstallation<'_> {
    fn origin(&self) -> &'static str {
        self.installation.origin().keyword()
    }

    fn invoke(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable> {
        let executable = self.installation.tool(invocation.tool());
        // No shell, no `PATH` lookup, no inherited standard input, and no
        // inherited environment: an absolute executable, an argument vector
        // this process built, and the variables it states on purpose.
        let mut command = Command::new(executable);
        command
            .args(invocation.arguments())
            // Never the engine's own working directory: a relative installable
            // is relative to the project root, as every authored project path
            // is. A held project's root is its anchor's descriptor path, which
            // resolves here because the change of directory happens in the
            // starting process, before `exec`.
            .current_dir(&self.working_directory)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            // And no standard error either. What Nix writes there is free
            // text this process would then have to carry somewhere, and the
            // only place a provider refusal goes is a retained result — so a
            // substituter URL an ordinary authentication failure echoes,
            // inline credential and all, would be durable history. Discarding
            // it at the transport is why no later code can leak it.
            .stderr(std::process::Stdio::null());
        self.environment.state(&mut command);
        // A process group of its own, so the ceiling's kill reaches everything
        // the tool started and can never reach the engine — asked for through
        // the crate that owns the boundary, which is what makes the group
        // nameable only while its leader is still uncollected.
        let mut child = start_leading_group(command).map_err(|error| {
            NixUnavailable::new(format!("{} would not run: {error}", executable.display()))
        })?;

        // Read while the tool runs rather than after it ends: a closure query
        // prints a line per member, and a large one would fill the pipe and
        // stop the tool at a write nothing was draining.
        let stream = child.take_stdout().expect("a piped standard output");
        // The reader is bounded one byte past what this transport accepts, so
        // a stream that reaches that length is known to have had more to say
        // rather than merely having filled the ceiling exactly. Raising the
        // flag is what ends the tool: the wait below is watching it.
        let bound = self.said_ceiling.saturating_add(1);
        let breached = Arc::new(AtomicBool::new(false));
        let raising = Arc::clone(&breached);
        // What the tool has said *so far*, shared rather than returned. The
        // reader appends to it as the bytes arrive, so the invocation can take
        // what was read at any moment rather than only at the read's end.
        let collected: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let collecting = Arc::clone(&collected);
        // The one thing that ends a read the stream itself will not end. It is
        // raised by whichever of the two waiting paths below decides this
        // invocation is over — the ceiling's kill, or the grace's — and the
        // reader answers it at its next poll rather than at the end of a read
        // nobody can promise will end.
        let give_up = Arc::new(AtomicBool::new(false));
        let giving_up = Arc::clone(&give_up);
        let reading = std::thread::spawn(move || {
            drain(stream, bound, &collecting, &raising, &giving_up);
        });

        let ended = self.wait(child, &breached, &reading, &give_up);
        // Joined, and the join is a bounded one.
        //
        // The join this restored was removed because it was not bounded, and
        // the reasoning for removing it was sound about the reader as it then
        // was: a descendant that calls `setsid` before the tool exits is in a
        // session and a group the kill never addressed, and it holds the
        // inherited write end for as long as it likes. `settle` returned at its
        // grace, and a reader blocked in a `read` on that pipe waited out the
        // escapee's whole life. Abandoning the thread bounded the *invocation*
        // and left the thread: one worker held for as long as somebody else's
        // process chose to live, and one more for every realization an
        // arbitrary expression could arrange, which is unbounded in the length
        // of an engine's life rather than in the length of one call.
        //
        // So the reader was bounded instead of abandoned. It reads through a
        // non-blocking descriptor and waits on `poll` for [`POLL_INTERVAL`] at
        // a time, so it is never inside a read that cannot return, and it
        // answers the give-up flag both waiting paths raise — the ceiling's
        // kill and the grace's — by dropping its descriptor and ending. The
        // join therefore returns within a poll of whichever of them happened,
        // and the thread is gone with it.
        //
        // What the invocation answers with is still what the reader had
        // appended by the time the wait ended, which in every ordinary case is
        // everything the tool said and in the escaped case is everything it
        // said up to the grace. The answer stays truthful because a partial
        // statement was already never believed. `crate::hermetic_store_resolution`
        // accepts an output list, a closure, and a provenance line only in an
        // exact shape, so a statement cut short at the grace is refused there —
        // and the status below is judged on the child's own exit either way.
        //
        // A reader that panicked is a thread that ended, which is all this
        // waits for; there is nothing in the join's answer to act on, because
        // what was collected is collected under a lock this side takes anyway.
        drop(reading.join());
        let said = collected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        // A breach outranks whatever the wait saw. The group was killed for
        // it, so the exit status is this transport's own doing rather than
        // anything the tool decided, and reporting it as a signal or an exit
        // code would attribute GIWRI's decision to the tool.
        let status = if breached.load(std::sync::atomic::Ordering::SeqCst) {
            NixStatus::Oversaid(self.said_ceiling)
        } else {
            match ended {
                None => NixStatus::Overdue(self.ceiling),
                Some(ended) if ended.success() => NixStatus::Succeeded,
                Some(ended) => ended
                    .code()
                    .map_or(NixStatus::Interrupted, NixStatus::Failed),
            }
        };
        Ok(NixAnswer::new(status, String::from_utf8_lossy(&said)))
    }
}

impl HostInstallation<'_> {
    /// Waits for `child` until it ends, either ceiling is reached, and says
    /// how it ended — or nothing at all, which is a ceiling having ended it.
    ///
    /// `breached` is raised by the reader thread when the tool has said more
    /// than this transport accepts. It is watched here rather than acted on
    /// there because ending the process group is the waiting thread's job in
    /// both cases, and because a tool this side has stopped reading would
    /// otherwise block on a full pipe until the wall-clock ceiling — an hour
    /// spent on a process already known to be unusable.
    ///
    /// The leader arrives by value rather than by mutable reference, because
    /// every path out of this loop collects it — and collecting consumes the
    /// leader, so that the group cannot be named from a process identifier the
    /// kernel is already free to reissue.
    ///
    /// `reading` is the thread draining the tool's standard output, and it is
    /// consulted here rather than joined here: the tool's exit ends neither the
    /// group nor the stream, so a child that has ended while the read has not
    /// is [`Self::settle`]'s case rather than an answer already. The join
    /// itself belongs to the caller, once this has decided the invocation is
    /// over.
    ///
    /// `give_up` is that decision, told to the reader. Every path out of this
    /// loop raises it, because every path out of it has already ended the
    /// invocation: a ceiling's kill leaves an escaped descendant holding the
    /// write end exactly as a clean exit can, and a reader still waiting on a
    /// stream nothing will close is the one thing that could make the caller's
    /// join unbounded.
    ///
    /// A wait that cannot be answered is read as "not yet", so a ceiling
    /// remains the one thing that always ends this loop.
    fn wait(
        &self,
        child: GroupLeader,
        breached: &AtomicBool,
        reading: &std::thread::JoinHandle<()>,
        give_up: &AtomicBool,
    ) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + self.ceiling;
        loop {
            if child.has_ended() {
                // The leader is a zombie and stays one until the collection
                // below. Everything between here and there — the grace, and the
                // group kill that may end it — therefore addresses a process
                // identifier the kernel cannot have handed to anybody else.
                Self::settle(&child.group(), reading, give_up);
                return child.reap().ok();
            }
            if breached.load(Ordering::SeqCst) || Instant::now() >= deadline {
                child.group().end();
                give_up.store(true, Ordering::SeqCst);
                // The direct child is reaped so the ceiling leaves no zombie;
                // the rest of its group is already unreachable from here.
                drop(child.reap());
                return None;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    /// Ends the group when the tool's stream outlives the tool.
    ///
    /// The child has ended, and if the read ended with it there is nothing to
    /// do: the group emptied itself, and this returns having signalled
    /// nothing, which is what an ordinary invocation does. What this is for is
    /// the other case — a descendant still holding the write end the tool
    /// passed it — where the caller's join would otherwise wait out that
    /// descendant's whole life with neither ceiling watching. So the flush is
    /// waited for, and then at [`COMPLETION_GRACE`] the group is ended, the
    /// write end closes with it, and the read reaches its end.
    ///
    /// The kill is this transport's decision rather than the tool's, so it
    /// changes nothing about how the invocation is reported: a breach still
    /// outranks, and a child that exited cleanly before its descendants were
    /// ended is still an invocation that exited cleanly. What was read is
    /// judged on its shape downstream either way.
    ///
    /// What this does *not* reach is a descendant that left the group before
    /// the tool ended — one that called `setsid` or `setpgid` and took the
    /// inherited write end with it. The kill is addressed to a group that
    /// process is no longer in, and no signal sent from here will reach it, so
    /// the stream stays open past the kill and the read would never reach an
    /// end of its own. That is why the grace ends with `give_up` raised as well
    /// as with the group signalled: [`drain`] answers the flag at its next
    /// poll, drops the descriptor, and ends, so the caller's join costs a poll
    /// rather than the escapee's lifetime.
    fn settle(
        group: &ProcessGroup<'_>,
        reading: &std::thread::JoinHandle<()>,
        give_up: &AtomicBool,
    ) {
        let grace = Instant::now() + COMPLETION_GRACE;
        while !reading.is_finished() {
            if Instant::now() >= grace {
                group.end();
                give_up.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // The budget belongs to the crate that owns the start now, and these two
    // witnesses are about that budget being honoured through this transport.
    use giwri_threshold::process::BUSY_GRACE;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    /// An installation directory holding three executables that behave like
    /// the three Nix tools enough to measure the transport: they print their
    /// arguments, and exit as told.
    fn installation(root: &Path, script: &str) -> PathBuf {
        let directory = root.join("bin");
        fs::create_dir_all(&directory).expect("a tool directory");
        for tool in [
            NIX_FILE_NAME,
            NIX_STORE_FILE_NAME,
            NIX_PREFETCH_URL_FILE_NAME,
        ] {
            let path = directory.join(tool);
            fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("a tool");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("an executable");
        }
        directory.join(NIX_FILE_NAME)
    }

    fn temporary() -> tempfile::TempDir {
        tempfile::tempdir().expect("a temporary directory")
    }

    /// The search never consults `PATH`, and a stated tool is never silently
    /// replaced by another one.
    #[test]
    fn the_search_states_where_it_looked_and_never_falls_through_a_stated_tool() {
        let root = temporary();
        let nix = installation(root.path(), "exit 0");

        let stated = NixSearch::new(Some(nix.clone()), Vec::new());
        let resolved = stated.resolve().expect("the stated tool is there");
        assert_eq!(resolved.origin(), NixOrigin::Stated);
        assert_eq!(resolved.tool(NixTool::Nix), nix);
        assert_eq!(
            resolved.tool(NixTool::NixStore),
            nix.with_file_name(NIX_STORE_FILE_NAME),
            "both tools come from one installation"
        );
        assert_eq!(
            resolved.tool(NixTool::NixPrefetchUrl),
            nix.with_file_name(NIX_PREFETCH_URL_FILE_NAME),
            "and so does the prefetch tool"
        );
        assert!(resolved.to_string().contains("stated"));

        assert_eq!(
            NixSearch::new(Some(PathBuf::from("nix")), Vec::new()).resolve(),
            Err(NixResolutionError::StatedRelative(PathBuf::from("nix")))
        );
        let absent = root.path().join("absent");
        assert_eq!(
            NixSearch::new(Some(absent.clone()), vec![(NixOrigin::Daemon, nix.clone())]).resolve(),
            Err(NixResolutionError::StatedAbsent(absent)),
            "a stated tool that is not there never falls through to an installed one"
        );
    }

    /// The installed layers are searched in order, and a half installation is
    /// refused rather than used.
    #[test]
    fn the_installed_layers_are_ordered_and_a_half_installation_is_refused() {
        let root = temporary();
        let complete = installation(root.path(), "exit 0");
        let lonely = root.path().join("lonely");
        fs::create_dir_all(&lonely).expect("a directory");
        let half = lonely.join(NIX_FILE_NAME);
        fs::write(&half, "#!/bin/sh\n").expect("a lone tool");

        let search = NixSearch::new(
            None,
            vec![
                (NixOrigin::Daemon, root.path().join("absent")),
                (NixOrigin::System, complete.clone()),
                (NixOrigin::User, complete.clone()),
            ],
        );
        assert_eq!(
            search.resolve().expect("the second layer answers").origin(),
            NixOrigin::System
        );

        assert_eq!(
            NixSearch::new(None, vec![(NixOrigin::User, half.clone())]).resolve(),
            Err(NixResolutionError::Incomplete(half))
        );

        // Every probed path is named, separated, so an operator sees the whole
        // search rather than only its first layer.
        let several = NixSearch::new(
            None,
            vec![
                (NixOrigin::Daemon, PathBuf::from("/first/nix")),
                (NixOrigin::User, PathBuf::from("/second/nix")),
            ],
        )
        .resolve()
        .expect_err("nothing is installed")
        .to_string();
        assert!(several.ends_with("/first/nix, /second/nix"), "{several}");

        let nothing = NixSearch::new(None, vec![(NixOrigin::Daemon, root.path().join("absent"))]);
        let refused = nothing.resolve().expect_err("nothing is installed");
        assert!(
            matches!(refused, NixResolutionError::NotInstalled(ref probed) if probed.len() == 1)
        );
        assert!(
            refused.to_string().contains("absent"),
            "a refusal names what it probed: {refused}"
        );

        // Every refusal explains itself in the same vocabulary.
        for error in [
            NixResolutionError::StatedRelative(PathBuf::from("nix")),
            NixResolutionError::StatedAbsent(PathBuf::from("/absent")),
            NixResolutionError::Incomplete(PathBuf::from("/absent/nix")),
        ] {
            assert_ne!(error.to_string(), "");
        }
        assert_eq!(NixOrigin::Daemon.to_string(), "daemon-profile");
        assert_eq!(NixOrigin::User.keyword(), "user-profile");
    }

    /// This process's own search reads the environment and the installed
    /// profiles, and nothing else. It is allowed to find nothing: the
    /// development host has no Nix, and that is a refusal rather than a panic.
    #[test]
    fn this_process_searches_the_environment_and_the_installed_profiles() {
        let search = NixSearch::of_this_process();
        drop(search.resolve());

        let candidates = installed_candidates(Some(PathBuf::from("/home/someone")));
        assert_eq!(
            candidates
                .iter()
                .map(|(origin, path)| (origin.keyword(), path.display().to_string()))
                .collect::<Vec<_>>(),
            vec![
                ("daemon-profile", DAEMON_PROFILE.to_owned()),
                ("system-profile", SYSTEM_PROFILE.to_owned()),
                (
                    "user-profile",
                    "/home/someone/.nix-profile/bin/nix".to_owned()
                ),
            ]
        );
        assert_eq!(
            installed_candidates(None).len(),
            2,
            "an account with no stated home has no user profile to probe"
        );
    }

    /// The transport runs a real process: the argument vector this module was
    /// given, the tool's own standard output, and its exit status — measured
    /// against real executables, because the development host this suite runs
    /// on has no Nix and a transport nothing exercises is a transport nothing
    /// checks.
    ///
    /// And what the tool wrote on its standard error is nowhere in the answer,
    /// which is the structural half of the containment law: a refused
    /// invocation whose diagnostic named a credential hands this process
    /// nothing to carry.
    #[test]
    fn the_transport_runs_the_stated_executable_and_reports_what_it_said() {
        let root = temporary();
        let nix = installation(
            root.path(),
            "echo \"$@\"\n[ \"$1\" = fail ] && { echo 'error: refused' >&2; exit 7; }\nexit 0",
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));
        let located = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there");

        assert_eq!(located.origin(), "stated");

        let answered = located
            .invoke(&NixInvocation::of(
                NixTool::Nix,
                &["config", "show", "system"],
            ))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(answered.stdout().trim(), "config show system");

        let refused = located
            .invoke(&NixInvocation::of(NixTool::NixStore, &["fail"]))
            .expect("the tool ran and refused");
        assert_eq!(refused.status(), NixStatus::Failed(7));
        assert_eq!(refused.stdout().trim(), "fail");
        assert!(
            !format!("{refused:?}").contains("error: refused"),
            "the transport holds no part of what the tool wrote on its standard error"
        );

        assert_eq!(
            NixInvocation::of(NixTool::Nix, &["build", "--"]).to_string(),
            "nix build --"
        );
        assert_eq!(NixTool::NixStore.file_name(), "nix-store");
        assert_eq!(NixTool::NixPrefetchUrl.file_name(), "nix-prefetch-url");
    }

    /// The prefetch tool is answered over the same transport as every other
    /// tool: its standard output is the answer, and its standard error is not
    /// part of the answer at all. The end-to-end credential law for the
    /// prefetch path is measured by
    /// `crate::hermetic_store_package_set_conformance`.
    #[test]
    fn the_prefetch_tool_is_answered_by_its_standard_output_alone() {
        let root = temporary();
        let nix = installation(
            root.path(),
            "echo 'error: https://operator:hunter2@mirror.example/archive refused' >&2
             echo 0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6",
        );
        let answered = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(
                NixTool::NixPrefetchUrl,
                &[
                    "--unpack",
                    "https://github.com/NixOS/nixpkgs/archive/x.tar.gz",
                ],
            ))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(
            answered.stdout().trim(),
            "0bbh1j40p71hp1z3n9857zy0hdf5m4q2xnlml139xc7kks5xrjp6"
        );
        assert!(!format!("{answered:?}").contains("hunter2"));
    }

    /// Every invocation runs in the directory its installation was located
    /// for, which is how a relative installable comes to mean the project's
    /// own `./runtime` rather than whatever directory the engine was started
    /// in.
    ///
    /// Measured with a held project's own spelling too: an anchored project
    /// root is the anchor's `/proc/self/fd/<n>`, which is safe as a working
    /// directory — unlike as an argument — because the change of directory
    /// happens in the starting process, before `exec`, where the descriptor
    /// is still this process's own.
    #[test]
    fn every_invocation_runs_in_the_directory_it_was_located_for() {
        let root = temporary();
        let project = temporary();
        let real = project.path().canonicalize().expect("a real project root");
        let nix = installation(root.path(), "pwd -P");
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));

        let answered = tooling
            .locate(project.path())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(answered.stdout().trim(), real.display().to_string());

        let held = fs::File::open(project.path()).expect("a held project root");
        let descriptor = PathBuf::from(format!(
            "/proc/self/fd/{}",
            std::os::fd::AsRawFd::as_raw_fd(&held)
        ));
        let answered = tooling
            .locate(&descriptor)
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::NixStore, &["--query"]))
            .expect("the tool ran");
        assert_eq!(answered.stdout().trim(), real.display().to_string());
    }

    /// *(guard)* A name only this process can resolve never reaches the tool.
    ///
    /// The out-link of a held project's realization was once composed beneath
    /// the anchor's `/proc/self/fd/<n>`, and `nix` resolved it against its own
    /// descriptor table. Whatever composes the next such name, the transport
    /// starts the tool through `giwri_threshold::process`, which refuses it
    /// before anything runs and names it — unavailability, never an answer the
    /// tool made up about a path it could not see.
    #[test]
    fn a_name_only_this_process_can_resolve_never_reaches_the_tool() {
        let root = temporary();
        let marker = root.path().join("ran");
        let nix = installation(root.path(), &format!("touch '{}'", marker.display()));
        let refused = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(
                NixTool::Nix,
                &["build", "--out-link", "/proc/self/fd/3/.giwri/runtime/held"],
            ))
            .expect_err("refused before the tool starts");
        assert!(
            refused
                .detail()
                .contains("would be handed /proc/self/fd/3/.giwri/runtime/held")
        );
        assert!(!marker.exists(), "the tool never ran");
    }

    /// The transport hands the tool an environment this process chose, not the
    /// one it happens to be running under: `NIX_CONFIG` alone would replace
    /// the substituters, the sandbox setting, and the experimental features
    /// that the frozen argument vector never mentions.
    #[test]
    fn the_transport_clears_the_environment_and_passes_only_what_it_states() {
        // What a POSIX shell defines for itself, which is not inheritance.
        const SYNTHESIZED: [&str; 5] = ["PWD", "OLDPWD", "SHLVL", "IFS", "_"];

        let root = temporary();
        let nix = installation(root.path(), "env\nexit 0");
        let inherited = |answer: &NixAnswer| -> BTreeSet<String> {
            answer
                .stdout()
                .lines()
                .filter_map(|line| line.split_once('='))
                .map(|(name, _)| name.to_owned())
                .filter(|name| !SYNTHESIZED.contains(&name.as_str()))
                .collect()
        };
        let ours: BTreeSet<String> = std::env::vars()
            .map(|(name, _)| name)
            .filter(|name| !SYNTHESIZED.contains(&name.as_str()))
            .collect();
        assert!(
            !ours.is_empty(),
            "this process must carry something for the scrub to be about"
        );
        assert!(
            ours.contains("PATH"),
            "a test process carries PATH, so the scrub below is measured against it"
        );

        let plain = HostNix::searching(NixSearch::new(Some(nix.clone()), Vec::new()));
        let scrubbed = plain
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(
            inherited(&scrubbed).intersection(&ours).collect::<Vec<_>>(),
            Vec::<&String>::new(),
            "nothing this process carries reaches the tool"
        );

        let passing = HostNix::searching(NixSearch::new(Some(nix), Vec::new())).passing(
            NixEnvironment::passing(vec![
                ("HOME".to_owned(), OsString::from("/stated/home")),
                (
                    "NIX_SSL_CERT_FILE".to_owned(),
                    OsString::from("/stated/ca-bundle.crt"),
                ),
            ]),
        );
        let stated = passing
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(
            inherited(&stated),
            ["HOME", "NIX_SSL_CERT_FILE"]
                .into_iter()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>(),
            "exactly the stated variables, and no others"
        );
        assert!(
            stated.stdout().contains("HOME=/stated/home"),
            "a passed variable arrives with the value it was passed"
        );
    }

    /// *(guard)* The hermetic allowlist is exactly two names, and a variable
    /// this process genuinely carries reaches neither a hermetic child nor a
    /// Waking's payload environment.
    ///
    /// Stated as the whole allowlist rather than as one variable's absence,
    /// because that is the assertion that catches a widening for *every*
    /// future variable rather than for one name someone remembered. The
    /// machine-local configuration file the CLI reads is one such variable
    /// (`GIWRI_CONFIG`), and nothing had to be added for it to stay out: a
    /// Waking's environment is composed from scratch, and this list is an
    /// allowlist.
    #[test]
    fn the_hermetic_allowlist_is_exactly_two_names_and_nothing_ambient_escapes() {
        assert_eq!(
            PASSED_VARIABLES,
            ["HOME", "NIX_SSL_CERT_FILE"],
            "widening this list widens what a hermetic realization can be steered by"
        );

        // A variable this test process genuinely carries, and which is not on
        // the list. `PATH` is the one every test process has.
        let ambient = "PATH";
        assert!(
            std::env::var_os(ambient).is_some(),
            "the guard is measured against something this process really has"
        );
        assert!(!PASSED_VARIABLES.contains(&ambient));
        assert!(
            !NixEnvironment::of_this_process().names().contains(&ambient),
            "nothing ambient reaches a hermetic child; the real-child measurement is \
             `the_transport_clears_the_environment_and_passes_only_what_it_states`"
        );

        // And a Waking's payload environment is composed from two explicit
        // maps, so no ambient variable can appear in it at all.
        let composed = crate::process_environment::EffectiveEnvironment::compose(
            &BTreeMap::from([("PROVIDER".to_owned(), "supplied".to_owned())]),
            &BTreeMap::from([("AUTHORED".to_owned(), "declared".to_owned())]),
        )
        .as_process_environment();
        assert_eq!(
            composed.keys().collect::<Vec<_>>(),
            vec!["AUTHORED", "PROVIDER"],
            "exactly the two explicit sources and nothing the host carries"
        );
        assert!(!composed.contains_key(ambient));
    }

    /// What this process passes on is the stated set and nothing it discovers.
    #[test]
    fn this_process_passes_on_only_the_variables_this_module_names() {
        let environment = NixEnvironment::of_this_process();
        for name in environment.names() {
            assert!(
                PASSED_VARIABLES.contains(&name),
                "{name} is not a variable this module states"
            );
        }
        assert!(
            NixEnvironment::passing(Vec::new()).names().is_empty(),
            "an environment passing nothing passes nothing"
        );
        assert!(
            !PASSED_VARIABLES.contains(&"PATH"),
            "the child runs with no PATH: V1's contract is the inputs Nix fetches in \
             process, and a stated PATH would be a second tool-resolution surface — see \
             this module's ambient-environment section"
        );
    }

    /// One located installation answers everything the operation that located
    /// it asks, and the search is not run again to answer any of it.
    ///
    /// Measured by making the search stop answering after the installation is
    /// located — the sibling `nix-store` is taken away, which is exactly what
    /// a profile changing mid-flight looks like to this module — and then
    /// asking the located installation for both tools anyway. A transport that
    /// re-resolved per call would refuse here, and the origin a result records
    /// would no longer be the origin of the Nix that answered it.
    #[test]
    fn a_located_installation_answers_the_whole_operation_that_located_it() {
        let root = temporary();
        let nix = installation(root.path(), "echo \"$@\"\nexit 0");
        let tooling = HostNix::searching(NixSearch::new(Some(nix.clone()), Vec::new()));

        let located = tooling
            .locate(&std::env::temp_dir())
            .expect("the installation is there");
        fs::remove_file(nix.with_file_name(NIX_STORE_FILE_NAME)).expect("the sibling tool");

        assert!(
            tooling.locate(&std::env::temp_dir()).is_err(),
            "a second search would now find only half an installation"
        );
        assert_eq!(located.origin(), "stated");
        assert_eq!(
            located
                .invoke(&NixInvocation::of(NixTool::Nix, &["--version"]))
                .expect("the located tool still answers")
                .stdout()
                .trim(),
            "--version"
        );
    }

    /// A tool that terminated on a signal is not a tool that refused, and the
    /// transport keeps them apart.
    #[test]
    fn a_signalled_tool_is_reported_as_interrupted_rather_than_as_a_refusal() {
        let root = temporary();
        let nix = installation(root.path(), "kill -TERM $$\nexit 0");
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));

        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Interrupted);
    }

    /// A tool that is still running at its ceiling is ended there, with
    /// everything it started, and is reported as overdue rather than as a
    /// refusal or a signal.
    ///
    /// The child forks a heartbeat away from itself before hanging, so what is
    /// measured is a real process group really being ended: a kill addressed
    /// to the tool alone would leave the fetcher a real `nix` shells out to
    /// running, holding the pipe this transport reads. And the answer keeps
    /// what the tool managed to print before the ceiling, because a partial
    /// statement is still evidence an operator may read.
    #[test]
    fn a_tool_still_running_at_its_ceiling_is_ended_with_everything_it_started() {
        let root = temporary();
        let beats = root.path().join("beats");
        let nix = installation(
            root.path(),
            &format!(
                "echo early\n( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) &\nsleep 300",
                beats = beats.display()
            ),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_millis(300));

        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran, and ran too long");
        assert_eq!(
            answered.status(),
            NixStatus::Overdue(Duration::from_millis(300)),
            "an ended-at-the-ceiling tool is neither a refusal nor a signal somebody sent"
        );
        assert_eq!(
            answered.stdout().trim(),
            "early",
            "what the tool said before the ceiling survives it"
        );

        let at_kill = fs::read(&beats).expect("the fork really ran").len();
        assert!(at_kill > 0, "the forked child must have been running");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fs::read(&beats).expect("the file outlives the group").len(),
            at_kill,
            "the whole process group stops dead at the ceiling and never resumes"
        );
    }

    /// A tool printing more than a pipe holds still ends, and everything it
    /// printed is read.
    ///
    /// This is the shape a real `nix-store --query --requisites` has on a
    /// large closure, and it is why the standard output is read while the tool
    /// runs rather than after it ends: a transport that drained afterwards
    /// would stop the tool at a full pipe and then end it as overdue, which
    /// would be a hang this transport invented.
    #[test]
    fn a_tool_that_outprints_a_pipe_buffer_still_ends_and_is_read_entire() {
        const LINES: usize = 20_000;

        let root = temporary();
        let nix = installation(
            root.path(),
            &format!(
                "i=0\nwhile [ $i -lt {LINES} ]; do echo /nix/store/member-$i; i=$((i+1)); done"
            ),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(60));

        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(
                NixTool::NixStore,
                &["--query", "--requisites", "/nix/store/aaa-env"],
            ))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(answered.stdout().lines().count(), LINES);
        assert!(answered.stdout().ends_with("/nix/store/member-19999\n"));
    }

    /// A tool that says more than the transport accepts is ended there and
    /// then, with everything it started, and is answered as oversaid rather
    /// than as a success holding a truncated statement.
    ///
    /// The wall-clock ceiling here is many times the measurement's own budget,
    /// so what the assertions prove is that the *byte* ceiling ended this
    /// invocation: an invocation that had to wait out the clock would not
    /// return in time to make them. The child forks a heartbeat before hanging
    /// for the same reason the overdue specimen does — a kill addressed to the
    /// tool alone would leave a real `nix`'s fetcher running.
    #[test]
    fn a_tool_that_says_more_than_the_transport_accepts_is_ended_and_refused() {
        const SAYS: usize = 8_192;
        const ACCEPTS: usize = 4_096;

        let root = temporary();
        let beats = root.path().join("beats");
        let nix = installation(
            root.path(),
            // The fork is started and waited for *before* the tool says too
            // much. It used to come after, and the specimen then depended on
            // the breach taking longer to notice than the shell took to reach
            // its next line — which stopped being true when the poll interval
            // was reconciled downwards. The property under test is that the
            // group is ended, so the fork being alive first is a precondition
            // of the specimen rather than a thing to hope for.
            &format!(
                "( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) &\n\
                 while [ ! -s {beats} ] ; do sleep 0.01 ; done\n\
                 head -c {SAYS} /dev/zero | tr '\\0' x\nsleep 300",
                beats = beats.display()
            ),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(120))
            .accepting(ACCEPTS);

        let began = Instant::now();
        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(
                NixTool::NixStore,
                &["--query", "--requisites", "/nix/store/aaa-env"],
            ))
            .expect("the tool ran, and said too much");
        let took = began.elapsed();

        assert_eq!(
            answered.status(),
            NixStatus::Oversaid(ACCEPTS),
            "a tool that outsays the transport is refused in its own vocabulary, and the refusal \
             carries the ceiling it exceeded"
        );
        assert!(
            took < Duration::from_secs(30),
            "the breach ends the invocation at once rather than leaving it to the wall-clock \
             ceiling: {took:?}"
        );

        let at_kill = fs::read(&beats).expect("the fork really ran").len();
        assert!(at_kill > 0, "the forked child must have been running");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fs::read(&beats).expect("the file outlives the group").len(),
            at_kill,
            "the whole process group stops dead at the byte ceiling too"
        );
    }

    /// Holding a tool open for writing makes its exec fail with `ETXTBSY`,
    /// which is what a write descriptor another thread holds across this
    /// process's fork looks like from the child. The hold here is real rather
    /// than a fork accident so the test is not itself a race: released a
    /// moment later, the launch is retried and the invocation is ordinary.
    #[test]
    fn a_tool_briefly_busy_at_launch_is_retried_rather_than_refused() {
        let root = temporary();
        let nix = installation(root.path(), "echo ran\nexit 0");
        let held = fs::OpenOptions::new()
            .append(true)
            .open(&nix)
            .expect("the tool is writable");
        let releasing = std::thread::spawn(move || {
            std::thread::sleep(BUSY_GRACE / 4);
            drop(held);
        });
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));

        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("a tool busy for a moment still runs");
        releasing.join().expect("the hold was released");

        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(answered.stdout().trim(), "ran");
    }

    /// A tool that stays busy past the grace is one this transport cannot run,
    /// and the refusal says so in the launch's own words rather than waiting
    /// on it indefinitely.
    #[test]
    fn a_tool_busy_past_the_grace_is_refused_as_unable_to_run() {
        let root = temporary();
        let nix = installation(root.path(), "echo ran\nexit 0");
        let _held = fs::OpenOptions::new()
            .append(true)
            .open(&nix)
            .expect("the tool is writable");
        let tooling = HostNix::searching(NixSearch::new(Some(nix.clone()), Vec::new()));

        let began = Instant::now();
        let refused = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect_err("a tool held busy cannot run");
        let took = began.elapsed();

        assert!(took >= BUSY_GRACE, "the grace was waited out: {took:?}");
        assert!(took < BUSY_GRACE * 4, "and not much longer: {took:?}");
        let message = refused.detail();
        assert!(
            message.contains(&format!("{} would not run", nix.display())),
            "{message}"
        );
        assert!(message.contains("Text file busy"), "{message}");
    }

    /// A tool that ends while something it started still holds the standard
    /// output open does not hold the transport open with it.
    ///
    /// A direct child's exit is not the end of its stream: the invocation runs
    /// in a process group of its own, and anything the tool forked inherited
    /// the write end of the pipe this side reads. Waiting on the child alone
    /// would hand the length of the read to a descendant's lifetime, past both
    /// ceilings — the wall-clock one stops watching at the child's exit, and
    /// the byte one never fires on a stream that has stopped arriving. So the
    /// group is ended once the grace has passed, and the answer is still the
    /// child's own: a group this transport ended after a clean exit is GIWRI's
    /// doing and is never attributed to the tool.
    #[test]
    fn a_descendant_that_outlives_the_tool_never_holds_the_transport_open() {
        let root = temporary();
        let beats = root.path().join("beats");
        let nix = installation(
            root.path(),
            &format!(
                "echo early\n( while : ; do printf x >> {beats} ; sleep 0.02 ; done ) &\nexit 0",
                beats = beats.display()
            ),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(600));

        let began = Instant::now();
        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        let took = began.elapsed();

        assert_eq!(
            answered.status(),
            NixStatus::Succeeded,
            "the tool exited cleanly, and a group this transport ended afterwards is its own \
             doing rather than a failure the tool decided"
        );
        assert_eq!(
            answered.stdout().trim(),
            "early",
            "what the tool said before it ended is read"
        );
        assert!(
            took < COMPLETION_GRACE * 4,
            "a descendant holding the stream open bounds the wait at the grace rather than at \
             the wall-clock ceiling: {took:?}"
        );

        let at_kill = fs::read(&beats).expect("the fork really ran").len();
        assert!(at_kill > 0, "the forked child must have been running");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fs::read(&beats).expect("the file outlives the group").len(),
            at_kill,
            "the group ends with the stream rather than merely with the tool"
        );
    }

    /// A descendant that leaves the process group entirely still cannot hold
    /// the invocation open.
    ///
    /// This is the case the group kill cannot reach. The tool forks two things
    /// and exits: one that stays in the group, and one that calls `setsid` and
    /// is therefore in a session and a process group of its own. Both inherited
    /// the write end of the pipe this side reads, so the stream stays open
    /// after the group is ended and the read has no end of its own to reach.
    ///
    /// So the four things worth pinning are pinned separately: the invocation
    /// comes back inside the grace and with the tool's own status, the reader
    /// came back with it, the group minus the escapee really is dead, and the
    /// escapee really is beyond reach. The reader's end is asserted through the
    /// invocation's own return, which joins it: the return *is* the join, so an
    /// invocation that answered inside the grace is an invocation that had no
    /// thread left waiting on the escapee. The escapee is given a life of its
    /// own that ends well after the grace and well before any patience a suite
    /// has, because a specimen about a process that cannot be killed must not
    /// leave one behind — and neither this test nor the transport waits on it,
    /// which is the very property under test.
    #[test]
    fn a_descendant_that_leaves_the_group_cannot_hold_the_invocation_open() {
        let root = temporary();
        let escaped = root.path().join("escaped-beats");
        let grouped = root.path().join("grouped-beats");
        let nix = installation(
            root.path(),
            &format!(
                "echo early
                 setsid sh -c 'i=0; while [ $i -lt 1500 ]; do printf x >> {escaped}; sleep 0.02; i=$((i+1)); done' &
                 ( while : ; do printf y >> {grouped} ; sleep 0.02 ; done ) &
                 exit 0",
                escaped = escaped.display(),
                grouped = grouped.display()
            ),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(600));

        let began = Instant::now();
        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        let took = began.elapsed();

        assert!(
            took < COMPLETION_GRACE + Duration::from_secs(1),
            "the invocation — the reader's join among it — is bounded by the grace and one poll \
             past it, not by the escapee's lifetime: {took:?}"
        );
        assert_eq!(
            answered.status(),
            NixStatus::Succeeded,
            "the answer is the tool's own exit, not this transport's decision about its children"
        );
        assert_eq!(
            answered.stdout().trim(),
            "early",
            "and what the tool said before it ended was read"
        );

        // The group really did end: the sibling that stayed in it stops.
        let grouped_at_kill = fs::read(&grouped).expect("the grouped fork ran").len();
        assert!(
            grouped_at_kill > 0,
            "the grouped fork must have been running"
        );
        // The escapee really did escape: it is still writing.
        let escaped_at_kill = fs::read(&escaped).expect("the escaped fork ran").len();
        assert!(
            escaped_at_kill > 0,
            "the escaped fork must have been running"
        );

        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            fs::read(&grouped)
                .expect("the file outlives the group")
                .len(),
            grouped_at_kill,
            "the sibling inside the group was ended with it"
        );
        assert!(
            fs::read(&escaped)
                .expect("the file outlives the group")
                .len()
                > escaped_at_kill,
            "and the one that left the group was not, which is exactly why the invocation must \
             not have been waiting on it"
        );
    }

    /// A tool that says exactly what the transport accepts is not a breach,
    /// and neither is an ordinary short statement.
    ///
    /// The ceiling is a limit on what may be held, not a limit one byte below
    /// it, and the boundary is where an off-by-one would live.
    #[test]
    fn a_statement_at_the_ceiling_and_a_short_one_are_both_answered_entire() {
        const ACCEPTS: usize = 4_096;

        let root = temporary();
        let nix = installation(
            root.path(),
            &format!("head -c {ACCEPTS} /dev/zero | tr '\\0' x"),
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(60))
            .accepting(ACCEPTS);
        let answered = tooling
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(
            answered.stdout().len(),
            ACCEPTS,
            "a statement of exactly the accepted size arrives whole"
        );

        let brief = temporary();
        let nix = installation(brief.path(), "echo /nix/store/aaa-env");
        let answered = HostNix::searching(NixSearch::new(Some(nix), Vec::new()))
            .waiting(Duration::from_secs(60))
            .accepting(ACCEPTS)
            .locate(&std::env::temp_dir())
            .expect("the tool is there")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(answered.stdout().trim(), "/nix/store/aaa-env");
    }

    /// A located executable that will not start, and a host with no
    /// installation at all, are both unavailability rather than an answer.
    #[test]
    fn tooling_that_cannot_run_is_unavailable_rather_than_an_answer() {
        let root = temporary();
        let directory = root.path().join("bin");
        fs::create_dir_all(&directory).expect("a tool directory");
        for tool in [NIX_FILE_NAME, NIX_STORE_FILE_NAME] {
            fs::write(directory.join(tool), "not an executable").expect("a file");
        }
        let tooling = HostNix::searching(NixSearch::new(
            Some(directory.join(NIX_FILE_NAME)),
            Vec::new(),
        ));
        let unavailable = tooling
            .locate(&std::env::temp_dir())
            .expect("the file is there, executable or not")
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect_err("the file is not executable");
        assert!(
            unavailable.detail().contains("would not run"),
            "an executable that will not start is unavailability, and says so"
        );

        let nowhere = HostNix::searching(NixSearch::new(
            None,
            vec![(NixOrigin::Daemon, root.path().join("absent"))],
        ));
        let unlocatable = nowhere
            .locate(&std::env::temp_dir())
            .err()
            .expect("nothing is installed");
        assert!(unlocatable.detail().contains("probed"));
        assert!(
            unlocatable.detail().contains("no Nix installation"),
            "an operation that located nothing is told so once, in one vocabulary: \
             {unlocatable:?}"
        );
        assert!(format!("{nowhere:?}").contains("HostNix"));
        assert!(format!("{:?}", NixAnswer::new(NixStatus::Succeeded, "")).contains("NixAnswer"));
    }
}
