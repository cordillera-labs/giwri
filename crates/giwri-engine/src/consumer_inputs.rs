//! How a consumer-declared Activation's inputs were pinned, by authored input
//! position (`docs/conditional-admission-record-freeze.md` §§2–3).
//!
//! The values themselves remain the set's ordinary `inputs` and
//! `typed_inputs`; this member records why each position holds what it
//! holds: which fact it read and how that fact was reached, or the proof that
//! a guarded position is absent. A guarded position names the classifier's
//! settling `ActivationResolution`, so the membership boolean can be checked
//! against the authoritative outcome set without re-evaluating the graph.

use crate::consumer_admission::InputResolution;
use crate::record_encoding::typed_references::validate_record_kind;
use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use giwri_domain::{CanonicalJson, RecordId, RecordKind};
use giwri_grammar::Name;

/// The classifier evidence of one guarded position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputGuardProof {
    /// The classifier Activation in the reader's current occurrence.
    pub classifier: RecordId,
    /// Its settling `ActivationResolution`.
    pub classification: RecordId,
    /// The guarding label.
    pub label: Name,
    /// Whether the outcome set carried the label.
    pub selected: bool,
}

/// One authored input position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdmittedInput {
    /// A producer fact, reached as `resolution` says, under an optional
    /// selecting guard.
    Value {
        fact: RecordId,
        resolution: InputResolution,
        guard: Option<InputGuardProof>,
    },
    /// Absent: by an unselected guard's proof, or as an ordinary historical
    /// optional read with no producer fact on the walk.
    Absent { guard: Option<InputGuardProof> },
    /// An invocation value fixed before any producer ran.
    Given,
    /// A loop visit's ordinal.
    VisitNumber { number: u32, visit: RecordId },
    /// A loop's visit budget.
    VisitLimit(u32),
}

impl InputGuardProof {
    fn validate(&self) -> Result<(), RecordDecodeError> {
        validate_record_kind(
            self.classifier,
            RecordKind::Activation,
            "admission.classifier",
        )?;
        validate_record_kind(
            self.classification,
            RecordKind::ActivationResolution,
            "admission.classification",
        )
    }

