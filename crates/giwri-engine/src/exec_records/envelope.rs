//! The process-visible execution envelope a Waking ran under.

use crate::execution_view::ExecutionView;
use crate::record_encoding::{BodyReader, RecordDecodeError, member};
use crate::resource_ceilings::EffectiveResourceCeilings;
use giwri_domain::CanonicalJson;
use giwri_grammar::{BindingKind, NameService, PayloadIdentity, ViewPath};
use giwri_sandbox::NetworkAuthority;

/// One scope of the process-visible view, as the envelope states it.
///
/// `docs/storage-and-execution-view-semantics.md` §14 requires the semantic
/// envelope to describe the resolved view — content identities, target paths,
/// visibility, mutability, fresh-versus-inherited origin — and to describe
/// **none** of the physical mechanism. No host path appears here for that
/// reason: changing where the engine materialized a value must not perturb
/// reuse identity, and a host path in the envelope would make it do exactly
/// that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeScope {
    path: ViewPath,
    kind: BindingKind,
}

impl EnvelopeScope {
    /// The scope `kind` grants at `path`.
    #[must_use]
    pub const fn new(path: ViewPath, kind: BindingKind) -> Self {
        Self { path, kind }
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    #[must_use]
    pub const fn kind(&self) -> BindingKind {
        self.kind
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("kind", CanonicalJson::string(self.kind.keyword())),
            member("path", CanonicalJson::string(self.path.as_node())),
        ])
    }

    fn decode(value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item("scope", value, |reader| {
            Ok(Self {
                kind: reader.named("kind", BindingKind::of_keyword)?,
                path: reader.named("path", |path| ViewPath::new(path).ok())?,
            })
        })
    }
}

/// One declared cache binding, as the envelope states it: which cache, and
/// where the payload sees it.
///
/// The declared contract is process-visible — the payload sees a cache, under
/// that name's tool-owned state, at that path — so it is in the envelope and
/// the exact-reuse key. What the cache *held* is not: cache validity is the
/// consuming tool's business, and neither the generation mounted nor its
/// contents appear here.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EnvelopeCache {
    name: giwri_grammar::CacheName,
    path: ViewPath,
}

impl EnvelopeCache {
    /// The cache `name`, mounted at `path`.
    #[must_use]
    pub const fn new(name: giwri_grammar::CacheName, path: ViewPath) -> Self {
        Self { name, path }
    }

    #[must_use]
    pub const fn name(&self) -> &giwri_grammar::CacheName {
        &self.name
    }

    #[must_use]
    pub const fn path(&self) -> &ViewPath {
        &self.path
    }

    fn to_canonical_value(&self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![
            member("name", CanonicalJson::string(self.name.as_str())),
            member("path", CanonicalJson::string(self.path.as_node())),
        ])
    }

    fn decode(value: &CanonicalJson) -> Result<Self, RecordDecodeError> {
        BodyReader::item("cache", value, |reader| {
            Ok(Self {
                name: reader.named("name", |name| giwri_grammar::CacheName::new(name).ok())?,
                path: reader.named("path", |path| ViewPath::new(path).ok())?,
            })
        })
    }
}

/// What one of a payload's streams was, as the process could observe it.
///
/// One fact and no others, because the envelope is the *process-visible*
/// execution contract and the exact-reuse key
/// (`docs/storage-and-execution-view-semantics.md` §14): whether a declared
/// slot claimed the stream, which decides whether the payload's output became a
/// value or was merely read. The effective byte ceiling a claimed stream was
/// enforced under is *not* stated here — it is one dimension of
/// [`crate::EffectiveResourceCeilings`], stated once, so two conforming
/// encoders of one contract cannot disagree. Which retention policy governed an
/// unclaimed stream is not something the payload could observe and is
/// deliberately absent too; it lives on the Waking's result, beside the
/// evidence it governs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StreamEnvelope {
    /// A declared slot claims this stream.
    Captured,
    /// No declared slot claims this stream.
    #[default]
    Uncaptured,
}

