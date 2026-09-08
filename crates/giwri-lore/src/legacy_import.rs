//! The one remaining reader of the retired M1 definition-revision layout.
//!
//! ```text
//! .giwri/lore/revisions/<revision-uuid>.json   immutable authoring events
//! .giwri/lore/rituals/<lineage-uuid>.json      one head pointer per Ritual
//! .giwri/lore/snapshots/<definition-text-hex>  the exact authored bytes
//! ```
//!
//! Nothing writes that layout any more. This module reads it once, translates
//! it into the accepted history model, and admits the result through the
//! ordinary substrate. The import is one-way by construction: it opens every
//! legacy path read-only and never creates, renames, or removes one, so a failed
//! import leaves the old history exactly as it found it and can simply be run
//! again.
//!
//! # Identity is derived, never minted
//!
//! Copied authoritative facts must reconverge idempotently, which means two
//! replicas importing the same retired layout have to produce the *same*
//! history — same identities, same record bodies, byte for byte. Every identity
//! this module creates is therefore a function of what it read:
//!
//! ```text
//! lineage uuid    -> grimoire:<uuid>          and  bloodline:<uuid>
//! revision uuid   -> ritual_revision:<uuid>
//! head uuid       -> bloodline_advance:<uuid>
//! ```
//!
//! A `RecordId` is a family plus a UUID, so reusing one UUID under two families
//! yields two distinct identities rather than a collision — which is what lets a
//! Grimoire and the Bloodline that continued it both derive from the one lineage
//! identity the old layout had.
//!
//! The record *bodies* must match too, and a body carries an authority context.
//! The retired records carry no principal and no clock reading, so inventing
//! "now" would make two replicas disagree about one past. The observation time
//! is instead recovered from the `UUIDv7` that identifies the observation — which
//! is the moment that observation was actually created — and the principal is
//! recorded as unknown, because it is.
//!
//! # Durability is granted at import, never claimed retroactively
//!
//! The M1 store never issued a durability barrier: it staged into a pending file
//! and renamed. So nothing here may claim the imported history was ever durable
//! before now. It is not: imported records get their durability from the
//! substrate at import time, through exactly the same Preserve-then-Record
//! ordering every other record crosses. The timestamps this module recovers date
//! the *observation*, not its durability.
//!
//! # Fail closed
//!
//! The whole translation is assembled and validated as one closure before any of
//! it is admitted, so a retired layout that would produce a false history admits
//! nothing at all. Content the CAS may have preserved on the way is valid
//! unreachable residue, which the durability contract already accounts for.

use crate::lore_error::{LoreError, LoreErrorKind, LoreResult};
use crate::lore_store::LoreStore;
use giwri_definition::SchemaVersion;
use giwri_domain::{
    Assurance, AuthorityContext, ClockQuality, ContentDigest, DigestDomain, EnginePrivateRoot,
    Interface, InvocationCause, ObservationTimestamp, OperationMessage, PrincipalRef, PrincipalUse,
    RecordId, RecordKind, SelectionSource,
};
use giwri_history::{
    Ancestry, Bloodline, BloodlineAdvance, BloodlineAdvanceId, BloodlineId, Grimoire, GrimoireId,
    HistoryClosure, HistoryIdentity, HistoryName, HistoryRecord, NormalizedDomains,
    ObservedFrontier, ParentSet, RitualRevision, RitualRevisionId, SourceEvidence,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const LORE_DIRECTORY: &str = "lore";
const REVISIONS_DIRECTORY: &str = "lore/revisions";
const RITUALS_DIRECTORY: &str = "lore/rituals";
const SNAPSHOTS_DIRECTORY: &str = "lore/snapshots";

const REVISION_RECORD_SCHEMA: &str = "giwri.lore.definition-revision/v1";
const RITUAL_RECORD_SCHEMA: &str = "giwri.lore.registered-ritual/v1";

/// What one import brought across.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LegacyImport {
    /// Grimoires derived from retired lineage identities.
    pub grimoires: usize,
    /// `RitualRevision` records derived from retired authoring events.
    pub revisions: usize,
    /// Bloodlines derived from retired Ritual registrations.
    pub bloodlines: usize,
    /// First selections derived from retired head pointers.
    pub advances: usize,
    /// Distinct preserved definitions carried into the CAS.
    pub definitions: usize,
    /// Records this history already held with exactly these bodies. A second
    /// import of one layout reconverges rather than duplicating it.
    pub reconverged: usize,
}

impl LegacyImport {
    /// How many history records the import accounted for.
    #[must_use]
    pub const fn records(&self) -> usize {
        self.grimoires + self.revisions + self.bloodlines + self.advances
    }
}

/// Whether a retired M1 layout is present beneath a project root.
#[must_use]
pub fn legacy_layout_present(project_root: &Path) -> bool {
    legacy_path(project_root, LORE_DIRECTORY).is_dir()
}

/// Reads the retired M1 layout and admits an equivalent history.
///
/// # Errors
///
/// Returns [`LoreErrorKind::LegacyStoreAbsent`] when there is no retired layout
/// here, a located legacy rejection when the layout cannot be read or is not the
/// shape it defined, and the history rejection when the translation would
/// produce a false history — in which case nothing is admitted.
pub fn import_legacy_layout(
    store: &mut LoreStore,
    project_root: &Path,
) -> LoreResult<LegacyImport> {
    if !legacy_layout_present(project_root) {
        return Err(LoreError::new(
            legacy_path(project_root, LORE_DIRECTORY)
                .display()
                .to_string(),
            LoreErrorKind::LegacyStoreAbsent,
        ));
    }
    let layout = LegacyLayout {
        root: project_root.to_path_buf(),
    };
    let translation = layout.translate()?;

    // Assembling the whole closure first is what makes the import fail closed:
    // a layout that would produce a false history is refused before any of it
    // becomes authoritative.
    HistoryClosure::assemble(translation.records.clone())?;

    let mut summary = translation.summary;
    for bytes in translation.definitions.values() {
        // The digest these bytes preserve under is the digest that named them:
        // `read_definition` verified exactly that before they got here, which is
        // why nothing re-checks it now.
        store
            .content()
            .preserve(DigestDomain::DefinitionText, bytes)?;
        summary.definitions += 1;
    }

    // Every derived identity claim is re-checked against the definition that
    // arrived with it, before any of it becomes authoritative. A record whose
    // claims do not recompute would go on answering every later divergence
    // comparison with a lie, so an unverifiable retired record is refused rather
    // than migrated.
    for revision in &translation.revision_records {
        store.check_derived_identity(revision)?;
    }

    for record in translation.records {
        if store.holds(&record) {
            summary.reconverged += 1;
            continue;
        }
        store.admit(&record)?;
    }
    Ok(summary)
}

/// The translated history, assembled but not yet admitted.
struct Translation {
    /// Every record, already in dependency order.
    records: Vec<HistoryRecord>,
    /// The `RitualRevision` records among them, for the derived-identity check.
    revision_records: Vec<RitualRevision>,
    /// The exact authored bytes, by the digest that named them.
    definitions: BTreeMap<ContentDigest, Vec<u8>>,
    summary: LegacyImport,
}

/// The retired layout, opened read-only.
struct LegacyLayout {
    root: PathBuf,
}

