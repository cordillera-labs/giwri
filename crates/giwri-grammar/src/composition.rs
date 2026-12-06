//! Ritual composition declarations: a parent's Alcoves and an imported
//! Ritual's restated contract (`docs/ritual-composition-and-alcoves.md`).
//!
//! Both are parsed here, beside the [`ConsumerRitual`](crate::ConsumerRitual)
//! they belong to, and nothing here resolves a reference across documents:
//! flattening a parent and its fills into one Ritual is `giwri-ritual`'s.
//! What this module settles is local to one document: the contract's shape,
//! the closed `standalone` vocabulary, and the reserved names composition
//! relies on.

use crate::error::DefinitionErrorKind;
use crate::json_shape::JsonShape;
use crate::reader::{Result, ValueReader};
use crate::vocabulary::ritual_document::{
    alcove, alcove_input, alcove_output, contract, contract_input, contract_output,
};
use crate::{AdmissionPredicate, AdmissionValuePath, Name, SlotKind, SlotRef, ValueContract};
use std::collections::{BTreeMap, BTreeSet};

/// The contract across an Alcove, as both sides state it: the named inputs
/// the parent supplies, the named outputs the fill produces, and the closed
/// outcome vocabulary the parent routes on.
///
/// Matching is exact: an Alcove and the Ritual filling it must state equal
/// contracts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlcoveContract {
    /// Every input is a `tree` in this slice.
    pub inputs: BTreeMap<Name, ValueContract>,
    pub outputs: BTreeMap<Name, ValueContract>,
    pub outcomes: BTreeSet<Name>,
}

/// A parent's typed empty place: its contract, the parent source bound to
/// each input, and the admission pushed down onto the fill's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alcove {
    pub contract: AlcoveContract,
    /// The parent source each contract input reads, by input.
    pub sources: BTreeMap<Name, AdmissionValuePath>,
    pub when: Option<AdmissionPredicate>,
    pub after: Vec<Name>,
}

/// What a contract input reads when its Ritual runs on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StandaloneSource {
    /// The admission Capture, `project.capture`.
    ProjectCapture,
}

impl StandaloneSource {
    /// The authored spelling, which is also the source it substitutes.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::ProjectCapture => "project.capture",
        }
    }
}

/// The contract an imported Ritual restates, and how it maps the contract
/// onto its own graph.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::zero_sized_map_values,
    reason = "a standalone source is a closed vocabulary with one keyword today; the map keeps each input's choice, as more sources join it"
)]
pub struct ImportedContract {
    pub contract: AlcoveContract,
    /// The standalone source of each input, by input.
    pub standalone: BTreeMap<Name, StandaloneSource>,
    /// The fill producer slot that is each output, by output.
    pub output_from: BTreeMap<Name, SlotRef>,
    /// The fill producer whose outcome and disposition are the Alcove's.
    pub result: Name,
}

/// A document's composition role: a parent declaring Alcoves, or an imported
/// Ritual restating its contract. One enum, so a document declaring both is
/// unrepresentable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompositionDeclarations {
    Alcoves(BTreeMap<Name, Alcove>),
    Contract(ImportedContract),
}

impl CompositionDeclarations {
    /// The authored table this role is declared under: `ritual.alcove` or
    /// `ritual.contract`.
    #[must_use]
    pub const fn location(&self) -> &'static str {
        match self {
            Self::Alcoves(_) => "ritual.alcove",
            Self::Contract(_) => "ritual.contract",
        }
    }
}

/// The member names a Summon slot may not take, which a contract member may
/// not take either: an aliased `<alcove>.state` would be read as a state.
const RESERVED_MEMBERS: [&str; 3] = ["state", "iteration", "disposition"];

fn member_name(key: &str, value: &ValueReader<'_>) -> Result<Name> {
    let name =
        Name::new(key).map_err(|error| value.error(DefinitionErrorKind::InvalidName(error)))?;
    if RESERVED_MEMBERS.contains(&name.as_str()) {
        return Err(value.error(DefinitionErrorKind::ReservedConsumerSlot(name)));
    }
    Ok(name)
}

fn kind_of(value: &ValueReader<'_>) -> Result<SlotKind> {
    let text = value.string()?;
    SlotKind::of_keyword(text).ok_or_else(|| {
        value.error(DefinitionErrorKind::UnknownValue {
            value: text.to_owned(),
            expected: "\"file\", \"tree\", \"collection\", \"json\"",
        })
    })
}

fn tree_input(value: &ValueReader<'_>) -> Result<ValueContract> {
    let kind = kind_of(value)?;
    if kind != SlotKind::Tree {
        return Err(value.error(DefinitionErrorKind::NonTreeContractInput(kind)));
    }
    Ok(ValueContract::opaque(kind))
}