    fn members(&self) -> Vec<(String, CanonicalJson)> {
        vec![
            member(
                "classification",
                CanonicalJson::string(self.classification.to_string()),
            ),
            member(
                "classifier",
                CanonicalJson::string(self.classifier.to_string()),
            ),
            member("label", CanonicalJson::string(self.label.as_str())),
            member("selected", CanonicalJson::boolean(self.selected)),
        ]
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Option<Self>, RecordDecodeError> {
        if reader.optional_member("classifier").is_none() {
            return Ok(None);
        }
        let id = |member: &str| reader.named(member, |text| text.parse::<RecordId>().ok());
        let proof = Self {
            classifier: id("classifier")?,
            classification: id("classification")?,
            label: reader.named("label", |text| Name::new(text).ok())?,
            selected: reader.boolean("selected")?,
        };
        proof.validate()?;
        Ok(Some(proof))
    }
}

impl AdmittedInput {
    /// Validate the families a position names.
    ///
    /// # Errors
    ///
    /// Refuses a fact of a family no input reads, a visit
    /// that is not a `LoopVisit`, a malformed proof, or a guard whose
    /// selection disagrees with the position (a selected guard with no value,
    /// an unselected one with a value).
    pub fn validate(&self) -> Result<(), RecordDecodeError> {
        match self {
            Self::Value {
                fact,
                guard,
                resolution,
            } => {
                if !matches!(
                    fact.kind(),
                    RecordKind::Activation
                        | RecordKind::GroupResult
                        | RecordKind::ExpansionInstance
                        | RecordKind::GatherResolution
                ) {
                    return Err(BodyReader::wrong_shape(
                        "admission.fact",
                        "an Activation, GroupResult, ExpansionInstance or GatherResolution",
                    ));
                }
                if let Some(proof) = guard {
                    proof.validate()?;
                    if !proof.selected || *resolution != InputResolution::SameVisit {
                        return Err(BodyReader::wrong_shape(
                            "admission.selected",
                            "a selected guard read in its current occurrence",
                        ));
                    }
                }
                Ok(())
            }
            Self::Absent { guard } => match guard {
                Some(proof) if proof.selected => Err(BodyReader::wrong_shape(
                    "admission.selected",
                    "an unselected guard for a proven absence",
                )),
                Some(proof) => proof.validate(),
                None => Ok(()),
            },
            Self::VisitNumber { visit, .. } => {
                validate_record_kind(*visit, RecordKind::LoopVisit, "admission.visit")
            }
            Self::Given | Self::VisitLimit(_) => Ok(()),
        }
    }

    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = match self {
            Self::Value {
                fact,
                resolution,
                guard,
            } => {
                let mut members = guard
                    .as_ref()
                    .map(InputGuardProof::members)
                    .unwrap_or_default();
                members.push(member("fact", CanonicalJson::string(fact.to_string())));
                members.push(member("kind", CanonicalJson::string("value")));
                members.push(member(
                    "resolution",
                    CanonicalJson::string(resolution.keyword()),
                ));
                members
            }
            Self::Absent { guard } => {
                let mut members = guard
                    .as_ref()
                    .map(InputGuardProof::members)
                    .unwrap_or_default();
                members.push(member("kind", CanonicalJson::string("absent")));
                members
            }
            Self::Given => vec![member("kind", CanonicalJson::string("given"))],
            Self::VisitNumber { number, visit } => vec![
                member("kind", CanonicalJson::string("visit_number")),
                member(
                    "number",
                    CanonicalJson::saturating_integer(i128::from(*number)),
                ),
                member("visit", CanonicalJson::string(visit.to_string())),
            ],
            Self::VisitLimit(limit) => vec![
                member("kind", CanonicalJson::string("visit_limit")),
                member(
                    "limit",
                    CanonicalJson::saturating_integer(i128::from(*limit)),
                ),
            ],
        };
        members.sort_by(|left, right| left.0.cmp(&right.0));
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(crate) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let number = |member: &str| {
            u32::try_from(reader.count(member)?)
                .map_err(|_| BodyReader::wrong_shape(member, "a visit count"))
        };
        let input = match reader.text("kind")? {
            "value" => Self::Value {
                fact: reader.named("fact", |text| text.parse::<RecordId>().ok())?,
                resolution: reader.named("resolution", resolution_of_keyword)?,
                guard: InputGuardProof::decode(reader)?,
            },
            "absent" => Self::Absent {
                guard: InputGuardProof::decode(reader)?,
            },
            "given" => Self::Given,
            "visit_number" => Self::VisitNumber {
                number: number("number")?,
                visit: reader.named("visit", |text| text.parse::<RecordId>().ok())?,
            },
            "visit_limit" => Self::VisitLimit(number("limit")?),
            other => {
                return Err(RecordDecodeError::UnreadableValue {
                    member: "admission.kind".to_owned(),
                    value: other.to_owned(),
                });
            }
        };
        input.validate()?;
        Ok(input)
    }
}

