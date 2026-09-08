//! Where an ephemeral secret file is allowed to exist, and what it is allowed
//! to be readable by.
//!
//! `docs/runtime-environment-and-secret-semantics.md` §8.0 states plainly why
//! this is a law rather than an implementation convenience:
//!
//! > The file adapter is only as safe as its placement, so placement is a law
//! > rather than an implementation convenience.
//!
//! and states the law itself in one sentence:
//!
//! > **An ephemeral secret file is never inside a declared scope, never inside
//! > the project or engine-private roots, and never reachable by the alias
//! > walk. Its removal is recorded, not assumed.**
//!
//! # Two realizations, two sets of available protections
//!
//! §8.0 refuses to state one law for two realizations that genuinely differ.
//!
//! **Sandboxed.** The file lives on the sandbox's own private `tmpfs`, under a
//! GIWRI-created facility path — the same class of minimal facility as its
//! `/proc`, `/dev`, and `/tmp`. It never touches the host filesystem, it dies
//! with the mount namespace, and it is outside every declared scope. Exclusion
//! from the alias walk and from harvest is therefore *structural*: neither
//! reaches outside the assembled execution view on the host, and the facility
//! is not in that view at all. [`SANDBOX_SECRET_FACILITY`] names the facility,
//! and [`sandbox_facility_placement`] is the one thing that can still go wrong
//! — a declared scope that covers the facility path would put a secret inside a
//! workflow projection after all, so it is refused before a Waking exists.
//!
//! **Unsandboxed bootstrap.** There is no private namespace, so §8.0 says
//! placement and cleanup *are* the only protections available.
//! [`EphemeralSecretDirectory`] is that: a directory created `0700` outside
//! every declared scope, outside the project root, and outside GIWRI's
//! engine-private roots, holding files created `0600`, whose removal is a
//! recorded [`CleanupOutcome`] rather than an assumption.
//!
//! §8.0's accepted weakness is accepted here too, deliberately unrepaired: a
//! `SIGKILL` between delivery and cleanup can leave the file on the host. The
//! bootstrap realization makes no least-authority claim in the first place, and
//! a process running unsandboxed on that host reaches equivalent host
//! credentials regardless.

use crate::exec_records::CleanupOutcome;
use crate::secret_resolution::SecretValue;
use giwri_definition::{SecretFileName, ViewPath, ViewPathError};
use std::fmt;
use std::fs;
use std::io;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use tempfile::{Builder, TempDir};

/// The mode of the directory holding ephemeral secret files: owner-only
/// traversal and access, per §8.0.
pub const SECRET_DIRECTORY_MODE: u32 = 0o700;

/// The mode of one ephemeral secret file: owner read/write only, per §8.0.
pub const SECRET_FILE_MODE: u32 = 0o600;

/// The GIWRI-created sandbox facility a sandboxed realization delivers
/// ephemeral secret files under.
///
/// It is a facility path, not a workflow path: a sandboxed Waking sees it
/// because GIWRI mounted a private `tmpfs` there, exactly as it sees `/tmp`,
/// and it is outside every declared scope.
pub const SANDBOX_SECRET_FACILITY: &str = "/run/giwri-secrets";

/// The facility root as an execution-view path.
///
/// # Panics
///
/// Never: [`SANDBOX_SECRET_FACILITY`] is a constant absolute path with no
/// segment any view path refuses, and the test below pins that.
#[must_use]
pub fn sandbox_facility_root() -> ViewPath {
    ViewPath::new(SANDBOX_SECRET_FACILITY).expect("the facility constant is a valid view path")
}

/// The in-sandbox path `name` is delivered at.
///
/// # Errors
///
/// Returns [`ViewPathError`] when `name`, though a valid secret file name, has
/// no execution-view spelling — a backslash is the one such case, since view
/// paths refuse the separator style outright.
pub fn sandbox_secret_path(name: &SecretFileName) -> Result<ViewPath, ViewPathError> {
    ViewPath::new(format!("{SANDBOX_SECRET_FACILITY}/{name}"))
}