fn output_contract(
    kind: &ValueReader<'_>,
    shape: Option<ValueReader<'_>>,
) -> Result<ValueContract> {
    let kind = match kind_of(kind)? {
        SlotKind::Collection => {
            return Err(kind.error(DefinitionErrorKind::CollectionContractOutput));
        }
        kind => kind,
    };
    let shape = match shape {
        Some(entry) if kind == SlotKind::Json => Some(JsonShape::parse(&entry)?),
        Some(entry) => return Err(entry.error(DefinitionErrorKind::ShapeOnNonJsonSlot)),
        None => None,
    };
    Ok(ValueContract { kind, shape })
}

fn outcomes(value: &ValueReader<'_>) -> Result<BTreeSet<Name>> {
    value.array()?.iter().map(ValueReader::name).collect()
}

/// Every member of an optional named table, parsed with its key.
fn members<T>(
    entry: Option<ValueReader<'_>>,
    mut parse: impl FnMut(Name, &ValueReader<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let Some(entry) = entry else {
        return Ok(Vec::new());
    };
    entry
        .table()?
        .entries()
        .into_iter()
        .map(|(key, value)| parse(member_name(key, &value)?, &value))
        .collect()
}

impl Alcove {
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let when = reader
            .optional(alcove::WHEN)
            .map(|entry| AdmissionPredicate::from_authored(entry.value(), entry.location()))
            .transpose()?;
        let after = reader
            .optional(alcove::AFTER)
            .map(|entry| entry.array()?.iter().map(ValueReader::name).collect())
            .transpose()?
            .unwrap_or_default();
        let mut inputs = BTreeMap::new();
        let mut sources = BTreeMap::new();
        for (name, contract, source) in members(reader.optional(alcove::INPUT), |name, value| {
            let mut input = value.table()?;
            let contract = tree_input(&input.required(alcove_input::KIND)?)?;
            let from = input.required(alcove_input::FROM)?;
            let source = AdmissionValuePath::parse(from.string()?).map_err(|error| {
                from.error(DefinitionErrorKind::InvalidAlcoveSource(error.to_string()))
            })?;
            input.finish()?;
            Ok((name, contract, source))
        })? {
            inputs.insert(name.clone(), contract);
            sources.insert(name, source);
        }
        let outputs = members(reader.optional(alcove::OUTPUT), |name, value| {
            let mut output = value.table()?;
            let kind = output.required(alcove_output::KIND)?;
            let shape = output.optional(alcove_output::SHAPE);
            let contract = output_contract(&kind, shape)?;
            output.finish()?;
            Ok((name, contract))
        })?
        .into_iter()
        .collect();
        let outcomes = outcomes(&reader.required(alcove::OUTCOMES)?)?;
        reader.finish()?;
        Ok(Self {
            contract: AlcoveContract {
                inputs,
                outputs,
                outcomes,
            },
            sources,
            when,
            after,
        })
    }
}

impl ImportedContract {
    #[expect(
        clippy::zero_sized_map_values,
        reason = "a standalone source is a closed vocabulary with one keyword today; the map keeps each input's choice, as more sources join it"
    )]
    pub(crate) fn parse(value: &ValueReader<'_>) -> Result<Self> {
        let mut reader = value.table()?;
        let mut inputs = BTreeMap::new();
        let mut standalone = BTreeMap::new();
        for (name, contract, source) in members(reader.optional(contract::INPUT), |name, value| {
            let mut input = value.table()?;
            let contract = tree_input(&input.required(contract_input::KIND)?)?;
            let entry = input.required(contract_input::STANDALONE)?;
            let text = entry.string()?;
            let source = if text == StandaloneSource::ProjectCapture.keyword() {
                StandaloneSource::ProjectCapture
            } else {
                return Err(entry.error(DefinitionErrorKind::InvalidStandaloneSource(
                    text.to_owned(),
                )));
            };
            input.finish()?;
            Ok((name, contract, source))
        })? {
            inputs.insert(name.clone(), contract);
            standalone.insert(name, source);
        }
        let mut outputs = BTreeMap::new();
        let mut output_from = BTreeMap::new();
        for (name, contract, from) in members(reader.optional(contract::OUTPUT), |name, value| {
            let mut output = value.table()?;
            let kind = output.required(contract_output::KIND)?;
            let shape = output.optional(contract_output::SHAPE);
            let from = output.required(contract_output::FROM)?;
            let contract = output_contract(&kind, shape)?;
            let from = from.slot_ref()?;
            output.finish()?;
            Ok((name, contract, from))
        })? {
            outputs.insert(name.clone(), contract);
            output_from.insert(name, from);
        }
        let outcomes = outcomes(&reader.required(contract::OUTCOMES)?)?;
        let result = reader.required(contract::RESULT)?.name()?;
        reader.finish()?;
        Ok(Self {
            contract: AlcoveContract {
                inputs,
                outputs,
                outcomes,
            },
            standalone,
            output_from,
            result,
        })
    }
}

#[cfg(test)]
mod tests;
