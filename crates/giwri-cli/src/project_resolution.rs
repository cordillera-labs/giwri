//! Which initialized project an invocation operates on.
//!
//! A project root is marked by its `giwri.toml` — the file `giwri init`
//! writes — and every command that touches project state requires one.
//! Nothing is founded implicitly: an engine substrate materializing beneath a
//! directory that was never initialized would let a mistyped path silently
//! mint a stray project, which is exactly the class of accident an explicit
//! marker exists to prevent.
//!
//! The two ways of naming a project are deliberately different:
//!
//! - **No `--project`**: the invocation's own directory is searched, then its
//!   ancestors, and the nearest initialized root wins — so a command run from
//!   anywhere inside a project operates on that project, the way version
//!   control tools resolve their repository.
//! - **`--project <dir>`**: the named directory must itself be an initialized
//!   root. An explicit claim is verified, never reinterpreted: walking upward
//!   from a mistyped path would quietly operate on whatever project happened
//!   to enclose it.
//!
//! The resolved root is returned absolute, however it was spelled. Executor
//! paths derived from it cross the sandbox boundary, which refuses every
//! relative path.

use crate::cli_error::{CliError, CliErrorKind, GiwriError};
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::local_config::PolicyProvenance;
use giwri_engine::{AdmissionCaptureFailure, CaptureFailure, ProjectAnchor};
use giwri_grammar::ProjectConfig;
use giwri_grammar::UnmappedPolicy;
use giwri_grammar::vocabulary::documents::PROJECT_MANIFEST;
use std::path::{Path, PathBuf};

/// The initialized project root this invocation operates on.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal: an explicit root that is not
/// an existing directory or is not initialized, or — with none given — no
/// initialized root here or in any ancestor of the working directory.
pub fn resolve_project(explicit: Option<&Path>) -> Result<PathBuf, GiwriError> {
    resolve_project_from(explicit, std::env::current_dir().ok().as_deref())
}

/// [`resolve_project`] with the directory the invocation stands in named
/// rather than read from the process.
///
/// The working directory is process-global, so a caller that has to say
/// where the upward walk starts — a test among many running in one process —
/// names it here instead of moving the whole process there. `None` is a
/// working directory the process cannot name.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal, as [`resolve_project`] does.
pub(crate) fn resolve_project_from(
    explicit: Option<&Path>,
    invoked_from: Option<&Path>,
) -> Result<PathBuf, GiwriError> {
    resolve_anchored_project_from(explicit, invoked_from)
        .map(|anchored| anchored.path().to_path_buf())
}

/// The same resolution, returning the *held* root rather than its name.
///
/// The order is the whole content of this function. Checking a pathname and
/// then opening it later are two resolutions of one name, and everything that
/// happens between them happens to a directory nobody has proved anything
/// about: an actor able to rename or replace the named root — with a symbolic
/// link, or with another initialized project — after the marker passed and
/// before the descriptor was taken makes the invocation operate on a project
/// whose configuration was never read and whose authority was never granted.
/// So the descriptor is taken *first* and the marker is validated through it,
/// and the anchor the caller receives is the directory that passed.
///
/// The two refusals stay exactly what they were, because they are about two
/// different mistakes an operator makes: a root that will not open as a
/// directory is one that is not there, and a root that opens but holds no
/// marker is one that `giwri init` has never been run in.
///
/// The upward walk is still a pathname walk. It has to be — the question it
/// answers is *which* ancestor is a project, which is a question about names —
/// and the answer is anchored the moment it is found, so the interval a caller
/// could otherwise be exposed to closes here rather than at each stage below.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal, as [`resolve_project`] does.
pub(crate) fn resolve_anchored_project(
    explicit: Option<&Path>,
) -> Result<ProjectAnchor, GiwriError> {
    resolve_anchored_project_from(explicit, std::env::current_dir().ok().as_deref())
}

