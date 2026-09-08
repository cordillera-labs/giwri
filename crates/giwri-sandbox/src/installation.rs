//! Where this host's stage-1 helper is installed, and how that is decided.
//!
//! # Why the path is resolved rather than compiled in
//!
//! `AppArmor` attaches profiles by executable path. That single fact — measured
//! in the S11 spike, where the stock `bwrap` profile turned out to be a policy
//! exemption granted to one path rather than a kernel difference — makes the
//! helper's location a deployment contract rather than an implementation
//! detail. A helper reached out of a build directory or `~/.cargo/bin` cannot
//! be confined, so the packaged location is fixed and non-user-writable, and
//! the profile in `packaging/apparmor/giwri-sandbox-helper` names exactly it.
//!
//! But a fixed location alone is not enough to develop against: a contributor
//! running `cargo run` has no `/usr/lib/giwri`, and a packager staging into a
//! `DESTDIR` has one that is not the installed one. So there are three layers,
//! tried in this order:
//!
//! 1. **The override**, `GIWRI_SANDBOX_HELPER`. An operator who sets it has
//!    said where the helper is, and being wrong about that is a configuration
//!    fault to report rather than a reason to quietly run some other binary.
//!    A relative value, or an absolute one naming no file, is therefore a typed
//!    error — never a fall-through to layer 2.
//! 2. **The packaged path**, [`PACKAGED_HELPER_PATH`]. What the Debian package
//!    installs and what the `AppArmor` profile is attached to. This is the only
//!    layer that can be confined.
//! 3. **The development layout**: the helper sitting beside the running binary,
//!    which is where `cargo build` leaves it. Cargo puts test and example
//!    binaries one level deeper, in `deps/`, so that directory's parent is a
//!    candidate too.
//!
//! # Falling through is a decision, not a default
//!
//! Only layers 2 and 3 fall through, and only on absence. This asymmetry is the
//! module's whole point. Absence of a packaged installation is the ordinary
//! state of a development machine and says nothing is wrong; a stated override
//! that does not resolve is somebody's mistake, and silently sandboxing Wakings
//! with a different binary than the operator named would make the sandbox's
//! provenance a guess.
//!
//! # Confinement is not claimed
//!
//! Resolving to [`HelperOrigin::Packaged`] means the helper is where a profile
//! could attach, not that one is loaded. Nothing here reads
//! `/sys/kernel/security/apparmor`, because whether the host actually confines
//! the helper is answered by [`crate::probe`] launching one, on the same
//! principle that keeps the availability probe away from sysctls.
//!
//! # A packaged helper can shadow a fresher build
//!
//! A contributor who rebuilds the helper while a packaged one is also
//! installed still gets the packaged binary: layer 2 is checked before layer
//! 3, unconditionally. That is the correct choice — only the packaged path
//! can be confined — but it is a trap for whoever forgot the package was
//! installed at all. When resolution chooses the packaged helper *and* a
//! build-layout helper also exists, [`InstalledHelper::shadowed`] carries a
//! [`ShadowedHelper`] naming both paths, so a caller can say so. Resolving to
//! the override or to the development layout never shadows anything: an
//! explicit override is an explicit choice, and there is nothing behind the
//! development layout to shadow.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

/// The environment variable that states where the helper is installed.
pub const HELPER_PATH_VARIABLE: &str = "GIWRI_SANDBOX_HELPER";

/// Where the Debian package installs the helper, and the path the `AppArmor`
/// profile is attached to.
pub const PACKAGED_HELPER_PATH: &str = "/usr/lib/giwri/giwri-sandbox-helper";

/// The helper's file name, which is the same in every layout.
pub const HELPER_FILE_NAME: &str = "giwri-sandbox-helper";

/// The directory Cargo puts test, benchmark, and example binaries in, one level
/// below where it puts the workspace's own.
const CARGO_DEPENDENCY_DIRECTORY: &str = "deps";

