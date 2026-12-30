//! The rules an author is held to and recorded text is not.
//!
//! A Ritual pinned or recorded before a rule still says what ran, so only a
//! loader of authored text asks.

use crate::view_scopes::check_slots_at_fresh_directories;
use crate::{ConsumerRefusal, ConsumerRefusalCode};
use giwri_grammar::ConsumerRitual;

/// Refuses the first thing `ritual` says that no author should still write.
pub(crate) fn check_authored(ritual: &ConsumerRitual) -> Result<(), ConsumerRefusal> {
    if let Some((name, _)) = ritual
        .gathers
        .iter()
        .find(|(_, gather)| gather.declares_slots)
    {
        return Err(ConsumerRefusal::new(
            ConsumerRefusalCode::GatherSlotsDeclared,
            format!("ritual.gather.{name}.slots"),
            "every Gather has the one output 'population' without declaring it; delete this line"
                .to_owned(),
        ));
    }
    check_slots_at_fresh_directories(ritual)
}
