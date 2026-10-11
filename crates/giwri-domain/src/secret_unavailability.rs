//! Closed, non-secret reasons an authorized payload secret was unavailable.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SecretUnavailable {
    Undeclared,
    Unconfigured,
    Absent,
    NoPlacement,
    Unwritable,
    Unnameable,
    PlacementRefused,
    PlacementUnavailable,
}

impl SecretUnavailable {
    pub const ALL: [Self; 8] = [
        Self::Undeclared,
        Self::Unconfigured,
        Self::Absent,
        Self::NoPlacement,
        Self::Unwritable,
        Self::Unnameable,
        Self::PlacementRefused,
        Self::PlacementUnavailable,
    ];

    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Undeclared => "undeclared",
            Self::Unconfigured => "unconfigured",
            Self::Absent => "absent",
            Self::NoPlacement => "no_placement",
            Self::Unwritable => "unwritable",
            Self::Unnameable => "unnameable",
            Self::PlacementRefused => "placement_refused",
            Self::PlacementUnavailable => "placement_unavailable",
        }
    }

    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.keyword() == value)
    }
}

impl fmt::Display for SecretUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Undeclared => "the selected Runtime declares no such secret requirement",
            Self::Unconfigured => "no engine-private source selection is configured for it",
            Self::Absent => "the explicitly selected engine-private source held no value",
            Self::NoPlacement => {
                "it is delivered as an ephemeral file and no secret directory was established"
            }
            Self::Unwritable => "its ephemeral file could not be written",
            Self::Unnameable => "its declared file name has no in-sandbox path",
            Self::PlacementRefused => "the ephemeral secret directory was not admissible",
            Self::PlacementUnavailable => "no ephemeral secret directory could be created",
        })
    }
}
