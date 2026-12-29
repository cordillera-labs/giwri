//! Ritual composition: flattening a parent and the Rituals filling its
//! Alcoves into one ordinary Ritual (`docs/ritual-composition-and-alcoves.md`,
//! `agent-plans/2026-12-05-alcove-first-slice.md` §3).
//!
//! [`Composition::compose`] is the one implementation. It takes texts, as
//! [`DocumentIdentity::compute`] does, so a live load and a resume from
//! pinned texts compose identically, and nothing else flattens. A root with no
//! composition declarations is *plain*: its Ritual is the parse. A root that
//! restates a contract is a fill run *standalone*: its contract reads become
//! their standalone sources. A root declaring Alcoves is *composed*: every
//! fill is namespaced under its Alcove, the parent's references to an Alcove
//! are aliased to the fill nodes they denote, and the existing validator
//! validates the result as one graph. Every refusal is located in the file
//! whose text is wrong.

mod acknowledgements;
mod checks;
mod parent_local;
mod rename;

use crate::consumer_normalization::normalized_consumer_ritual_record;
use crate::view_scopes::check_slots_at_fresh_directories;
use crate::{ConsumerRefusal, ConsumerRefusalCode, DocumentIdentity, IdentityError};
use crate::{NormalizationError, ValidatedConsumerRitual};
use acknowledgements::Merged;
use checks::{AliasTarget, ParentAlias, alias_targets, fill_local};
use giwri_domain::{ContentDigest, DigestDomain};
use giwri_grammar::{
    Acknowledgements, AdmissionPredicate, AdmissionValuePath, AdmissionValueSource, Alcove,
    CompositionDeclarations, ConsumerRitual, ConsumerRitualDocument, DefinitionError,
    ImportedContract, Name, ReportKind, SlotKind, StandaloneSource,
};
use rename::{Role, Site, map_predicate, map_ritual, namespaced};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Which document a node or a refusal belongs to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Component {
    /// The document composed: the parent, a standalone fill, or a plain
    /// Ritual.
    Root,
    /// The Ritual filling this Alcove.
    Fill(Name),
    /// The project configuration that binds the fills.
    Project,
}

/// How a root composed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionMode {
    /// No composition declarations: the Ritual is the parse.
    Plain,
    /// A fill run on its own: contract reads read their standalone sources.
    Standalone,
    /// A parent and its fills, flattened into one graph.
    Composed,
}

/// The refusals only composition has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompositionCode {
    /// An Alcove has no fill.
    MissingFill,
    /// A fill names no Alcove of the parent.
    UnknownAlcove,
    /// A fill's restated contract differs from its Alcove's.
    ContractMismatch,
    /// A fill's contract is not well formed against its own graph.
    InvalidContract,
    /// A parent depends on what an Alcove does not expose.
    InvalidAlcoveReference,
    /// A fill reads past its contract.
    ReadBeyondContract,
    /// A parent binds an Alcove input to a source that is not a tree.
    AlcoveBindingMismatch,
    /// A fill entry waits for nothing once composed.
    UnanchoredImportedSummon,
    /// A fill shape this slice does not compose.
    UnsupportedComposition,
}

impl CompositionCode {
    /// The stable `snake_case` code.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::MissingFill => "missing_fill",
            Self::UnknownAlcove => "unknown_alcove",
            Self::ContractMismatch => "contract_mismatch",
            Self::InvalidContract => "invalid_contract",
            Self::InvalidAlcoveReference => "invalid_alcove_reference",
            Self::ReadBeyondContract => "read_beyond_contract",
            Self::AlcoveBindingMismatch => "alcove_binding_mismatch",
            Self::UnanchoredImportedSummon => "unanchored_imported_summon",
            Self::UnsupportedComposition => "unsupported_composition",
        }
    }
}

/// What was refused: a component's own parse, identity or validation
/// refusal, or one only composition has.
#[derive(Debug, Clone, PartialEq)]
pub enum CompositionError {
    Definition(DefinitionError),
    Normalization(NormalizationError),
    Admission(ConsumerRefusal),
    Composition {
        code: CompositionCode,
        location: String,
        message: String,
    },
}

