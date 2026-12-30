//! The one parser of the identities `why` questions take (plan item 2.3).
//!
//! Every record identity `report`, the runtime overlay and each `why`
//! answer print is a [`RecordId`] spelled by its one `Display`
//! implementation, `<kind>:<uuid>`; this is the inverse every question
//! uses, so any printed identity can be pasted back into the question
//! about its family. A typed identity of another family is refused with
//! [`ExecErrorKind::IdKindMismatch`] before anything is looked up — by the
//! execution questions and by the workflow-history questions (`why
//! grimoire`, `why ritual-revision`, `why bloodline`) alike. The bare UUIDs
//! `why waking` and `why activation` accepted before typed identities existed
//! are still accepted where a question names the family they are read as.

use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use giwri_domain::{ActivationId, RecordId, RecordKind};

/// What one question accepts.
pub(crate) struct Accepts {
    /// The families a typed identity may spell.
    pub(super) kinds: &'static [RecordKind],
    /// The family a bare UUID is read as, where one is accepted.
    pub(super) bare: Option<RecordKind>,
    /// What the question is about, for a refusal.
    pub(super) asked: &'static str,
}

/// Why a value names no identity the question accepts.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refused {
    /// Not an identity at all; the parser's diagnosis.
    Malformed(String),
    /// A typed identity of another family.
    Mismatch(RecordKind),
}

impl Accepts {
    /// The identity `value` names.
    ///
    /// # Errors
    ///
    /// [`Refused`] says whether it is malformed or of another family.
    pub(super) fn parse(&self, value: &str) -> Result<RecordId, Refused> {
        if value.contains(':') {
            let id: RecordId = value
                .parse()
                .map_err(|error: giwri_domain::RecordIdError| {
                    Refused::Malformed(error.to_string())
                })?;
            return self.family(id);
        }
        let Some(kind) = self.bare else {
            return Err(Refused::Malformed(
                "record identity must be written as `kind:uuid`".to_owned(),
            ));
        };
        let uuid = value
            .parse::<ActivationId>()
            .map_err(|error| Refused::Malformed(error.to_string()))?
            .as_uuid();
        Ok(RecordId::new(kind, uuid).expect("a parsed observation identity is a UUIDv7"))
    }

    /// `id` when its family is one this question accepts.
    fn family(&self, id: RecordId) -> Result<RecordId, Refused> {
        if self.kinds.contains(&id.kind()) {
            Ok(id)
        } else {
            Err(Refused::Mismatch(id.kind()))
        }
    }

    /// `id`, already parsed from `value`, when its family is one this
    /// question accepts; otherwise the located
    /// [`ExecErrorKind::IdKindMismatch`] refusal. For a question that
    /// diagnoses a malformed value itself.
    ///
    /// # Errors
    ///
    /// As above.
    pub(crate) fn admit(
        &self,
        location: &str,
        value: &str,
        id: RecordId,
    ) -> Result<RecordId, GiwriError> {
        self.family(id)
            .map_err(|_| self.mismatch(location, value, id.kind()))
    }

    /// The identity `value` names, or the located refusal: a malformed
    /// value as [`ExecErrorKind::MalformedRecordId`], another family as
    /// [`ExecErrorKind::IdKindMismatch`].
    ///
    /// # Errors
    ///
    /// As above.
    pub(super) fn resolve(&self, location: &str, value: &str) -> Result<RecordId, GiwriError> {
        self.parse(value).map_err(|refused| match refused {
            Refused::Malformed(detail) => GiwriError::from(ExecError::new(
                location.to_owned(),
                ExecErrorKind::MalformedRecordId {
                    value: value.to_owned(),
                    detail,
                },
            )),
            Refused::Mismatch(found) => self.mismatch(location, value, found),
        })
    }

    /// The refusal of a typed identity of family `found`.
    pub(crate) fn mismatch(&self, location: &str, value: &str, found: RecordKind) -> GiwriError {
        GiwriError::from(ExecError::new(
            location.to_owned(),
            ExecErrorKind::IdKindMismatch {
                value: value.to_owned(),
                asked: self.asked,
                found: found.keyword().to_owned(),
            },
        ))
    }
}

