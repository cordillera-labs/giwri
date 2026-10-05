use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::CanonicalJson;
use std::fmt;

/// What became of the private execution state after the attempt ended.
///
/// Recorded rather than assumed. Scratch and the private view are removed
/// because they are disposable, and a removal that did not happen is a fact an
/// operator needs — a view left behind is disk that will not come back on its
/// own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupOutcome {
    /// Scratch and the private execution state were removed.
    Removed,
    /// They were deliberately kept, for inspection.
    Retained,
    /// Removal was attempted and refused.
    Failed(String),
}

impl CleanupOutcome {
    /// The stable keyword this outcome is recorded as.
    #[must_use]
    pub const fn keyword(&self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::Retained => "retained",
            Self::Failed(_) => "failed",
        }
    }

    /// The two removals of one attempt's private state, as one recorded
    /// outcome.
    ///
    /// A Waking now owns two ephemeral directories — the execution view's, and
    /// the capture transport's — and the record carries one cleanup fact. The
    /// join keeps the *worse* of the two, because "removed" beside a failure
    /// would be a record claiming residue was cleared when some of it was not,
    /// and an operator reading one word needs the word that sends them looking.
    #[must_use]
    pub fn merged(self, other: Self) -> Self {
        match (&self, &other) {
            (Self::Failed(_), _) => self,
            (_, Self::Failed(_)) => other,
            (Self::Retained, _) | (_, Self::Retained) => Self::Retained,
            (Self::Removed, Self::Removed) => Self::Removed,
        }
    }

    /// What refused, when removal was attempted and refused.
    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        match self {
            Self::Failed(detail) => Some(detail),
            Self::Removed | Self::Retained => None,
        }
    }

    pub(super) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![member("outcome", CanonicalJson::string(self.keyword()))];
        if let Self::Failed(detail) = self {
            members.push(member("detail", CanonicalJson::string(detail)));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    /// The cleanup outcome one recorded object states, the inverse of
    /// [`Self::to_canonical_value`] and beside it.
    ///
    /// Lossless: a refusal's own detail is written, so this is the one
    /// terminal member that can be read back without inventing anything.
    ///
    /// `pub(crate)` rather than private: [`crate::secret_resolution`]'s
    /// recorded secret-delivery provenance embeds a `cleanup` member in this
    /// exact shape and reuses this decoder rather than restating it.
    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let keyword = reader.text("outcome")?;
        // Spelled through `keyword` rather than against literals, so the
        // written and read vocabularies cannot drift apart.
        if let Some(outcome) = [Self::Removed, Self::Retained]
            .into_iter()
            .find(|outcome| outcome.keyword() == keyword)
        {
            return Ok(outcome);
        }
        if keyword == Self::Failed(String::new()).keyword() {
            return Ok(Self::Failed(reader.text("detail")?.to_owned()));
        }
        Err(RecordDecodeError::UnreadableValue {
            member: "outcome".to_owned(),
            value: keyword.to_owned(),
        })
    }
}

impl fmt::Display for CleanupOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(detail) => write!(f, "failed: {detail}"),
            other => f.write_str(other.keyword()),
        }
    }
}