/// A refusal, and the component whose text it is located in.
#[derive(Debug, Clone, PartialEq)]
pub struct CompositionRefusal {
    component: Component,
    error: CompositionError,
}

impl CompositionRefusal {
    /// A composition refusal located at `location` in `component`.
    #[must_use]
    pub fn new(
        component: Component,
        code: CompositionCode,
        location: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            component,
            error: CompositionError::Composition {
                code,
                location: location.into(),
                message: message.into(),
            },
        }
    }

    fn of(component: Component, error: CompositionError) -> Self {
        Self { component, error }
    }

    /// The component whose text is wrong.
    #[must_use]
    pub const fn component(&self) -> &Component {
        &self.component
    }

    /// What was refused.
    #[must_use]
    pub const fn error(&self) -> &CompositionError {
        &self.error
    }

    /// The authored key path within the component.
    #[must_use]
    pub fn location(&self) -> &str {
        match &self.error {
            CompositionError::Definition(error) => error.location(),
            CompositionError::Normalization(error) => error.location(),
            CompositionError::Admission(error) => error.location(),
            CompositionError::Composition { location, .. } => location,
        }
    }

    /// The refusal's text, without its location. A message about a
    /// flattened graph names its nodes as flattened (`build/compile`).
    #[must_use]
    pub fn message(&self) -> String {
        match &self.error {
            CompositionError::Definition(error) => error.kind().to_string(),
            CompositionError::Normalization(error) => error.kind().to_string(),
            CompositionError::Admission(error) => error.message().to_owned(),
            CompositionError::Composition { message, .. } => message.clone(),
        }
    }

    /// The same composition refusal, moved to `location` in `component`: a
    /// caller that knows the project locates what the composer could only
    /// locate in the parent.
    #[must_use]
    pub fn relocated(self, component: Component, location: impl Into<String>) -> Self {
        let error = match self.error {
            CompositionError::Composition { code, message, .. } => CompositionError::Composition {
                code,
                location: location.into(),
                message,
            },
            other => other,
        };
        Self { component, error }
    }
}

impl fmt::Display for CompositionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.location(), self.message())
    }
}

impl std::error::Error for CompositionRefusal {}

/// A refusal of a composition rule, before its component is known.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fault {
    code: CompositionCode,
    location: String,
    message: String,
}

impl Fault {
    fn in_component(self, component: Component) -> CompositionRefusal {
        CompositionRefusal::new(component, self.code, self.location, self.message)
    }
}

fn identity_refusal(component: Component, error: IdentityError) -> CompositionRefusal {
    CompositionRefusal::of(
        component,
        match error {
            IdentityError::Definition(error) => CompositionError::Definition(error),
            IdentityError::Normalization(error) => CompositionError::Normalization(error),
        },
    )
}

/// A validated flattened Ritual, and what it was composed from.
#[derive(Debug, Clone)]
pub struct Composition {
    mode: CompositionMode,
    root: DocumentIdentity,
    fills: BTreeMap<Name, DocumentIdentity>,
    alcoves: BTreeSet<Name>,
    ritual: ValidatedConsumerRitual,
    flattened_definition: ContentDigest,
}