/// Which layer of the search a helper was found in.
///
/// Recorded and reported rather than discarded: "the sandbox is unavailable" is
/// a very different report depending on whether the binary that failed was the
/// packaged one a profile could confine or a build-directory one it could not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HelperOrigin {
    /// Stated by [`HELPER_PATH_VARIABLE`].
    Override,
    /// The packaged installation at [`PACKAGED_HELPER_PATH`].
    Packaged,
    /// Beside the running binary, where a build leaves it.
    Development,
}

impl HelperOrigin {
    /// Every origin, in the order they are searched.
    pub const ALL: [Self; 3] = [Self::Override, Self::Packaged, Self::Development];

    /// The stable spelling of this origin.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Packaged => "packaged",
            Self::Development => "development",
        }
    }

    /// Whether an `AppArmor` profile can attach to a helper found this way.
    ///
    /// Only the packaged path can be confined, because a profile names one
    /// fixed path and the other two layers are by construction not it.
    #[must_use]
    pub const fn is_confinable(self) -> bool {
        matches!(self, Self::Packaged)
    }
}

impl fmt::Display for HelperOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.keyword())
    }
}

/// A development-layout helper that exists but was not chosen, because the
/// packaged helper was preferred over it.
///
/// Carried as data on [`InstalledHelper`] rather than printed from here: this
/// crate resolves paths, it does not decide how a caller reports them. A
/// contributor who rebuilds the helper and runs the engine from the build
/// tree still gets the stale packaged binary — this is the fact that lets a
/// caller say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowedHelper {
    packaged: PathBuf,
    development: PathBuf,
}

impl ShadowedHelper {
    /// `packaged` was chosen; `development` is the build-layout helper it
    /// shadowed.
    #[must_use]
    pub fn new(packaged: impl Into<PathBuf>, development: impl Into<PathBuf>) -> Self {
        Self {
            packaged: packaged.into(),
            development: development.into(),
        }
    }

    /// The packaged helper that was chosen.
    #[must_use]
    pub fn packaged(&self) -> &Path {
        &self.packaged
    }

    /// The build-layout helper that was shadowed.
    #[must_use]
    pub fn development(&self) -> &Path {
        &self.development
    }
}

impl fmt::Display for ShadowedHelper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} shadows {}",
            self.packaged.display(),
            self.development.display()
        )
    }
}

/// A helper that was found, and where the search found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledHelper {
    path: PathBuf,
    origin: HelperOrigin,
    shadowed: Option<ShadowedHelper>,
}

impl InstalledHelper {
    /// The helper at `path`, found in `origin`'s layer, shadowing nothing.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, origin: HelperOrigin) -> Self {
        Self {
            path: path.into(),
            origin,
            shadowed: None,
        }
    }

    /// The same helper, additionally carrying the build-layout helper it
    /// shadowed, if any.
    #[must_use]
    pub fn with_shadowed(mut self, shadowed: Option<ShadowedHelper>) -> Self {
        self.shadowed = shadowed;
        self
    }

    /// Where the helper is.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Which layer found it.
    #[must_use]
    pub const fn origin(&self) -> HelperOrigin {
        self.origin
    }

    /// The development-layout helper this resolution shadowed, if the
    /// packaged helper was chosen while one also existed.
    #[must_use]
    pub const fn shadowed(&self) -> Option<&ShadowedHelper> {
        self.shadowed.as_ref()
    }
}

impl InstalledHelper {
    /// Whether the host will confine this helper, established from the file
    /// itself rather than from which layer named it.
    ///
    /// A helper the kernel will confine is a regular, non-symlink file owned by
    /// root and not writable by group or other: an unprivileged user can
    /// neither replace it between the availability probe and a later launch nor
    /// point a symlink somewhere else. `is_confinable` reports what the
    /// *origin* allows a profile to name; this reports what the file on disk
    /// actually is.
    #[cfg(unix)]
    #[must_use]
    pub fn trust(&self) -> HelperTrust {
        use std::os::unix::fs::MetadataExt as _;
        let metadata = match std::fs::symlink_metadata(&self.path) {
            Ok(metadata) => metadata,
            Err(error) => {
                return HelperTrust::Untrusted(format!(
                    "{} could not be inspected: {error}",
                    self.path.display()
                ));
            }
        };
        evaluate_trust(
            &self.path,
            metadata.file_type().is_symlink(),
            metadata.is_file(),
            metadata.uid(),
            metadata.mode(),
        )
    }

