//! The name of a reusable cache a `cache` binding selects.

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