impl Composition {
    /// Composes the root document `root` with the texts filling its Alcoves,
    /// by Alcove, and validates the result.
    ///
    /// # Errors
    ///
    /// Returns the first refusal, located in the component whose text is
    /// wrong: a component's own parse or validation refusal, or one of the
    /// [`CompositionCode`]s.
    ///
    /// # Panics
    ///
    /// Never in practice: every component normalized on its own, and
    /// flattening only renames and moves what they declared, so the
    /// flattened Ritual normalizes too.
    pub fn compose(root: &str, fills: &BTreeMap<Name, &str>) -> Result<Self, CompositionRefusal> {
        let (identity, document) = DocumentIdentity::compute(root)
            .map_err(|error| identity_refusal(Component::Root, error))?;
        let alcoves = match document.composition() {
            Some(CompositionDeclarations::Alcoves(alcoves)) => alcoves.clone(),
            _ => BTreeMap::new(),
        };
        if let Some(unknown) = fills.keys().find(|alcove| !alcoves.contains_key(*alcove)) {
            return Err(CompositionRefusal::new(
                Component::Root,
                CompositionCode::UnknownAlcove,
                "ritual.alcove",
                format!("a fill is bound for '{unknown}', and this Ritual declares no such Alcove"),
            ));
        }
        let (mode, flattened, ritual, fills) = match document.composition() {
            None => {
                let flattened = document.ritual().clone();
                let ritual = ValidatedConsumerRitual::validate(flattened.clone())
                    .map_err(|error| admission(Component::Root, error))?;
                (CompositionMode::Plain, flattened, ritual, BTreeMap::new())
            }
            Some(CompositionDeclarations::Contract(contract)) => {
                let (flattened, ritual) = standalone(document.ritual(), contract)
                    .map_err(|refusal| refusal.in_component(Component::Root))?;
                (
                    CompositionMode::Standalone,
                    flattened,
                    ritual,
                    BTreeMap::new(),
                )
            }
            Some(CompositionDeclarations::Alcoves(_)) => {
                let (flattened, ritual, fills) = composed(&document, &alcoves, fills)?;
                (CompositionMode::Composed, flattened, ritual, fills)
            }
        };
        // Every component normalized on its own, and flattening only
        // renames and moves what they declared, so the flattened Ritual
        // normalizes too.
        let record = normalized_consumer_ritual_record(&flattened, &document.schemas)
            .expect("a Ritual flattened from normalizable components is normalizable");
        Ok(Self {
            mode,
            root: identity,
            fills,
            alcoves: alcoves.into_keys().collect(),
            ritual,
            flattened_definition: ContentDigest::compute(
                DigestDomain::NormalizedDefinition,
                &record.to_canonical_bytes(),
            ),
        })
    }

    /// How the root composed.
    #[must_use]
    pub const fn mode(&self) -> CompositionMode {
        self.mode
    }

    /// The identities of the root document as authored.
    #[must_use]
    pub const fn root_identity(&self) -> &DocumentIdentity {
        &self.root
    }

    /// The identities of each fill text, by Alcove.
    #[must_use]
    pub const fn fill_identities(&self) -> &BTreeMap<Name, DocumentIdentity> {
        &self.fills
    }

    /// The Alcoves the root declares.
    #[must_use]
    pub const fn alcoves(&self) -> &BTreeSet<Name> {
        &self.alcoves
    }

    /// The validated flattened Ritual.
    #[must_use]
    pub const fn ritual(&self) -> &ValidatedConsumerRitual {
        &self.ritual
    }

    /// The validated flattened Ritual, owned.
    #[must_use]
    pub fn into_ritual(self) -> ValidatedConsumerRitual {
        self.ritual
    }

    /// The flattened-definition identity: the `normalized-definition` digest
    /// of the flattened Ritual. It answers "would these execute
    /// identically?", and is never a `RitualRevision` association.
    #[must_use]
    pub const fn flattened_definition(&self) -> ContentDigest {
        self.flattened_definition
    }

    /// The rule an author is held to and a recorded run is not: a slot whose
    /// value is a file is not at a directory the engine makes. Such a slot can
    /// never be satisfied, but a Ritual pinned before the rule still says what
    /// ran, so only a loader of authored text asks.
    ///
    /// # Errors
    ///
    /// Returns the first such slot, located in the component that wrote it.
    pub fn check_authoring(&self) -> Result<(), CompositionRefusal> {
        check_slots_at_fresh_directories(self.ritual.ritual()).map_err(|error| {
            let (component, location) = component_location(error.location(), &self.alcoves);
            admission(component, error.with_location(location))
        })
    }

    /// The component a flattened node belongs to: exact, because no
    /// composing document's own names contain `/`.
    #[must_use]
    pub fn component_of(&self, node: &Name) -> Component {
        component_of(&self.alcoves, node.as_str())
    }
}

