//! The one project every record fixture in this crate is attributed to.
//!
//! A project identity is minted, and a minted identity is different every time.
//! A fixture that minted one would make every pinned canonical body a different
//! body from run to run, so the fixture identity is fixed — exactly as the
//! fixture record identities in `giwri-history` are fixed, and for the same
//! reason.
//!
//! It is stated once here rather than in each suite that needs it, because four
//! copies of one constant are four things that can drift apart while every test
//! still passes.

use giwri_domain::ProjectId;

/// The project the crate's fixtures attribute their observations to.
pub(crate) fn fixture_project() -> ProjectId {
    "01920000-0000-7000-8000-000000000001"
        .parse()
        .expect("the fixture spells a version 7 UUID")
}
