//! What a runtime provider may ask of the history it records into.
//!
//! A provider is handed a [`crate::runtime_realization::ProviderAuthority`] and
//! nothing else, and for most providers that is the whole of what they need:
//! the authored source is in the pinned definition, and the result is recorded
//! around them by [`crate::runtime_resolution`]. A provider that *writes* the
//! input its tooling evaluates needs two more things, and [`ProviderHistory`]
//! is exactly those two and nothing wider:
//!
//! - **preserve** the bytes it is about to hand its tooling, so the result —
//!   success or refusal — can name them, and history alone can reproduce what
//!   was asked;
//! - **read back** facts earlier *authorized, successful* results of the same
//!   provider stated, so a value first established by one resolution (a
//!   content pin, say) can be reused by the next rather than re-established,
//!   and merged histories that established two different values can be told
//!   apart from ones that agree.
//!
//! It names no ecosystem. The executor builds one over the content store and
//! registry it already holds and hands it to provider selection; a provider
//! that needs neither capability ignores it.

use crate::instance_recovery::RecoveryFailure;
use crate::runtime_realization::ProviderFacts;
use crate::runtime_resolution::survey_provider_operations;
use giwri_domain::{ContentDigest, DigestDomain, RecordId};
use giwri_store::{ContentStore, PhysicalObjectStore, RecordRegistry, StoreError};
use std::fmt;

/// One earlier successful result whose provenance stated the fact asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordedResult {
    result: RecordId,
    provenance: ProviderFacts,
}

impl RecordedResult {
    /// The durable result that stated it.
    pub(crate) const fn result(&self) -> RecordId {
        self.result
    }

    /// Everything that result's provenance stated.
    pub(crate) const fn provenance(&self) -> &ProviderFacts {
        &self.provenance
    }
}

/// The two capabilities, over whatever store and registry back them.
trait HistoryAccess {
    fn preserve(&self, bytes: &[u8]) -> Result<ContentDigest, StoreError>;

    fn recorded(
        &self,
        provider: &str,
        fact: &str,
        value: &str,
    ) -> Result<Vec<RecordedResult>, RecoveryFailure>;
}

/// The content store and registry one executor records provider work into.
struct Recorded<'h, P: PhysicalObjectStore, R: RecordRegistry> {
    content: &'h ContentStore<P>,
    registry: &'h R,
}

impl<P: PhysicalObjectStore, R: RecordRegistry> HistoryAccess for Recorded<'_, P, R> {
    fn preserve(&self, bytes: &[u8]) -> Result<ContentDigest, StoreError> {
        self.content
            .preserve(DigestDomain::FileContent, bytes)
            .map(|preserved| preserved.digest())
    }

    fn recorded(
        &self,
        provider: &str,
        fact: &str,
        value: &str,
    ) -> Result<Vec<RecordedResult>, RecoveryFailure> {
        // The tolerant survey, because one undecodable body somewhere in a
        // merged history must not make every later resolution of this provider
        // impossible. What the tolerance costs here is nothing: an unreadable
        // result states no fact, and an unauthorized one is passed over below.
        let survey = survey_provider_operations(self.content, self.registry)?;
        Ok(survey
            .results()
            .iter()
            .filter(|result| {
                survey
                    .operation(result.resolution())
                    .is_some_and(|operation| operation.provider().as_str() == provider)
            })
            .filter_map(|result| {
                let facts = result.realization()?;
                let stated = facts
                    .provenance()
                    .iter()
                    .any(|(name, text)| name.as_str() == fact && text.as_str() == value);
                stated.then(|| RecordedResult {
                    result: result.id(),
                    provenance: facts.provenance().clone(),
                })
            })
            .collect())
    }
}

/// What a provider may ask of the history it records into.
///
/// Built by the executor over the store it already holds; see the module doc
/// for why it is these two capabilities and no others.
pub(crate) struct ProviderHistory<'h> {
    access: Box<dyn HistoryAccess + 'h>,
}

impl<'h> ProviderHistory<'h> {
    /// The history recorded into `content` and `registry`.
    pub(crate) fn of<P, R>(content: &'h ContentStore<P>, registry: &'h R) -> Self
    where
        P: PhysicalObjectStore + 'h,
        R: RecordRegistry + 'h,
    {
        Self {
            access: Box::new(Recorded { content, registry }),
        }
    }

    /// Preserves `bytes` as file content and names them.
    ///
    /// # Errors
    ///
    /// Returns the storage failure that kept them from being preserved.
    pub(crate) fn preserve(&self, bytes: &[u8]) -> Result<ContentDigest, StoreError> {
        self.access.preserve(bytes)
    }

    /// Every *authorized, successful* result of `provider` whose provenance
    /// states `fact` as exactly `value`, under any Runtime definition.
    ///
    /// A failed result states no realization and so no fact; a result whose
    /// operation this history does not hold authorized nothing and is passed
    /// over, exactly as reclamation passes over it for reuse.
    ///
    /// # Errors
    ///
    /// Returns the failure that kept the history from being read at all.
    pub(crate) fn recorded(
        &self,
        provider: &str,
        fact: &str,
        value: &str,
    ) -> Result<Vec<RecordedResult>, RecoveryFailure> {
        self.access.recorded(provider, fact, value)
    }
}