fn component_of(alcoves: &BTreeSet<Name>, node: &str) -> Component {
    node.split_once('/')
        .and_then(|(alcove, _)| alcoves.iter().find(|declared| declared.as_str() == alcove))
        .map_or(Component::Root, |alcove| Component::Fill(alcove.clone()))
}

fn admission(component: Component, error: ConsumerRefusal) -> CompositionRefusal {
    CompositionRefusal::of(component, CompositionError::Admission(error))
}

/// Why the whole standalone path can fail before its component is known.
enum Unlocated {
    Fault(Fault),
    Admission(ConsumerRefusal),
}

impl Unlocated {
    fn in_component(self, component: Component) -> CompositionRefusal {
        match self {
            Self::Fault(fault) => fault.in_component(component),
            Self::Admission(error) => admission(component, error),
        }
    }
}

/// A fill run on its own: its fill-local rules first, then each contract
/// read replaced by its standalone source, validated with its own entries.
fn standalone(
    ritual: &ConsumerRitual,
    contract: &ImportedContract,
) -> Result<(ConsumerRitual, ValidatedConsumerRitual), Unlocated> {
    fill_local(ritual, contract).map_err(Unlocated::Fault)?;
    let sources = contract
        .standalone
        .iter()
        .map(|(input, source)| {
            let path = match source {
                StandaloneSource::ProjectCapture => AdmissionValuePath {
                    source: AdmissionValueSource::ProjectCapture,
                    fields: Vec::new(),
                },
            };
            (input.clone(), path)
        })
        .collect();
    let flattened = rename::substituted(ritual, &sources);
    let validated =
        ValidatedConsumerRitual::validate(flattened.clone()).map_err(Unlocated::Admission)?;
    Ok((flattened, validated))
}

/// A fill ready to flatten: its identity, its Ritual, and its contract.
struct Prepared {
    identity: DocumentIdentity,
    ritual: ConsumerRitual,
    contract: ImportedContract,
}

/// Steps 1 and 3 for one fill: parse, preconditions, standalone validity,
/// and equality with its Alcove.
fn prepare(
    alcove_name: &Name,
    alcove: &Alcove,
    text: &str,
) -> Result<Prepared, CompositionRefusal> {
    let component = Component::Fill(alcove_name.clone());
    let unsupported = |location: &str, message: &str| {
        CompositionRefusal::new(
            component.clone(),
            CompositionCode::UnsupportedComposition,
            location,
            message,
        )
    };
    let (identity, document) = DocumentIdentity::compute(text)
        .map_err(|error| identity_refusal(component.clone(), error))?;
    let contract = match document.composition() {
        Some(CompositionDeclarations::Alcoves(_)) => {
            return Err(unsupported(
                "ritual.alcove",
                "a Ritual that fills an Alcove cannot declare Alcoves of its own yet",
            ));
        }
        Some(CompositionDeclarations::Contract(contract)) => contract.clone(),
        None => {
            return Err(CompositionRefusal::new(
                component,
                CompositionCode::ContractMismatch,
                "ritual",
                format!(
                    "this Ritual restates no [ritual.contract], so it cannot fill Alcove '{alcove_name}'"
                ),
            ));
        }
    };
    if !document.ritual().arguments.is_empty() {
        return Err(unsupported(
            "ritual.argument",
            "a Ritual that fills an Alcove declares no arguments yet, so it cannot loop either",
        ));
    }
    if document.fault_overlay.is_some() {
        return Err(unsupported(
            "fault_overlay",
            "a fill's fault overlay would be dropped by flattening, so it is refused",
        ));
    }
    if document.metadata.is_some() {
        return Err(unsupported(
            "metadata",
            "a fill's metadata would be dropped by flattening, so it is refused",
        ));
    }
    standalone(document.ritual(), &contract)
        .map_err(|error| error.in_component(component.clone()))?;
    if let Some((location, message)) = contract_difference(alcove_name, &alcove.contract, &contract)
    {
        return Err(CompositionRefusal::new(
            component,
            CompositionCode::ContractMismatch,
            location,
            message,
        ));
    }
    Ok(Prepared {
        identity,
        ritual: document.ritual().clone(),
        contract,
    })
}

