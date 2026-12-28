//! What membership one expansion site decides from its collection.
//!
//! The decision is a pure function of the preserved collection and the site's
//! authored `key` (`docs/mapped-expansion-runtime-semantics.md`, "Deciding the
//! membership"), so a resumed run that finds no recorded instance decides the
//! same thing again.

use crate::DispositionDetail;
use crate::observed_condition::project;
use giwri_domain::CanonicalJson;
use giwri_grammar::Name;
use giwri_ritual::MAX_EXPANSION_POPULATION;
use std::collections::HashSet;

/// The mapped key of every member, in the collection's own order.
///
/// # Errors
///
/// The detail of the site's `contract_failed` result: too many elements, or
/// the first element in source order whose key is missing, is not a string,
/// or repeats an earlier one.
pub fn decide_membership<'a>(
    elements: &'a [CanonicalJson],
    key: &Name,
) -> Result<Vec<&'a str>, DispositionDetail> {
    let members = count(elements.len());
    if u64::from(members) > MAX_EXPANSION_POPULATION {
        return Err(DispositionDetail::population_limit_exceeded(members));
    }
    let field = std::slice::from_ref(key);
    let mut seen = HashSet::with_capacity(elements.len());
    elements
        .iter()
        .enumerate()
        .map(|(index, element)| {
            let mapped = project(element, field)
                .and_then(CanonicalJson::text)
                .ok_or_else(|| DispositionDetail::mapped_key_invalid(count(index)))?;
            if seen.insert(mapped) {
                Ok(mapped)
            } else {
                Err(DispositionDetail::mapped_key_duplicate(count(index)))
            }
        })
        .collect()
}

/// A count as evidence carries it. No collection the engine can hold in
/// memory reaches the bound.
fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide(text: &str) -> Result<Vec<String>, DispositionDetail> {
        let collection = CanonicalJson::parse(text.as_bytes()).unwrap();
        decide_membership(collection.items().unwrap(), &Name::new("id").unwrap())
            .map(|keys| keys.into_iter().map(str::to_owned).collect())
    }

    #[test]
    fn every_element_is_one_member_in_source_order() {
        assert_eq!(decide("[]").unwrap(), Vec::<String>::new());
        assert_eq!(
            decide(r#"[{"id":"b","n":1},{"id":"a","n":1},{"id":""},{"id":"../x"}]"#).unwrap(),
            ["b", "a", "", "../x"]
        );
    }

    #[test]
    fn the_first_element_without_a_usable_key_fails_the_site() {
        for element in [r#"{"n":1}"#, r#"{"id":7}"#, r#"{"id":null}"#, "3", "[]"] {
            let text = format!(r#"[{{"id":"a"}},{element},{{"id":"a"}}]"#);
            assert_eq!(
                decide(&text),
                Err(DispositionDetail::mapped_key_invalid(1)),
                "{element}"
            );
        }
    }

    #[test]
    fn the_first_repeated_key_fails_the_site() {
        assert_eq!(
            decide(r#"[{"id":"a"},{"id":"b"},{"id":"a","n":2},{"n":1}]"#),
            Err(DispositionDetail::mapped_key_duplicate(2))
        );
    }

    #[test]
    fn a_population_past_the_limit_fails_before_its_elements_are_read() {
        let of = |n: usize| {
            CanonicalJson::array((0..n).map(|index| {
                CanonicalJson::object_of_distinct_members(vec![(
                    "id".to_owned(),
                    CanonicalJson::string(index.to_string()),
                )])
            }))
        };
        let key = Name::new("id").unwrap();
        let limit = usize::try_from(MAX_EXPANSION_POPULATION).unwrap();
        let full = of(limit);
        assert_eq!(
            decide_membership(full.items().unwrap(), &key)
                .unwrap()
                .len(),
            limit
        );
        let over = CanonicalJson::array(vec![CanonicalJson::null(); limit + 1]);
        assert_eq!(
            decide_membership(over.items().unwrap(), &key),
            Err(DispositionDetail::population_limit_exceeded(1_001))
        );
    }
}