/// Whether the sandbox secret facility would sit inside, or over, any declared
/// scope of the execution view.
///
/// This is the one way §8.0's structural sandbox guarantee can still be lost:
/// the facility is outside every workflow projection *unless* a declared scope
/// covers it, in which case a secret file would land inside something the
/// alias walk and harvest do reach. It is therefore refused before a Waking
/// exists rather than filtered afterwards.
///
/// # Errors
///
/// Returns the first declared scope that overlaps the facility.
pub fn sandbox_facility_placement(scopes: &[ViewPath]) -> Result<(), ViewPath> {
    let facility = sandbox_facility_root();
    scopes
        .iter()
        .find(|scope| giwri_definition::containment(scope, &facility).is_some())
        .map_or(Ok(()), |scope| Err(scope.clone()))
}

/// Which region §8.0 forbids a secret directory from a candidate placement
/// landed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementRefusal {
    /// Inside — or over — a declared scope of the graph instance.
    DeclaredScope(PathBuf),
    /// Inside — or over — the project root.
    ProjectRoot(PathBuf),
    /// Inside — or over — GIWRI's engine-private roots: the CAS, the
    /// `RecordRegistry`, and administrative state.
    EnginePrivateRoot(PathBuf),
}

impl PlacementRefusal {
    /// The forbidden region the placement overlapped.
    #[must_use]
    pub fn region(&self) -> &Path {
        match self {
            Self::DeclaredScope(path) | Self::ProjectRoot(path) | Self::EnginePrivateRoot(path) => {
                path
            }
        }
    }

    /// The stable keyword naming which class of region was overlapped.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::DeclaredScope(_) => "declared-scope",
            Self::ProjectRoot(_) => "project-root",
            Self::EnginePrivateRoot(_) => "engine-private-root",
        }
    }
}

impl fmt::Display for PlacementRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "an ephemeral secret directory may not overlap the {} at {}",
            self.keyword(),
            self.region().display()
        )
    }
}

/// The regions an ephemeral secret directory must lie outside of.
///
/// The three classes are named separately rather than flattened into one list
/// because §8.0 names them separately, and a refusal that says *which* law it
/// broke is the one worth reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlacementBoundary {
    scopes: Vec<PathBuf>,
    project_root: Option<PathBuf>,
    engine_roots: Vec<PathBuf>,
}

impl PlacementBoundary {
    /// The empty boundary, which forbids nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same boundary, additionally outside every declared scope in
    /// `scopes`.
    #[must_use]
    pub fn outside_scopes(mut self, scopes: impl IntoIterator<Item = PathBuf>) -> Self {
        self.scopes.extend(scopes.into_iter().map(resolved));
        self
    }

    /// The same boundary, additionally outside the project root.
    #[must_use]
    pub fn outside_project(mut self, project_root: impl AsRef<Path>) -> Self {
        self.project_root = Some(resolved(project_root.as_ref().to_path_buf()));
        self
    }

    /// The same boundary, additionally outside one engine-private root.
    #[must_use]
    pub fn outside_engine_root(mut self, engine_root: impl AsRef<Path>) -> Self {
        self.engine_roots
            .push(resolved(engine_root.as_ref().to_path_buf()));
        self
    }

    /// Whether `candidate` may hold an ephemeral secret directory.
    ///
    /// Overlap is checked in both directions: a candidate *inside* a forbidden
    /// region is obviously refused, and so is one that *contains* it, because
    /// a directory holding a declared scope is no more outside it than one
    /// sitting inside.
    ///
    /// # Errors
    ///
    /// Returns the first [`PlacementRefusal`] the candidate incurs.
    pub fn admits(&self, candidate: &Path) -> Result<(), PlacementRefusal> {
        let candidate = resolved(candidate.to_path_buf());
        for scope in &self.scopes {
            if overlaps(&candidate, scope) {
                return Err(PlacementRefusal::DeclaredScope(scope.clone()));
            }
        }
        if let Some(project_root) = &self.project_root
            && overlaps(&candidate, project_root)
        {
            return Err(PlacementRefusal::ProjectRoot(project_root.clone()));
        }
        for engine_root in &self.engine_roots {
            if overlaps(&candidate, engine_root) {
                return Err(PlacementRefusal::EnginePrivateRoot(engine_root.clone()));
            }
        }
        Ok(())
    }
}