/// [`resolve_anchored_project`] with the starting directory named, for the
/// reason [`resolve_project_from`] gives.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal, as [`resolve_project`] does.
pub(crate) fn resolve_anchored_project_from(
    explicit: Option<&Path>,
    invoked_from: Option<&Path>,
) -> Result<ProjectAnchor, GiwriError> {
    // Which root, and what its two refusals mean for the way it was named.
    // Composed piece by piece rather than as one branch per spelling, because
    // the *opening* below is shared and has to stay shared: the order it
    // happens in is the whole content of this function, and two copies of that
    // order are two places for it to stop being the same order.
    //
    // `unwrap_or` rather than a closure: the fallback for a working directory
    // the process cannot name is the path exactly as spelled, and the boundary
    // that requires absoluteness will say so.
    let claimed = explicit.map(|root| std::path::absolute(root).unwrap_or(root.to_path_buf()));
    // Read whichever spelling was used, because it is also where a refusal
    // about the *enclosing* project has to be located. A working directory the
    // process cannot even name resolves like one enclosed by no project: the
    // walk has nowhere to start, and the refusal below already says what to do
    // about it.
    let located = claimed.as_ref().map_or_else(
        || {
            invoked_from.map_or(String::from("."), |directory| {
                directory.display().to_string()
            })
        },
        |root| root.display().to_string(),
    );
    // The two refusals are about two different mistakes an operator makes, and
    // only an *explicit* root can tell them apart: one that will not open as a
    // directory is not there, and one that opens holding no marker has never
    // had `giwri init` run in it. A root the walk found is neither — it is the
    // absence of an enclosing project, whichever way it fails.
    let (missing, unmarked) = claimed.as_ref().map_or(
        (
            CliErrorKind::NoEnclosingProject,
            CliErrorKind::NoEnclosingProject,
        ),
        |_| {
            (
                CliErrorKind::ProjectRootMissing,
                CliErrorKind::ProjectNotInitialized,
            )
        },
    );
    // The walk finds the marker by *name*; the anchor below holds what that
    // name meant and reads the marker again through it. A root that stops being
    // a project in that interval is one the walk would not have found, so it is
    // the same refusal rather than a new one.
    let root = match claimed {
        Some(root) => root,
        None => invoked_from
            .and_then(nearest_root)
            .ok_or_else(|| GiwriError::from(CliError::new(located.clone(), unmarked.clone())))?,
    };

    // The descriptor is taken first and the marker is validated through it, and
    // that order is the whole point. Checking a pathname and opening it later
    // are two resolutions of one name, and everything between them happens to a
    // directory nobody has proved anything about: an actor able to rename or
    // replace the named root — with a symbolic link, or with another
    // initialized project — after the marker passed and before the descriptor
    // was taken makes the invocation operate on a project whose configuration
    // was never read and whose authority was never granted. The anchor the
    // caller receives is the directory that passed.
    let anchored = ProjectAnchor::open(&root)
        .map_err(|_| GiwriError::from(CliError::new(located.clone(), missing)))?;
    if anchored.read(PROJECT_MANIFEST).is_err() {
        return Err(GiwriError::from(CliError::new(located, unmarked)));
    }
    Ok(anchored)
}

/// The nearest initialized root at or above `start`.
pub(crate) fn nearest_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|candidate| candidate.join(PROJECT_MANIFEST).is_file())
        .map(Path::to_path_buf)
}

/// Opens the project root once and holds it, for every stage that would
/// otherwise resolve its pathname again.
///
/// A command that touches project state has several stages that each take a
/// *pathname*: reading the configuration that says what may be observed,
/// opening the substrate the observation is written to, and walking the bytes.
/// A component of the path renamed or replaced between any two of them makes
/// those stages describe different directories, and the result is not an
/// abstract hazard — it is a Capture whose recorded boundary and provenance
/// belong to one project and whose content belongs to another, written into a
/// third project's store. The anchor is the one resolution they all share.
///
/// # Errors
///
/// Returns [`GiwriError`] when the root cannot be opened as a directory.
#[cfg(test)]
pub(crate) fn anchor_project(project_root: &Path) -> Result<ProjectAnchor, GiwriError> {
    ProjectAnchor::open(project_root).map_err(|source| {
        GiwriError::from(CliError::new(
            project_root.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        ))
    })
}

/// Reads and parses `giwri.toml` *through* the held root.
///
/// The project's own statement of what may be observed has to come from the
/// project that is about to be observed. Reading it by pathname would let the
/// authority and the content come from two different directories, which is the
/// same seam [`anchor_project`] exists to close and would reopen at the one
/// stage that decides what the rest of the invocation is allowed to do.
///
/// # Errors
///
/// Returns [`GiwriError`] when the marker cannot be read through the anchor, is
/// not text, or is not a project document.
pub(crate) fn read_anchored_project(anchored: &ProjectAnchor) -> Result<ProjectConfig, GiwriError> {
    let located = anchored.path().join(PROJECT_MANIFEST);
    let unreadable = |source: &dyn std::fmt::Display| {
        GiwriError::from(CliError::new(
            located.display().to_string(),
            CliErrorKind::UnreadableFile(source.to_string()),
        ))
    };
    let bytes = anchored
        .read(PROJECT_MANIFEST)
        .map_err(|source| unreadable(&source))?;
    let text = String::from_utf8(bytes).map_err(|source| unreadable(&source))?;
    Ok(ProjectConfig::parse(&text)?)
}