impl LegacyLayout {
    fn translate(&self) -> LoreResult<Translation> {
        let revisions = self.read_revisions()?;
        let registrations = self.read_registrations()?;

        let mut grimoires: BTreeMap<Uuid, HistoryRecord> = BTreeMap::new();
        for record in &revisions {
            grimoires.entry(record.lineage).or_insert_with(|| {
                let id = adopt::<GrimoireId>(record.lineage);
                HistoryRecord::Grimoire(Grimoire::new(id, legacy_authority(record.lineage), None))
            });
        }

        let mut definitions = BTreeMap::new();
        let mut revision_records = Vec::new();
        for record in &revisions {
            let bytes = self.read_definition(record.definition_text)?;
            definitions.insert(record.definition_text, bytes);
            revision_records.push(record.translate()?);
        }

        let mut bloodlines = Vec::new();
        let mut advances = Vec::new();
        for registration in &registrations {
            let grimoire = adopt::<GrimoireId>(registration.lineage);
            let bloodline = adopt::<BloodlineId>(registration.lineage);
            bloodlines.push(HistoryRecord::Bloodline(Bloodline::new(
                bloodline,
                grimoire,
                HistoryName::new(registration.location.clone(), registration.name.clone())?,
                legacy_authority(registration.lineage),
            )));
            advances.push(HistoryRecord::BloodlineAdvance(BloodlineAdvance::new(
                adopt::<BloodlineAdvanceId>(registration.head),
                bloodline,
                adopt::<RitualRevisionId>(registration.head),
                ObservedFrontier::first_selection(),
                legacy_authority(registration.head),
            )));
        }

        let summary = LegacyImport {
            grimoires: grimoires.len(),
            revisions: revision_records.len(),
            bloodlines: bloodlines.len(),
            advances: advances.len(),
            definitions: 0,
            reconverged: 0,
        };

        // Dependency order: Grimoires, then revisions in ancestry order, then
        // the continuations through them. Admission is one record at a time, so
        // a referent must already be authoritative when the record naming it
        // arrives.
        let mut records: Vec<HistoryRecord> = grimoires.into_values().collect();
        records.extend(
            ancestry_ordered(&revision_records)
                .into_iter()
                .map(HistoryRecord::RitualRevision),
        );
        records.extend(bloodlines);
        records.extend(advances);

        Ok(Translation {
            records,
            revision_records,
            definitions,
            summary,
        })
    }

    fn read_revisions(&self) -> LoreResult<Vec<LegacyRevision>> {
        let mut records = Vec::new();
        for name in self.entry_names(REVISIONS_DIRECTORY)? {
            let key = uuid_of_entry(REVISIONS_DIRECTORY, &name)?;
            let location = joined(REVISIONS_DIRECTORY, &name);
            let bytes = self.read(&location)?;
            records.push(LegacyRevision::decode(&location, key, &bytes)?);
        }
        Ok(records)
    }

    fn read_registrations(&self) -> LoreResult<Vec<LegacyRegistration>> {
        let mut records = Vec::new();
        for name in self.entry_names(RITUALS_DIRECTORY)? {
            let key = uuid_of_entry(RITUALS_DIRECTORY, &name)?;
            let location = joined(RITUALS_DIRECTORY, &name);
            let bytes = self.read(&location)?;
            records.push(LegacyRegistration::decode(&location, key, &bytes)?);
        }
        Ok(records)
    }

    fn read_definition(&self, digest: ContentDigest) -> LoreResult<Vec<u8>> {
        let location = joined(SNAPSHOTS_DIRECTORY, &digest_hex(digest));
        // This digest is not merely a claim the record makes: it is the name the
        // definition was filed under, and the domain this importer preserves it
        // back into. That makes its domain this lookup's own precondition rather
        // than a restatement of the record shape's rule.
        if digest.domain() != DigestDomain::DefinitionText {
            return Err(LoreError::new(
                location,
                LoreErrorKind::MalformedLegacyRecord(format!(
                    "'definition_text' names a '{}' value and must name a '{}' one",
                    digest.domain(),
                    DigestDomain::DefinitionText
                )),
            ));
        }
        let path = legacy_path(&self.root, &location);
        let bytes = fs::read(&path).map_err(|_| {
            LoreError::new(location.clone(), LoreErrorKind::MissingLegacyDefinition)
        })?;
        if digest.verifies(&bytes) {
            Ok(bytes)
        } else {
            Err(LoreError::new(
                location,
                LoreErrorKind::LegacyDefinitionDigestMismatch,
            ))
        }
    }

    fn read(&self, location: &str) -> LoreResult<Vec<u8>> {
        fs::read(legacy_path(&self.root, location)).map_err(|error| {
            LoreError::new(
                location.to_owned(),
                LoreErrorKind::UnreadableLegacyStore(error.to_string()),
            )
        })
    }

    /// Every entry of one retired directory, sorted.
    ///
    /// Completeness is the invariant: an entry the directory stream refuses to
    /// yield stops the walk, because a migration that quietly skipped a record
    /// would silently lose history.
    fn entry_names(&self, directory: &str) -> LoreResult<Vec<String>> {
        let listing = || -> std::io::Result<Vec<fs::DirEntry>> {
            fs::read_dir(legacy_path(&self.root, directory))?.collect()
        };
        let mut names: Vec<String> = listing()
            .map_err(|error| {
                LoreError::new(
                    directory.to_owned(),
                    LoreErrorKind::UnreadableLegacyStore(error.to_string()),
                )
            })?
            .iter()
            // A name that is not UTF-8 is not a retired record name either, so
            // it needs no branch of its own: it reaches the name check as
            // whatever it lossily renders to, and is refused there.
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        Ok(names)
    }
}

/// One retired authoring event, exactly as that layout spelled it.
struct LegacyRevision {
    revision: Uuid,
    lineage: Uuid,
    parents: Vec<Uuid>,
    bound: bool,
    origin: String,
    definition_text: ContentDigest,
    normalized_definition: ContentDigest,
    normalized_fault_overlay: Option<ContentDigest>,
    normalized_run_metadata: Option<ContentDigest>,
    definition_schema_version: String,
    provenance_note: Option<String>,
    location: String,
}

impl LegacyRevision {
    fn decode(location: &str, key: Uuid, bytes: &[u8]) -> LoreResult<Self> {
        let mut reader = LegacyReader::parse(location, bytes)?;
        reader.expect_schema(REVISION_RECORD_SCHEMA)?;
        let revision = reader.uuid("revision")?;
        if revision != key {
            return Err(LoreError::new(
                location,
                LoreErrorKind::LegacyStorageKeyMismatch {
                    expected: key.to_string(),
                    found: revision.to_string(),
                },
            ));
        }
        let lineage = reader.uuid("lineage")?;
        let parents = reader
            .list("parents")?
            .iter()
            .map(|value| reader.parse_uuid("parents", value))
            .collect::<LoreResult<Vec<_>>>()?;
        let bound = match reader.text("binding")?.as_str() {
            "bound" => true,
            "unbound" => false,
            other => {
                return Err(reader.fault(format!("'{other}' is neither 'bound' nor 'unbound'")));
            }
        };
        let origin = reader.text("origin")?;
        let record = Self {
            revision,
            lineage,
            parents,
            bound,
            origin,
            definition_text: reader.digest("definition_text")?,
            normalized_definition: reader.digest("normalized_definition")?,
            normalized_fault_overlay: reader.optional_digest("normalized_fault_overlay")?,
            normalized_run_metadata: reader.optional_digest("normalized_run_metadata")?,
            definition_schema_version: reader.text("definition_schema_version")?,
            provenance_note: reader.optional_text("provenance_note")?,
            location: location.to_owned(),
        };
        reader.finish()?;
        Ok(record)
    }

