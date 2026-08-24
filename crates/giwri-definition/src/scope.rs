//! The authored path-scope algebra shared by bindings, input targets, slot
//! adapters, and Capture configuration.
//!
//! Authored paths are not a glob or gitignore pattern language. A trailing
//! slash means the recursive directory scope rooted at that path; anything
//! else names one exact file. The two concrete types differ only in the
//! coordinate system they address: [`ViewPath`] addresses the absolute
//! execution view presented to a Waking, while [`CapturePattern`] addresses
//! project-relative content and therefore reuses the core [`LogicalPath`]
//! portability rules.

use giwri_core::{LogicalPath, LogicalPathError};
use std::fmt;

/// Engine-private project directories that Capture never traverses and that
/// configuration therefore may not mention.
pub const ENGINE_RESERVED_CAPTURE_SEGMENTS: [&str; 2] = [".giwri", ".git"];

/// Whether an authored path names one file or a recursive directory scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PathScope {
    /// No trailing slash: exactly one file.
    File,
    /// Trailing slash: the directory and everything beneath it.
    RecursiveDirectory,
}

impl PathScope {
    #[must_use]
    pub const fn is_recursive(self) -> bool {
        matches!(self, Self::RecursiveDirectory)
    }
}

fn split_scope(value: &str) -> (&str, PathScope) {
    value
        .strip_suffix('/')
        .map_or((value, PathScope::File), |body| {
            (body, PathScope::RecursiveDirectory)
        })
}

/// Error returned when an authored execution-view path has no single portable
/// meaning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewPathError {
    Empty,
    Relative,
    Backslash,
    ControlCharacter,
    EmptySegment,
    CurrentDirectorySegment,
    ParentTraversal,
}

impl fmt::Display for ViewPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("view path must not be empty"),
            Self::Relative => f.write_str("view path must be absolute and start with '/'"),
            Self::Backslash => f.write_str("view paths use '/' separators, not backslashes"),
            Self::ControlCharacter => f.write_str("view path must not contain control characters"),
            Self::EmptySegment => f.write_str("view path must not contain empty segments"),
            Self::CurrentDirectorySegment => {
                f.write_str("view path must not contain '.' segments; write the path directly")
            }
            Self::ParentTraversal => f.write_str("view path must not contain '..' traversal"),
        }
    }
}

impl std::error::Error for ViewPathError {}

/// An absolute path in a Summon's declared execution view, carrying its scope.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewPath {
    canonical: String,
    scope: PathScope,
}

impl ViewPath {
    /// Creates an execution-view path from its authored text.
    ///
    /// # Errors
    ///
    /// Returns [`ViewPathError`] when `value` is empty, relative, uses
    /// backslashes or control characters, or contains empty, `.`, or `..`
    /// segments.
    pub fn new(value: impl AsRef<str>) -> Result<Self, ViewPathError> {
        Self::validated(value.as_ref())
    }

    fn validated(value: &str) -> Result<Self, ViewPathError> {
        if value.is_empty() {
            return Err(ViewPathError::Empty);
        }
        let Some(rest) = value.strip_prefix('/') else {
            return Err(ViewPathError::Relative);
        };
        if value.contains('\\') {
            return Err(ViewPathError::Backslash);
        }
        if value.chars().any(char::is_control) {
            return Err(ViewPathError::ControlCharacter);
        }
        if rest.is_empty() {
            return Ok(Self {
                canonical: "/".to_owned(),
                scope: PathScope::RecursiveDirectory,
            });
        }

        let (body, scope) = split_scope(rest);
        let mut segments = Vec::new();
        for segment in body.split('/') {
            match segment {
                "" => return Err(ViewPathError::EmptySegment),
                "." => return Err(ViewPathError::CurrentDirectorySegment),
                ".." => return Err(ViewPathError::ParentTraversal),
                other => segments.push(other),
            }
        }

        let suffix = if scope.is_recursive() { "/" } else { "" };
        Ok(Self {
            canonical: format!("/{}{suffix}", segments.join("/")),
            scope,
        })
    }

    /// The canonical authored text, including the trailing slash of a
    /// recursive directory scope.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.canonical
    }

    #[must_use]
    pub const fn scope(&self) -> PathScope {
        self.scope
    }
}

impl fmt::Display for ViewPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical)
    }
}

/// Error returned when a Capture include/exclude entry is not a usable scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CapturePatternError {
    Empty,
    Path(LogicalPathError),
    EngineReserved(&'static str),
}

impl fmt::Display for CapturePatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("capture pattern must not be empty"),
            Self::Path(error) => write!(f, "capture pattern is not a portable path: {error}"),
            Self::EngineReserved(segment) => write!(
                f,
                "'{segment}' is excluded by the engine regardless of configuration and must not be listed"
            ),
        }
    }
}

impl std::error::Error for CapturePatternError {}

/// A project-relative Capture boundary entry with its scope.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CapturePattern {
    path: LogicalPath,
    scope: PathScope,
}

impl CapturePattern {
    /// Creates a Capture boundary entry from its authored text.
    ///
    /// # Errors
    ///
    /// Returns [`CapturePatternError`] when `value` is empty, is not a
    /// portable relative [`LogicalPath`], or names an engine-reserved
    /// directory that configuration cannot govern.
    pub fn new(value: impl AsRef<str>) -> Result<Self, CapturePatternError> {
        Self::validated(value.as_ref())
    }

