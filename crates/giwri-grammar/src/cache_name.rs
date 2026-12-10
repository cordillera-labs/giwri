//! The name of a reusable cache a `cache` binding selects.
//!
//! A cache name is an authored [`Name`] and one thing more: it is the name of
//! a directory, `.giwri/cache/<name>`, so it is exactly one path component.
//! [`Name`] already refuses `.` — and with it `.` and `..` — so what is added
//! here is the separator.

use crate::name::{Name, NameError};
use std::fmt;
use std::str::FromStr;

/// Why a value cannot name a cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheNameError {
    /// Not an authored name at all.
    Name(NameError),
    /// A `/`, which would make the name more than one path component.
    PathSeparator,
}

impl fmt::Display for CacheNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(error) => error.fmt(f),
            Self::PathSeparator => f.write_str(
                "a cache name must not contain '/': it names one path component beneath \
                 .giwri/cache",
            ),
        }
    }
}

impl std::error::Error for CacheNameError {}

/// The project-local name of one reusable cache.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CacheName(Name);

impl CacheName {
    /// Validates `value` as a cache name.
    ///
    /// # Errors
    ///
    /// Returns [`CacheNameError::Name`] when `value` is not an authored name,
    /// and [`CacheNameError::PathSeparator`] when it holds a `/`.
    pub fn new(value: impl Into<String>) -> Result<Self, CacheNameError> {
        let name = Name::new(value).map_err(CacheNameError::Name)?;
        if name.as_str().contains('/') {
            return Err(CacheNameError::PathSeparator);
        }
        Ok(Self(name))
    }

    /// The name as authored.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl fmt::Display for CacheName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CacheName {
    type Err = CacheNameError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::name::NameError;

    #[test]
    fn a_cache_name_is_one_authored_name_and_one_path_component() {
        let name = CacheName::new("cargo-target").expect("an ordinary authored name");
        assert_eq!(name.as_str(), "cargo-target");
        assert_eq!(name.to_string(), "cargo-target");
        assert_eq!("cargo-target".parse::<CacheName>(), Ok(name));
    }

    #[test]
    fn a_cache_name_refuses_what_would_leave_its_directory() {
        for (value, refusal) in [
            ("a/b", CacheNameError::PathSeparator),
            ("/", CacheNameError::PathSeparator),
            (".", CacheNameError::Name(NameError::DottedSeparator)),
            ("..", CacheNameError::Name(NameError::DottedSeparator)),
            ("", CacheNameError::Name(NameError::Empty)),
            ("a b", CacheNameError::Name(NameError::Whitespace)),
            ("a\u{0}b", CacheNameError::Name(NameError::ControlCharacter)),
        ] {
            assert_eq!(CacheName::new(value), Err(refusal.clone()), "{value:?}");
            assert!(!refusal.to_string().is_empty());
        }
        assert!(
            CacheNameError::PathSeparator
                .to_string()
                .contains("one path component")
        );
    }
}