/// The first member at which a fill's contract differs from its Alcove's, as
/// a location in the fill and a message naming the Alcove's member.
fn contract_difference(
    alcove: &Name,
    expected: &giwri_grammar::AlcoveContract,
    restated: &ImportedContract,
) -> Option<(String, String)> {
    for (side, expected, restated) in [
        ("input", &expected.inputs, &restated.contract.inputs),
        ("output", &expected.outputs, &restated.contract.outputs),
    ] {
        let names: BTreeSet<&Name> = expected.keys().chain(restated.keys()).collect();
        for member in names {
            if expected.get(member) != restated.get(member) {
                let parent = expected.get(member).map_or_else(
                    || "declares no such member".to_owned(),
                    |contract| format!("declares {}", contract_text(contract)),
                );
                return Some((
                    format!("ritual.contract.{side}.{member}"),
                    format!(
                        "Alcove '{alcove}' {side} '{member}' {parent}, and this contract restates it differently"
                    ),
                ));
            }
        }
    }
    (expected.outcomes != restated.contract.outcomes).then(|| {
        let labels: Vec<&str> = expected.outcomes.iter().map(Name::as_str).collect();
        (
            "ritual.contract.outcomes".to_owned(),
            format!(
                "Alcove '{alcove}' routes on the outcomes [{}], and this contract restates others",
                labels.join(", ")
            ),
        )
    })
}

fn contract_text(contract: &giwri_grammar::ValueContract) -> String {
    match &contract.shape {
        Some(shape) => format!("a {} of shape {shape:?}", contract.kind),
        None => format!("a {}", contract.kind),
    }
}

/// Steps 2 to 8 for a parent: resolve and prepare each fill, alias the
/// parent, rewrite each fill, merge, check each Alcove binding, and validate
/// the result as one graph.
fn composed(
    document: &ConsumerRitualDocument,
    alcoves: &BTreeMap<Name, Alcove>,
    texts: &BTreeMap<Name, &str>,
) -> Result<
    (
        ConsumerRitual,
        ValidatedConsumerRitual,
        BTreeMap<Name, DocumentIdentity>,
    ),
    CompositionRefusal,
> {
    let mut prepared = BTreeMap::new();
    for (alcove_name, alcove) in alcoves {
        let Some(text) = texts.get(alcove_name) else {
            return Err(CompositionRefusal::new(
                Component::Root,
                CompositionCode::MissingFill,
                format!("ritual.alcove.{alcove_name}"),
                format!("Alcove '{alcove_name}' has no fill"),
            ));
        };
        prepared.insert(alcove_name.clone(), prepare(alcove_name, alcove, text)?);
    }
    let targets = alias_targets(
        prepared
            .iter()
            .map(|(alcove, fill)| (alcove, &fill.contract)),
    );
    let parent = document.ritual();
    let exempt = acknowledgements::abstract_check(parent, alcoves, &targets)
        .map_err(|fault| fault.in_component(Component::Root))?;
    let mut flattened = map_ritual(parent, &mut ParentAlias { alcoves: &targets })
        .map_err(|fault| fault.in_component(Component::Root))?;
    let mut merged = Merged::of_parent(
        &parent.acknowledge,
        std::mem::take(&mut flattened.acknowledge),
        &targets,
    );
    let mut sources = BTreeMap::new();
    for (alcove_name, alcove) in alcoves {
        let fill = &prepared[alcove_name];
        let bound = bound_sources(alcove_name, alcove, &targets)?;
        let admission = pushed_admission(alcove_name, alcove, &targets)?;
        let (authored, renamed) = flattened_fill(alcove_name, fill, &bound, &admission);
        let ConsumerRitual {
            runtimes,
            summons,
            expansions,
            gathers,
            groups,
            acknowledge,
            ..
        } = renamed;
        merged.add_fill(alcove_name, &authored, acknowledge);
        flattened.runtimes.extend(runtimes);
        flattened.summons.extend(summons);
        flattened.expansions.extend(expansions);
        flattened.gathers.extend(gathers);
        flattened.groups.extend(groups);
        sources.insert(alcove_name.clone(), bound);
    }
    flattened.acknowledge = merged.acknowledgements();
    for (alcove_name, bound) in &sources {
        check_bindings(&flattened, alcove_name, bound)?;
    }
    let alcove_names = alcoves.keys().cloned().collect();
    let validated = ValidatedConsumerRitual::validate_composed(
        flattened.clone(),
        &|node, kind, qualifier, producers| {
            exempt.contains(&(node.clone(), kind, qualifier.clone()))
                || merged.alias_exempt(node, kind, qualifier, producers, &|claimant| {
                    component_of(&alcove_names, claimant)
                })
        },
    )
    .map_err(|error| relocated(error, &alcove_names, &merged))?;
    let identities = prepared
        .into_iter()
        .map(|(alcove, fill)| (alcove, fill.identity))
        .collect();
    Ok((flattened, validated, identities))
}

