//! One value bound into a Waking's view, and the durable source class that
//! supplies it.

use giwri_grammar::{AccessMode, Name, ViewPath};

/// Which durable source class supplies one edge binding's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ValueSource {
    /// The producer's recorded `ActivationResolution` output.
    Resolution,
    /// An immutable value produced by project-admission or explicit Capture.
    Capture,
    /// The retained candidate slot evidence of the triggering Waking.
    Evidence,
}

impl ValueSource {
    /// Both source classes, in the order the closed vocabulary states them.
    pub const ALL: [Self; 3] = [Self::Resolution, Self::Capture, Self::Evidence];

    /// The keyword this source class is recorded and reported as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Resolution => "resolution",
            Self::Capture => "capture",
            Self::Evidence => "evidence",
        }
    }

    /// The source class a recorded keyword names, or `None` when it names
    /// none.
    ///
    /// A recorded `ResolvedInputSet` states each input's source class, and
    /// reading that record back needs the same table that wrote it.
    #[must_use]
    pub fn of_keyword(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.keyword() == value)
    }
}

/// One producer slot bound into a consumer's view by a derived edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeBinding {
    pub slot: Name,
    pub source: ValueSource,
    pub target: ViewPath,
    pub access: AccessMode,
}
