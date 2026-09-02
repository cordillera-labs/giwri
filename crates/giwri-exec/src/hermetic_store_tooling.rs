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
//! # One seam, and it is the process boundary
//!
//! [`NixTooling`] is the whole interface the realization path has to Nix:
//! run one invocation, and say what the tool said. [`HostNix`] implements it
//! by spawning the resolved executable. The argument vector is built by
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

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The environment variable that states where this host's `nix` is.
pub(crate) const NIX_PATH_VARIABLE: &str = "GIWRI_NIX";

/// The realization tool's file name.
const NIX_FILE_NAME: &str = "nix";

/// The store-query tool's file name.
const NIX_STORE_FILE_NAME: &str = "nix-store";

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
    origin: NixOrigin,
}

impl NixInstallation {
    /// The executable one [`NixTool`] names.
    pub(crate) fn tool(&self, tool: NixTool) -> &Path {
        match tool {
            NixTool::Nix => &self.nix,
            NixTool::NixStore => &self.nix_store,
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
    Ok(NixInstallation {
        nix: nix.to_path_buf(),
        nix_store,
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
}

impl NixTool {
    /// The tool's file name, which is also how an invocation reads in a
    /// refusal.
    pub(crate) const fn file_name(self) -> &'static str {
        match self {
            Self::Nix => NIX_FILE_NAME,
            Self::NixStore => NIX_STORE_FILE_NAME,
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
    /// The tool exited non-zero, and said why on its standard error.
    Failed(i32),
    /// The tool was terminated by a signal. It did not decide anything, so
    /// what it had done so far is unfinished rather than refused.
    Interrupted,
}

/// What one invocation said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NixAnswer {
    status: NixStatus,
    stdout: String,
    stderr: String,
}

impl NixAnswer {
    /// The answer `status`, with `stdout` and `stderr` as the tool wrote them.
    pub(crate) fn new(
        status: NixStatus,
        stdout: impl Into<String>,
        stderr: impl Into<String>,
    ) -> Self {
        Self {
            status,
            stdout: stdout.into(),
            stderr: stderr.into(),
        }
    }

    pub(crate) const fn status(&self) -> NixStatus {
        self.status
    }

    pub(crate) fn stdout(&self) -> &str {
        &self.stdout
    }

    /// The last thing the tool said, which is where Nix puts the error it
    /// stopped on. Progress and warnings precede it and are not a diagnosis.
    pub(crate) fn last_said(&self) -> &str {
        self.stderr
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .unwrap_or("(the tool said nothing)")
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
pub(crate) trait NixTooling: fmt::Debug + Send + Sync {
    /// How this build located the tooling it invokes, as the keyword a durable
    /// result records — or why it located none.
    fn origin(&self) -> Result<&'static str, NixUnavailable>;

    /// Runs `invocation` and reports what the tool said.
    fn invoke(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable>;
}

/// The tooling installed on this host.
#[derive(Debug)]
pub(crate) struct HostNix {
    search: NixSearch,
}

impl HostNix {
    /// The tooling this process's own search finds.
    pub(crate) fn of_this_process() -> Self {
        Self {
            search: NixSearch::of_this_process(),
        }
    }

    /// The tooling `search` finds, which is how a test aims the real process
    /// transport at real executables without touching this process's
    /// environment.
    #[cfg(test)]
    pub(crate) const fn searching(search: NixSearch) -> Self {
        Self { search }
    }

    fn installation(&self) -> Result<NixInstallation, NixUnavailable> {
        self.search.resolve().map_err(NixUnavailable::new)
    }
}

impl NixTooling for HostNix {
    fn origin(&self) -> Result<&'static str, NixUnavailable> {
        Ok(self.installation()?.origin().keyword())
    }

    fn invoke(&self, invocation: &NixInvocation) -> Result<NixAnswer, NixUnavailable> {
        let installation = self.installation()?;
        let executable = installation.tool(invocation.tool());
        // No shell, no `PATH` lookup, no inherited standard input: an
        // absolute executable and an argument vector this process built.
        let produced = Command::new(executable)
            .args(invocation.arguments())
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| {
                NixUnavailable::new(format!("{} would not run: {error}", executable.display()))
            })?;
        let status = if produced.status.success() {
            NixStatus::Succeeded
        } else {
            produced
                .status
                .code()
                .map_or(NixStatus::Interrupted, NixStatus::Failed)
        };
        Ok(NixAnswer::new(
            status,
            String::from_utf8_lossy(&produced.stdout),
            String::from_utf8_lossy(&produced.stderr),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    /// An installation directory holding two executables that behave like the
    /// two Nix tools enough to measure the transport: they print their
    /// arguments, and exit as told.
    fn installation(root: &Path, script: &str) -> PathBuf {
        let directory = root.join("bin");
        fs::create_dir_all(&directory).expect("a tool directory");
        for tool in [NIX_FILE_NAME, NIX_STORE_FILE_NAME] {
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
            assert!(!error.to_string().is_empty());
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
    /// given, the tool's own standard output and error, and its exit status —
    /// measured against real executables, because the development host this
    /// suite runs on has no Nix and a transport nothing exercises is a
    /// transport nothing checks.
    #[test]
    fn the_transport_runs_the_stated_executable_and_reports_what_it_said() {
        let root = temporary();
        let nix = installation(
            root.path(),
            "echo \"$@\"\n[ \"$1\" = fail ] && { echo 'error: refused' >&2; exit 7; }\nexit 0",
        );
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));

        assert_eq!(tooling.origin().expect("the tool is there"), "stated");

        let answered = tooling
            .invoke(&NixInvocation::of(
                NixTool::Nix,
                &["config", "show", "system"],
            ))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Succeeded);
        assert_eq!(answered.stdout().trim(), "config show system");
        assert_eq!(answered.last_said(), "(the tool said nothing)");

        let refused = tooling
            .invoke(&NixInvocation::of(NixTool::NixStore, &["fail"]))
            .expect("the tool ran and refused");
        assert_eq!(refused.status(), NixStatus::Failed(7));
        assert_eq!(refused.last_said(), "error: refused");

        assert_eq!(
            NixInvocation::of(NixTool::Nix, &["build", "--"]).to_string(),
            "nix build --"
        );
        assert_eq!(NixTool::NixStore.file_name(), "nix-store");
    }

    /// A tool that terminated on a signal is not a tool that refused, and the
    /// transport keeps them apart.
    #[test]
    fn a_signalled_tool_is_reported_as_interrupted_rather_than_as_a_refusal() {
        let root = temporary();
        let nix = installation(root.path(), "kill -TERM $$\nexit 0");
        let tooling = HostNix::searching(NixSearch::new(Some(nix), Vec::new()));

        let answered = tooling
            .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
            .expect("the tool ran");
        assert_eq!(answered.status(), NixStatus::Interrupted);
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
        assert!(
            nowhere
                .origin()
                .expect_err("nothing is installed")
                .detail()
                .contains("probed")
        );
        assert!(
            nowhere
                .invoke(&NixInvocation::of(NixTool::Nix, &["build"]))
                .expect_err("nothing is installed")
                .detail()
                .contains("no Nix installation")
        );
        assert!(format!("{nowhere:?}").contains("HostNix"));
        assert!(
            format!("{:?}", NixAnswer::new(NixStatus::Succeeded, "", "")).contains("NixAnswer")
        );
    }
}
