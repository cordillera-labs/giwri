//! The authored path scopes shared by bindings, input targets, slot adapters,
//! and Capture configuration.
//!
//! An authored path names one **node**, and its scope is that node together
//! with everything beneath it — for a node that turns out to be a file, that
//! is just the file, because nothing is beneath it. There is no second scope
//! form to choose between, so the trailing slash carries no meaning: `src` and
//! `src/` name the same node. It is accepted because authors trained on
//! gitignore will write it, and it is *semantically inert*.
//!
//! Whether a node is a file or a directory is never encoded in its spelling.
//! Where a value is involved it follows from the declared slot kind, and for a
//! view binding it follows from the captured tree the view is materialized
//! from — facts about content, settled where content is settled, rather than
//! punctuation the author has to keep in agreement with them.
//!
//! Both types therefore carry two spellings of one path, which is the settled
//! two-layer split made concrete: the authored spelling, digested verbatim by
//! the normalized document record because that record *is* the authored
//! document's identity, and the canonical node form, used by every semantic
//! comparison and by the elaborated graph. The two types differ only in the
//! coordinate system they address: [`ViewPath`] addresses the absolute
//! execution view presented to a Waking, while [`CapturePattern`] addresses
//! project-relative content and therefore reuses the core [`LogicalPath`]
//! portability rules.
//!
//! The two engine-reserved project-root names this module refuses are not
//! defined here: they live in `giwri_domain::reserved`, which states them on
//! the engine's own authority, and reach the authored surface through
//! [`crate::vocabulary::reserved`]. The re-export below keeps the array at its
//! existing public path.

use giwri_domain::{LogicalPath, LogicalPathError};
use std::fmt;

/// Engine-private project directories that Capture never traverses and that
/// configuration therefore may not mention.
///
/// Defined by [`giwri_domain`], which states the fact on the engine's own
/// authority, and re-exported here as vocabulary the authored files respect.
/// [`crate::vocabulary::reserved`] is where an authored-surface reader finds
/// it, beside the rest of the grammar.
pub use giwri_domain::ENGINE_RESERVED_CAPTURE_SEGMENTS;

/// The path body without the inert trailing slash an author may have written.
fn node_body(value: &str) -> &str {
    value.strip_suffix('/').unwrap_or(value)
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

/// An absolute path naming one node of a Summon's declared execution view.
///
/// Two spellings of one path are recoverable, and which one a caller wants is
/// always a question of which identity layer it is speaking for:
/// [`Self::to_authored`] is what the author wrote, and is what the normalized
/// document record digests; [`Self::as_node`] is the canonical node, without
/// the inert trailing slash, and is what every semantic comparison and the
/// elaborated graph use. They differ by exactly one character, so only the
/// node and the author's punctuation are stored.
///
/// Equality is over both, so a value can always be rendered back as it was
/// authored; code asking whether two declarations address the same node asks
/// [`crate::path_overlap::containment`], which compares nodes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ViewPath {
    node: String,
    /// Whether the author wrote the inert trailing slash. Never set for the
    /// root, whose node spelling already is its separator.
    slashed: bool,
}

impl ViewPath {
    /// Creates an execution-view path from its authored text.
    ///
    /// A trailing slash is accepted and preserved, and names the same node as
    /// the same path without it.
    ///
    /// # Errors
    ///
    /// Returns [`ViewPathError`] when `value` is empty, relative, uses
    /// backslashes or control characters, or contains empty, `.`, or `..`
    /// segments.
    pub fn new(value: impl AsRef<str>) -> Result<Self, ViewPathError> {
        Self::validated(value.as_ref())
    }

    /// The execution view's own root, which every other path descends from.
    ///
    /// The root has no authored trailing-slash spelling to preserve: its node
    /// already is its separator.
    #[must_use]
    pub fn root() -> Self {
        Self {
            node: "/".to_owned(),
            slashed: false,
        }
    }

    fn validated(value: &str) -> Result<Self, ViewPathError> {
        if value.is_empty() {
            return Err(ViewPathError::Empty);
        }
        // Separator style is diagnosed before absoluteness: a Windows-style
        // path is not a relative path that happens to lack a leading slash,
        // and telling its author to prepend '/' would send them to a path that
        // still cannot mean anything here.
        if value.contains('\\') {
            return Err(ViewPathError::Backslash);
        }
        let Some(rest) = value.strip_prefix('/') else {
            return Err(ViewPathError::Relative);
        };
        if value.chars().any(char::is_control) {
            return Err(ViewPathError::ControlCharacter);
        }
        if rest.is_empty() {
            return Ok(Self::root());
        }

        let mut segments = Vec::new();
        for segment in node_body(rest).split('/') {
            match segment {
                "" => return Err(ViewPathError::EmptySegment),
                "." => return Err(ViewPathError::CurrentDirectorySegment),
                ".." => return Err(ViewPathError::ParentTraversal),
                other => segments.push(other),
            }
        }

        Ok(Self {
            node: format!("/{}", segments.join("/")),
            slashed: rest.ends_with('/'),
        })
    }

