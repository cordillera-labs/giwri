//! Turning one authored OCI reference into an exact immutable identity and a
//! root filesystem on this executor's disk.
//!
//! This is the whole of what O2 adds behind
//! [`crate::runtime_realization::RuntimeProvider`]: resolve, verify, acquire,
//! materialize, and say truthfully what was obtained. Everything above it is
//! M2.1's — the durable [`crate::runtime_resolution::RuntimeResolution`] that
//! authorizes this work, the result that records it, and the Waking that
//! points at that result. Everything below it belongs to `oci-client` and
//! `ocirender`, per
//! `agent-plans/2026-08-28-m2.2-o0-oci-tooling-spike.md` §1: no registry
//! protocol, layer format, whiteout rule, or digest algorithm is written here.
//!
//! # Two immutability claims, and they are not the same claim
//!
//! The spike's load-bearing finding (§8.3) is that a multi-platform reference
//! has **two** immutable digests:
//!
//! ```text
//! base:latest
//!   index digest     sha256:dc2d74b2…   what `docker pull` reports
//!   manifest digest  sha256:1cfa4e2b…   what identifies THIS platform's userspace
//! ```
//!
//! So an authored `base@sha256:AAA` may pin an *index*, and honouring it does
//! not mean the realization identity equals AAA. The two claims are kept
//! apart, and both are retained:
//!
//! - **The authored reference is immutable.** [`honour_immutability`] refuses
//!   unless the resolution agrees with the authored digest at whichever level
//!   the author pinned. A drifted immutable reference is a truthful failure,
//!   never a substitution.
//! - **The realization identity is the platform manifest digest.**
//!   [`crate::runtime_realization::RealizationIdentity::Strong`] carries that
//!   and never the index digest, because two Wakings that resolved one index
//!   on different architectures did *not* obtain the same userspace, and
//!   `establishes_equivalence` comparing index digests would silently claim
//!   they did. The index digest is retained as provenance, where nothing
//!   compares it.
//!
//! Neither is the same as digest *stability*. A mutable tag may legitimately
//! resolve to one manifest for one Waking and another after reacquisition,
//! resume, or retry; both results are retained and each Waking points at the
//! one it used. §6.3: replay safety is not digest stability.
//!
//! # A registry conflates absence with denial, so this refusal vocabulary does
//!
//! The spike measured it (§7): a private repository and a repository that does
//! not exist both answer `Not authorized`. A refusal code promising to tell
//! them apart would be promising something no registry supplies, so
//! [`UNRESOLVABLE`] deliberately covers absent, unauthorized, and denied
//! together. What *is* distinguished is a registry that answered from one that
//! never did, which is a difference an operator can act on.
//!
//! # Executor-local paths are not identity
//!
//! Where this machine put the blobs and the extracted tree is
//! [`crate::hermetic_blob_cache`]'s business. None of it reaches
//! [`crate::runtime_realization::RealizationFacts`], which cannot see
//! `userspace` at all — so two executors holding the same image in different
//! directories record identical facts.
//!
//! # Unprivileged extraction flattens ownership
//!
//! Layers are applied as this executor's own uid, so the image's `uid`/`gid`
//! are not preserved; modes, sticky bits, symlinks, and hardlinks are. The
//! spike measured Docker's own unprivileged export losing ownership
//! identically (§9.2), so this is a property of extracting without a mapped
//! subuid range rather than of `ocirender`. It is the mechanical reason
//! arbitrary image-user semantics stay deferred to O4.

use crate::hermetic_blob_cache::BlobCache;
use giwri_definition::{OciDigest, OciReference};
use oci_client::client::Config;
use oci_client::config::ConfigFile;
use oci_client::errors::OciDistributionError;
use oci_client::manifest::OciImageManifest;
use oci_client::secrets::RegistryAuth;
use oci_client::{Client, Reference};
use ocirender::{ImageSpec, LayerMeta, StreamingPacker};
use std::fmt;
use std::path::PathBuf;

/// The registry answered, and did not yield this reference.
///
/// Absent, unauthorized, and denied are deliberately one code: registries
/// conflate them, and a vocabulary that promised otherwise would be lying
/// about what it learned.
pub(crate) const UNRESOLVABLE: &str = "oci_reference_unresolvable";

/// No registry answered at all. Distinguished from [`UNRESOLVABLE`] because
/// the difference is one an operator can act on, and one the transport
/// genuinely reports.
pub(crate) const UNREACHABLE: &str = "oci_registry_unreachable";

/// An immutable authored reference did not resolve to itself.
pub(crate) const DRIFTED: &str = "oci_reference_drifted";