/// Whether `first` and `second` name the same node, or either holds the other.
fn overlaps(first: &Path, second: &Path) -> bool {
    first.starts_with(second) || second.starts_with(first)
}

/// The path as the filesystem resolves it, or as given when it does not yet
/// exist.
///
/// Containment over unresolved paths would be defeated by a symlinked parent —
/// `/tmp` is one on more than one ordinary host — so the comparison is made
/// over resolved paths wherever the filesystem can supply them.
fn resolved(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

/// Why an ephemeral secret directory could not be established.
#[derive(Debug)]
pub enum PlacementError {
    /// The placement would have broken §8.0's law.
    Refused(PlacementRefusal),
    /// The filesystem refused to supply the directory.
    Unavailable(io::Error),
}

impl fmt::Display for PlacementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => refusal.fmt(f),
            Self::Unavailable(error) => {
                write!(f, "no ephemeral secret directory could be created: {error}")
            }
        }
    }
}

impl std::error::Error for PlacementError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(_) => None,
            Self::Unavailable(error) => Some(error),
        }
    }
}

/// One owner-only directory holding the ephemeral secret files of one Waking,
/// for the unsandboxed bootstrap realization.
///
/// The directory is created `0700` and every file within it `0600`, and its
/// placement was admitted by a [`PlacementBoundary`] before it existed. Its
/// removal is [`Self::discard`], which reports a [`CleanupOutcome`] the Waking
/// records — §8.0 makes that a fact the record carries rather than a step a
/// caller is trusted to have taken.
#[derive(Debug)]
pub struct EphemeralSecretDirectory {
    directory: TempDir,
}

impl EphemeralSecretDirectory {
    /// Creates the directory beneath the host's temporary directory.
    ///
    /// # Errors
    ///
    /// Returns [`PlacementError`] when the resulting placement would break
    /// §8.0's law, or when the filesystem refuses the directory.
    pub fn create(boundary: &PlacementBoundary) -> Result<Self, PlacementError> {
        Self::create_within(boundary, &std::env::temp_dir())
    }

    /// Creates the directory beneath `parent`.
    ///
    /// The placement is checked *after* creation, because the boundary is
    /// stated over resolved paths and the candidate has no resolution until it
    /// exists. A refused directory is removed before the refusal is returned,
    /// so a rejected placement leaves nothing behind.
    ///
    /// # Errors
    ///
    /// Returns [`PlacementError`] when the resulting placement would break
    /// §8.0's law, or when the filesystem refuses the directory.
    pub fn create_within(
        boundary: &PlacementBoundary,
        parent: &Path,
    ) -> Result<Self, PlacementError> {
        let directory = Builder::new()
            .prefix("giwri-secret-")
            .permissions(fs::Permissions::from_mode(SECRET_DIRECTORY_MODE))
            .tempdir_in(parent)
            .map_err(PlacementError::Unavailable)?;
        if let Err(refusal) = boundary.admits(directory.path()) {
            // Nothing has been written yet, and nothing will be: the refusal
            // happens before any value reaches this directory.
            drop(directory);
            return Err(PlacementError::Refused(refusal));
        }
        Ok(Self { directory })
    }

    /// The directory itself.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    /// Writes `value` into `name` within this directory, `0600`, and returns
    /// where it landed.
    ///
    /// The mode is set at creation rather than afterwards, so the file is
    /// never, even momentarily, more readable than §8.0 permits.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the file cannot be created
    /// or written.
    pub fn place(&self, name: &SecretFileName, value: &SecretValue) -> io::Result<PathBuf> {
        let path = self.directory.path().join(name.as_str());
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(SECRET_FILE_MODE)
            .open(&path)?;
        file.write_all(value.expose_for_delivery().as_bytes())?;
        file.sync_all()?;
        Ok(path)
    }