/// `why activation`, `why boundary` and `--trace`: an Activation, typed or
/// bare.
pub(super) const ACTIVATION: Accepts = Accepts {
    kinds: &[RecordKind::Activation],
    bare: Some(RecordKind::Activation),
    asked: "an Activation",
};

/// `why waking`: a Waking, by its attempt identity (bare, or typed) or by
/// its record identity (typed).
pub(super) const WAKING: Accepts = Accepts {
    kinds: &[RecordKind::Waking],
    bare: Some(RecordKind::Waking),
    asked: "a Waking",
};

/// `why graph-instance`, `report`, the overlay and `--instance`.
pub(super) const GRAPH_INSTANCE: Accepts = Accepts {
    kinds: &[RecordKind::GraphInstance],
    bare: None,
    asked: "a GraphInstance",
};

/// `why fact`: a fact a consumer can be admitted on or read, an Activation
/// bare or typed.
pub(super) const FACT: Accepts = Accepts {
    kinds: &[
        RecordKind::Activation,
        RecordKind::Exhaustion,
        RecordKind::GroupResult,
        RecordKind::ExpansionInstance,
        RecordKind::GatherResolution,
    ],
    bare: Some(RecordKind::Activation),
    asked: "an Activation, Exhaustion, GroupResult, ExpansionInstance or GatherResolution",
};

/// `why grimoire`.
pub(crate) const GRIMOIRE: Accepts = Accepts {
    kinds: &[RecordKind::Grimoire],
    bare: None,
    asked: "a Grimoire",
};

/// `why ritual-revision`.
pub(crate) const RITUAL_REVISION: Accepts = Accepts {
    kinds: &[RecordKind::RitualRevision],
    bare: None,
    asked: "a RitualRevision",
};

/// `why bloodline`.
pub(crate) const BLOODLINE: Accepts = Accepts {
    kinds: &[RecordKind::Bloodline],
    bare: None,
    asked: "a Bloodline",
};

/// `why exhaustion`.
pub(super) const EXHAUSTION: Accepts = Accepts {
    kinds: &[RecordKind::Exhaustion],
    bare: None,
    asked: "an Exhaustion",
};

/// `why group-result`, which answers for a Gather's cohort too.
pub(super) const GROUP_RESULT: Accepts = Accepts {
    kinds: &[RecordKind::GroupResult, RecordKind::GatherResolution],
    bare: None,
    asked: "a GroupResult or GatherResolution",
};

/// `why group-stop`.
pub(super) const GROUP_STOP: Accepts = Accepts {
    kinds: &[RecordKind::GroupStop],
    bare: None,
    asked: "a GroupStop",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_identity_parses_as_itself_and_a_bare_one_as_its_family() {
        let id = RecordId::generate(RecordKind::Activation);
        assert_eq!(ACTIVATION.parse(&id.to_string()), Ok(id));
        assert_eq!(ACTIVATION.parse(&id.as_uuid().to_string()), Ok(id));
        assert_eq!(FACT.parse(&id.to_string()), Ok(id));
        let exhaustion = RecordId::generate(RecordKind::Exhaustion);
        assert_eq!(FACT.parse(&exhaustion.to_string()), Ok(exhaustion));
        assert_eq!(
            ACTIVATION.parse(&exhaustion.to_string()),
            Err(Refused::Mismatch(RecordKind::Exhaustion))
        );
        assert!(matches!(
            EXHAUSTION.parse(&exhaustion.as_uuid().to_string()),
            Err(Refused::Malformed(_))
        ));
        assert!(matches!(
            ACTIVATION.parse("nope"),
            Err(Refused::Malformed(_))
        ));
        assert!(matches!(
            ACTIVATION.parse("nope:0192"),
            Err(Refused::Malformed(_))
        ));
    }
}