    fn validated(value: &str) -> Result<Self, CapturePatternError> {
        if value.is_empty() {
            return Err(CapturePatternError::Empty);
        }
        let (body, scope) = split_scope(value);
        let path = LogicalPath::new(body).map_err(CapturePatternError::Path)?;

        let first = path.as_str().split('/').next().unwrap_or_default();
        for reserved in ENGINE_RESERVED_CAPTURE_SEGMENTS {
            if first == reserved {
                return Err(CapturePatternError::EngineReserved(reserved));
            }
        }
        Ok(Self { path, scope })
    }

    /// The canonical project-relative path, without any trailing slash.
    #[must_use]
    pub const fn path(&self) -> &LogicalPath {
        &self.path
    }

    #[must_use]
    pub const fn scope(&self) -> PathScope {
        self.scope
    }
}

impl fmt::Display for CapturePattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.scope.is_recursive() { "/" } else { "" };
        write!(f, "{}{suffix}", self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_paths_carry_the_trailing_slash_scope() {
        let file = ViewPath::new("/results/report.json").unwrap();
        assert_eq!(file.as_str(), "/results/report.json");
        assert_eq!(file.scope(), PathScope::File);
        assert!(!file.scope().is_recursive());

        let directory = ViewPath::new("/workspace/generated/").unwrap();
        assert_eq!(directory.to_string(), "/workspace/generated/");
        assert_eq!(directory.scope(), PathScope::RecursiveDirectory);
        assert!(directory.scope().is_recursive());

        let root = ViewPath::new("/").unwrap();
        assert_eq!(root.as_str(), "/");
        assert_eq!(root.scope(), PathScope::RecursiveDirectory);
    }

    #[test]
    fn view_paths_reject_non_portable_shapes() {
        assert_eq!(ViewPath::new(""), Err(ViewPathError::Empty));
        assert_eq!(ViewPath::new("workspace/"), Err(ViewPathError::Relative));
        assert_eq!(ViewPath::new(r"/a\b"), Err(ViewPathError::Backslash));
        assert_eq!(
            ViewPath::new("/a\u{0000}b"),
            Err(ViewPathError::ControlCharacter)
        );
        assert_eq!(ViewPath::new("//a"), Err(ViewPathError::EmptySegment));
        assert_eq!(ViewPath::new("/a//b"), Err(ViewPathError::EmptySegment));
        assert_eq!(
            ViewPath::new("/a/./b"),
            Err(ViewPathError::CurrentDirectorySegment)
        );
        assert_eq!(
            ViewPath::new("/a/../b"),
            Err(ViewPathError::ParentTraversal)
        );
    }

    #[test]
    fn view_path_error_messages_are_stable() {
        assert_eq!(
            ViewPathError::Empty.to_string(),
            "view path must not be empty"
        );
        assert_eq!(
            ViewPathError::Relative.to_string(),
            "view path must be absolute and start with '/'"
        );
        assert_eq!(
            ViewPathError::Backslash.to_string(),
            "view paths use '/' separators, not backslashes"
        );
        assert_eq!(
            ViewPathError::ControlCharacter.to_string(),
            "view path must not contain control characters"
        );
        assert_eq!(
            ViewPathError::EmptySegment.to_string(),
            "view path must not contain empty segments"
        );
        assert_eq!(
            ViewPathError::CurrentDirectorySegment.to_string(),
            "view path must not contain '.' segments; write the path directly"
        );
        assert_eq!(
            ViewPathError::ParentTraversal.to_string(),
            "view path must not contain '..' traversal"
        );
    }

    #[test]
    fn capture_patterns_are_relative_scoped_paths() {
        let directory = CapturePattern::new("src/").unwrap();
        assert_eq!(directory.path().as_str(), "src");
        assert_eq!(directory.scope(), PathScope::RecursiveDirectory);
        assert_eq!(directory.to_string(), "src/");

        let file = CapturePattern::new("Cargo.toml").unwrap();
        assert_eq!(file.scope(), PathScope::File);
        assert_eq!(file.to_string(), "Cargo.toml");

        let nested = CapturePattern::new("src/generated/").unwrap();
        assert_eq!(nested.path().as_str(), "src/generated");
    }

    #[test]
    fn capture_patterns_reject_empty_absolute_and_engine_reserved_entries() {
        assert_eq!(CapturePattern::new(""), Err(CapturePatternError::Empty));
        assert_eq!(
            CapturePattern::new("/"),
            Err(CapturePatternError::Path(LogicalPathError::Empty))
        );
        assert_eq!(
            CapturePattern::new("/src"),
            Err(CapturePatternError::Path(LogicalPathError::Absolute))
        );
        assert_eq!(
            CapturePattern::new(".giwri/"),
            Err(CapturePatternError::EngineReserved(".giwri"))
        );
        assert_eq!(
            CapturePattern::new(".git/objects/"),
            Err(CapturePatternError::EngineReserved(".git"))
        );
        assert!(CapturePattern::new("src/.gitignore").is_ok());
    }

    #[test]
    fn capture_pattern_error_messages_are_stable() {
        assert_eq!(
            CapturePatternError::Empty.to_string(),
            "capture pattern must not be empty"
        );
        assert_eq!(
            CapturePatternError::Path(LogicalPathError::Absolute).to_string(),
            "capture pattern is not a portable path: logical path must be relative"
        );
        assert_eq!(
            CapturePatternError::EngineReserved(".git").to_string(),
            "'.git' is excluded by the engine regardless of configuration and must not be listed"
        );
    }
}
