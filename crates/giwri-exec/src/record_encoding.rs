//! The canonical body frame the pre-Waking dataflow records share.
//!
//! Three record families are written here — `ResolvedInputSet`,
//! `InputConflict`, and `TerminalDisposition` — and all three are ordinary
//! canonical CAS values under [`giwri_definition::CanonicalJson`], the one JCS
//! encoder in the workspace. This module adds nothing to that encoder: it
//! supplies the two shapes every body in this crate needs — a named member, and
//! a top-level object already carrying the layout schema marker — so the three
//! modules above it state their own fields and nothing else.
//!
//! It exists rather than being inlined into one of those modules because the
//! frame belongs to none of them in particular. It is deliberately tiny and
//! deliberately closed: a body's *content* is always written where that body's
//! meaning lives.
//!
//! # No decoder here, and why
//!
//! These bodies are written and preserved; nothing in this slice reads one back
//! into a value. `giwri_store::verify` already establishes that every admitted
//! identity's body is present and rehashes under the identity that named it,
//! which is the integrity property this slice depends on. The semantic decoder
//! belongs with the execution-history read path that will need it, and writing
//! a second JSON scanner here to have one early would be exactly the duplicated
//! validator GIWRI's one-canonical-implementation rule forbids.

use giwri_definition::{CANONICAL_RECORD_SCHEMA, CanonicalJson};

/// One named member of a canonical record body.
pub(crate) fn member(name: &str, value: CanonicalJson) -> (String, CanonicalJson) {
    (name.to_owned(), value)
}

/// A top-level record body: the caller's members plus the layout schema marker
/// every canonical GIWRI record carries.
///
/// Member names are literal record keys, so they are distinct by construction
/// and the fallible object constructor would have nothing to report.
pub(crate) fn body(members: Vec<(String, CanonicalJson)>) -> Vec<u8> {
    let mut members = members;
    members.push(member(
        "schema",
        CanonicalJson::integer(CANONICAL_RECORD_SCHEMA),
    ));
    CanonicalJson::object_of_distinct_members(members).to_canonical_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_carries_the_schema_marker_and_sorts_its_members() {
        let encoded = body(vec![
            member("zeta", CanonicalJson::string("last")),
            member("alpha", CanonicalJson::string("first")),
        ]);
        assert_eq!(
            String::from_utf8(encoded).expect("canonical bytes are UTF-8"),
            r#"{"alpha":"first","schema":1,"zeta":"last"}"#
        );
        assert_eq!(
            body(Vec::new()),
            br#"{"schema":1}"#.to_vec(),
            "a body with no fields is still a canonical record"
        );
    }

    #[test]
    fn a_member_is_its_name_and_its_value() {
        let (name, value) = member("target", CanonicalJson::string("/app"));
        assert_eq!(name, "target");
        assert_eq!(value, CanonicalJson::string("/app"));
    }
}