impl StreamEnvelope {
    /// The recorded keyword this is written as.
    #[must_use]
    pub const fn keyword(self) -> &'static str {
        match self {
            Self::Captured => "captured",
            Self::Uncaptured => "uncaptured",
        }
    }

    /// What a resolved capture ceiling says about the stream it belongs to.
    ///
    /// Derived rather than stored: the ceilings already say whether a slot
    /// claimed each stream, and a mode kept beside them could contradict them.
    #[must_use]
    pub const fn of_ceiling(limit_bytes: Option<u64>) -> Self {
        match limit_bytes {
            Some(_) => Self::Captured,
            None => Self::Uncaptured,
        }
    }

    fn to_canonical_value(self) -> CanonicalJson {
        CanonicalJson::object_of_distinct_members(vec![member(
            "mode",
            CanonicalJson::string(self.keyword()),
        )])
    }

    fn decode(reader: &BodyReader<'_>, key: &'static str) -> Result<Self, RecordDecodeError> {
        reader.object(key, |stream| {
            let mode = stream.text("mode")?;
            match mode {
                "captured" => Ok(Self::Captured),
                "uncaptured" => Ok(Self::Uncaptured),
                _ => Err(RecordDecodeError::Malformed(format!(
                    "'{mode}' is not a recorded stream envelope"
                ))),
            }
        })
    }
}

/// The effective execution envelope one Waking ran under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeSummary {
    scopes: Vec<EnvelopeScope>,
    network: NetworkAuthority,
    ceilings: EffectiveResourceCeilings,
    name_service: Option<NameService>,
    payload_identity: Option<PayloadIdentity>,
    /// Sorted, so two declarations of one set state one contract.
    caches: Vec<EnvelopeCache>,
}

impl EnvelopeSummary {
    /// The envelope granting `scopes`, bounded by `ceilings`, reaching
    /// `network`.
    ///
    /// [`Self::of_view`] is how an executor builds one, because the scopes an
    /// attempt actually got are the assembled view's. This states the same
    /// value directly, for a caller that already has the resolved contract and
    /// no view to read it off.
    #[must_use]
    pub const fn new(
        scopes: Vec<EnvelopeScope>,
        network: NetworkAuthority,
        ceilings: EffectiveResourceCeilings,
    ) -> Self {
        Self {
            scopes,
            network,
            ceilings,
            name_service: None,
            payload_identity: None,
            caches: Vec::new(),
        }
    }

    /// The same envelope, with `caches` mounted over its view.
    #[must_use]
    pub fn with_caches(mut self, mut caches: Vec<EnvelopeCache>) -> Self {
        caches.sort();
        self.caches = caches;
        self
    }

    /// Every declared cache binding, sorted by name.
    #[must_use]
    pub fn caches(&self) -> &[EnvelopeCache] {
        &self.caches
    }

    /// The same envelope, under a kernel sandbox that builds GIWRI's `/etc`
    /// and takes the payload's name-service files from `source`.
    ///
    /// Absent for an unsandboxed Waking, which reads the host's own `/etc`
    /// and is governed by no such choice, and on every body recorded before
    /// the generated `/etc` existed.
    #[must_use]
    pub const fn resolving_names_through(mut self, source: NameService) -> Self {
        self.name_service = Some(source);
        self
    }

    /// The explicit payload identity selected inside the private user
    /// namespace. Present only for a kernel-sandboxed Waking.
    #[must_use]
    pub const fn identifying_payload_as(mut self, identity: PayloadIdentity) -> Self {
        self.payload_identity = Some(identity);
        self
    }

    /// The selected namespace-local identity, absent for unsandboxed runs.
    #[must_use]
    pub const fn payload_identity(&self) -> Option<PayloadIdentity> {
        self.payload_identity
    }

    /// Where the payload's name-service files came from, when GIWRI built its
    /// `/etc`.
    #[must_use]
    pub const fn name_service(&self) -> Option<NameService> {
        self.name_service
    }

    /// The envelope of `view`, bounded by `ceilings` and reaching `network`.
    #[must_use]
    pub fn of_view(
        view: &ExecutionView,
        network: NetworkAuthority,
        ceilings: EffectiveResourceCeilings,
    ) -> Self {
        Self {
            scopes: view
                .scopes()
                .iter()
                .map(|scope| EnvelopeScope::new(scope.view_path().clone(), scope.kind()))
                .collect(),
            network,
            ceilings,
            name_service: None,
            payload_identity: None,
            caches: Vec::new(),
        }
        .with_caches(
            view.caches()
                .iter()
                .map(|cache| EnvelopeCache::new(cache.name().clone(), cache.view_path().clone()))
                .collect(),
        )
    }

    /// Every scope the process could see, in the order the view resolved them.
    #[must_use]
    pub fn scopes(&self) -> &[EnvelopeScope] {
        &self.scopes
    }

