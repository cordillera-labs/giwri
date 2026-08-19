use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// Canonical workflow-visible logical path.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct LogicalPath(String);

/// Error returned when a logical path cannot have one portable identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicalPathError {
    Empty,
    Absolute,
    DrivePrefix,
    EmptySegment,
    ParentTraversal,
    Backslash,
    ControlCharacter,
}

impl fmt::Display for LogicalPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("logical path must not be empty"),
            Self::Absolute => f.write_str("logical path must be relative"),
            Self::DrivePrefix => {
                f.write_str("logical path must not contain a Windows drive prefix")
            }
            Self::EmptySegment => f.write_str("logical path must not contain empty segments"),
            Self::ParentTraversal => f.write_str("logical path must not contain '..' traversal"),
            Self::Backslash => f.write_str("logical paths use '/' separators, not backslashes"),
            Self::ControlCharacter => {
                f.write_str("logical path must not contain control characters")
            }
        }
    }
}

impl std::error::Error for LogicalPathError {}

impl LogicalPath {
    /// Creates a portable, canonical workflow-visible path.
    ///
    /// # Errors
    ///
    /// Returns [`LogicalPathError`] when `value` is empty, absolute,
    /// non-portable, or cannot be reduced to a safe canonical relative path.
    pub fn new(value: impl AsRef<str>) -> Result<Self, LogicalPathError> {
        let value = value.as_ref();
        if value.is_empty() {
            return Err(LogicalPathError::Empty);
        }
        if value.starts_with('/') {
            return Err(LogicalPathError::Absolute);
        }
        if has_windows_drive_prefix(value) {
            return Err(LogicalPathError::DrivePrefix);
        }
        if value.contains('\\') {
            return Err(LogicalPathError::Backslash);
        }
        if value.chars().any(char::is_control) {
            return Err(LogicalPathError::ControlCharacter);
        }

        let mut canonical = Vec::new();
        for segment in value.split('/') {
            match segment {
                "" => return Err(LogicalPathError::EmptySegment),
                "." => {}
                ".." => return Err(LogicalPathError::ParentTraversal),
                other => canonical.push(other),
            }
        }
        if canonical.is_empty() {
            return Err(LogicalPathError::Empty);
        }
        Ok(Self(canonical.join("/")))
    }

    pub(crate) fn from_canonical_static(value: &'static str) -> Self {
        Self(value.to_owned())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

impl fmt::Display for LogicalPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for LogicalPath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::new(value).map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logical_paths_are_relative_portable_and_canonical() {
        assert_eq!(LogicalPath::new(""), Err(LogicalPathError::Empty));
        assert_eq!(LogicalPath::new("/root"), Err(LogicalPathError::Absolute));
        assert_eq!(
            LogicalPath::new("C:/root"),
            Err(LogicalPathError::DrivePrefix)
        );
        assert_eq!(
            LogicalPath::new("z:relative"),
            Err(LogicalPathError::DrivePrefix)
        );
        assert_eq!(
            LogicalPath::new("a//b"),
            Err(LogicalPathError::EmptySegment)
        );
        assert_eq!(
            LogicalPath::new("a/../b"),
            Err(LogicalPathError::ParentTraversal)
        );
        assert_eq!(LogicalPath::new(r"a\b"), Err(LogicalPathError::Backslash));
        assert_eq!(
            LogicalPath::new("a\u{0000}b"),
            Err(LogicalPathError::ControlCharacter)
        );
        assert_eq!(LogicalPath::new("./"), Err(LogicalPathError::EmptySegment));
        assert_eq!(LogicalPath::new("."), Err(LogicalPathError::Empty));

        let path = LogicalPath::new("a/./b").unwrap();
        assert_eq!(path.as_str(), "a/b");
        assert_eq!(path.to_string(), "a/b");
        assert_eq!(serde_json::to_string(&path).unwrap(), "\"a/b\"");
        assert_eq!(
            serde_json::from_str::<LogicalPath>("\"a/./b\"").unwrap(),
            path
        );
    }

    #[test]
    fn path_error_messages_are_stable() {
        assert_eq!(
            LogicalPathError::Empty.to_string(),
            "logical path must not be empty"
        );
        assert_eq!(
            LogicalPathError::Absolute.to_string(),
            "logical path must be relative"
        );
        assert_eq!(
            LogicalPathError::DrivePrefix.to_string(),
            "logical path must not contain a Windows drive prefix"
        );
        assert_eq!(
            LogicalPathError::EmptySegment.to_string(),
            "logical path must not contain empty segments"
        );
        assert_eq!(
            LogicalPathError::ParentTraversal.to_string(),
            "logical path must not contain '..' traversal"
        );
        assert_eq!(
            LogicalPathError::Backslash.to_string(),
            "logical paths use '/' separators, not backslashes"
        );
        assert_eq!(
            LogicalPathError::ControlCharacter.to_string(),
            "logical path must not contain control characters"
        );
    }

    #[test]
    fn deserialization_cannot_bypass_path_validation() {
        assert!(serde_json::from_str::<LogicalPath>("42").is_err());

        let absolute = serde_json::from_str::<LogicalPath>("\"/root\"").unwrap_err();
        assert!(
            absolute
                .to_string()
                .contains("logical path must be relative")
        );

        let drive = serde_json::from_str::<LogicalPath>("\"C:/root\"").unwrap_err();
        assert!(
            drive
                .to_string()
                .contains("logical path must not contain a Windows drive prefix")
        );

        let traversal = serde_json::from_str::<LogicalPath>("\"a/../b\"").unwrap_err();
        assert!(
            traversal
                .to_string()
                .contains("logical path must not contain '..' traversal")
        );
    }
}