    /// Removes the directory and everything in it, reporting what happened.
    ///
    /// The outcome is the value a Waking records. A failure is reported rather
    /// than swallowed: "whether ephemeral delivery state was removed is a fact
    /// the record carries".
    #[must_use]
    pub fn discard(self) -> CleanupOutcome {
        removed(self.directory)
    }
}

/// The mode of the directory holding a Waking's capture transport: owner-only
/// traversal and access, for the ordinary reason an engine-private directory
/// is.
///
/// Its own constant rather than the secret directory's, so that the two
/// directories share the [`PlacementBoundary`] and nothing else: a change made
/// to what "secret" placement permits for a credential's sake does not silently
/// become a change to what a payload's own bytes are stored as.
const CAPTURE_DIRECTORY_MODE: u32 = 0o700;

/// The mode of one file within it: owner read/write only, so a captured
/// payload is never more readable than the directory holding it.
const CAPTURE_FILE_MODE: u32 = 0o600;

/// One owner-only directory holding a Waking's capture transport: the FIFOs
/// its streams are drained through, whatever a large semantic capture spills
/// to, and the ephemeral file a declared value reaches its standard input from.
///
/// It is a *sibling* of [`EphemeralSecretDirectory`] rather than a reuse of it,
/// deliberately. The two share the one thing they should — the
/// [`PlacementBoundary`] that says where an engine-private directory may not
/// land, which is path-generic and has no opinion about what is in the
/// directory — and share nothing else. The secret directory's name prefix says
/// "secret" to anyone reading a process listing, and it exists only on the
/// unsandboxed path because the sandboxed realization has its own in-sandbox
/// tmpfs facility. Capture has neither property: its files hold a payload's own
/// bytes rather than a credential, and both realizations need it, because there
/// is no in-sandbox facility a FIFO the *engine* must hold the read end of
/// could live on.
///
/// It is created `0700` for the ordinary reason an engine-private directory is,
/// and removed under a recorded [`CleanupOutcome`] for the ordinary reason
/// ephemeral state is: whether it was removed is a fact rather than an
/// assumption.
#[derive(Debug)]
pub struct EphemeralCaptureDirectory {
    directory: TempDir,
}

impl EphemeralCaptureDirectory {
    /// Creates the directory beneath the host's temporary directory.
    ///
    /// # Errors
    ///
    /// Returns [`PlacementError`] when the resulting placement would land
    /// inside a region the boundary forbids, or when the filesystem refuses
    /// the directory.
    pub fn create(boundary: &PlacementBoundary) -> Result<Self, PlacementError> {
        Self::create_within(boundary, &std::env::temp_dir())
    }

    /// Creates the directory beneath `parent`.
    ///
    /// The placement is checked after creation, and a refused directory is
    /// removed before the refusal is returned, for exactly the reasons
    /// [`EphemeralSecretDirectory::create_within`] gives.
    ///
    /// # Errors
    ///
    /// Returns [`PlacementError`] when the resulting placement would land
    /// inside a region the boundary forbids, or when the filesystem refuses
    /// the directory.
    pub fn create_within(
        boundary: &PlacementBoundary,
        parent: &Path,
    ) -> Result<Self, PlacementError> {
        let directory = Builder::new()
            .prefix("giwri-capture-")
            .permissions(fs::Permissions::from_mode(CAPTURE_DIRECTORY_MODE))
            .tempdir_in(parent)
            .map_err(PlacementError::Unavailable)?;
        if let Err(refusal) = boundary.admits(directory.path()) {
            drop(directory);
            return Err(PlacementError::Refused(refusal));
        }
        Ok(Self { directory })
    }