fn resolution_of_keyword(text: &str) -> Option<InputResolution> {
    [
        InputResolution::SameVisit,
        InputResolution::PreviousVisit,
        InputResolution::EnclosingScope,
        InputResolution::ExitedLoop,
    ]
    .into_iter()
    .find(|resolution| resolution.keyword() == text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ResolvedInputSet;

    fn id(kind: RecordKind) -> RecordId {
        RecordId::generate(kind)
    }

    fn proof(selected: bool) -> InputGuardProof {
        InputGuardProof {
            classifier: id(RecordKind::Activation),
            classification: id(RecordKind::ActivationResolution),
            label: Name::new("auth").unwrap(),
            selected,
        }
    }

    fn empty_set() -> ResolvedInputSet {
        crate::dataflow_fixture::reading_at(giwri_domain::ActivationId::generate(), &[], None)
            .expect("an empty set cannot overlap")
    }

    #[test]
    fn every_position_round_trips_through_the_input_set() {
        let pins = vec![
            AdmittedInput::Value {
                fact: id(RecordKind::Activation),
                resolution: InputResolution::PreviousVisit,
                guard: None,
            },
            AdmittedInput::Value {
                fact: id(RecordKind::GroupResult),
                resolution: InputResolution::SameVisit,
                guard: Some(proof(true)),
            },
            AdmittedInput::Absent {
                guard: Some(proof(false)),
            },
            AdmittedInput::Absent { guard: None },
            AdmittedInput::Given,
            AdmittedInput::VisitNumber {
                number: 2,
                visit: id(RecordKind::LoopVisit),
            },
            AdmittedInput::VisitLimit(3),
        ];
        let set = empty_set().with_admission(pins.clone()).unwrap();
        let decoded = ResolvedInputSet::decode(&set.to_canonical_bytes()).unwrap();
        assert_eq!(decoded.admission(), Some(pins.as_slice()));
        assert_eq!(decoded, set);
        assert_eq!(empty_set().admission(), None);
        for resolution in [
            InputResolution::SameVisit,
            InputResolution::PreviousVisit,
            InputResolution::EnclosingScope,
            InputResolution::ExitedLoop,
        ] {
            assert_eq!(
                resolution_of_keyword(resolution.keyword()),
                Some(resolution)
            );
        }
        assert_eq!(resolution_of_keyword("elsewhere"), None);
    }

    #[test]
    fn a_visit_count_beyond_u32_is_refused() {
        let set = empty_set()
            .with_admission(vec![AdmittedInput::VisitLimit(3)])
            .unwrap();
        let text = String::from_utf8(set.to_canonical_bytes()).unwrap();
        let changed = text.replace("\"limit\":3", "\"limit\":99999999999");
        assert_ne!(changed, text);
        assert!(matches!(
            ResolvedInputSet::decode(changed.as_bytes()),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "limit"
        ));
    }

    #[test]
    fn a_guard_naming_a_classifier_of_another_family_is_refused() {
        let pin = AdmittedInput::Absent {
            guard: Some(InputGuardProof {
                classifier: id(RecordKind::Waking),
                ..proof(false)
            }),
        };
        assert!(matches!(
            empty_set().with_admission(vec![pin]),
            Err(RecordDecodeError::UnexpectedShape { member, .. }) if member == "admission.classifier"
        ));
    }

    #[test]
    fn a_pin_that_contradicts_its_guard_or_family_is_refused() {
        for pin in [
            AdmittedInput::Value {
                fact: id(RecordKind::Waking),
                resolution: InputResolution::SameVisit,
                guard: None,
            },
            AdmittedInput::Value {
                fact: id(RecordKind::Activation),
                resolution: InputResolution::SameVisit,
                guard: Some(proof(false)),
            },
            AdmittedInput::Value {
                fact: id(RecordKind::Activation),
                resolution: InputResolution::PreviousVisit,
                guard: Some(proof(true)),
            },
            AdmittedInput::Absent {
                guard: Some(proof(true)),
            },
            AdmittedInput::Absent {
                guard: Some(InputGuardProof {
                    classification: id(RecordKind::TerminalDisposition),
                    ..proof(false)
                }),
            },
            AdmittedInput::VisitNumber {
                number: 1,
                visit: id(RecordKind::Activation),
            },
        ] {
            assert!(
                empty_set().with_admission(vec![pin.clone()]).is_err(),
                "{pin:?}"
            );
        }
        let set = empty_set()
            .with_admission(vec![AdmittedInput::VisitLimit(3), AdmittedInput::Given])
            .unwrap();
        let text = String::from_utf8(set.to_canonical_bytes()).unwrap();
        for (from, to) in [
            ("\"kind\":\"given\"", "\"kind\":\"other\""),
            ("\"limit\":3", "\"limit\":-3"),
        ] {
            let changed = text.replace(from, to);
            assert_ne!(changed, text);
            assert!(
                ResolvedInputSet::decode(changed.as_bytes()).is_err(),
                "{from}"
            );
        }
        let unselected = empty_set()
            .with_admission(vec![AdmittedInput::Absent {
                guard: Some(proof(false)),
            }])
            .unwrap();
        let text = String::from_utf8(unselected.to_canonical_bytes()).unwrap();
        let selected = text.replace("\"selected\":false", "\"selected\":true");
        assert!(ResolvedInputSet::decode(selected.as_bytes()).is_err());
    }
}
