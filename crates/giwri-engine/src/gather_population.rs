//! The canonical `GatherPopulation` value, schema 2.
//!
//! `docs/gather-population-record-encoding.md` freezes these bytes. The
//! representation makes most of its rules structural: a member's slot values
//! are its resolution when it resolved and its retained evidence otherwise,
//! so no value can be stated in both maps.

use crate::record_encoding::{BodyReader, RecordDecodeError, body_with_schema, member, parsed};
use crate::{DispositionDetail, TerminalClassification};
use giwri_domain::{CanonicalJson, ContentDigest, DetailCode, DigestDomain, Disposition};
use giwri_grammar::Name;
use std::collections::{BTreeMap, HashSet};

/// How one member ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberFate {
    /// It resolved, with these outcome labels, sorted and distinct.
    Resolved(Vec<Name>),
    /// It failed or was abandoned.
    Failed(DispositionDetail),
    /// Its fail-fast group stopped it, after a Waking began or before.
    Cancelled {
        /// Whether a Waking had begun.
        started: bool,
    },
}

impl MemberFate {
    /// The member's terminal class.
    #[must_use]
    pub const fn disposition(&self) -> Disposition {
        match self {
            Self::Resolved(_) => Disposition::Resolved,
            Self::Failed(detail) => detail.disposition(),
            Self::Cancelled { .. } => Disposition::Cancelled,
        }
    }

    /// The `disposition_detail` value; `null` when resolved.
    #[must_use]
    pub fn detail_value(&self) -> CanonicalJson {
        match self {
            Self::Resolved(_) => CanonicalJson::null(),
            Self::Failed(detail) => detail.to_canonical_value(),
            Self::Cancelled { started } => CanonicalJson::object_of_distinct_members(vec![
                member(
                    "code",
                    CanonicalJson::string(DetailCode::GroupStop.keyword()),
                ),
                member(
                    "terminal_evidence",
                    CanonicalJson::object_of_distinct_members(vec![member(
                        "started",
                        CanonicalJson::boolean(*started),
                    )]),
                ),
            ]),
        }
    }

    /// The member's own `outcomes` value; `null` unless resolved.
    #[must_use]
    pub fn outcomes_value(&self) -> CanonicalJson {
        match self {
            Self::Resolved(labels) => names_value(labels),
            Self::Failed(_) | Self::Cancelled { .. } => CanonicalJson::null(),
        }
    }

    fn validate(&self) -> Result<(), RecordDecodeError> {
        match self {
            Self::Resolved(labels) => validate_names(labels),
            Self::Failed(detail) if detail.code().is_of_expansion_site() => {
                Err(BodyReader::wrong_shape(
                    "disposition_detail",
                    "a detail an Activation can end with",
                ))
            }
            Self::Failed(_) | Self::Cancelled { .. } => Ok(()),
        }
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let outcomes = reader.required_member("outcomes")?;
        let disposition = reader.named("disposition", Disposition::from_key)?;
        let fate = match disposition {
            Disposition::Cancelled => Self::Cancelled {
                started: reader.object("disposition_detail", |detail| {
                    let code = detail.named("code", DetailCode::of_keyword)?;
                    if code != DetailCode::GroupStop {
                        return Err(BodyReader::wrong_shape("code", "group_stop"));
                    }
                    detail.object("terminal_evidence", |evidence| evidence.boolean("started"))
                })?,
            },
            _ => match TerminalClassification::decode(reader)?.detail() {
                Some(detail) => Self::Failed(detail.clone()),
                None if disposition == Disposition::Resolved => {
                    Self::Resolved(decode_names("outcomes", outcomes)?)
                }
                None => {
                    return Err(BodyReader::wrong_shape(
                        "disposition",
                        "a terminal class a mapped member can end with",
                    ));
                }
            },
        };
        if fate.outcomes_value() != *outcomes {
            return Err(BodyReader::wrong_shape(
                "outcomes",
                "labels exactly when the member resolved",
            ));
        }
        Ok(fate)
    }
}