    /// The path exactly as authored, trailing slash and all.
    #[must_use]
    pub fn to_authored(&self) -> String {
        self.to_string()
    }

    /// The canonical node this path names, without the inert trailing slash.
    #[must_use]
    pub fn as_node(&self) -> &str {
        &self.node
    }
}

impl fmt::Display for ViewPath {
    /// Renders the authored spelling, so a diagnostic quotes the line the
    /// author has open rather than a respelling of it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.slashed { "/" } else { "" };
        write!(f, "{}{suffix}", self.node)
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

/// A project-relative Capture boundary entry naming one node.
///
/// The same two spellings [`ViewPath`] carries, for the same reason:
/// [`Self::to_authored`] is what the author wrote, and [`Self::path`] is the
/// canonical node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CapturePattern {
    path: LogicalPath,
    /// Whether the author wrote the inert trailing slash.
    slashed: bool,
}

impl CapturePattern {
    /// Creates a Capture boundary entry from its authored text.
    ///
    /// A trailing slash is accepted and preserved, and names the same node as
    /// the same path without it: include and exclude entries read like the
    /// gitignore lines authors are used to writing, without the trailing
    /// slash meaning anything different here.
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
        let path = LogicalPath::new(node_body(value)).map_err(CapturePatternError::Path)?;

        let first = path.as_str().split('/').next().unwrap_or_default();
        for reserved in ENGINE_RESERVED_CAPTURE_SEGMENTS {
            if first == reserved {
                return Err(CapturePatternError::EngineReserved(reserved));
            }
        }
        Ok(Self {
            path,
            slashed: value.ends_with('/'),
        })
    }

    /// The canonical project-relative node, without any trailing slash.
    #[must_use]
    pub const fn path(&self) -> &LogicalPath {
        &self.path
    }

    /// The entry exactly as authored, trailing slash and all.
    #[must_use]
    pub fn to_authored(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for CapturePattern {
    /// Renders the authored spelling, so a warning quotes the entry the author
    /// wrote.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let suffix = if self.slashed { "/" } else { "" };
        write!(f, "{}{suffix}", self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The named root and the parsed one are the same value, so a caller that
    /// needs the root never has to reach for a fallible parse to get it.
    #[test]
    fn the_named_root_is_the_parsed_root() {
        assert_eq!(ViewPath::root(), ViewPath::new("/").unwrap());
        assert_eq!(ViewPath::root().as_node(), "/");
        assert_eq!(ViewPath::root().to_authored(), "/");
    }

    /// The trailing slash is preserved for the authoring layer and dropped
    /// for the semantic one; it never selects between two kinds of scope.
    #[test]
    fn view_paths_keep_the_authored_spelling_and_canonicalize_the_node() {
        let plain = ViewPath::new("/results/report.json").unwrap();
        assert_eq!(plain.to_authored(), "/results/report.json");
        assert_eq!(plain.as_node(), "/results/report.json");

        let slashed = ViewPath::new("/workspace/generated/").unwrap();
        assert_eq!(slashed.to_string(), "/workspace/generated/");
        assert_eq!(slashed.as_node(), "/workspace/generated");

        let unslashed = ViewPath::new("/workspace/generated").unwrap();
        assert_eq!(
            unslashed.as_node(),
            slashed.as_node(),
            "both spellings name one node"
        );
        assert_ne!(
            unslashed, slashed,
            "while the authored spelling still tells them apart for the normalized record"
        );

        let root = ViewPath::new("/").unwrap();
        assert_eq!(root.to_authored(), "/");
        assert_eq!(root.as_node(), "/");
    }

    #[test]
    fn view_paths_reject_non_portable_shapes() {
        assert_eq!(ViewPath::new(""), Err(ViewPathError::Empty));
        assert_eq!(ViewPath::new("workspace/"), Err(ViewPathError::Relative));
        assert_eq!(ViewPath::new(r"/a\b"), Err(ViewPathError::Backslash));
        assert_eq!(
            ViewPath::new(r"workspace\generated"),
            Err(ViewPathError::Backslash),
            "a Windows-style path is diagnosed by its separators, not sent to add a leading '/'"
        );
        assert_eq!(ViewPath::new(r"C:\dist"), Err(ViewPathError::Backslash));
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
    fn capture_patterns_are_relative_nodes_written_either_way() {
        let slashed = CapturePattern::new("src/").unwrap();
        assert_eq!(slashed.path().as_str(), "src");
        assert_eq!(slashed.to_authored(), "src/");
        assert_eq!(slashed.to_string(), "src/");

        let unslashed = CapturePattern::new("src").unwrap();
        assert_eq!(
            unslashed.path(),
            slashed.path(),
            "a gitignore-style trailing slash names the same node"
        );
        assert_eq!(unslashed.to_string(), "src");

        let file = CapturePattern::new("Cargo.toml").unwrap();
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
