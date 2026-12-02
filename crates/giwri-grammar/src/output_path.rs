//! A slot of one producer, optionally projected through required JSON object
//! fields: the path an outcome's value selector reads.

use crate::Name;

/// A slot of the source Summon, optionally projected through required JSON
/// object fields. It does not repeat the producer's name in authored syntax.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct OutputPath {
    pub slot: Name,
    pub fields: Vec<Name>,
}

impl OutputPath {
    /// Parse `slot[.required_field...]` without resolving the slot's shape.
    ///
    /// # Errors
    ///
    /// Refuses empty or noncanonical path components.
    pub fn parse(text: &str) -> std::result::Result<Self, crate::NameError> {
        let mut names = text.split('.').map(Name::new);
        // `str::split` always yields at least one item, including for the
        // empty string; no absent-first-component recovery is possible here.
        let slot = names.next().unwrap_or(Err(crate::NameError::Empty))?;
        let fields = names.collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Self { slot, fields })
    }
}

/// `slot[.field...]`, the authored spelling [`OutputPath::parse`] reads.
impl std::fmt::Display for OutputPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.slot.as_str())?;
        for field in &self.fields {
            write!(f, ".{}", field.as_str())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_names_its_slot_and_then_its_required_fields() {
        let path = OutputPath::parse("verdict.score.value").unwrap();
        assert_eq!(path.slot.as_str(), "verdict");
        assert_eq!(
            path.fields.iter().map(Name::as_str).collect::<Vec<_>>(),
            ["score", "value"]
        );
        assert_eq!(OutputPath::parse("verdict").unwrap().fields, Vec::new());
        assert!(OutputPath::parse("").is_err());
        assert!(OutputPath::parse("verdict..value").is_err());
    }

    #[test]
    fn a_path_displays_as_the_spelling_it_parses_from() {
        for spelled in ["verdict", "verdict.score.value"] {
            assert_eq!(OutputPath::parse(spelled).unwrap().to_string(), spelled);
        }
    }
}