/// One member of a settled population.
#[derive(Debug, Clone, PartialEq)]
pub struct PopulationMember {
    /// Its mapped key.
    pub key: String,
    /// The collection element it was mapped from.
    pub item: CanonicalJson,
    /// How it ended.
    pub fate: MemberFate,
    /// Every declared template slot: the resolved value of a resolved
    /// member, a retained candidate of any other, or nothing.
    pub slots: BTreeMap<Name, Option<ContentDigest>>,
}

impl PopulationMember {
    fn to_canonical_value(&self) -> CanonicalJson {
        let resolved = self.fate.disposition() == Disposition::Resolved;
        let slots = |stated: bool| {
            CanonicalJson::object_of_distinct_members(
                self.slots
                    .iter()
                    .map(|(slot, value)| {
                        let value = value
                            .filter(|_| stated)
                            .map_or_else(CanonicalJson::null, |digest| {
                                CanonicalJson::string(digest.to_string())
                            });
                        member(slot.as_str(), value)
                    })
                    .collect(),
            )
        };
        CanonicalJson::object_of_distinct_members(vec![
            member(
                "disposition",
                CanonicalJson::string(self.fate.disposition().key()),
            ),
            member("disposition_detail", self.fate.detail_value()),
            member("evidence", slots(!resolved)),
            member("item", self.item.clone()),
            member("key", CanonicalJson::string(&self.key)),
            member("outcomes", self.fate.outcomes_value()),
            member("resolution", slots(resolved)),
        ])
    }

    fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let slots = |name: &str| {
            reader.object(name, |slots| {
                slots
                    .entries()
                    .iter()
                    .map(|(slot, value)| Ok((decode_name(name, slot)?, decode_value(name, value)?)))
                    .collect::<Result<BTreeMap<_, _>, RecordDecodeError>>()
            })
        };
        let fate = MemberFate::decode(reader)?;
        let (evidence, resolution) = (slots("evidence")?, slots("resolution")?);
        let (stated, silent) = if fate.disposition() == Disposition::Resolved {
            (resolution, evidence)
        } else {
            (evidence, resolution)
        };
        if !silent.values().all(Option::is_none) || !silent.keys().eq(stated.keys()) {
            return Err(BodyReader::wrong_shape(
                "resolution",
                "the same slots as evidence, with values in one map only",
            ));
        }
        Ok(Self {
            key: reader.text("key")?.to_owned(),
            item: reader.required_member("item")?.clone(),
            fate,
            slots: stated,
        })
    }
}

/// The complete terminal population of one expansion, as a Gather reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct GatherPopulation {
    members: Vec<PopulationMember>,
    outcomes: Vec<Name>,
}

impl GatherPopulation {
    /// Digest domain of the canonical bytes.
    pub const DOMAIN: DigestDomain = DigestDomain::GatherPopulation;
    /// This record family's layout version.
    pub const SCHEMA: i32 = 2;

    /// A population, whose members may be given in any order.
    ///
    /// # Errors
    ///
    /// Refuses a repeated key, members that disagree on the template's slots,
    /// a slot value outside the slot domains, a detail no Activation ends
    /// with, and outcome names that are not sorted and distinct.
    pub fn new(
        mut members: Vec<PopulationMember>,
        outcomes: Vec<Name>,
    ) -> Result<Self, RecordDecodeError> {
        validate_names(&outcomes)?;
        let mut keys = HashSet::with_capacity(members.len());
        for one in &members {
            one.fate.validate()?;
            if !keys.insert(one.key.as_str()) {
                return Err(BodyReader::wrong_shape("key", "distinct mapped keys"));
            }
            if !one.slots.keys().eq(members[0].slots.keys()) {
                return Err(BodyReader::wrong_shape(
                    "resolution",
                    "the same declared slots on every member",
                ));
            }
            if one
                .slots
                .values()
                .flatten()
                .any(|value| !is_slot_value(*value))
            {
                return Err(BodyReader::wrong_shape("resolution", "slot values"));
            }
        }
        members.sort_by_cached_key(|one| one.to_canonical_value().to_canonical_bytes());
        Ok(Self { members, outcomes })
    }