    /// On a non-unix host the helper cannot run at all, so it is never one the
    /// host will confine.
    #[cfg(not(unix))]
    #[must_use]
    pub fn trust(&self) -> HelperTrust {
        HelperTrust::Untrusted("the sandbox helper is confined only on a unix host".to_owned())
    }
}

/// Whether a helper file is one the host will confine, decided from its
/// inspected attributes alone so the policy is unit-testable without a
/// root-owned file the test user cannot create.
#[must_use]
fn evaluate_trust(
    path: &Path,
    is_symlink: bool,
    is_file: bool,
    uid: u32,
    mode: u32,
) -> HelperTrust {
    if is_symlink {
        return HelperTrust::Untrusted(format!(
            "{} is a symlink, so what it resolves to could change between probe and launch",
            path.display()
        ));
    }
    if !is_file {
        return HelperTrust::Untrusted(format!("{} is not a regular file", path.display()));
    }
    if uid != 0 {
        return HelperTrust::Untrusted(format!(
            "{} is owned by uid {uid}, not root, so an unprivileged user could replace it",
            path.display()
        ));
    }
    if mode & 0o022 != 0 {
        return HelperTrust::Untrusted(format!(
            "{} is writable by group or other (mode {:04o})",
            path.display(),
            mode & 0o7777
        ));
    }
    HelperTrust::Trusted
}

/// Whether the host will confine a resolved helper.
///
/// `is_confinable` is a property of the origin — only the packaged path can
/// carry a profile. This is a property of the file: a profile is worthless if
/// an unprivileged user can swap the bytes it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperTrust {
    /// A regular, root-owned, non-symlink file not writable by group or other.
    Trusted,
    /// The stated reason the file is not one the host will confine.
    Untrusted(String),
}

impl HelperTrust {
    /// Whether the host will confine the helper.
    #[must_use]
    pub const fn is_trusted(&self) -> bool {
        matches!(self, Self::Trusted)
    }

    /// The reason it will not, when it will not.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Trusted => None,
            Self::Untrusted(reason) => Some(reason),
        }
    }
}

impl fmt::Display for InstalledHelper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.path.display(), self.origin)
    }
}

/// Why no helper could be named.
///
/// Every variant carries the paths involved, because an installation fault an
/// operator cannot see the paths of is one they have to guess at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperResolutionError {
    /// [`HELPER_PATH_VARIABLE`] was set to a relative path.
    ///
    /// Refused rather than resolved against the working directory: the helper
    /// is spawned by a long-running engine whose working directory is not the
    /// one the operator set the variable in.
    OverrideRelative(PathBuf),
    /// [`HELPER_PATH_VARIABLE`] named an absolute path that is not a file.
    OverrideAbsent(PathBuf),
    /// Nothing was found in any searched layer.
    NotInstalled(Vec<PathBuf>),
}

impl HelperResolutionError {
    /// Every path this search actually looked at.
    #[must_use]
    pub fn probed(&self) -> Vec<&Path> {
        match self {
            Self::OverrideRelative(path) | Self::OverrideAbsent(path) => vec![path.as_path()],
            Self::NotInstalled(paths) => paths.iter().map(PathBuf::as_path).collect(),
        }
    }

    /// What an operator can do about it.
    #[must_use]
    pub const fn guidance(&self) -> &'static str {
        match self {
            Self::OverrideRelative(_) => {
                "set GIWRI_SANDBOX_HELPER to an absolute path, or unset it to search the \
                 packaged and development locations"
            }
            Self::OverrideAbsent(_) => {
                "GIWRI_SANDBOX_HELPER names a path that is not a file; correct it or unset it. \
                 A stated helper is never silently replaced by another one"
            }
            Self::NotInstalled(_) => {
                "install the giwri package, which puts the helper at a fixed, non-user-writable \
                 path an AppArmor profile can attach to, or build the workspace so the helper \
                 sits beside the binary that spawns it"
            }
        }
    }
}