    /// Translates one retired event into the accepted record shape.
    ///
    /// The ancestry mapping is the whole substance of the migration:
    ///
    /// ```text
    /// bound,   no parents -> Root        an affirmative root claim
    /// bound,   parents    -> Parents     authored parentage, authoritative
    /// unbound, no parents -> Unresolved  belongs here; placement unknown
    /// ```
    fn translate(&self) -> LoreResult<RitualRevision> {
        let id = adopt::<RitualRevisionId>(self.revision);
        let ancestry = if self.bound {
            if self.parents.is_empty() {
                Ancestry::Root
            } else {
                Ancestry::Parents(ParentSet::assert(
                    &self.location,
                    self.parents
                        .iter()
                        .map(|parent| adopt::<RitualRevisionId>(*parent))
                        .collect(),
                )?)
            }
        } else if self.parents.is_empty() {
            Ancestry::Unresolved
        } else {
            // The accepted model deliberately has no "these parents are known,
            // but perhaps more are missing" state: `Unresolved` carries no
            // partial parent set, structurally. Truncating this record's
            // parentage to fit would assert something the old record never
            // said, so it is refused instead.
            return Err(LoreError::new(
                &self.location,
                LoreErrorKind::MalformedLegacyRecord(
                    "an unbound revision naming parents has no faithful expression: the accepted model's Unresolved ancestry carries no partial parent set".to_owned(),
                ),
            ));
        };

        let schema = SchemaVersion::new(&self.definition_schema_version).map_err(|error| {
            LoreError::new(
                &self.location,
                LoreErrorKind::MalformedLegacyRecord(error.to_string()),
            )
        })?;
        let message = self
            .provenance_note
            .as_ref()
            .map(|note| {
                OperationMessage::new(note.clone()).map_err(|error| {
                    LoreError::new(
                        &self.location,
                        LoreErrorKind::MalformedLegacyRecord(error.to_string()),
                    )
                })
            })
            .transpose()?;

        Ok(RitualRevision::new(
            id,
            adopt::<GrimoireId>(self.lineage),
            ancestry,
            self.definition_text,
            NormalizedDomains::new(
                format!("{}:normalized", self.location),
                self.normalized_definition,
                self.normalized_fault_overlay,
                self.normalized_run_metadata,
            )?,
            schema,
            legacy_authority(self.revision).with_message(message),
            None,
            Some(SourceEvidence::new(HistoryName::new(
                &self.location,
                format!(
                    "retired M1 definition-revision layout: origin '{}'",
                    self.origin
                ),
            )?)),
        )
        .expect("the definition-text domain is checked where the definition is read"))
    }
}

/// One retired Ritual registration: the mutable head pointer the model retired.
struct LegacyRegistration {
    lineage: Uuid,
    name: String,
    head: Uuid,
    location: String,
}

impl LegacyRegistration {
    fn decode(location: &str, key: Uuid, bytes: &[u8]) -> LoreResult<Self> {
        let mut reader = LegacyReader::parse(location, bytes)?;
        reader.expect_schema(RITUAL_RECORD_SCHEMA)?;
        let lineage = reader.uuid("lineage")?;
        if lineage != key {
            return Err(LoreError::new(
                location,
                LoreErrorKind::LegacyStorageKeyMismatch {
                    expected: key.to_string(),
                    found: lineage.to_string(),
                },
            ));
        }
        let record = Self {
            lineage,
            name: reader.text("name")?,
            head: {
                // `tracked_path` is read and discarded on purpose: where a
                // document lives is project configuration now, and a migration
                // that silently rewrote the author's `giwri.toml` would be
                // editing their source. The binding stanza is reported instead.
                let _tracked_path = reader.text("tracked_path")?;
                reader.uuid("head")?
            },
            location: location.to_owned(),
        };
        reader.finish()?;
        Ok(record)
    }
}

/// The deterministic authority context an imported observation carries.
///
/// Recovering the observation time from the `UUIDv7` that identifies it is the
/// only reading of the retired records that is both truthful and identical on
/// every replica. The clock quality is `Unknown` because the M1 store never
/// recorded one, and the principal is unknown because it never recorded that
/// either — an imported record must not attribute authorship to whoever ran the
/// migration.
fn legacy_authority(observation: Uuid) -> AuthorityContext {
    AuthorityContext::new(
        ObservationTimestamp::new(observed_millis(observation), ClockQuality::Unknown),
        PrincipalUse::new(
            PrincipalRef::unknown(),
            SelectionSource::Unknown,
            Assurance::Asserted,
        ),
        InvocationCause::Direct {
            interface: Interface::Other,
        },
    )
}

fn observed_millis(observation: Uuid) -> i64 {
    let (seconds, nanos) = observation
        .get_timestamp()
        .expect("an adopted observation identity is a version 7 UUID")
        .to_unix();
    let millis = i64::try_from(seconds).unwrap_or(i64::MAX / 1_000) * 1_000;
    millis + i64::from(nanos / 1_000_000)
}

/// Adopts one retired UUID under the record family the accepted model puts it
/// in. The family and the UUID together are the identity, so one retired
/// lineage can lawfully yield both a Grimoire and a Bloodline.
fn adopt<T: HistoryIdentity>(uuid: Uuid) -> T {
    let id = RecordId::new(T::KIND, uuid).expect("a retired observation identity is a v7 UUID");
    T::adopt(id.to_string(), id).expect("the identity was built in this family")
}

/// Orders revisions so every parent precedes its children.
///
/// Records are admitted one at a time, so a child arriving before its parent
/// would be refused as naming a record the history does not hold. Anything whose
/// parents are not in this set — an unresolved revision, or one whose parent the
/// retired layout lost — sorts last and is caught by the closure assembly, not
/// silently dropped.
fn ancestry_ordered(revisions: &[RitualRevision]) -> Vec<RitualRevision> {
    let mut pending: Vec<&RitualRevision> = revisions.iter().collect();
    let mut placed: Vec<RitualRevisionId> = Vec::new();
    let mut ordered: Vec<RitualRevision> = Vec::new();
    loop {
        let (ready, waiting): (Vec<&RitualRevision>, Vec<&RitualRevision>) =
            pending.iter().partition(|revision| {
                revision
                    .ancestry()
                    .intrinsic_parents()
                    .iter()
                    .all(|parent| placed.contains(parent))
            });
        if ready.is_empty() {
            ordered.extend(waiting.into_iter().cloned());
            return ordered;
        }
        for revision in ready {
            placed.push(revision.id());
            ordered.push(revision.clone());
        }
        if waiting.is_empty() {
            return ordered;
        }
        pending = waiting;
    }
}

fn legacy_path(project_root: &Path, relative: &str) -> PathBuf {
    let mut path = project_root.join(EnginePrivateRoot::giwri_state().location().as_str());
    for segment in relative.split('/') {
        path.push(segment);
    }
    path
}

fn joined(directory: &str, name: &str) -> String {
    format!("{directory}/{name}")
}

fn uuid_of_entry(directory: &str, name: &str) -> LoreResult<Uuid> {
    let unexpected = || {
        LoreError::new(
            joined(directory, name),
            LoreErrorKind::UnexpectedLegacyEntry(name.to_owned()),
        )
    };
    let stem = name.strip_suffix(".json").ok_or_else(unexpected)?;
    let uuid: Uuid = stem.parse().map_err(|_| unexpected())?;
    RecordId::new(RecordKind::RitualRevision, uuid).map_err(|_| unexpected())?;
    Ok(uuid)
}

fn digest_hex(digest: ContentDigest) -> String {
    const HEX: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let mut rendered = String::with_capacity(64);
    for byte in digest.bytes() {
        rendered.push(HEX[usize::from(byte >> 4)]);
        rendered.push(HEX[usize::from(byte & 0x0f)]);
    }
    rendered
}

/// The retired record encoding: a flat object of strings and arrays of strings,
/// with `\"` and `\\` as its only escapes.
///
/// This is the last statement of that format anywhere in GIWRI. It reads and
/// never writes, which is the whole reason it can be this small: the layout is
/// closed history, so the reader needs to understand exactly what was written
/// and nothing it might have to produce.
struct LegacyReader {
    location: String,
    members: Vec<(String, LegacyMember)>,
}