/// The registry answered with something this provider cannot realize.
pub(crate) const UNUSABLE: &str = "oci_userspace_unusable";

/// Content named by the resolution could not be obtained, or did not agree
/// with the digest that named it.
pub(crate) const UNAVAILABLE: &str = "oci_content_unavailable";

/// The content was obtained and the root filesystem could not be built from
/// it.
pub(crate) const UNMATERIALIZED: &str = "oci_materialization_failed";

/// The declared runtime named no source for this provider to realize.
pub(crate) const SOURCELESS: &str = "oci_source_absent";

/// Why one authored reference did not become a realization.
///
/// A code and a bounded detail: the code is the stable vocabulary a caller
/// matches on, and the detail is what the composed tooling said, carried into
/// the durable failed result so a refusal explains itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unrealized {
    code: &'static str,
    detail: String,
}

impl Unrealized {
    pub(crate) fn new(code: &'static str, detail: impl fmt::Display) -> Self {
        Self {
            code,
            detail: detail.to_string(),
        }
    }

    pub(crate) const fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn detail(&self) -> &str {
        &self.detail
    }

    /// The refusal one failed registry answer becomes.
    ///
    /// This is the one place the distinction between "no answer" and "an
    /// answer that did not yield the reference" is drawn, and the one place it
    /// stops: every status-bearing answer collapses into [`UNRESOLVABLE`].
    fn of_registry(error: &OciDistributionError) -> Self {
        match error {
            OciDistributionError::RequestError(_) => Self::new(UNREACHABLE, error),
            _ => Self::new(UNRESOLVABLE, error),
        }
    }
}

/// What one authoritative resolution obtained, in provider vocabulary.
///
/// Every field except [`Self::root`] is durable: it is what the result
/// records. `root` is where this executor happens to hold the tree, and goes
/// nowhere near [`crate::runtime_realization::RealizationFacts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedUserspace {
    /// The platform manifest digest. This, and never the index digest, is the
    /// realization identity.
    pub(crate) manifest: OciDigest,
    /// The index the reference resolved through, when it went through one.
    pub(crate) index: Option<OciDigest>,
    pub(crate) config: OciDigest,
    pub(crate) layers: usize,
    pub(crate) operating_system: String,
    pub(crate) architecture: String,
    /// Executor-local, and never identity.
    pub(crate) root: PathBuf,
}

/// Resolves `reference` to an exact immutable identity, acquires what it
/// names, and materializes a root filesystem.
///
/// Synchronous over an async client on purpose: `RuntimeProvider::realize` is
/// synchronous, and the provider owns one long-lived runtime rather than
/// building one per call (the spike's §8.1 constraint, stated rather than
/// discovered).
pub(crate) fn realize(
    runtime: &tokio::runtime::Runtime,
    client: &Client,
    cache: &BlobCache,
    reference: &OciReference,
) -> Result<ResolvedUserspace, Unrealized> {
    runtime.block_on(obtain(client, cache, reference))
}

async fn obtain(
    client: &Client,
    cache: &BlobCache,
    reference: &OciReference,
) -> Result<ResolvedUserspace, Unrealized> {
    let addressed: Reference = reference
        .to_string()
        .parse()
        .map_err(|error| Unrealized::new(UNUSABLE, error))?;

    // Metadata reads only, and the first externally observable act of the
    // whole provider operation. Nothing before this line touches a registry,
    // and nothing reaches this line without the durable `ProviderAuthority`
    // that `RuntimeProvider::realize` cannot be called without.
    let (manifest, manifest_digest, config_json, index_digest) = client
        .pull_manifest_and_config_and_list_digest(&addressed, &RegistryAuth::Anonymous)
        .await
        .map_err(|error| Unrealized::of_registry(&error))?;

    let manifest_digest = addressable(&manifest_digest)?;
    let index_digest = index_digest.as_deref().map(addressable).transpose()?;
    honour_immutability(reference, &manifest_digest, index_digest.as_ref())?;

    let config_digest = addressable(&manifest.config.digest)?;
    let described = ConfigFile::try_from(Config {
        data: config_json.into_bytes().into(),
        media_type: manifest.config.media_type.clone(),
        annotations: None,
    })
    .map_err(|error| Unrealized::new(UNUSABLE, error))?;

    let held = acquire(client, cache, &addressed, &manifest).await?;
    let root = if cache.materialized(&manifest_digest) {
        // The spike measured this as the ordinary case across an interrupted
        // run: complete content is content, whoever wrote it.
        cache.root_filesystem(&manifest_digest)
    } else {
        materialize(cache, &manifest_digest, &manifest, held).await?
    };

    Ok(ResolvedUserspace {
        manifest: manifest_digest,
        index: index_digest,
        config: config_digest,
        layers: manifest.layers.len(),
        operating_system: described.os.to_string(),
        architecture: described.architecture.to_string(),
        root,
    })
}