impl fmt::Display for HelperResolutionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OverrideRelative(path) => write!(
                f,
                "{HELPER_PATH_VARIABLE} is set to the relative path {}",
                path.display()
            ),
            Self::OverrideAbsent(path) => write!(
                f,
                "{HELPER_PATH_VARIABLE} names {}, which is not a file",
                path.display()
            ),
            Self::NotInstalled(paths) => {
                f.write_str("no sandbox helper is installed; probed ")?;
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

impl std::error::Error for HelperResolutionError {}

/// The three layers to search, in order.
///
/// Constructed from the host by [`HelperSearch::of_this_process`] and by hand
/// everywhere else, which is what lets the ordering be tested against real
/// directories without any test mutating the process environment. That is not
/// merely convenient: `std::env::set_var` is `unsafe` in the 2024 edition, and
/// this workspace forbids `unsafe` outright, so an environment-reading search
/// that could only be tested by setting the environment could not be tested at
/// all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperSearch {
    overridden: Option<PathBuf>,
    packaged: PathBuf,
    development: Vec<PathBuf>,
}

impl HelperSearch {
    /// The search with `overridden` stated, `packaged` installed, and
    /// `development` as the build-layout candidates in order.
    #[must_use]
    pub fn new(
        overridden: Option<PathBuf>,
        packaged: impl Into<PathBuf>,
        development: Vec<PathBuf>,
    ) -> Self {
        Self {
            overridden,
            packaged: packaged.into(),
            development,
        }
    }

    /// The search this process is subject to: its environment, the packaged
    /// path, and the layout its own executable sits in.
    #[must_use]
    pub fn of_this_process() -> Self {
        Self::new(
            stated_override(std::env::var_os(HELPER_PATH_VARIABLE)),
            PACKAGED_HELPER_PATH,
            development_candidates(std::env::current_exe().ok().as_deref()),
        )
    }

    /// Names the helper this host should use.
    ///
    /// The host Nix-tooling search in
    /// `crates/giwri-engine/src/hermetic_store_tooling.rs` spells this same
    /// override-then-ordered-probe shape, and says at its own site why the two
    /// are not shared: they agree only up to the located file, and then one
    /// decides confinability and shadowing while the other decides whether an
    /// installation is complete. That counterpart is named by its file rather
    /// than linked, because `giwri-engine` depends on this crate and not the
    /// other way about, so nothing reachable from here can stand for it and a
    /// dependency added to carry a documentation link would invert the
    /// layering it describes.
    ///
    /// # Errors
    ///
    /// Returns [`HelperResolutionError::OverrideRelative`] or
    /// [`HelperResolutionError::OverrideAbsent`] when the override is set and
    /// does not name an existing file — neither falls through to a later layer
    /// — and [`HelperResolutionError::NotInstalled`] when no layer holds one.
    pub fn resolve(&self) -> Result<InstalledHelper, HelperResolutionError> {
        if let Some(stated) = &self.overridden {
            if !stated.is_absolute() {
                return Err(HelperResolutionError::OverrideRelative(stated.clone()));
            }
            if !stated.is_file() {
                return Err(HelperResolutionError::OverrideAbsent(stated.clone()));
            }
            return Ok(InstalledHelper::new(stated.clone(), HelperOrigin::Override));
        }
        if self.packaged.is_file() {
            let shadowed = self
                .development
                .iter()
                .find(|candidate| candidate.is_file())
                .map(|development| ShadowedHelper::new(self.packaged.clone(), development.clone()));
            return Ok(
                InstalledHelper::new(self.packaged.clone(), HelperOrigin::Packaged)
                    .with_shadowed(shadowed),
            );
        }
        for candidate in &self.development {
            if candidate.is_file() {
                return Ok(InstalledHelper::new(
                    candidate.clone(),
                    HelperOrigin::Development,
                ));
            }
        }
        Err(HelperResolutionError::NotInstalled(self.searched()))
    }