#[cfg(test)]
impl ProviderHistory<'static> {
    /// A history over a fresh in-memory store kept for the rest of the test
    /// process, for a specimen whose provider is never asked to record or
    /// read anything — or one that asks and only needs the answer to hold.
    pub(crate) fn detached() -> Self {
        let content: &'static ContentStore<
            giwri_store::AssumedDurable<giwri_store::MemoryObjectStore>,
        > = Box::leak(Box::new(ContentStore::new(
            giwri_store::AssumedDurable::new(giwri_store::MemoryObjectStore::new()),
        )));
        let registry: &'static giwri_store::MemoryRecordRegistry =
            Box::leak(Box::new(giwri_store::MemoryRecordRegistry::new()));
        Self::of(content, registry)
    }
}

impl fmt::Debug for ProviderHistory<'_> {
    /// Written out because what it holds is a store, which says nothing
    /// useful about itself here.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderHistory").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_fixture::{QueuedProvider, WholeTreeRuntime, name, refusal, text};
    use crate::runtime_realization::{RealizationFacts, RuntimeProvider};
    use crate::runtime_resolution::{
        ResolutionRequest, RuntimeResolutionResult, record_runtime_resolution,
        record_runtime_resolution_result,
    };
    use giwri_domain::{
        ClockQuality, ExecutionContinuationId, ExecutorInstanceId, ObservationTimestamp, RecordKind,
    };
    use giwri_store::{AssumedDurable, MemoryObjectStore, MemoryRecordRegistry};

    type Store = ContentStore<AssumedDurable<MemoryObjectStore>>;

    fn now() -> ObservationTimestamp {
        ObservationTimestamp::observe(ClockQuality::Unknown)
    }

    /// Authorizes one operation of a provider named `provider` and records
    /// `outcome` as its result, returning the result's identity.
    fn record(
        content: &Store,
        registry: &MemoryRecordRegistry,
        provider: &str,
        resolved: Option<&str>,
    ) -> RecordId {
        let queued = QueuedProvider::<WholeTreeRuntime>::answering(provider, Vec::new());
        assert_eq!(queued.provider().as_str(), provider);
        let (resolution, _) = record_runtime_resolution(
            content,
            registry,
            &queued,
            &ResolutionRequest::new(
                crate::runtime_fixture::any_effective_runtime(),
                ExecutionContinuationId::generate(),
                ExecutorInstanceId::generate(),
            ),
            now(),
        )
        .expect("the authorization is durable");
        let id = RecordId::generate(RecordKind::RuntimeResolutionResult);
        let result = match resolved {
            Some(pin) => RuntimeResolutionResult::resolved(
                id,
                resolution.id(),
                RealizationFacts::of(
                    &WholeTreeRuntime::exactly("sha256:aaa", "/held")
                        .stated_by("whole-tree", "src")
                        .stating(&[("rev", "r1"), ("pin", pin)]),
                ),
                now(),
            ),
            None => RuntimeResolutionResult::failed(id, resolution.id(), refusal("no"), now()),
        };
        record_runtime_resolution_result(content, registry, &result).expect("durable");
        id
    }

    /// The read is authorized, successful results of one provider stating one
    /// fact exactly, and nothing else: another provider's, a failure's, and
    /// one whose authorization this history does not hold are passed over.
    #[test]
    fn only_authorized_successful_results_of_the_named_provider_are_read_back() {
        let content = Store::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let wanted = record(&content, &registry, "pinned", Some("p1"));
        record(&content, &registry, "other", Some("p2"));
        record(&content, &registry, "pinned", None);
        // A result whose authorization is not in this history.
        let orphan = RuntimeResolutionResult::resolved(
            RecordId::generate(RecordKind::RuntimeResolutionResult),
            RecordId::generate(RecordKind::RuntimeResolution),
            RealizationFacts::of(
                &WholeTreeRuntime::exactly("sha256:aaa", "/held").stating(&[("rev", "r1")]),
            ),
            now(),
        );
        record_runtime_resolution_result(&content, &registry, &orphan).expect("durable");

        let history = ProviderHistory::of(&content, &registry);
        let found = history.recorded("pinned", "rev", "r1").expect("readable");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].result(), wanted);
        assert_eq!(found[0].provenance().get(&name("pin")), Some(&text("p1")));
        assert!(
            history
                .recorded("pinned", "rev", "r2")
                .expect("readable")
                .is_empty(),
            "a different value is a different fact"
        );
        assert!(format!("{history:?}").contains("ProviderHistory"));
    }

    /// Preserved bytes are file content in the store the history is over.
    #[test]
    fn preserved_bytes_are_file_content_in_the_recorded_store() {
        let content = Store::new(AssumedDurable::new(MemoryObjectStore::new()));
        let registry = MemoryRecordRegistry::new();
        let history = ProviderHistory::of(&content, &registry);
        let digest = history.preserve(b"rendered").expect("an available store");
        assert_eq!(digest.domain(), DigestDomain::FileContent);
        assert_eq!(content.load(&digest).expect("preserved"), b"rendered");
    }
}