/// States that the pathname still names the held root, or refuses.
///
/// One spelling for every stage that has to hand a pathname out, because a
/// check whose ends refused differently would be two answers to one question.
///
/// # Errors
///
/// Returns the located [`CaptureFailure::Displaced`] refusal when the pathname
/// has come to mean a different directory.
pub(crate) fn still_anchored(anchored: &ProjectAnchor) -> Result<(), GiwriError> {
    anchored
        .confirm()
        .map_err(|error| capture_refusal(anchored.path(), error))
}

/// One **admission** Capture refusal as the located machine code an operator
/// sees.
///
/// The five ways any Capture fails are delegated unchanged to
/// [`capture_refusal`], which [`still_anchored`] keeps calling: the
/// displaced-root path is a check rather than an admission, and routing it
/// through a function named for one would make it say so.
///
/// `policy` is what lets the refusal name the scope that demanded it. The
/// engine knows only the resolved value; which file to edit is the CLI's own
/// knowledge, because the CLI is where the two scopes were combined.
pub(crate) fn capture_failure(
    root: &Path,
    error: AdmissionCaptureFailure,
    policy: &PolicyProvenance,
) -> GiwriError {
    match error {
        AdmissionCaptureFailure::Capture(error) => capture_refusal(root, error),
        AdmissionCaptureFailure::UnmappedRefused { .. } => GiwriError::from(ExecError::new(
            root.display().to_string(),
            ExecErrorKind::CaptureUnmappedRefused(format!("{error}; {}", demanded_by(policy))),
        )),
    }
}

/// Which scope or scopes demanded the refusal, and where to go to change it.
fn demanded_by(policy: &PolicyProvenance) -> String {
    let mut scopes = Vec::new();
    if policy.project == UnmappedPolicy::Refuse {
        scopes.push("this project's giwri.toml states [capture] unmapped = \"refuse\"".to_owned());
    }
    if policy.local == UnmappedPolicy::Refuse {
        scopes.push(match policy.source.as_deref() {
            Some(path) => format!(
                "the machine-local configuration at {} states [capture] unmapped = \"refuse\"",
                path.display()
            ),
            // Unreachable while the only way to state `refuse` locally is to
            // write it in a file, and stated rather than unwrapped because a
            // refusal is the worst place to panic.
            None => {
                "the machine-local configuration states [capture] unmapped = \"refuse\"".to_owned()
            }
        });
    }
    format!("refusal demanded because {}", scopes.join(", and "))
}