    /// Every path [`HelperSearch::resolve`] would look at when no override is
    /// set, in order.
    #[must_use]
    pub fn searched(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.packaged.clone()];
        paths.extend(self.development.iter().cloned());
        paths
    }
}

/// Names the helper this host should use.
///
/// # Errors
///
/// As [`HelperSearch::resolve`].
pub fn installed_helper() -> Result<InstalledHelper, HelperResolutionError> {
    HelperSearch::of_this_process().resolve()
}

/// The override an environment value states, if it states one.
fn stated_override(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from)
}

/// Where a build leaves the helper relative to `executable`, most specific
/// first.
///
/// Two candidates rather than one because Cargo has two output directories. A
/// workspace binary lands in `target/<profile>/`, beside the helper; a test or
/// example binary lands in `target/<profile>/deps/`, one level below it. Both
/// spawn helpers, so both layouts resolve.
fn development_candidates(executable: Option<&Path>) -> Vec<PathBuf> {
    let Some(directory) = executable.and_then(Path::parent) else {
        return Vec::new();
    };
    let mut candidates = vec![directory.join(HELPER_FILE_NAME)];
    if directory.file_name() == Some(CARGO_DEPENDENCY_DIRECTORY.as_ref())
        && let Some(parent) = directory.parent()
    {
        candidates.push(parent.join(HELPER_FILE_NAME));
    }
    candidates
}

#[cfg(test)]
mod tests {

    #[test]
    fn helper_trust_is_decided_from_the_file_attributes() {
        let path = Path::new("/usr/lib/giwri/giwri-sandbox-helper");

        assert_eq!(
            evaluate_trust(path, false, true, 0, 0o755),
            HelperTrust::Trusted
        );
        assert!(evaluate_trust(path, false, true, 0, 0o755).is_trusted());
        assert!(
            evaluate_trust(path, false, true, 0, 0o755)
                .reason()
                .is_none()
        );

        // A symlink could resolve elsewhere between probe and launch.
        let symlink = evaluate_trust(path, true, true, 0, 0o755);
        assert!(!symlink.is_trusted());
        assert!(symlink.reason().unwrap().contains("symlink"));

        // Not a regular file.
        assert!(!evaluate_trust(path, false, false, 0, 0o755).is_trusted());

        // Owned by an unprivileged user, who could replace it.
        let owned = evaluate_trust(path, false, true, 1000, 0o755);
        assert!(!owned.is_trusted());
        assert!(owned.reason().unwrap().contains("uid 1000"));

        // Group-writable, and world-writable, are both untrusted.
        assert!(!evaluate_trust(path, false, true, 0, 0o775).is_trusted());
        assert!(
            evaluate_trust(path, false, true, 0, 0o775)
                .reason()
                .unwrap()
                .contains("writable by group or other")
        );
        assert!(!evaluate_trust(path, false, true, 0, 0o757).is_trusted());
    }

    #[test]
    fn a_helper_that_cannot_be_inspected_is_untrusted() {
        // A path with nothing at it cannot be inspected, so trust() reports it
        // untrusted with the operating system's own reason rather than
        // pretending the absent file is one the host will confine.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let missing = dir.path().join("no-such-helper");
        let installed = InstalledHelper::new(missing, HelperOrigin::Packaged);
        let trust = installed.trust();
        assert!(!trust.is_trusted());
        assert!(trust.reason().unwrap().contains("could not be inspected"));
    }

    #[test]
    fn a_real_user_owned_helper_is_untrusted() {
        // A file this test can actually create is owned by the test user, not
        // root, so trust() reports it untrusted — the honest answer on a dev
        // host, and why production selection refuses a packaged helper here.
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("giwri-sandbox-helper");
        std::fs::write(&path, b"#!/bin/sh\n").expect("writes");
        let installed = InstalledHelper::new(path, HelperOrigin::Packaged);
        assert!(!installed.trust().is_trusted());
    }
    use super::*;
    use std::fs;