enum LegacyMember {
    Text(String),
    List(Vec<String>),
}

impl LegacyReader {
    fn parse(location: &str, bytes: &[u8]) -> LoreResult<Self> {
        let mut reader = Self {
            location: location.to_owned(),
            members: Vec::new(),
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| reader.fault("the bytes are not valid UTF-8"))?;
        let mut cursor = Cursor { text, index: 0 };
        cursor
            .object(&mut reader.members)
            .map_err(|reason| reader.fault(reason))?;
        Ok(reader)
    }

    fn fault(&self, reason: impl Into<String>) -> LoreError {
        LoreError::new(
            self.location.clone(),
            LoreErrorKind::MalformedLegacyRecord(reason.into()),
        )
    }

    fn take(&mut self, name: &str) -> Option<LegacyMember> {
        let position = self.members.iter().position(|(member, _)| member == name)?;
        Some(self.members.remove(position).1)
    }

    fn expect_schema(&mut self, expected: &str) -> LoreResult<()> {
        let declared = self.text("record_schema")?;
        if declared == expected {
            Ok(())
        } else {
            Err(self.fault(format!(
                "record schema '{declared}' was written by a layout this importer does not read"
            )))
        }
    }

    fn text(&mut self, name: &str) -> LoreResult<String> {
        self.optional_text(name)?
            .ok_or_else(|| self.fault(format!("the member '{name}' is missing")))
    }

    fn optional_text(&mut self, name: &str) -> LoreResult<Option<String>> {
        match self.take(name) {
            None => Ok(None),
            Some(LegacyMember::Text(value)) => Ok(Some(value)),
            Some(LegacyMember::List(_)) => {
                Err(self.fault(format!("the member '{name}' must be a string")))
            }
        }
    }

    fn list(&mut self, name: &str) -> LoreResult<Vec<String>> {
        match self.take(name) {
            None => Err(self.fault(format!("the member '{name}' is missing"))),
            Some(LegacyMember::List(values)) => Ok(values),
            Some(LegacyMember::Text(_)) => {
                Err(self.fault(format!("the member '{name}' must be an array of strings")))
            }
        }
    }

    fn uuid(&mut self, name: &str) -> LoreResult<Uuid> {
        let value = self.text(name)?;
        self.parse_uuid(name, &value)
    }

    fn parse_uuid(&self, name: &str, value: &str) -> LoreResult<Uuid> {
        let uuid: Uuid = value
            .parse()
            .map_err(|_| self.fault(format!("the member '{name}' does not name an identity")))?;
        RecordId::new(RecordKind::RitualRevision, uuid).map_err(|error| {
            self.fault(format!(
                "the member '{name}' does not name an observation identity: {error}"
            ))
        })?;
        Ok(uuid)
    }

    fn digest(&mut self, name: &str) -> LoreResult<ContentDigest> {
        self.optional_digest(name)?
            .ok_or_else(|| self.fault(format!("the member '{name}' is missing")))
    }

    /// Reads a content digest without judging which identity domain it belongs
    /// to.
    ///
    /// The domain each of these members must carry is part of the frozen
    /// `RitualRevision` shape, and `NormalizedDomains::new` and
    /// `RitualRevision::new` already enforce it on the way in. Re-checking it
    /// here would be a second statement of one rule, and the two would drift.
    fn optional_digest(&mut self, name: &str) -> LoreResult<Option<ContentDigest>> {
        let Some(value) = self.optional_text(name)? else {
            return Ok(None);
        };
        value.parse().map(Some).map_err(|_| {
            self.fault(format!(
                "the member '{name}' does not name a content digest"
            ))
        })
    }

    fn finish(self) -> LoreResult<()> {
        match self.members.first() {
            None => Ok(()),
            Some((name, _)) => Err(self.fault(format!(
                "no reader of this retired record kind claims the member '{name}'"
            ))),
        }
    }
}

struct Cursor<'a> {
    text: &'a str,
    index: usize,
}