/// Every layer blob, held in this executor's cache and verified against the
/// digest that names it.
///
/// A blob the cache already holds is not fetched again, and a blob it holds
/// under a name its bytes disagree with is not held at all — that check is
/// [`BlobCache::held`]'s, and it is why a corrupted entry is refetched rather
/// than used.
async fn acquire(
    client: &Client,
    cache: &BlobCache,
    addressed: &Reference,
    manifest: &OciImageManifest,
) -> Result<Vec<PathBuf>, Unrealized> {
    if manifest.layers.is_empty() {
        return Err(Unrealized::new(
            UNUSABLE,
            "an image with no layers realizes no userspace",
        ));
    }

    let mut held = Vec::with_capacity(manifest.layers.len());
    for descriptor in &manifest.layers {
        let digest = addressable(&descriptor.digest)?;
        if let Some(path) = cache.held(&digest) {
            held.push(path);
            continue;
        }
        let mut bytes = Vec::new();
        client
            .pull_blob(addressed, descriptor, &mut bytes)
            .await
            .map_err(|error| Unrealized::new(UNAVAILABLE, error))?;
        held.push(
            cache
                .store(&digest, &bytes)
                .map_err(|error| Unrealized::new(UNAVAILABLE, error))?,
        );
    }
    Ok(held)
}

/// Applies `held` into a root filesystem named by `digest`, and publishes it.
///
/// Materialization is never resumed. A partially written tree is discarded and
/// rebuilt: the spike measured the rebuild at 58–141 ms and proved it
/// byte-identical to an uninterrupted one (§6.2), so resumption would buy
/// nothing and could only introduce a way to be subtly wrong.
async fn materialize(
    cache: &BlobCache,
    digest: &OciDigest,
    manifest: &OciImageManifest,
    held: Vec<PathBuf>,
) -> Result<PathBuf, Unrealized> {
    let staging = cache
        .staging(digest)
        .map_err(|error| Unrealized::new(UNMATERIALIZED, error))?;

    let packer = StreamingPacker::new(
        manifest
            .layers
            .iter()
            .enumerate()
            .map(|(index, descriptor)| LayerMeta {
                index,
                media_type: descriptor.media_type.clone(),
            })
            .collect(),
        ImageSpec::Dir {
            path: staging.clone(),
        },
        None,
    );
    // Handing a layer over fails only when the merge has already failed and
    // closed its channel, and the merge's own error is the better one to
    // report — it says what went wrong rather than that something did. So the
    // outcome of each hand-off is deliberately dropped and `finish` is the
    // single place a materialization failure is read, which also keeps the
    // failure this reports independent of how far the merge had raced ahead.
    for (index, path) in held.into_iter().enumerate() {
        drop(packer.notify_layer_ready(index, path).await);
    }
    packer
        .finish()
        .await
        .map_err(|error| Unrealized::new(UNMATERIALIZED, error))?;

    cache
        .publish(&staging, digest)
        .map_err(|error| Unrealized::new(UNMATERIALIZED, error))
}

/// The digest `stated` names, or a refusal that this provider cannot address
/// it.
///
/// [`OciDigest`] accepts exactly `sha256:` and 64 lowercase hex digits, which
/// is both the identity GIWRI records and the name the cache is keyed on. A
/// registry offering anything else is offering content this provider has no
/// honest way to name.
fn addressable(stated: &str) -> Result<OciDigest, Unrealized> {
    OciDigest::parse(stated).map_err(|error| Unrealized::new(UNUSABLE, error))
}