/// Each Alcove input's parent source, aliased into the flattened graph.
fn bound_sources(
    alcove_name: &Name,
    alcove: &Alcove,
    targets: &BTreeMap<Name, AliasTarget>,
) -> Result<BTreeMap<Name, AdmissionValuePath>, CompositionRefusal> {
    let mut alias = ParentAlias { alcoves: targets };
    alcove
        .sources
        .iter()
        .map(|(input, source)| {
            let site = Site {
                location: format!("ritual.alcove.{alcove_name}.input.{input}.from"),
                role: Role::Input { optional: false },
            };
            rename::Mapper::path(&mut alias, source, &site)
                .map(|path| (input.clone(), path))
                .map_err(|fault| fault.in_component(Component::Root))
        })
        .collect()
}

/// The Alcove's `when` and `after`, aliased into the flattened graph.
fn pushed_admission(
    alcove_name: &Name,
    alcove: &Alcove,
    targets: &BTreeMap<Name, AliasTarget>,
) -> Result<(Option<AdmissionPredicate>, Vec<Name>), CompositionRefusal> {
    let mut alias = ParentAlias { alcoves: targets };
    let at = |key: &str, role| Site {
        location: format!("ritual.alcove.{alcove_name}.{key}"),
        role,
    };
    let when = alcove
        .when
        .as_ref()
        .map(|when| map_predicate(when, &at("when", Role::When), &mut alias))
        .transpose();
    let after_site = at("after", Role::After);
    let after = alcove
        .after
        .iter()
        .map(|producer| rename::Mapper::producer(&mut alias, producer, &after_site))
        .collect::<Result<Vec<_>, _>>();
    match (when, after) {
        (Ok(when), Ok(after)) => Ok((when, after)),
        (Err(fault), _) | (_, Err(fault)) => Err(fault.in_component(Component::Root)),
    }
}

/// One fill, namespaced, substituted, with each command Summon's defaults
/// pushed down explicitly and the Alcove's admission pushed onto its
/// entries (plan §3 step 6), beside the acknowledgements it keeps as
/// authored: its result producer's outcome and disposition entries are
/// dropped, because composed those cases are the Alcove's.
fn flattened_fill(
    alcove_name: &Name,
    fill: &Prepared,
    bound: &BTreeMap<Name, AdmissionValuePath>,
    (when, after): &(Option<AdmissionPredicate>, Vec<Name>),
) -> (Acknowledgements, ConsumerRitual) {
    let mut kept = fill.ritual.clone();
    if let Some(kinds) = kept.acknowledge.get_mut(&fill.contract.result) {
        kinds.remove(&ReportKind::UnhandledOutcome);
        kinds.remove(&ReportKind::UnhandledFailure);
        if kinds.is_empty() {
            kept.acknowledge.remove(&fill.contract.result);
        }
    }
    let mut renamed = rename::namespaced_fill(alcove_name, &kept, bound);
    for (name, summon) in &fill.ritual.summons {
        let flattened = renamed
            .summons
            .get_mut(&namespaced(alcove_name, name))
            .expect("every fill Summon is renamed");
        if summon.boundary.is_none() {
            // Standalone validity guarantees the fill resolves its own
            // Runtime, so the parent's default never applies here.
            let runtime = crate::effective_runtime(&fill.ritual, name)
                .expect("a standalone-valid fill resolves every command Summon's Runtime");
            if flattened.runtime.is_none() {
                flattened.runtime = Some(namespaced(alcove_name, runtime.name()));
            }
            flattened.diagnostic_capture = Some(summon.effective_diagnostic_capture(
                fill.ritual.diagnostic_capture,
                runtime.definition(),
            ));
        }
        if fill.ritual.entries.contains(name) {
            let control = &mut flattened.control;
            // An entry's own guard, if it has one, is conjoined with the
            // Alcove's.
            let guards: Vec<_> = control
                .when
                .take()
                .into_iter()
                .chain(when.clone())
                .collect();
            control.when = match <[AdmissionPredicate; 1]>::try_from(guards) {
                Ok([only]) => Some(only),
                Err(guards) => (!guards.is_empty()).then_some(AdmissionPredicate::All(guards)),
            };
            control.after.extend(after.iter().cloned());
        }
    }
    (kept.acknowledge, renamed)
}

