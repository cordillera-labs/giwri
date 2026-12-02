//! Which declared entries one invocation selects.
//!
//! An invocation either names entries explicitly or, when the Ritual
//! declares exactly one, selects it automatically. The rule is resolved
//! before admission and creates no Activation identity; how the selection
//! was made is recorded on the effective configuration snapshot.

use giwri_grammar::Name;
use std::collections::BTreeSet;

/// Whether an invocation's effective entry selection came from an explicit
/// choice or the automatic one-entry rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntrySelectionSource {
    /// The invocation explicitly named one or more entries.
    Explicit,
    /// A sole declared entry was selected automatically.
    AutomaticSoleEntry,
}

/// A root-entry selection that does not resolve against a Ritual's declared
/// entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntrySelectionError {
    /// An explicit choice is not one of the declared entries.
    UndeclaredEntry(Name),
    /// Several entries exist, but the invocation did not choose any.
    NoEntrySelected(BTreeSet<Name>),
}

/// Resolves the invocation's explicit entries, or the automatic sole-entry
/// rule, against the Ritual's declared entry set.
///
/// # Errors
///
/// Returns [`EntrySelectionError`] when an explicit entry is undeclared or
/// multiple entries require an explicit invocation choice.
pub fn resolve_entry_selection(
    declared: &BTreeSet<Name>,
    selected: &BTreeSet<Name>,
) -> Result<BTreeSet<Name>, EntrySelectionError> {
    for name in selected {
        if !declared.contains(name) {
            return Err(EntrySelectionError::UndeclaredEntry(name.clone()));
        }
    }
    if !selected.is_empty() {
        return Ok(declared
            .iter()
            .filter(|name| selected.contains(*name))
            .cloned()
            .collect());
    }
    let mut entries = declared.iter();
    match (entries.next(), entries.next()) {
        (Some(sole), None) => Ok(BTreeSet::from([sole.clone()])),
        _ => Err(EntrySelectionError::NoEntrySelected(declared.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(values: &[&str]) -> BTreeSet<Name> {
        values
            .iter()
            .map(|value| Name::new(*value).unwrap())
            .collect()
    }

    #[test]
    fn a_sole_entry_is_selected_automatically_and_several_require_a_choice() {
        assert_eq!(
            resolve_entry_selection(&names(&["a"]), &BTreeSet::new()),
            Ok(names(&["a"]))
        );
        assert_eq!(
            resolve_entry_selection(&names(&["a", "b"]), &BTreeSet::new()),
            Err(EntrySelectionError::NoEntrySelected(names(&["a", "b"])))
        );
    }

    #[test]
    fn an_explicit_choice_selects_only_declared_entries() {
        assert_eq!(
            resolve_entry_selection(&names(&["a", "b", "c"]), &names(&["c", "a"])),
            Ok(names(&["a", "c"]))
        );
        assert_eq!(
            resolve_entry_selection(&names(&["a"]), &names(&["z"])),
            Err(EntrySelectionError::UndeclaredEntry(
                Name::new("z").unwrap()
            ))
        );
    }
}