    /// An executable file at `path`, since resolution asks the filesystem
    /// rather than trusting the caller.
    fn installed_at(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "#!/bin/sh\n").unwrap();
    }

    fn search(
        overridden: Option<PathBuf>,
        packaged: PathBuf,
        development: Vec<PathBuf>,
    ) -> HelperSearch {
        HelperSearch::new(overridden, packaged, development)
    }

    #[test]
    fn every_origin_states_its_spelling_and_whether_a_profile_can_attach() {
        for origin in HelperOrigin::ALL {
            assert_eq!(origin.to_string(), origin.keyword());
        }
        assert!(
            HelperOrigin::Packaged.is_confinable(),
            "the packaged path is the one the profile names"
        );
        assert!(!HelperOrigin::Override.is_confinable());
        assert!(!HelperOrigin::Development.is_confinable());
        assert!(HelperOrigin::Override < HelperOrigin::Packaged);
        assert!(format!("{:?}", HelperOrigin::Packaged).contains("Packaged"));
    }

    /// Layer 1 wins outright, even when a packaged installation exists: an
    /// operator who states a helper gets that helper.
    #[test]
    fn a_stated_override_that_exists_wins_over_every_later_layer() {
        let scratch = tempfile::tempdir().unwrap();
        let stated = scratch.path().join("stated/giwri-sandbox-helper");
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        installed_at(&stated);
        installed_at(&packaged);

        let resolved = search(Some(stated.clone()), packaged, Vec::new())
            .resolve()
            .expect("the stated helper is there");
        assert_eq!(resolved.path(), stated);
        assert_eq!(resolved.origin(), HelperOrigin::Override);
        assert!(resolved.to_string().contains("(override)"));
        assert_eq!(resolved.clone(), resolved);
    }

    /// The asymmetry this module exists for. A stated helper that does not
    /// resolve must never be replaced by a different binary, so both bad-override
    /// shapes are refused *while a perfectly good packaged helper is present*.
    #[test]
    fn a_bad_override_is_refused_rather_than_falling_through_to_an_installed_helper() {
        let scratch = tempfile::tempdir().unwrap();
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        installed_at(&packaged);
        assert!(
            packaged.is_file(),
            "the fall-through this test forbids must actually be available"
        );

        let relative = PathBuf::from("target/debug/giwri-sandbox-helper");
        let error = search(Some(relative.clone()), packaged.clone(), Vec::new())
            .resolve()
            .expect_err("a relative override is a configuration fault");
        assert_eq!(error, HelperResolutionError::OverrideRelative(relative));
        assert!(error.to_string().contains("relative path"));
        assert!(error.guidance().contains("absolute path"));

        let absent = scratch.path().join("nowhere/giwri-sandbox-helper");
        let error = search(Some(absent.clone()), packaged, Vec::new())
            .resolve()
            .expect_err("an override naming no file is a configuration fault");
        assert_eq!(error, HelperResolutionError::OverrideAbsent(absent.clone()));
        assert_eq!(error.probed(), vec![absent.as_path()]);
        assert!(error.to_string().contains("not a file"));
        assert!(error.guidance().contains("never silently replaced"));
    }

    /// A directory at the override path is not a helper. Resolution asks
    /// whether a *file* is there, so this is the absent case rather than a
    /// success that fails much later at spawn.
    #[test]
    fn an_override_naming_a_directory_is_absent_rather_than_resolved() {
        let scratch = tempfile::tempdir().unwrap();
        let directory = scratch.path().join("a-directory");
        fs::create_dir(&directory).unwrap();
        assert!(directory.exists(), "the path exists; it is just not a file");

        assert_eq!(
            search(
                Some(directory.clone()),
                scratch.path().join("absent"),
                Vec::new()
            )
            .resolve(),
            Err(HelperResolutionError::OverrideAbsent(directory))
        );
    }

    /// Layer 2 is preferred over layer 3 whenever it exists, because it is the
    /// only one an `AppArmor` profile can confine.
    #[test]
    fn the_packaged_helper_is_preferred_over_the_build_layout() {
        let scratch = tempfile::tempdir().unwrap();
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        let development = scratch.path().join("target/debug/giwri-sandbox-helper");
        installed_at(&packaged);
        installed_at(&development);

        let resolved = search(None, packaged.clone(), vec![development.clone()])
            .resolve()
            .expect("both layers hold one");
        assert_eq!(resolved.path(), packaged);
        assert_eq!(resolved.origin(), HelperOrigin::Packaged);
        assert!(resolved.origin().is_confinable());
        let shadow = resolved
            .shadowed()
            .expect("the packaged helper shadowed a real build-layout helper");
        assert_eq!(shadow.packaged(), packaged);
        assert_eq!(shadow.development(), development);
        assert!(shadow.to_string().contains("shadows"));
        assert_eq!(shadow.clone(), shadow.clone());
    }

    /// The packaged helper shadows nothing when no build-layout helper
    /// actually exists: an absent candidate is not a shadow.
    #[test]
    fn the_packaged_helper_shadows_nothing_when_no_development_helper_exists() {
        let scratch = tempfile::tempdir().unwrap();
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        let development = scratch.path().join("target/debug/giwri-sandbox-helper");
        installed_at(&packaged);
        assert!(!development.is_file());

        let resolved = search(None, packaged, vec![development])
            .resolve()
            .expect("the packaged layer holds one");
        assert_eq!(resolved.origin(), HelperOrigin::Packaged);
        assert!(
            resolved.shadowed().is_none(),
            "nothing was actually shadowed"
        );
    }

    /// A stated override never warns about shadowing, even when both the
    /// packaged and development layers also hold a helper: an explicit
    /// override is an explicit choice.
    #[test]
    fn a_stated_override_never_reports_a_shadow() {
        let scratch = tempfile::tempdir().unwrap();
        let stated = scratch.path().join("stated/giwri-sandbox-helper");
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        let development = scratch.path().join("target/debug/giwri-sandbox-helper");
        installed_at(&stated);
        installed_at(&packaged);
        installed_at(&development);

        let resolved = search(Some(stated), packaged, vec![development])
            .resolve()
            .expect("the stated helper is there");
        assert_eq!(resolved.origin(), HelperOrigin::Override);
        assert!(resolved.shadowed().is_none());
    }

    /// The development layout never reports a shadow: nothing more specific
    /// was skipped to reach it.
    #[test]
    fn the_development_layout_never_reports_a_shadow() {
        let scratch = tempfile::tempdir().unwrap();
        let development = scratch.path().join("target/debug/giwri-sandbox-helper");
        installed_at(&development);

        let resolved = search(
            None,
            scratch.path().join("no-package/giwri-sandbox-helper"),
            vec![development],
        )
        .resolve()
        .expect("the development layer holds one");
        assert_eq!(resolved.origin(), HelperOrigin::Development);
        assert!(resolved.shadowed().is_none());
    }

    /// Layer 3 is reached only on absence, and its candidates are tried in the
    /// order they were given.
    #[test]
    fn the_build_layout_is_searched_in_order_when_nothing_is_packaged() {
        let scratch = tempfile::tempdir().unwrap();
        let first = scratch
            .path()
            .join("target/debug/deps/giwri-sandbox-helper");
        let second = scratch.path().join("target/debug/giwri-sandbox-helper");
        installed_at(&second);

        let candidates = vec![first.clone(), second.clone()];
        let resolved = search(
            None,
            scratch.path().join("no-package/giwri-sandbox-helper"),
            candidates.clone(),
        )
        .resolve()
        .expect("the second candidate holds one");
        assert_eq!(resolved.path(), second);
        assert_eq!(resolved.origin(), HelperOrigin::Development);

        installed_at(&first);
        let resolved = search(
            None,
            scratch.path().join("no-package/giwri-sandbox-helper"),
            candidates,
        )
        .resolve()
        .expect("the first candidate now holds one too");
        assert_eq!(
            resolved.path(),
            first,
            "the earlier candidate wins once it exists"
        );
    }

    #[test]
    fn nothing_installed_anywhere_names_every_path_that_was_probed() {
        let scratch = tempfile::tempdir().unwrap();
        let packaged = scratch.path().join("packaged/giwri-sandbox-helper");
        let development = scratch.path().join("target/debug/giwri-sandbox-helper");

        let search = search(None, packaged.clone(), vec![development.clone()]);
        assert_eq!(
            search.searched(),
            vec![packaged.clone(), development.clone()]
        );

        let error = search.resolve().expect_err("no layer holds a helper");
        assert_eq!(
            error,
            HelperResolutionError::NotInstalled(vec![packaged.clone(), development.clone()])
        );
        assert_eq!(
            error.probed(),
            vec![packaged.as_path(), development.as_path()]
        );
        let rendered = error.to_string();
        assert!(rendered.contains(&packaged.display().to_string()));
        assert!(
            rendered.contains(&development.display().to_string()),
            "every probed path is named, not only the first: {rendered}"
        );
        assert!(
            rendered.contains(", "),
            "the paths are separated: {rendered}"
        );
        assert!(error.guidance().contains("install the giwri package"));
        assert!(std::error::Error::source(&error).is_none());
    }

    /// Cargo's two output directories, and the case where the executable has
    /// no directory to be beside at all.
    #[test]
    fn the_build_layout_covers_both_of_cargos_output_directories() {
        assert_eq!(
            development_candidates(Some(Path::new("/build/target/debug/giwri"))),
            vec![PathBuf::from("/build/target/debug/giwri-sandbox-helper")],
            "a workspace binary looks beside itself and nowhere else"
        );
        assert_eq!(
            development_candidates(Some(Path::new("/build/target/debug/deps/giwri_cli-abc123"))),
            vec![
                PathBuf::from("/build/target/debug/deps/giwri-sandbox-helper"),
                PathBuf::from("/build/target/debug/giwri-sandbox-helper"),
            ],
            "a test binary also looks one level up, where cargo puts the workspace's own"
        );
        assert_eq!(
            development_candidates(Some(Path::new("/deps"))),
            vec![PathBuf::from("/giwri-sandbox-helper")],
            "a deps directory at the root has a parent but nothing above it to add"
        );
        assert!(
            development_candidates(Some(Path::new("/"))).is_empty(),
            "a path with no parent contributes no candidate"
        );
        assert!(
            development_candidates(None).is_empty(),
            "an unknowable executable contributes no candidate"
        );
    }

    #[test]
    fn a_stated_environment_value_becomes_the_override_and_an_unset_one_does_not() {
        assert_eq!(
            stated_override(Some(OsString::from("/usr/lib/giwri/giwri-sandbox-helper"))),
            Some(PathBuf::from("/usr/lib/giwri/giwri-sandbox-helper"))
        );
        assert_eq!(stated_override(None), None);
    }

    /// The host-facing constructor, exercised as a whole. It cannot assert a
    /// resolution — that depends on what is installed on the machine running
    /// the suite — but it can assert that it searches the packaged path and
    /// this process's own layout, which is the composition it is responsible
    /// for.
    #[test]
    fn the_process_search_looks_at_the_packaged_path_and_this_binarys_layout() {
        let search = HelperSearch::of_this_process();
        let searched = search.searched();
        assert_eq!(searched.first().unwrap(), Path::new(PACKAGED_HELPER_PATH));
        assert!(
            searched.len() > 1,
            "this test binary has a directory, so it contributes a development candidate"
        );
        assert!(
            searched
                .iter()
                .skip(1)
                .all(|path| path.file_name() == Some(HELPER_FILE_NAME.as_ref())),
            "every development candidate names the helper: {searched:?}"
        );
        assert_eq!(search.clone(), search);
        assert!(format!("{search:?}").contains("packaged"));

        // The free function is the same search, so it agrees with it.
        assert_eq!(installed_helper().ok(), search.resolve().ok());
    }
}
