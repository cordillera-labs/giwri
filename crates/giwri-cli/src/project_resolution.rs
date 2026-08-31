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
use std::path::{Path, PathBuf};

/// The file whose presence marks an initialized project root.
const PROJECT_MARKER: &str = "giwri.toml";

/// The initialized project root this invocation operates on.
///
/// # Errors
///
/// Returns [`GiwriError`] locating the refusal: an explicit root that is not
/// an existing directory or is not initialized, or — with none given — no
/// initialized root here or in any ancestor of the working directory.
pub fn resolve_project(explicit: Option<&Path>) -> Result<PathBuf, GiwriError> {
    if let Some(root) = explicit {
        if !root.is_dir() {
            return Err(GiwriError::from(CliError::new(
                root.display().to_string(),
                CliErrorKind::ProjectRootMissing,
            )));
        }
        if !root.join(PROJECT_MARKER).is_file() {
            return Err(GiwriError::from(CliError::new(
                root.display().to_string(),
                CliErrorKind::ProjectNotInitialized,
            )));
        }
        // `unwrap_or` rather than a closure: the fallback for a working
        // directory the process cannot name is the path exactly as spelled,
        // and the boundary that requires absoluteness will say so.
        return Ok(std::path::absolute(root).unwrap_or(root.to_path_buf()));
    }

    // A working directory the process cannot even name resolves like one
    // enclosed by no project: the walk has nowhere to start, and the refusal
    // below already says what to do about it.
    let invoked_from = std::env::current_dir().ok();
    let located = invoked_from
        .as_ref()
        .map_or(String::from("."), |directory| {
            directory.display().to_string()
        });
    invoked_from
        .as_deref()
        .and_then(nearest_root)
        .ok_or_else(|| GiwriError::from(CliError::new(located, CliErrorKind::NoEnclosingProject)))
}

/// The nearest initialized root at or above `start`.
pub(crate) fn nearest_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|candidate| candidate.join(PROJECT_MARKER).is_file())
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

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