    #[must_use]
    pub const fn network(&self) -> NetworkAuthority {
        self.network
    }

    /// Every resource ceiling this attempt was authorized and enforced under.
    ///
    /// One member holding one value: the wall clock, the two stream capture
    /// ceilings, core-file bytes and the scratch footprint are one
    /// sub-component of this envelope
    /// (`docs/waking-resource-ceiling-semantics.md` §1, §10), not facts
    /// scattered across it.
    #[must_use]
    pub const fn ceilings(&self) -> &EffectiveResourceCeilings {
        &self.ceilings
    }

    /// What the payload's standard output was, as the payload could observe it.
    #[must_use]
    pub const fn stdout(&self) -> StreamEnvelope {
        StreamEnvelope::of_ceiling(self.ceilings.stdout_bytes())
    }

    /// What the payload's standard error was, as the payload could observe it.
    #[must_use]
    pub const fn stderr(&self) -> StreamEnvelope {
        StreamEnvelope::of_ceiling(self.ceilings.stderr_bytes())
    }

    /// The canonical value of this envelope.
    ///
    /// `pub(crate)` because the exact-reuse key is computed over the *same*
    /// envelope value the Waking records, through this one encoder rather than
    /// through a second spelling of it: two encodings of one contract could
    /// drift, and a key that drifted from the record would answer a question
    /// about a program nobody ran.
    pub(crate) fn to_canonical_value(&self) -> CanonicalJson {
        let mut members = vec![
            member("ceilings", self.ceilings.to_canonical_value()),
            member("network", CanonicalJson::string(self.network.keyword())),
            member(
                "scope",
                CanonicalJson::array(self.scopes.iter().map(EnvelopeScope::to_canonical_value)),
            ),
            member("stderr", self.stderr().to_canonical_value()),
            member("stdout", self.stdout().to_canonical_value()),
        ];
        // Part of the process-visible contract, so part of the exact-reuse
        // key too: the key is computed over this same value.
        if let Some(source) = self.name_service {
            members.push(member(
                "name_service",
                CanonicalJson::string(source.keyword()),
            ));
        }
        if let Some(identity) = self.payload_identity {
            members.push(member(
                "payload_identity",
                CanonicalJson::string(identity.keyword()),
            ));
        }
        // Absent when no cache is declared, so every envelope — and every
        // exact-reuse key — computed before caches existed is unchanged.
        if !self.caches.is_empty() {
            members.push(member(
                "cache",
                CanonicalJson::array(self.caches.iter().map(EnvelopeCache::to_canonical_value)),
            ));
        }
        CanonicalJson::object_of_distinct_members(members)
    }

    pub(super) fn decode(reader: &BodyReader<'_>) -> Result<Self, RecordDecodeError> {
        let ceilings = EffectiveResourceCeilings::decode(reader)?;
        let summary = Self {
            scopes: reader
                .array("scope")?
                .iter()
                .map(EnvelopeScope::decode)
                .collect::<Result<Vec<_>, _>>()?,
            network: reader.named("network", NetworkAuthority::from_keyword)?,
            ceilings,
            name_service: reader
                .optional_member("name_service")
                .map(|_| reader.named("name_service", NameService::of_keyword))
                .transpose()?,
            payload_identity: reader
                .optional_member("payload_identity")
                .map(|_| {
                    reader.named("payload_identity", |value| match value {
                        "user" => Some(PayloadIdentity::User),
                        "root" => Some(PayloadIdentity::Root),
                        _ => None,
                    })
                })
                .transpose()?,
            caches: match reader.optional_member("cache") {
                Some(_) => reader
                    .array("cache")?
                    .iter()
                    .map(EnvelopeCache::decode)
                    .collect::<Result<Vec<_>, _>>()?,
                None => Vec::new(),
            },
        };
        // The stream members are derived from the ceilings, so a body whose
        // two spellings disagree is a body no conforming encoder produced.
        // Reading it would silently pick one of two contracts.
        for (key, stated, derived) in [
            (
                "stdout",
                StreamEnvelope::decode(reader, "stdout")?,
                summary.stdout(),
            ),
            (
                "stderr",
                StreamEnvelope::decode(reader, "stderr")?,
                summary.stderr(),
            ),
        ] {
            if stated != derived {
                return Err(RecordDecodeError::Malformed(format!(
                    "{key} is recorded {} while its ceiling says {}",
                    stated.keyword(),
                    derived.keyword()
                )));
            }
        }
        Ok(summary)
    }
}