/// Refuses unless a resolution honours the authored reference's own
/// immutability.
///
/// An authored digest may pin either level, so it is honoured against either:
/// an author who pinned an index asked for that index, and an author who
/// pinned a platform manifest asked for that manifest. What is *not* permitted
/// is a resolution agreeing with neither — which is drift, and a truthful
/// failure rather than a substitution.
///
/// A mutable reference constrains nothing here. That is not laxity: §5's law
/// is that a mutable source may resolve differently across observations, and
/// the retained result records which resolution each Waking actually used.
fn honour_immutability(
    reference: &OciReference,
    manifest: &OciDigest,
    index: Option<&OciDigest>,
) -> Result<(), Unrealized> {
    let Some(authored) = reference.digest() else {
        return Ok(());
    };
    if authored == manifest || Some(authored) == index {
        return Ok(());
    }
    Err(Unrealized::new(
        DRIFTED,
        format!(
            "{reference} resolved to {manifest}, which is neither the authored digest nor an \
             index carrying it"
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(hex: char) -> OciDigest {
        OciDigest::parse(&format!("sha256:{}", String::from(hex).repeat(64)))
            .expect("a well-formed digest")
    }

    fn reference(text: &str) -> OciReference {
        OciReference::parse(text).expect("the fixture parses")
    }

    /// A mutable reference constrains no resolution: that is §5's law, not an
    /// omission.
    #[test]
    fn a_mutable_reference_admits_any_resolution() {
        assert_eq!(
            honour_immutability(&reference("example.test/base:v1"), &digest('a'), None),
            Ok(())
        );
        assert_eq!(
            honour_immutability(
                &reference("example.test/base"),
                &digest('b'),
                Some(&digest('c'))
            ),
            Ok(())
        );
    }

    /// An authored digest may pin either level, and is honoured against
    /// either. This is the spike's §8.3 subtlety, stated as behaviour: the
    /// authored reference's immutability and the realization identity are
    /// different claims.
    #[test]
    fn an_authored_digest_is_honoured_at_whichever_level_it_pinned() {
        let manifest = digest('a');
        let index = digest('b');

        let pinned_manifest = reference(&format!("example.test/base@{manifest}"));
        assert_eq!(
            honour_immutability(&pinned_manifest, &manifest, None),
            Ok(()),
            "an author who pinned a platform manifest got that manifest"
        );
        assert_eq!(
            honour_immutability(&pinned_manifest, &manifest, Some(&index)),
            Ok(()),
            "and the presence of an index above it changes nothing"
        );

        let pinned_index = reference(&format!("example.test/base@{index}"));
        assert_eq!(
            honour_immutability(&pinned_index, &manifest, Some(&index)),
            Ok(()),
            "an author who pinned an index got that index — the realization \
             identity is still the platform manifest below it"
        );
    }

    /// An immutable source cannot drift. A resolution agreeing with neither
    /// level the author could have pinned is a truthful failure, never a
    /// substitution.
    #[test]
    fn an_immutable_reference_that_resolved_to_something_else_is_refused() {
        let authored = reference(&format!("example.test/base@{}", digest('a')));
        let refused = honour_immutability(&authored, &digest('c'), Some(&digest('b')))
            .expect_err("an immutable source cannot drift");

        assert_eq!(refused.code(), DRIFTED);
        assert!(refused.detail().contains(digest('c').as_str()));
        assert!(refused.detail().contains("example.test/base"));
    }

    /// A digest this provider cannot address is refused rather than carried
    /// into a cache key or an identity.
    #[test]
    fn a_digest_this_provider_cannot_address_is_refused() {
        assert_eq!(
            addressable(&format!("sha256:{}", "a".repeat(64))),
            Ok(digest('a'))
        );
        let refused = addressable("sha512:abc").expect_err("V1 addresses sha256 alone");
        assert_eq!(refused.code(), UNUSABLE);
        assert!(!refused.detail().is_empty());
    }

    /// A registry that never answered is distinguished from one that answered
    /// without yielding the reference — and absence, denial, and refusal are
    /// deliberately not distinguished from each other.
    #[test]
    fn a_silent_registry_is_distinguished_but_absence_and_denial_are_not() {
        assert_eq!(
            Unrealized::of_registry(&OciDistributionError::UnauthorizedError {
                url: "http://example.test/v2/base/manifests/v1".to_owned(),
            })
            .code(),
            UNRESOLVABLE
        );
        assert_eq!(
            Unrealized::of_registry(&OciDistributionError::ServerError {
                code: 404,
                url: "http://example.test/v2/base/manifests/v1".to_owned(),
                message: "unknown".to_owned(),
            })
            .code(),
            UNRESOLVABLE,
            "a registry conflates absence with denial, so this vocabulary does"
        );
        assert_eq!(
            Unrealized::of_registry(&OciDistributionError::ImageManifestNotFoundError(
                "no matching platform".to_owned()
            ))
            .code(),
            UNRESOLVABLE
        );

        let unrealized = Unrealized::new(UNAVAILABLE, "a detail");
        assert_eq!(unrealized.detail(), "a detail");
        assert_eq!(unrealized.clone(), unrealized);
        assert!(format!("{unrealized:?}").contains("Unrealized"));
    }
}