/// One Capture refusal as the located machine code an operator sees.
fn capture_refusal(root: &Path, error: CaptureFailure) -> GiwriError {
    let location = root.display().to_string();
    let kind = match error {
        CaptureFailure::Refinement(error) => ExecErrorKind::CaptureRefinement(error.to_string()),
        CaptureFailure::Observation(error) => ExecErrorKind::CaptureObservation(error.to_string()),
        CaptureFailure::Encoding(error) => ExecErrorKind::CaptureEncoding(error.to_string()),
        CaptureFailure::Storage(error) => ExecErrorKind::CaptureStorage(error.to_string()),
        CaptureFailure::Displaced { .. } => ExecErrorKind::CaptureDisplacedRoot(error.to_string()),
    };
    GiwriError::from(ExecError::new(location, kind))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    /// Resolution finds a root by the manifest the authored grammar names, and
    /// by nothing else. The fixture writes the constant rather than a
    /// re-spelling, so deleting the constant fails to compile and changing it
    /// still resolves — a literal here would have been a second definition.
    #[test]
    fn the_project_marker_is_the_manifest_the_grammar_names() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join(PROJECT_MANIFEST), "").unwrap();
        assert!(resolve_project(Some(root.path())).is_ok());

        let other = TempDir::new().unwrap();
        fs::write(other.path().join("giwri-configuration.toml"), "").unwrap();
        assert_eq!(
            crate::error_code::code(&resolve_project(Some(other.path())).unwrap_err()),
            "project_not_initialized",
            "a file that is not the manifest does not mark a project root"
        );
    }

    #[test]
    fn an_explicit_initialized_root_resolves_to_itself_absolutely() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("giwri.toml"), "").unwrap();
        let resolved = resolve_project(Some(root.path())).unwrap();
        assert!(resolved.is_absolute());
        assert!(resolved.ends_with(root.path().file_name().unwrap()));
    }

    #[test]
    fn an_explicit_uninitialized_root_is_a_located_refusal_naming_init() {
        let root = TempDir::new().unwrap();
        let error = resolve_project(Some(root.path())).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_not_initialized");
        assert_eq!(error.location(), root.path().display().to_string());
        assert!(
            error.to_string().contains("giwri init"),
            "the refusal tells the operator what establishes a project: {error}"
        );
    }

    /// The marker is validated through the held descriptor, so the directory
    /// that passed validation is the directory the caller goes on to hold.
    ///
    /// A race cannot be staged deterministically from a unit test, so what is
    /// established here is the property that makes the race unwinnable: the
    /// anchor is opened before anything is validated, everything after is asked
    /// of it, and the two refusals still tell the operator's two mistakes
    /// apart.
    #[test]
    fn the_project_marker_is_validated_through_the_held_root() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("giwri.toml"), "").unwrap();
        let anchored = resolve_anchored_project(Some(root.path())).unwrap();
        assert!(
            format!("{anchored:?}").contains("ProjectAnchor"),
            "the held root is inspectable, so a refusal about one can name it"
        );
        assert!(anchored.path().is_absolute());
        assert!(
            anchored.read("giwri.toml").is_ok(),
            "the anchor the caller receives is the one the marker was read through"
        );
        anchored.confirm().unwrap();

        // A root that will not open as a directory is one that is not there,
        // whatever else stands at the name.
        let not_a_directory = root.path().join("giwri.toml");
        let error = resolve_anchored_project(Some(&not_a_directory)).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_root_missing");

        // A root that opens and holds no *readable* marker is uninitialized.
        let unmarked = TempDir::new().unwrap();
        fs::create_dir(unmarked.path().join("giwri.toml")).unwrap();
        let error = resolve_anchored_project(Some(unmarked.path())).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_not_initialized");
    }

    #[test]
    fn an_explicit_missing_root_is_the_existing_refusal() {
        let error = resolve_project(Some(Path::new("/nonexistent/giwri-project"))).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "project_root_missing");
    }

    /// The upward walk is exercised directly: `resolve_project(None)` reads
    /// the process working directory, which a test must not mutate (it is
    /// process-global), so the walk itself is the unit under test.
    #[test]
    fn the_walk_finds_the_nearest_initialized_ancestor() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join("giwri.toml"), "").unwrap();
        let nested = root.path().join("a").join("b");
        fs::create_dir_all(&nested).unwrap();

        assert_eq!(nearest_root(&nested).unwrap(), root.path());
        assert_eq!(nearest_root(root.path()).unwrap(), root.path());

        let outside = TempDir::new().unwrap();
        assert_eq!(nearest_root(outside.path()), None);
    }

    /// With no explicit root, resolution starts from the directory it is told
    /// the invocation stands in and returns the anchored enclosing root; with
    /// nothing enclosing it — or nowhere the process can name to start — the
    /// refusal is the absence of an enclosing project, located where the walk
    /// began.
    #[test]
    fn an_implicit_root_is_the_nearest_ancestor_of_the_starting_directory() {
        let root = TempDir::new().unwrap();
        fs::write(root.path().join(PROJECT_MANIFEST), "").unwrap();
        let nested = root.path().join("a").join("b");
        fs::create_dir_all(&nested).unwrap();
        assert_eq!(
            resolve_project_from(None, Some(&nested)).unwrap(),
            root.path()
        );

        let outside = TempDir::new().unwrap();
        let error = resolve_project_from(None, Some(outside.path())).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "no_enclosing_project");
        assert_eq!(error.location(), outside.path().display().to_string());

        let error = resolve_anchored_project_from(None, None).unwrap_err();
        assert_eq!(crate::error_code::code(&error), "no_enclosing_project");
        assert_eq!(error.location(), ".");
    }

    /// Two nested initialized roots: the nearer one wins, because the
    /// invocation is inside it.
    #[test]
    fn a_nested_project_shadows_its_enclosing_one() {
        let outer = TempDir::new().unwrap();
        fs::write(outer.path().join("giwri.toml"), "").unwrap();
        let inner = outer.path().join("vendored");
        fs::create_dir_all(&inner).unwrap();
        fs::write(inner.join("giwri.toml"), "").unwrap();

        assert_eq!(nearest_root(&inner.join("src")).unwrap(), inner);
        assert_eq!(nearest_root(outer.path()).unwrap(), outer.path());
    }
}