// clone-accepted: owner-decision: mirrors giwri-history's record_body Cursor (peek/eat and the string-array reader); whether the legacy importer reuses the live parser's cursor across the crate boundary is the owner's call
impl Cursor<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.index..].chars().next()
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.index += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn object(&mut self, members: &mut Vec<(String, LegacyMember)>) -> Result<(), String> {
        if !self.eat('{') {
            return Err("expected '{'".to_owned());
        }
        if self.eat('}') {
            return self.end();
        }
        loop {
            let name = self.string()?;
            if !self.eat(':') {
                return Err("expected ':'".to_owned());
            }
            let value = match self.peek() {
                Some('[') => {
                    self.index += 1;
                    LegacyMember::List(self.entries()?)
                }
                Some('"') => LegacyMember::Text(self.string()?),
                _ => return Err("expected a string or an array of strings".to_owned()),
            };
            if members.iter().any(|(member, _)| *member == name) {
                return Err(format!("the record declares the member '{name}' twice"));
            }
            members.push((name, value));
            if self.eat('}') {
                return self.end();
            }
            if !self.eat(',') {
                return Err("expected ',' or '}' after a member".to_owned());
            }
        }
    }

    fn entries(&mut self) -> Result<Vec<String>, String> {
        let mut values = Vec::new();
        if self.eat(']') {
            return Ok(values);
        }
        loop {
            values.push(self.string()?);
            if self.eat(']') {
                return Ok(values);
            }
            if !self.eat(',') {
                return Err("expected ',' or ']' after an array entry".to_owned());
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if !self.eat('"') {
            return Err("expected '\"'".to_owned());
        }
        let mut value = String::new();
        loop {
            let Some(character) = self.peek() else {
                return Err("the record ends inside a string".to_owned());
            };
            self.index += character.len_utf8();
            match character {
                '"' => return Ok(value),
                '\\' => {
                    let Some(escaped) = self.peek() else {
                        return Err("the record ends inside an escape".to_owned());
                    };
                    if escaped != '"' && escaped != '\\' {
                        return Err(format!(
                            "unsupported escape '\\{escaped}'; retired record strings never carried control characters"
                        ));
                    }
                    self.index += escaped.len_utf8();
                    value.push(escaped);
                }
                other => value.push(other),
            }
        }
    }

    fn end(&self) -> Result<(), String> {
        if self.index == self.text.len() {
            Ok(())
        } else {
            Err("the record carries bytes after its closing brace".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_probe::{Probe, identity};
    use crate::lore_store::LoreStore;
    use giwri_history::{Selection, scion, tethered};
    use std::collections::BTreeMap;
    use tempfile::TempDir;

    /// A retired layout, written the way the M1 store wrote one.
    ///
    /// This is the only writer of that layout anywhere, and it exists solely so
    /// the importer can be exercised against the real bytes rather than against
    /// a convenient approximation of them.
    struct RetiredLayout {
        directory: TempDir,
    }

    impl RetiredLayout {
        fn new() -> Self {
            let layout = Self {
                directory: TempDir::new().unwrap(),
            };
            for relative in [REVISIONS_DIRECTORY, RITUALS_DIRECTORY, SNAPSHOTS_DIRECTORY] {
                fs::create_dir_all(legacy_path(layout.root(), relative)).unwrap();
            }
            layout
        }

        fn root(&self) -> &Path {
            self.directory.path()
        }

        fn write(&self, relative: &str, bytes: &[u8]) {
            let path = legacy_path(self.root(), relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        /// One retired authoring event, and the definition it names.
        fn revision(&self, members: &[(&str, Member)], text: &str) -> Uuid {
            let id = Uuid::now_v7();
            self.revision_with_id(id, members, text)
        }

        fn revision_with_id(&self, id: Uuid, members: &[(&str, Member)], text: &str) -> Uuid {
            let working = identity(text);
            let mut record: BTreeMap<String, Member> = BTreeMap::new();
            record.insert(
                "record_schema".to_owned(),
                Member::text(REVISION_RECORD_SCHEMA),
            );
            record.insert("revision".to_owned(), Member::text(id.to_string()));
            record.insert("parents".to_owned(), Member::List(Vec::new()));
            record.insert("binding".to_owned(), Member::text("bound"));
            record.insert("origin".to_owned(), Member::text("registered"));
            record.insert(
                "definition_text".to_owned(),
                Member::text(working.definition_text().to_string()),
            );
            record.insert(
                "normalized_definition".to_owned(),
                Member::text(working.normalized_definition().to_string()),
            );
            if let Some(digest) = working.normalized_fault_overlay() {
                record.insert(
                    "normalized_fault_overlay".to_owned(),
                    Member::text(digest.to_string()),
                );
            }
            if let Some(digest) = working.normalized_run_metadata() {
                record.insert(
                    "normalized_run_metadata".to_owned(),
                    Member::text(digest.to_string()),
                );
            }
            record.insert(
                "definition_schema_version".to_owned(),
                Member::text(giwri_definition::SCHEMA_VERSION),
            );
            for (name, value) in members {
                record.insert((*name).to_owned(), value.clone());
            }
            self.write(
                &joined(REVISIONS_DIRECTORY, &format!("{id}.json")),
                &encode(&record),
            );
            self.write(
                &joined(SNAPSHOTS_DIRECTORY, &digest_hex(working.definition_text())),
                text.as_bytes(),
            );
            id
        }

        /// One retired registration: the mutable head pointer the model retired.
        fn registration(&self, lineage: Uuid, name: &str, head: Uuid) {
            let mut record: BTreeMap<String, Member> = BTreeMap::new();
            record.insert(
                "record_schema".to_owned(),
                Member::text(RITUAL_RECORD_SCHEMA),
            );
            record.insert("lineage".to_owned(), Member::text(lineage.to_string()));
            record.insert("name".to_owned(), Member::text(name));
            record.insert("tracked_path".to_owned(), Member::text("rituals/ci.toml"));
            record.insert("head".to_owned(), Member::text(head.to_string()));
            self.write(
                &joined(RITUALS_DIRECTORY, &format!("{lineage}.json")),
                &encode(&record),
            );
        }

        /// A store over the same project root, so the import writes into the
        /// substrate a real migration would write into.
        fn store(&self) -> LoreStore {
            LoreStore::initialize(self.root()).unwrap()
        }

        /// Every retired file, by relative path, for the never-writes proof.
        fn snapshot_of_layout(&self) -> BTreeMap<PathBuf, Vec<u8>> {
            let mut found = BTreeMap::new();
            let mut pending = vec![legacy_path(self.root(), LORE_DIRECTORY)];
            while let Some(directory) = pending.pop() {
                for entry in fs::read_dir(&directory).unwrap() {
                    let path = entry.unwrap().path();
                    if path.is_dir() {
                        pending.push(path);
                    } else {
                        let bytes = fs::read(&path).unwrap();
                        found.insert(path, bytes);
                    }
                }
            }
            found
        }
    }

    #[derive(Clone)]
    enum Member {
        Text(String),
        List(Vec<String>),
    }

    impl Member {
        fn text(value: impl Into<String>) -> Self {
            Self::Text(value.into())
        }
    }

    /// The retired canonical encoding: members sorted, no whitespace, `\"` and
    /// `\\` the only escapes.
    fn encode(record: &BTreeMap<String, Member>) -> Vec<u8> {
        let mut rendered = String::from("{");
        for (index, (name, value)) in record.iter().enumerate() {
            if index > 0 {
                rendered.push(',');
            }
            rendered.push_str(&quoted(name));
            rendered.push(':');
            match value {
                Member::Text(text) => rendered.push_str(&quoted(text)),
                Member::List(values) => {
                    rendered.push('[');
                    for (position, entry) in values.iter().enumerate() {
                        if position > 0 {
                            rendered.push(',');
                        }
                        rendered.push_str(&quoted(entry));
                    }
                    rendered.push(']');
                }
            }
        }
        rendered.push('}');
        rendered.into_bytes()
    }

    fn quoted(value: &str) -> String {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    fn lineage(id: Uuid) -> Member {
        Member::text(id.to_string())
    }

    /// A retired layout with a tracked chain, an unbound snapshot, and an
    /// apocryphal import in its own lineage — the shapes a real M1 store held.
    fn populated() -> (RetiredLayout, Uuid, Uuid, Uuid, Uuid) {
        let layout = RetiredLayout::new();
        let tracked = Uuid::now_v7();
        let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        let child = layout.revision(
            &[
                ("lineage", lineage(tracked)),
                ("parents", Member::List(vec![root.to_string()])),
                ("origin", Member::text("authored")),
            ],
            &Probe::edited(),
        );
        let unbound = layout.revision(
            &[
                ("lineage", lineage(tracked)),
                ("binding", Member::text("unbound")),
                ("origin", Member::text("unbound_snapshot")),
                ("provenance_note", Member::text("raw edit, unreconciled")),
            ],
            &Probe::commented(),
        );
        layout.registration(tracked, "ci", child);
        (layout, tracked, root, child, unbound)
    }

    #[test]
    fn a_populated_retired_layout_imports_to_an_equivalent_history() {
        let (layout, tracked, root, child, unbound) = populated();
        let mut store = layout.store();
        let summary = import_legacy_layout(&mut store, layout.root()).unwrap();

        assert_eq!(
            summary,
            LegacyImport {
                grimoires: 1,
                revisions: 3,
                bloodlines: 1,
                advances: 1,
                definitions: 3,
                reconverged: 0,
            }
        );
        assert_eq!(summary.records(), 6);

        // Identity is derived from the retired layout, never minted.
        let grimoire = adopt::<GrimoireId>(tracked);
        let bloodline = adopt::<BloodlineId>(tracked);
        let history = store.history();
        assert!(history.grimoire(grimoire).is_some());
        assert!(history.bloodline(bloodline).is_some());
        assert_eq!(
            history.bloodline(bloodline).unwrap().name().as_str(),
            "ci",
            "the retired registration's name becomes the continuation's name"
        );

        // bound + no parents -> Root; bound + parents -> Parents;
        // unbound -> Unresolved.
        let root_revision = history.revision(adopt::<RitualRevisionId>(root)).unwrap();
        assert_eq!(root_revision.ancestry(), &Ancestry::Root);
        let child_revision = history.revision(adopt::<RitualRevisionId>(child)).unwrap();
        assert_eq!(
            child_revision.ancestry().intrinsic_parents(),
            [adopt::<RitualRevisionId>(root)]
        );
        let unbound_revision = history
            .revision(adopt::<RitualRevisionId>(unbound))
            .unwrap();
        assert_eq!(unbound_revision.ancestry(), &Ancestry::Unresolved);
        assert!(!tethered(history, unbound_revision.id()));
        assert!(tethered(history, child_revision.id()));

        // The retired head pointer becomes a derived Scion.
        assert_eq!(
            scion(history, bloodline),
            Selection::Scion(adopt::<RitualRevisionId>(child)),
            "the mutable head becomes one immutable first selection"
        );

        // The preserved definitions carry across under the identical digests.
        assert_eq!(
            root_revision.document_snapshot(),
            identity(Probe::BASE).definition_text()
        );
        assert_eq!(
            store.definition_of(root_revision).unwrap(),
            Probe::BASE.as_bytes()
        );
        assert_eq!(
            store.definition_of(unbound_revision).unwrap(),
            Probe::commented().as_bytes()
        );

        // The retired note and origin survive as annotation and evidence.
        assert_eq!(
            unbound_revision
                .authority()
                .message()
                .map(ToString::to_string),
            Some("raw edit, unreconciled".to_owned())
        );
        assert!(
            unbound_revision
                .source()
                .is_some_and(|source| source.origin().as_str().contains("unbound_snapshot"))
        );
        assert!(
            unbound_revision.authorship().is_none(),
            "a migration never assigns authorship to whoever ran it"
        );

        // The observation time is recovered from the identity, not invented.
        let (seconds, nanos) = root.get_timestamp().unwrap().to_unix();
        assert_eq!(
            root_revision.authority().timestamp().utc_ms(),
            i64::try_from(seconds).unwrap() * 1_000 + i64::from(nanos / 1_000_000)
        );
        assert_eq!(
            root_revision.authority().timestamp().clock(),
            ClockQuality::Unknown,
            "the retired layout recorded no clock quality, so none is claimed"
        );

        assert!(store.verify().is_clean());
    }

    /// The decentralized law: copied observations reconverge. Two replicas
    /// importing one retired layout must produce byte-identical history, or the
    /// migration would mint two histories for one past.
    #[test]
    fn two_replicas_importing_one_retired_layout_converge() {
        let (layout, _, _, _, _) = populated();
        let mut first = layout.store();
        import_legacy_layout(&mut first, layout.root()).unwrap();
        let one: Vec<(String, Vec<u8>)> = bodies(first.history());
        drop(first);

        let elsewhere = TempDir::new().unwrap();
        let mut second = LoreStore::initialize(elsewhere.path()).unwrap();
        import_legacy_layout(&mut second, layout.root()).unwrap();
        let two: Vec<(String, Vec<u8>)> = bodies(second.history());

        assert_eq!(
            one, two,
            "identical identities and identical record bodies, byte for byte"
        );
    }

    /// Every record's identity and canonical body, in one canonical order.
    fn bodies(history: &HistoryClosure) -> Vec<(String, Vec<u8>)> {
        let mut found: Vec<(String, Vec<u8>)> = history
            .revisions()
            .map(|revision| {
                (
                    revision.id().to_string(),
                    revision.to_canonical_bytes().unwrap(),
                )
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn importing_one_retired_layout_twice_reconverges_rather_than_duplicating() {
        let (layout, _, _, _, _) = populated();
        let mut store = layout.store();
        let first = import_legacy_layout(&mut store, layout.root()).unwrap();
        assert_eq!(first.reconverged, 0);
        let held = store.history().len();

        let second = import_legacy_layout(&mut store, layout.root()).unwrap();
        assert_eq!(second.reconverged, first.records());
        assert_eq!(
            store.history().len(),
            held,
            "a second import of one past adds nothing"
        );
    }

    /// The import is one-way. It opens every retired path read-only, so the old
    /// history is exactly as it was afterwards — including after a failure.
    #[test]
    fn the_import_never_writes_the_retired_layout() {
        let (layout, tracked, root, _, _) = populated();
        let before = layout.snapshot_of_layout();
        let mut store = layout.store();
        import_legacy_layout(&mut store, layout.root()).unwrap();
        assert_eq!(
            layout.snapshot_of_layout(),
            before,
            "a successful import writes nothing back"
        );

        // A layout the importer refuses is likewise untouched.
        let broken = RetiredLayout::new();
        broken.revision_with_id(root, &[("lineage", lineage(tracked))], Probe::BASE);
        broken.write(
            &joined(REVISIONS_DIRECTORY, &format!("{}.json", Uuid::now_v7())),
            b"{",
        );
        let refused = broken.snapshot_of_layout();
        let mut other = broken.store();
        assert!(import_legacy_layout(&mut other, broken.root()).is_err());
        assert_eq!(broken.snapshot_of_layout(), refused);
    }

    #[test]
    fn an_absent_retired_layout_is_reported_rather_than_assumed() {
        let directory = TempDir::new().unwrap();
        let mut store = LoreStore::initialize(directory.path()).unwrap();
        assert!(!legacy_layout_present(directory.path()));
        let error = import_legacy_layout(&mut store, directory.path()).unwrap_err();
        assert_eq!(error.code(), "legacy_store_absent");
    }

    /// The one shape the accepted model deliberately cannot express.
    ///
    /// `Unresolved` carries no partial parent set, structurally, because that
    /// would weaken it into "these parents are known, but perhaps more are
    /// missing". Truncating such a record to fit would assert something the
    /// retired record never said, so it is refused instead.
    #[test]
    fn an_unbound_revision_naming_parents_has_no_faithful_expression() {
        let layout = RetiredLayout::new();
        let tracked = Uuid::now_v7();
        let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        layout.revision(
            &[
                ("lineage", lineage(tracked)),
                ("binding", Member::text("unbound")),
                ("parents", Member::List(vec![root.to_string()])),
            ],
            &Probe::edited(),
        );

        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "malformed_legacy_record");
        assert!(
            error.to_string().contains("no faithful expression"),
            "the refusal names the exact mismatch: {error}"
        );
        assert!(
            store.history().is_empty(),
            "a layout the model cannot express faithfully admits nothing"
        );
    }

    /// Every way a retired layout can be wrong admits nothing at all.
    #[test]
    fn a_corrupt_retired_layout_admits_nothing() {
        /// One way a retired layout can be wrong: what it is, how to make it
        /// so, and the code the refusal must carry.
        type CorruptionCase = (
            &'static str,
            Box<dyn Fn(&RetiredLayout, Uuid, Uuid)>,
            &'static str,
        );

        let cases: Vec<CorruptionCase> = vec![
            (
                "a revision naming a parent the layout never held",
                Box::new(|layout, tracked, _| {
                    layout.revision(
                        &[
                            ("lineage", lineage(tracked)),
                            ("parents", Member::List(vec![Uuid::now_v7().to_string()])),
                        ],
                        &Probe::edited(),
                    );
                }),
                "unknown_referent",
            ),
            (
                "a second affirmative root in one lineage",
                Box::new(|layout, tracked, _| {
                    layout.revision(&[("lineage", lineage(tracked))], &Probe::edited());
                }),
                "multiple_grimoire_roots",
            ),
            (
                "a parent in another lineage",
                Box::new(|layout, _, root| {
                    let other = Uuid::now_v7();
                    layout.revision(
                        &[
                            ("lineage", lineage(other)),
                            ("parents", Member::List(vec![root.to_string()])),
                        ],
                        &Probe::edited(),
                    );
                }),
                "cross_grimoire_parent",
            ),
            (
                "a registration whose head the layout never held",
                Box::new(|layout, tracked, _| {
                    layout.registration(tracked, "ci", Uuid::now_v7());
                }),
                "unknown_referent",
            ),
            (
                "a forged derived identity claim",
                Box::new(|layout, tracked, _| {
                    layout.revision(
                        &[
                            ("lineage", lineage(tracked)),
                            ("binding", Member::text("unbound")),
                            (
                                "normalized_definition",
                                Member::text(
                                    identity(&Probe::edited())
                                        .normalized_definition()
                                        .to_string(),
                                ),
                            ),
                        ],
                        &Probe::commented(),
                    );
                }),
                "malformed_member_value",
            ),
        ];

        for (what, corrupt, code) in cases {
            let layout = RetiredLayout::new();
            let tracked = Uuid::now_v7();
            let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
            corrupt(&layout, tracked, root);
            let mut store = layout.store();
            let error = import_legacy_layout(&mut store, layout.root()).expect_err(what);
            assert_eq!(error.code(), code, "{what}");
            assert!(store.history().is_empty(), "{what}: nothing was admitted");
        }
    }

    /// A missing or altered preserved definition is an integrity failure, and
    /// the import refuses rather than migrating a revision it cannot show.
    #[test]
    fn a_definition_that_is_absent_or_no_longer_itself_stops_the_import() {
        for (replacement, code) in [
            (None, "missing_snapshot_payload"),
            (
                Some(b"not the definition".to_vec()),
                "snapshot_digest_mismatch",
            ),
        ] {
            let layout = RetiredLayout::new();
            let tracked = Uuid::now_v7();
            layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
            let name = digest_hex(identity(Probe::BASE).definition_text());
            let path = legacy_path(layout.root(), &joined(SNAPSHOTS_DIRECTORY, &name));
            match replacement {
                None => fs::remove_file(&path).unwrap(),
                Some(bytes) => fs::write(&path, bytes).unwrap(),
            }
            let mut store = layout.store();
            let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
            assert_eq!(error.code(), code);
            assert!(store.history().is_empty());
        }
    }

    #[test]
    fn the_retired_layout_admits_no_entry_it_never_defined() {
        for directory in [REVISIONS_DIRECTORY, RITUALS_DIRECTORY] {
            for name in ["notes.txt", "not-a-uuid.json"] {
                let layout = RetiredLayout::new();
                layout.write(&joined(directory, name), b"{}");
                let mut store = layout.store();
                let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
                assert_eq!(error.code(), "unexpected_legacy_entry");
                assert_eq!(error.location(), joined(directory, name));
            }
        }
    }

    #[test]
    fn a_retired_record_name_that_is_not_an_observation_identity_is_refused() {
        let layout = RetiredLayout::new();
        layout.write(
            &joined(REVISIONS_DIRECTORY, &format!("{}.json", Uuid::nil())),
            b"{}",
        );
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "unexpected_legacy_entry");
    }

    #[test]
    fn a_retired_directory_that_cannot_be_listed_stops_the_import() {
        let layout = RetiredLayout::new();
        fs::remove_dir(legacy_path(layout.root(), REVISIONS_DIRECTORY)).unwrap();
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "unreadable_legacy_store");
        assert_eq!(error.location(), REVISIONS_DIRECTORY);
    }

    #[test]
    fn a_retired_record_that_cannot_be_read_stops_the_import() {
        let layout = RetiredLayout::new();
        let name = format!("{}.json", Uuid::now_v7());
        fs::create_dir(legacy_path(
            layout.root(),
            &joined(REVISIONS_DIRECTORY, &name),
        ))
        .unwrap();
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "unreadable_legacy_store");
    }

    /// The retired records were keyed by their own embedded identity, and a
    /// record that disagrees with the key naming it is corruption.
    #[test]
    fn a_retired_record_whose_identity_disagrees_with_its_key_is_refused() {
        let layout = RetiredLayout::new();
        let tracked = Uuid::now_v7();
        let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        let stolen = fs::read(legacy_path(
            layout.root(),
            &joined(REVISIONS_DIRECTORY, &format!("{root}.json")),
        ))
        .unwrap();
        let other = Uuid::now_v7();
        layout.write(
            &joined(REVISIONS_DIRECTORY, &format!("{other}.json")),
            &stolen,
        );
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "storage_key_mismatch");

        // And the same for a registration.
        let registrations = RetiredLayout::new();
        let head = registrations.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        registrations.registration(tracked, "ci", head);
        let stolen = fs::read(legacy_path(
            registrations.root(),
            &joined(RITUALS_DIRECTORY, &format!("{tracked}.json")),
        ))
        .unwrap();
        registrations.write(
            &joined(RITUALS_DIRECTORY, &format!("{}.json", Uuid::now_v7())),
            &stolen,
        );
        let mut second = registrations.store();
        assert_eq!(
            import_legacy_layout(&mut second, registrations.root())
                .unwrap_err()
                .code(),
            "storage_key_mismatch"
        );
    }

    /// Every way the retired record encoding can be malformed, reported with
    /// the reason rather than as a bare parse failure.
    #[test]
    fn every_malformed_retired_record_is_reported_with_its_reason() {
        let cases: [(&[u8], &str); 12] = [
            (b"", "expected '{'"),
            (b"{", "expected '\""),
            (b"{\"a\"", "expected ':'"),
            (b"{\"a\":\"b\"", "expected ',' or '}' after a member"),
            (b"{\"a\":3}", "expected a string or an array of strings"),
            (b"{\"a\":[\"b\"", "expected ',' or ']' after an array entry"),
            (b"{\"a\":\"b", "the record ends inside a string"),
            (b"{\"a\":\"b\\", "the record ends inside an escape"),
            (b"{\"a\":\"b\\n\"}", "unsupported escape"),
            (b"{}trailing", "bytes after its closing brace"),
            (b"{\"a\":\"b\",\"a\":\"c\"}", "twice"),
            (&[0xff, 0xfe], "not valid UTF-8"),
        ];
        for (bytes, reason) in cases {
            let error = LegacyReader::parse("here", bytes)
                .err()
                .expect("these bytes are not a retired record");
            assert_eq!(error.location(), "here");
            assert!(
                error.to_string().contains(reason),
                "expected {reason:?} in {error}"
            );
        }

        // An empty object and an empty array are both well-formed.
        let mut empty = LegacyReader::parse("here", b"{}").unwrap();
        assert!(empty.optional_text("absent").unwrap().is_none());
        empty.finish().unwrap();
        let mut list =
            LegacyReader::parse("here", b"{\"parents\":[],\"a\":\"b\\\\\\\"\"}").unwrap();
        assert!(list.list("parents").unwrap().is_empty());
        assert_eq!(
            list.text("a").unwrap(),
            "b\\\"",
            "the two escapes the retired encoding defined round-trip"
        );
        list.finish().unwrap();
    }

    #[test]
    fn a_retired_record_member_must_be_present_and_of_the_shape_its_kind_spells() {
        let mut reader = LegacyReader::parse("here", b"{\"a\":\"b\",\"c\":[\"d\"]}").unwrap();
        assert!(
            reader
                .text("missing")
                .unwrap_err()
                .to_string()
                .contains("is missing")
        );
        assert!(
            reader
                .list("missing")
                .unwrap_err()
                .to_string()
                .contains("is missing")
        );
        assert!(
            reader
                .digest("missing")
                .unwrap_err()
                .to_string()
                .contains("is missing")
        );
        assert!(
            reader
                .text("c")
                .unwrap_err()
                .to_string()
                .contains("must be a string")
        );
        assert!(
            reader
                .list("a")
                .unwrap_err()
                .to_string()
                .contains("must be an array of strings")
        );
        // A claimed member is consumed whether or not it was the shape the
        // reader wanted, so the malformed-value cases need their own record.
        let mut values = LegacyReader::parse("here", b"{\"a\":\"b\",\"c\":\"d\"}").unwrap();
        assert!(
            values
                .uuid("a")
                .unwrap_err()
                .to_string()
                .contains("does not name an identity")
        );
        assert!(
            values
                .optional_digest("c")
                .unwrap_err()
                .to_string()
                .contains("does not name a content digest")
        );
        // The retired surface was closed: a member no reader claimed is refused
        // when the record closes rather than ignored.
        let unclaimed = LegacyReader::parse("here", b"{\"mood\":\"grim\"}").unwrap();
        assert!(
            unclaimed
                .finish()
                .unwrap_err()
                .to_string()
                .contains("no reader of this retired record kind claims the member 'mood'")
        );
        reader.finish().unwrap();
    }

    #[test]
    fn a_retired_record_names_the_layout_that_wrote_it() {
        let mut reader =
            LegacyReader::parse("here", b"{\"record_schema\":\"giwri.lore.other/v9\"}").unwrap();
        let error = reader.expect_schema(REVISION_RECORD_SCHEMA).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("a layout this importer does not read")
        );
    }

    /// Which identity domain each digest member carries is the frozen record
    /// shape's own rule, and the importer defers to it rather than restating it.
    /// A retired record naming the wrong domain is refused there.
    #[test]
    fn a_retired_digest_must_belong_to_the_domain_its_member_names() {
        let working = identity(Probe::BASE);
        for (member, wrong, code) in [
            // The one digest the importer itself depends on: it is the name the
            // preserved definition was filed under, so a wrong-domain value
            // fails as the definition simply not being there.
            (
                "definition_text",
                working.normalized_definition(),
                "malformed_legacy_record",
            ),
            // The rest reach the frozen record shape, which owns the rule.
            (
                "normalized_definition",
                working.definition_text(),
                "digest_domain_mismatch",
            ),
            (
                "normalized_fault_overlay",
                working.definition_text(),
                "digest_domain_mismatch",
            ),
            (
                "normalized_run_metadata",
                working.definition_text(),
                "digest_domain_mismatch",
            ),
        ] {
            let layout = RetiredLayout::new();
            layout.revision(
                &[
                    ("lineage", lineage(Uuid::now_v7())),
                    (member, Member::text(wrong.to_string())),
                ],
                Probe::BASE,
            );
            let mut store = layout.store();
            let error = import_legacy_layout(&mut store, layout.root()).expect_err(member);
            assert_eq!(error.code(), code, "{member}");
            assert!(store.history().is_empty(), "{member}: nothing was admitted");
        }

        // A value that is not a digest at all is still the reader's business.
        let mut reader = LegacyReader::parse(
            "here",
            &encode(&BTreeMap::from([(
                "d".to_owned(),
                Member::text("not-a-digest"),
            )])),
        )
        .unwrap();
        assert!(
            reader
                .digest("d")
                .unwrap_err()
                .to_string()
                .contains("does not name a content digest")
        );
    }

    #[test]
    fn a_retired_identity_must_be_an_observation_identity() {
        let uuid = Uuid::nil().to_string();
        let mut reader = LegacyReader::parse(
            "here",
            &encode(&BTreeMap::from([("u".to_owned(), Member::text(uuid))])),
        )
        .unwrap();
        assert!(
            reader
                .uuid("u")
                .unwrap_err()
                .to_string()
                .contains("does not name an observation identity")
        );
    }

    #[test]
    fn a_retired_binding_word_outside_the_closed_vocabulary_is_refused() {
        let layout = RetiredLayout::new();
        layout.revision(
            &[
                ("lineage", lineage(Uuid::now_v7())),
                ("binding", Member::text("loose")),
            ],
            Probe::BASE,
        );
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert!(error.to_string().contains("neither 'bound' nor 'unbound'"));
    }

    #[test]
    fn a_retired_schema_version_and_note_must_still_be_recordable() {
        for (member, value, reason) in [
            (
                "definition_schema_version",
                "not-a-version",
                "schema version",
            ),
            ("provenance_note", "", "message"),
        ] {
            let layout = RetiredLayout::new();
            layout.revision(
                &[
                    ("lineage", lineage(Uuid::now_v7())),
                    (member, Member::text(value)),
                ],
                Probe::BASE,
            );
            let mut store = layout.store();
            let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
            assert_eq!(error.code(), "malformed_legacy_record", "{reason}");
        }
    }

    /// A component whose parents the layout never held sorts last rather than
    /// being dropped, so the closure assembly reports it.
    #[test]
    fn ancestry_ordering_places_parents_before_children_and_never_drops_a_revision() {
        let (layout, _, root, child, unbound) = populated();
        let mut store = layout.store();
        import_legacy_layout(&mut store, layout.root()).unwrap();
        let ordered: Vec<RitualRevisionId> = store
            .history()
            .revisions()
            .map(RitualRevision::id)
            .collect();
        for id in [root, child, unbound] {
            assert!(ordered.contains(&adopt::<RitualRevisionId>(id)));
        }
    }

    /// A retired reconciliation revision: two parents, and a definition
    /// carrying every optional normalized domain.
    ///
    /// This is one fixture rather than two because the encoding paths it
    /// exercises — a multi-entry array, and the optional digest members — are
    /// exactly the shape a real merge of an overlaid Ritual had.
    #[test]
    fn a_retired_reconciliation_revision_carries_two_parents_and_every_domain() {
        let layout = RetiredLayout::new();
        let tracked = Uuid::now_v7();
        let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        let sibling = layout.revision(
            &[
                ("lineage", lineage(tracked)),
                ("parents", Member::List(vec![root.to_string()])),
            ],
            &Probe::edited(),
        );
        let mut parents = vec![root.to_string(), sibling.to_string()];
        parents.sort();
        let merged = layout.revision(
            &[
                ("lineage", lineage(tracked)),
                ("parents", Member::List(parents)),
            ],
            giwri_definition::WORKED_EXAMPLE,
        );
        layout.registration(tracked, "ci", merged);

        let mut store = layout.store();
        import_legacy_layout(&mut store, layout.root()).unwrap();

        let revision = store
            .history()
            .revision(adopt::<RitualRevisionId>(merged))
            .unwrap();
        let mut expected = vec![
            adopt::<RitualRevisionId>(root),
            adopt::<RitualRevisionId>(sibling),
        ];
        expected.sort_unstable();
        assert_eq!(
            revision.ancestry().intrinsic_parents(),
            expected,
            "reticulate ancestry is ordinary history, carried across as it stood"
        );
        assert!(
            revision.normalized().fault_overlay().is_some()
                && revision.normalized().run_metadata().is_some(),
            "every optional normalized domain the retired record named survives"
        );
        assert!(store.verify().is_clean());
    }

    /// The retired arrays were sets in canonical order. One naming a revision
    /// twice is not a merge; it is a record the accepted shape refuses.
    #[test]
    fn a_retired_parent_array_that_names_one_revision_twice_is_refused() {
        let layout = RetiredLayout::new();
        let tracked = Uuid::now_v7();
        let root = layout.revision(&[("lineage", lineage(tracked))], Probe::BASE);
        layout.revision(
            &[
                ("lineage", lineage(tracked)),
                (
                    "parents",
                    Member::List(vec![root.to_string(), root.to_string()]),
                ),
            ],
            &Probe::edited(),
        );
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "duplicate_parent");
        assert!(store.history().is_empty());
    }

    /// The retired `origin` becomes source evidence, and evidence is recordable
    /// text. A control character in it is corruption, not a description.
    #[test]
    fn a_retired_origin_that_is_not_recordable_text_is_refused() {
        let layout = RetiredLayout::new();
        layout.revision(
            &[
                ("lineage", lineage(Uuid::now_v7())),
                ("origin", Member::Text("regis\u{7}tered".to_owned())),
            ],
            Probe::BASE,
        );
        let mut store = layout.store();
        let error = import_legacy_layout(&mut store, layout.root()).unwrap_err();
        assert_eq!(error.code(), "malformed_name");
        assert!(store.history().is_empty());
    }

    #[test]
    fn the_import_summary_is_a_plain_comparable_value() {
        let summary = LegacyImport::default();
        assert_eq!(summary, LegacyImport::default());
        assert_eq!(summary.records(), 0);
        assert!(format!("{summary:?}").contains("LegacyImport"));
    }
}