    /// The path `name` takes within this directory.
    #[must_use]
    pub fn at(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    /// The directory itself.
    #[must_use]
    pub fn path(&self) -> &Path {
        self.directory.path()
    }

    /// Writes `bytes` into `name` within this directory, `0600`, and returns
    /// where it landed.
    ///
    /// The mode is set at creation rather than afterwards, so the file is
    /// never, even momentarily, more readable than the directory it is in.
    ///
    /// # Errors
    ///
    /// Returns the operating system's refusal when the file cannot be created
    /// or written.
    pub fn place(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.at(name);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(CAPTURE_FILE_MODE)
            .open(&path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(path)
    }

    /// Removes the directory and everything in it, reporting what happened.
    #[must_use]
    pub fn discard(self) -> CleanupOutcome {
        removed(self.directory)
    }
}

/// Removes one ephemeral directory, reporting what happened.
///
/// One implementation for both of them. The two directories differ in what
/// they hold and in where they may be placed; what "removed" means, and what a
/// refused removal is recorded as, is the same question, and answering it twice
/// would let the two answers drift.
fn removed(directory: TempDir) -> CleanupOutcome {
    directory.close().map_or_else(
        |error| CleanupOutcome::Failed(error.to_string()),
        |()| CleanupOutcome::Removed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use giwri_store::AssumedDurable;
    use std::fs::File;
    use tempfile::tempdir;

    fn value(text: &str) -> SecretValue {
        SecretValue::new(text)
    }

    fn file_name(text: &str) -> SecretFileName {
        SecretFileName::new(text).expect("fixture file name")
    }

    fn mode_of(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// The permission half of §8.0: the directory is owner-only and the file
    /// is owner read/write, and neither is relaxed after the fact.
    #[test]
    fn the_directory_is_owner_only_and_each_secret_file_is_owner_read_write() {
        let host = tempdir().unwrap();
        let directory =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .expect("an unconstrained placement is admitted");

        assert_eq!(mode_of(directory.path()), SECRET_DIRECTORY_MODE);
        assert_eq!(SECRET_DIRECTORY_MODE, 0o700);
        assert_eq!(SECRET_FILE_MODE, 0o600);

        let placed = directory
            .place(&file_name("github-token"), &value("ghp-fixture"))
            .expect("the file is writable");
        assert_eq!(mode_of(&placed), SECRET_FILE_MODE);
        assert_eq!(fs::read_to_string(&placed).unwrap(), "ghp-fixture");
        assert_eq!(placed, directory.path().join("github-token"));

        // A second delivery under one name is refused rather than silently
        // overwriting a credential already in place.
        assert!(
            directory
                .place(&file_name("github-token"), &value("other"))
                .is_err()
        );
        assert!(format!("{directory:?}").contains("EphemeralSecretDirectory"));
    }

    /// The default placement is the host's temporary directory, which the law
    /// admits precisely because no declared scope, project root, or
    /// engine-private root is ever established inside it.
    #[test]
    fn the_default_placement_is_the_host_temporary_directory() {
        let project = tempdir().unwrap();
        let boundary = PlacementBoundary::new()
            .outside_project(project.path())
            .outside_engine_root(project.path().join(".giwri"));

        let directory = EphemeralSecretDirectory::create(&boundary)
            .expect("the host has a temporary directory");
        assert!(directory.path().starts_with(resolved(std::env::temp_dir())));
        assert_eq!(mode_of(directory.path()), SECRET_DIRECTORY_MODE);
        assert_eq!(directory.discard(), CleanupOutcome::Removed);
    }

    /// Removal is an outcome, not an assumption: the directory is gone, and
    /// the value says so.
    #[test]
    fn discarding_the_directory_removes_it_and_reports_the_outcome() {
        let host = tempdir().unwrap();
        let directory =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        let path = directory.path().to_path_buf();
        directory
            .place(&file_name("token"), &value("s3cret"))
            .unwrap();

        assert_eq!(directory.discard(), CleanupOutcome::Removed);
        assert!(!path.exists(), "and the secret file went with it");
    }

    /// A removal the filesystem refuses is reported as a failed cleanup rather
    /// than reported as success.
    #[test]
    fn a_refused_removal_is_recorded_as_a_failed_cleanup() {
        let host = tempdir().unwrap();
        let directory =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), host.path())
                .unwrap();
        directory
            .place(&file_name("token"), &value("s3cret"))
            .unwrap();
        // Removing the directory out from under the value is the portable way
        // to make its own removal fail.
        fs::remove_dir_all(directory.path()).unwrap();

        let outcome = directory.discard();
        assert_eq!(outcome.keyword(), "failed");
        assert!(outcome.failure().is_some());
        assert!(
            !outcome.failure().unwrap().contains("s3cret"),
            "a cleanup failure explains the filesystem, never the credential"
        );
    }

    /// The placement half of §8.0, in all three of the regions it names, and
    /// in both directions of overlap.
    #[test]
    fn a_placement_inside_or_over_any_forbidden_region_is_refused() {
        let host = tempdir().unwrap();
        let scope = host.path().join("view/dist");
        let project = host.path().join("project");
        // A separate engine-private root, so each class is checked against a
        // region only it names: an engine root nested inside the project would
        // be refused by the project rule first, and prove nothing about its
        // own.
        let engine = host.path().join("state/.giwri");
        for directory in [&scope, &project, &engine] {
            fs::create_dir_all(directory).unwrap();
        }

        let boundary = PlacementBoundary::new()
            .outside_scopes([scope.clone()])
            .outside_project(&project)
            .outside_engine_root(&engine);

        let elsewhere = host.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        assert_eq!(boundary.admits(&elsewhere), Ok(()));

        assert_eq!(
            boundary.admits(&scope.join("secrets")),
            Err(PlacementRefusal::DeclaredScope(resolved(scope.clone()))),
            "a secret directory inside a declared scope is reachable as a workflow path"
        );
        assert_eq!(
            boundary.admits(&project.join("secrets")),
            Err(PlacementRefusal::ProjectRoot(resolved(project.clone()))),
        );
        assert_eq!(
            boundary.admits(&engine.join("secrets")),
            Err(PlacementRefusal::EnginePrivateRoot(resolved(
                engine.clone()
            ))),
        );

        // A directory that *holds* a forbidden region is no more outside it.
        assert_eq!(
            boundary.admits(host.path()),
            Err(PlacementRefusal::DeclaredScope(resolved(scope.clone()))),
        );

        for refusal in [
            PlacementRefusal::DeclaredScope(scope.clone()),
            PlacementRefusal::ProjectRoot(project.clone()),
            PlacementRefusal::EnginePrivateRoot(engine.clone()),
        ] {
            assert!(refusal.to_string().contains("may not overlap the"));
            assert!(!refusal.keyword().is_empty());
            assert!(refusal.region().is_absolute());
            assert_eq!(refusal.clone(), refusal);
        }
        assert!(format!("{boundary:?}").contains("scopes"));
        assert_eq!(boundary, boundary.clone());
    }

    /// A refused placement leaves nothing behind, and says which law it broke.
    #[test]
    fn a_refused_directory_is_removed_before_the_refusal_returns() {
        let host = tempdir().unwrap();
        let boundary = PlacementBoundary::new().outside_project(host.path());

        let error = EphemeralSecretDirectory::create_within(&boundary, host.path())
            .expect_err("this placement is inside the project root");
        assert_eq!(
            error.to_string(),
            PlacementRefusal::ProjectRoot(resolved(host.path().to_path_buf())).to_string(),
            "the filesystem was available, so the refusal is the law's and names which law"
        );
        assert!(std::error::Error::source(&error).is_none());

        let remaining: Vec<_> = fs::read_dir(host.path()).unwrap().collect();
        assert!(
            remaining.is_empty(),
            "a rejected placement leaves no directory behind"
        );
    }

    /// A filesystem that cannot supply the directory is a distinct failure
    /// from a placement the law refuses.
    #[test]
    fn an_unavailable_filesystem_is_not_a_refused_placement() {
        let host = tempdir().unwrap();
        let not_a_directory = host.path().join("file");
        File::create(&not_a_directory).unwrap();

        let error =
            EphemeralSecretDirectory::create_within(&PlacementBoundary::new(), &not_a_directory)
                .expect_err("a file is not a parent directory");
        assert!(matches!(error, PlacementError::Unavailable(_)));
        assert!(
            error
                .to_string()
                .contains("no ephemeral secret directory could be created")
        );
        assert!(std::error::Error::source(&error).is_some());
        assert!(format!("{error:?}").contains("Unavailable"));
    }

    /// The other half of §8.0's law for the unsandboxed bootstrap: a secret
    /// file placed under the law is unreachable by the alias walk and is never
    /// a harvest candidate — and both are true *structurally*, because neither
    /// the walk nor harvest ever leaves the assembled execution view, and the
    /// secret directory is outside it by construction.
    #[test]
    fn a_lawfully_placed_secret_file_is_invisible_to_the_alias_walk_and_to_harvest() {
        use crate::execution_view::ExecutionView;
        use crate::harvest::{harvest_candidates, harvestable_roots};
        use crate::materialization_cache::{CopyMechanism, MaterializationCache};
        use crate::view_assembly::{BoundScope, ViewSpec, assemble};
        use giwri_definition::BindingKind;
        use giwri_store::{ContentStore, MemoryObjectStore};

        let project = tempdir().unwrap();
        let views = crate::execution_view::Scratch::new();
        let engine = tempdir().unwrap();
        let elsewhere = tempdir().unwrap();

        let store = ContentStore::new(AssumedDurable::new(MemoryObjectStore::new()));
        let cache = MaterializationCache::with_mechanism(project.path(), CopyMechanism::Cloning);
        let spec = ViewSpec::new([
            BoundScope::fresh(BindingKind::Create, ViewPath::new("/out").unwrap()),
            BoundScope::fresh(BindingKind::Scratch, ViewPath::new("/scratch").unwrap()),
        ]);
        let view: ExecutionView =
            assemble(&spec, &store, &cache, &views.path().join("w0")).expect("a complete view");

        // The boundary the law states, over the regions this Waking actually
        // has: every declared scope, the project root, the engine-private root.
        let boundary = PlacementBoundary::new()
            .outside_scopes(
                view.scopes()
                    .iter()
                    .map(|scope| scope.host_path().to_path_buf()),
            )
            .outside_scopes([view.root().to_path_buf()])
            .outside_project(project.path())
            .outside_engine_root(engine.path());

        let directory = EphemeralSecretDirectory::create_within(&boundary, elsewhere.path())
            .expect("a placement the law admits");
        let placed = directory
            .place(&file_name("github-token"), &value("ghp-fixture"))
            .unwrap();

        assert!(
            !placed.starts_with(view.root()),
            "the secret file is outside the execution view entirely"
        );
        assert!(!placed.starts_with(project.path()));
        assert!(!placed.starts_with(engine.path()));

        // The alias walk answers §4's question about the view, and the file is
        // not in the view, so there is nothing for it to find.
        assert_eq!(
            view.aliases(engine.path()).expect("a walkable view"),
            Vec::new()
        );

        // Harvest walks the persistence-eligible roots, and the secret
        // directory is not one, nor beneath one.
        let roots = harvestable_roots(&view);
        assert_eq!(roots, vec![view.host_path(&ViewPath::new("/out").unwrap())]);
        assert!(roots.iter().all(|root| !placed.starts_with(root)));
        assert_eq!(harvest_candidates(&view).unwrap(), Vec::new());

        // And it is still there to be cleaned up, which is the whole reason
        // cleanup is a recorded outcome rather than an assumption.
        assert!(placed.exists());
        assert_eq!(directory.discard(), CleanupOutcome::Removed);
        assert!(!placed.exists());
    }

    /// The sandboxed realization's structural claim, checked where it can
    /// still be lost: the facility is outside every declared scope, and a
    /// scope that covered it would be refused before a Waking exists.
    #[test]
    fn the_sandbox_facility_lies_outside_every_declared_scope_or_is_refused() {
        assert_eq!(SANDBOX_SECRET_FACILITY, "/run/giwri-secrets");
        assert_eq!(sandbox_facility_root().as_node(), SANDBOX_SECRET_FACILITY);
        assert_eq!(
            sandbox_secret_path(&file_name("github-token"))
                .unwrap()
                .as_node(),
            "/run/giwri-secrets/github-token"
        );

        let path = |value: &str| ViewPath::new(value).unwrap();
        assert_eq!(
            sandbox_facility_placement(&[path("/app/"), path("/dist/"), path("/runtime")]),
            Ok(()),
            "ordinary workflow scopes never reach the facility"
        );
        assert_eq!(
            sandbox_facility_placement(&[path("/run/")]),
            Err(path("/run/")),
            "a scope above the facility would put a secret in a workflow projection"
        );
        assert_eq!(
            sandbox_facility_placement(&[path("/run/giwri-secrets/token")]),
            Err(path("/run/giwri-secrets/token")),
        );
        assert_eq!(
            sandbox_facility_placement(&[path("/")]),
            Err(path("/")),
            "and so, most of all, would the view root"
        );

        // A file name a view path has no spelling for is reported rather than
        // guessed at: the backslash is the one such case the surface admits.
        assert_eq!(
            sandbox_secret_path(&file_name("a\\b")),
            Err(ViewPathError::Backslash)
        );
    }

    /// The capture directory answers to the same placement law and keeps its
    /// own removal as a recorded fact, exactly as the secret directory does —
    /// and shares nothing else with it.
    #[test]
    fn a_capture_directory_is_placed_under_the_same_law_and_removed_on_the_record() {
        let parent = tempdir().expect("a parent directory");
        let held =
            EphemeralCaptureDirectory::create_within(&PlacementBoundary::new(), parent.path())
                .expect("an unconstrained boundary admits it");
        assert!(held.path().starts_with(parent.path()));
        assert!(
            held.path()
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("giwri-capture-")),
            "its own prefix, because it holds a payload's bytes rather than a credential"
        );
        assert_eq!(mode_of(held.path()), CAPTURE_DIRECTORY_MODE);
        assert_eq!(
            held.at("stdout"),
            held.path().join("stdout"),
            "a name within it is a path within it"
        );

        let placed = held
            .place("stdin", b"the declared value")
            .expect("it is written");
        assert_eq!(std::fs::read(&placed).unwrap(), b"the declared value");
        assert_eq!(
            std::fs::metadata(&placed).unwrap().permissions().mode() & 0o777,
            CAPTURE_FILE_MODE,
            "never, even momentarily, more readable than the directory it is in"
        );
        assert_eq!(CAPTURE_DIRECTORY_MODE, 0o700);
        assert_eq!(CAPTURE_FILE_MODE, 0o600);
        assert!(
            held.place("stdin", b"again").is_err(),
            "and a name is written once"
        );
        assert!(format!("{held:?}").contains("EphemeralCaptureDirectory"));

        let path = held.path().to_path_buf();
        assert_eq!(held.discard(), CleanupOutcome::Removed);
        assert!(
            !path.exists(),
            "removal is a fact rather than an assumption"
        );

        let refused = EphemeralCaptureDirectory::create_within(
            &PlacementBoundary::new().outside_engine_root(parent.path()),
            parent.path(),
        )
        .expect_err("a directory inside an engine-private root is refused");
        assert!(matches!(refused, PlacementError::Refused(_)));

        let unavailable = EphemeralCaptureDirectory::create_within(
            &PlacementBoundary::new(),
            &parent.path().join("no-such-directory"),
        )
        .expect_err("there is no parent to create it in");
        assert!(matches!(unavailable, PlacementError::Unavailable(_)));

        // The unconfigured form reaches the host's own temporary directory,
        // which is where a deployment that states nothing wants it.
        assert_eq!(
            EphemeralCaptureDirectory::create(&PlacementBoundary::new())
                .expect("the host temporary directory admits one")
                .discard(),
            CleanupOutcome::Removed
        );
    }
}