/// Each Alcove input must be bound to a tree (plan §3 step 6, I6).
fn check_bindings(
    flattened: &ConsumerRitual,
    alcove_name: &Name,
    bound: &BTreeMap<Name, AdmissionValuePath>,
) -> Result<(), CompositionRefusal> {
    for (input, source) in bound {
        let contract = crate::consumer_input_validation::input_contract(flattened, source);
        if !matches!(&contract, Ok(Some(contract)) if contract.kind == SlotKind::Tree && contract.shape.is_none())
        {
            let found = match contract {
                Ok(Some(contract)) => format!("a {}", contract.kind),
                Ok(None) => "a value with no tree contract".to_owned(),
                Err(reason) => reason.to_owned(),
            };
            return Err(CompositionRefusal::new(
                Component::Root,
                CompositionCode::AlcoveBindingMismatch,
                format!("ritual.alcove.{alcove_name}.input.{input}"),
                format!(
                    "Alcove '{alcove_name}' input '{input}' is a tree, and its source '{source}' is {found}"
                ),
            ));
        }
    }
    Ok(())
}

/// A validator refusal about the flattened graph, located in the file that
/// wrote its subject: constructs by namespace, acknowledgements by origin.
fn relocated(
    error: ConsumerRefusal,
    alcoves: &BTreeSet<Name>,
    merged: &Merged,
) -> CompositionRefusal {
    if let Some((component, location)) = merged.origin_of(error.location()) {
        return admission(component, error.with_location(location));
    }
    let (component, location) = component_location(error.location(), alcoves);
    if error.code() == ConsumerRefusalCode::InvalidEntry && matches!(component, Component::Fill(_))
    {
        return CompositionRefusal::new(
            component,
            CompositionCode::UnanchoredImportedSummon,
            location,
            format!(
                "{}; once composed it is a root of the parent's graph, so give its Alcove a 'when' or 'after'",
                error.message()
            ),
        );
    }
    admission(component, error.with_location(location))
}

/// The component a location in the flattened graph belongs to, by the
/// namespace of the construct it names, and the location within it.
fn component_location(flattened: &str, alcoves: &BTreeSet<Name>) -> (Component, String) {
    let parts: Vec<&str> = flattened.splitn(3, '.').collect();
    match parts.as_slice() {
        ["ritual", kind, rest]
            if matches!(
                *kind,
                "summon" | "expansion" | "gather" | "group" | "runtime"
            ) =>
        {
            match component_of(alcoves, rest) {
                Component::Fill(alcove) => {
                    let stripped = &rest[alcove.as_str().len() + 1..];
                    (Component::Fill(alcove), format!("ritual.{kind}.{stripped}"))
                }
                other => (other, flattened.to_owned()),
            }
        }
        _ => (Component::Root, flattened.to_owned()),
    }
}

#[cfg(test)]
mod tests;