    /// The members, in canonical order, which carries no meaning.
    #[must_use]
    pub fn members(&self) -> &[PopulationMember] {
        &self.members
    }

    /// The Gather's cohort outcomes that hold, sorted.
    #[must_use]
    pub fn outcomes(&self) -> &[Name] {
        &self.outcomes
    }

    /// The canonical bytes.
    #[must_use]
    pub fn to_canonical_bytes(&self) -> Vec<u8> {
        body_with_schema(
            Self::SCHEMA,
            vec![
                member(
                    "member",
                    CanonicalJson::array(
                        self.members
                            .iter()
                            .map(PopulationMember::to_canonical_value),
                    ),
                ),
                member("outcomes", names_value(&self.outcomes)),
            ],
        )
    }

    /// The population's content identity.
    #[must_use]
    pub fn digest(&self) -> ContentDigest {
        ContentDigest::compute(Self::DOMAIN, &self.to_canonical_bytes())
    }

    /// Decode one canonical schema-2 population.
    ///
    /// # Errors
    ///
    /// Refuses another schema, an unknown or missing member, anything
    /// [`Self::new`] refuses, and bytes that are not the canonical ones.
    pub fn decode(bytes: &[u8]) -> Result<Self, RecordDecodeError> {
        let value = parsed(bytes)?;
        let population = BodyReader::of_record_schema(&value, Self::SCHEMA, |reader| {
            let members = reader
                .array("member")?
                .iter()
                .map(|one| BodyReader::item("member", one, PopulationMember::decode))
                .collect::<Result<Vec<_>, _>>()?;
            Self::new(
                members,
                decode_names("outcomes", reader.required_member("outcomes")?)?,
            )
        })?;
        if population.to_canonical_bytes() != bytes {
            return Err(BodyReader::wrong_shape(
                "member",
                "members in canonical order",
            ));
        }
        Ok(population)
    }
}

/// Whether a digest is in a domain some slot kind resolves to.
const fn is_slot_value(value: ContentDigest) -> bool {
    matches!(
        value.domain(),
        DigestDomain::FileContent
            | DigestDomain::Tree
            | DigestDomain::CollectionValue
            | DigestDomain::JsonValue
    )
}

pub(crate) fn names_value(names: &[Name]) -> CanonicalJson {
    CanonicalJson::array(
        names
            .iter()
            .map(|name| CanonicalJson::string(name.as_str())),
    )
}

pub(crate) fn validate_names(names: &[Name]) -> Result<(), RecordDecodeError> {
    if names.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(BodyReader::wrong_shape(
            "outcomes",
            "sorted distinct outcome names",
        ));
    }
    Ok(())
}

pub(crate) fn decode_names(
    member: &str,
    value: &CanonicalJson,
) -> Result<Vec<Name>, RecordDecodeError> {
    value
        .items()
        .and_then(|items| {
            items
                .iter()
                .map(|item| item.text().and_then(|text| Name::new(text).ok()))
                .collect()
        })
        .ok_or_else(|| BodyReader::wrong_shape(member, "an array of names"))
}

fn decode_name(member: &str, text: &str) -> Result<Name, RecordDecodeError> {
    Name::new(text).map_err(|_| BodyReader::wrong_shape(member, "declared slot names"))
}

fn decode_value(
    member: &str,
    value: &CanonicalJson,
) -> Result<Option<ContentDigest>, RecordDecodeError> {
    if *value == CanonicalJson::null() {
        return Ok(None);
    }
    value
        .text()
        .and_then(|text| text.parse().ok())
        .map(Some)
        .ok_or_else(|| BodyReader::wrong_shape(member, "a slot value's digest or null"))
}

#[cfg(test)]
mod tests;
