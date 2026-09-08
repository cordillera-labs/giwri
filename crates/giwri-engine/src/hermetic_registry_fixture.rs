//! A real OCI registry, in this process, on the loopback interface.
//!
//! # Why a registry rather than a mock
//!
//! The thing O2 has to be right about is the *composition*: what `oci-client`
//! does with a moved tag, what it reports when a registry conflates absence
//! with denial, what `ocirender` does with a whiteout. A mock of GIWRI's own
//! adapter would assert only that GIWRI calls itself the way GIWRI expects,
//! and would keep passing after the composition broke.
//!
//! So the seam is one layer lower down: the tests speak the distribution
//! protocol over a loopback socket, and everything above it — reference
//! parsing, the `/v2/` challenge, manifest and index dispatch, platform
//! selection, sha256 verification, blob transfer, layer decompression, the
//! overlay merge — is the real code that will face a real registry.
//! `oci-client` speaks plain HTTP when [`super::hermetic_provider`] configures
//! it to, which is exactly what makes this possible without a certificate.
//!
//! The quality gate stays hermetic: nothing here leaves the loopback
//! interface, and no test in the library suite contacts a public registry.
//!
//! # What it serves
//!
//! Three endpoints, which is all `pull_manifest_and_config_and_list_digest`
//! and `pull_blob` ask for:
//!
//! ```text
//! GET /v2/                                 200, and no WWW-Authenticate:
//!                                          anonymous, no token exchange
//! GET /v2/<repository>/manifests/<ref>     the stored bytes, verbatim
//! GET /v2/<repository>/blobs/<digest>      the stored bytes, verbatim
//! ```
//!
//! Manifest and blob bytes are stored, never re-serialized per request: a
//! digest names exactly the bytes that were hashed to produce it, and
//! re-encoding between two requests would be a way for a resolution to drift
//! for a reason no registry would ever produce.
//!
//! [`Catalogue::retag`] is the whole of the mutable-tag apparatus. A test
//! moves a tag between two resolutions and asserts what the spike found:
//! replay safety is not digest stability.

use crate::hermetic_blob_cache::sha256_of;
use oci_client::config::{Architecture, ConfigFile, Os, Rootfs};
use oci_client::manifest::{
    IMAGE_CONFIG_MEDIA_TYPE, IMAGE_LAYER_MEDIA_TYPE, OCI_IMAGE_INDEX_MEDIA_TYPE,
    OCI_IMAGE_MEDIA_TYPE, OciDescriptor, OciImageIndex, OciImageManifest, Platform,
};
use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// The repository every fixture image is published under.
pub(crate) const REPOSITORY: &str = "giwri/fixture";

/// One document this registry serves, and the digest that names it.
#[derive(Debug, Clone)]
pub(crate) struct Document {
    pub(crate) bytes: Vec<u8>,
    pub(crate) digest: String,
}

impl Document {
    fn of(bytes: Vec<u8>) -> Self {
        let digest = sha256_of(&bytes);
        Self { bytes, digest }
    }
}

/// What this registry currently holds. A test mutates it between resolutions
/// to make a tag move, or to make an endpoint refuse.
#[derive(Debug, Default)]
pub(crate) struct Catalogue {
    /// Keyed by the reference a manifest is reachable at: a tag, or a digest.
    manifests: BTreeMap<String, Document>,
    blobs: BTreeMap<String, Vec<u8>>,
    /// Status codes to answer a request path with instead of serving it. A
    /// registry conflates "absent" with "unauthorized", and this is how a test
    /// makes it do both.
    refusals: BTreeMap<String, u16>,
    /// How many requests this registry has answered, of any kind.
    served: usize,
}

impl Catalogue {
    /// Publishes `document` under its own digest, and additionally at `tag`
    /// when one is given.
    fn publish(&mut self, tag: Option<&str>, document: &Document) {
        if let Some(tag) = tag {
            self.manifests.insert(tag.to_owned(), document.clone());
        }
        self.manifests
            .insert(document.digest.clone(), document.clone());
    }

    /// Points `tag` at `document` instead of whatever it named before, leaving
    /// the previous document reachable by its own digest — exactly as a
    /// registry does when a tag is moved.
    pub(crate) fn retag(&mut self, tag: &str, document: &Document) {
        self.publish(Some(tag), document);
    }

    /// Answers `status` for every request whose path ends with `suffix`,
    /// instead of serving what is stored.
    pub(crate) fn refuse(&mut self, suffix: &str, status: u16) {
        self.refusals.insert(suffix.to_owned(), status);
    }

    /// Replaces the stored bytes of the blob `digest` names with `bytes`,
    /// which is how a test makes a registry hand back content that does not
    /// hash to the digest that was asked for.
    pub(crate) fn corrupt(&mut self, digest: &str, bytes: Vec<u8>) {
        self.blobs.insert(digest.to_owned(), bytes);
    }

    /// What to answer `path` with: a status, and a body.
    ///
    /// Every answered request is counted, which is how a test observes that
    /// nothing was contacted before the durable `RuntimeResolution` existed.
    fn answer(&mut self, path: &str) -> (u16, &'static str, Vec<u8>) {
        self.served += 1;
        self.answering(path)
    }

    fn answering(&self, path: &str) -> (u16, &'static str, Vec<u8>) {
        if let Some(status) = self
            .refusals
            .iter()
            .find_map(|(suffix, status)| path.ends_with(suffix.as_str()).then_some(*status))
        {
            return (status, "application/json", b"{\"errors\":[]}".to_vec());
        }
        if path == "/v2/" {
            return (200, "application/json", b"{}".to_vec());
        }
        let prefix = format!("/v2/{REPOSITORY}/");
        let Some(rest) = path.strip_prefix(&prefix) else {
            return not_found();
        };
        if let Some(reference) = rest.strip_prefix("manifests/") {
            return self
                .manifests
                .get(reference)
                .map_or_else(not_found, |held| {
                    (200, OCI_IMAGE_MEDIA_TYPE, held.bytes.clone())
                });
        }
        if let Some(digest) = rest.strip_prefix("blobs/") {
            return self.blobs.get(digest).map_or_else(not_found, |held| {
                (200, "application/octet-stream", held.clone())
            });
        }
        not_found()
    }
}

fn not_found() -> (u16, &'static str, Vec<u8>) {
    (
        404,
        "application/json",
        br#"{"errors":[{"code":"MANIFEST_UNKNOWN","message":"unknown"}]}"#.to_vec(),
    )
}

/// A registry listening on the loopback interface for as long as this value
/// lives.
#[derive(Debug)]
pub(crate) struct FixtureRegistry {
    address: SocketAddr,
    catalogue: Arc<Mutex<Catalogue>>,
    stopping: Arc<AtomicBool>,
    served: Option<JoinHandle<()>>,
}

impl FixtureRegistry {
    /// Starts a registry on an ephemeral loopback port.
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port is available");
        let address = listener
            .local_addr()
            .expect("a bound listener has an address");
        let catalogue = Arc::new(Mutex::new(Catalogue::default()));
        let stopping = Arc::new(AtomicBool::new(false));

        let served = {
            let catalogue = Arc::clone(&catalogue);
            let stopping = Arc::clone(&stopping);
            std::thread::spawn(move || {
                // `flatten` drops a connection this fixture could not accept:
                // the client reports that for itself, and there is nothing
                // better to do with it here than move on to the next.
                for stream in listener.incoming().flatten() {
                    if stopping.load(Ordering::SeqCst) {
                        break;
                    }
                    serve(&stream, &catalogue);
                }
            })
        };

        Self {
            address,
            catalogue,
            stopping,
            served: Some(served),
        }
    }

    /// The `host:port` authority a reference must name to reach this registry.
    pub(crate) fn authority(&self) -> String {
        self.address.to_string()
    }

    /// The reference naming `tag` in this registry's fixture repository.
    pub(crate) fn reference(&self, tag: &str) -> String {
        format!("{}/{REPOSITORY}:{tag}", self.authority())
    }

    /// The reference naming `digest` in this registry's fixture repository.
    pub(crate) fn digest_reference(&self, digest: &str) -> String {
        format!("{}/{REPOSITORY}@{digest}", self.authority())
    }

    /// What this registry holds, for a test that needs to change it.
    pub(crate) fn catalogue(&self) -> std::sync::MutexGuard<'_, Catalogue> {
        self.catalogue
            .lock()
            .expect("the fixture catalogue is live")
    }

    /// How many requests this registry has answered.
    ///
    /// Zero is the interesting value: it is how a test states that a provider
    /// contacted nothing at all before its `RuntimeResolution` was durable.
    pub(crate) fn answered(&self) -> usize {
        self.catalogue().served
    }

    /// Publishes one single-platform image built from `layers`, under `tag`,
    /// and answers the manifest document that names it.
    ///
    /// Each layer is an uncompressed tar — the media type `ocirender`
    /// dispatches to a plain reader — so a fixture stays byte-for-byte
    /// predictable and a test can state exactly which entries a layer carries.
    pub(crate) fn publish_image(&self, tag: Option<&str>, layers: Vec<Vec<u8>>) -> Document {
        self.publish_image_with(tag, layers, IMAGE_LAYER_MEDIA_TYPE)
    }

    /// As [`Self::publish_image`], with the layer media type stated: a media
    /// type no decompressor answers to is how a test reaches the refusal that
    /// layer application could not be performed.
    pub(crate) fn publish_image_with(
        &self,
        tag: Option<&str>,
        layers: Vec<Vec<u8>>,
        layer_media_type: &str,
    ) -> Document {
        let config = serde_json::to_vec(&ConfigFile {
            architecture: Architecture::default(),
            os: Os::default(),
            rootfs: Rootfs {
                r#type: "layers".to_owned(),
                diff_ids: layers.iter().map(|layer| sha256_of(layer)).collect(),
            },
            ..ConfigFile::default()
        })
        .expect("a config file serializes");
        self.publish_described(tag, layers, layer_media_type, config)
    }

    /// As [`Self::publish_image`], with the image's own configuration document
    /// stated.
    ///
    /// The descriptor is built from whatever bytes are given, so its digest
    /// agrees with them. That is how a test reaches a registry which served
    /// exactly the content it promised, and whose configuration is
    /// nevertheless not one this provider can read — a case a corrupted blob
    /// cannot produce, because verification would catch it first.
    pub(crate) fn publish_image_with_config(
        &self,
        tag: Option<&str>,
        layers: Vec<Vec<u8>>,
        config: Vec<u8>,
    ) -> Document {
        self.publish_described(tag, layers, IMAGE_LAYER_MEDIA_TYPE, config)
    }

    fn publish_described(
        &self,
        tag: Option<&str>,
        layers: Vec<Vec<u8>>,
        layer_media_type: &str,
        config: Vec<u8>,
    ) -> Document {
        let manifest = OciImageManifest {
            config: descriptor(&config, IMAGE_CONFIG_MEDIA_TYPE),
            layers: layers
                .iter()
                .map(|layer| descriptor(layer, layer_media_type))
                .collect(),
            media_type: Some(OCI_IMAGE_MEDIA_TYPE.to_owned()),
            ..OciImageManifest::default()
        };
        let document = Document::of(serde_json::to_vec(&manifest).expect("a manifest serializes"));

        let mut catalogue = self.catalogue();
        catalogue.blobs.insert(sha256_of(&config), config);
        for layer in layers {
            catalogue.blobs.insert(sha256_of(&layer), layer);
        }
        catalogue.publish(tag, &document);
        document
    }

    /// Publishes an image index over `manifest`, under `tag`, and answers the
    /// index document.
    ///
    /// The index entry states this host's own platform, so the real
    /// `current_platform_resolver` selects it wherever the gate runs. The
    /// index and the platform manifest are two different immutable digests,
    /// which is the whole point of the identity law O2 encodes.
    pub(crate) fn publish_index(&self, tag: Option<&str>, manifest: &Document) -> Document {
        let index = OciImageIndex {
            schema_version: 2,
            media_type: Some(OCI_IMAGE_INDEX_MEDIA_TYPE.to_owned()),
            manifests: vec![oci_client::manifest::ImageIndexEntry {
                media_type: OCI_IMAGE_MEDIA_TYPE.to_owned(),
                digest: manifest.digest.clone(),
                size: i64::try_from(manifest.bytes.len()).expect("a fixture manifest is small"),
                platform: Some(Platform {
                    architecture: Architecture::default(),
                    os: Os::default(),
                    os_version: None,
                    os_features: None,
                    variant: None,
                    features: None,
                }),
                annotations: None,
                artifact_type: None,
            }],
            artifact_type: None,
            annotations: None,
        };
        let document = Document::of(serde_json::to_vec(&index).expect("an index serializes"));
        self.catalogue().publish(tag, &document);
        document
    }
}

impl Drop for FixtureRegistry {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::SeqCst);
        // The accept loop is blocked in `accept`, so it has to be woken before
        // it can notice it should stop. One connection does that.
        drop(TcpStream::connect(self.address));
        if let Some(served) = self.served.take() {
            drop(served.join());
        }
    }
}

/// The descriptor naming `bytes` as content of `media_type`.
fn descriptor(bytes: &[u8], media_type: &str) -> OciDescriptor {
    OciDescriptor {
        media_type: media_type.to_owned(),
        digest: sha256_of(bytes),
        size: i64::try_from(bytes.len()).expect("a fixture blob is small"),
        ..OciDescriptor::default()
    }
}

/// Reads one request, answers it, and closes.
///
/// Deliberately minimal: the request head is consumed in full before anything
/// is written — a client that had its request discarded would report a broken
/// pipe rather than the status this fixture is trying to state — and the
/// response announces `Connection: close` so no keep-alive state has to be
/// tracked.
fn serve(stream: &TcpStream, catalogue: &Arc<Mutex<Catalogue>>) {
    let mut reader = BufReader::new(stream);

    // The head, to its blank line. `map_while(Result::ok)` ends the read on a
    // closed or unreadable connection exactly as it ends on end-of-head, and
    // both mean the same thing here: there is no more request to answer.
    let mut head = Vec::new();
    for line in reader.by_ref().lines().map_while(Result::ok) {
        let blank = line.trim().is_empty();
        head.push(line);
        if blank {
            break;
        }
    }

    // "GET /v2/... HTTP/1.1" — the path is the second word, and a connection
    // carrying no such request line is not one this fixture can answer.
    let Some(path) = head.first().and_then(|line| line.split_whitespace().nth(1)) else {
        return;
    };
    let (status, content_type, body) = catalogue
        .lock()
        .expect("the fixture catalogue is live")
        .answer(path);

    let mut response = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        if status == 200 { "OK" } else { "Error" },
        body.len()
    )
    .into_bytes();
    response.extend_from_slice(&body);

    // A client that has already gone away is not this fixture's problem, and
    // the test it belonged to will fail on its own terms.
    let mut writer = stream;
    drop(writer.write_all(&response));
    drop(writer.flush());
    drop(stream.shutdown(Shutdown::Write));
    // Draining lets the client see the whole response before the socket is
    // torn down, which some stacks otherwise report as a reset.
    drop(reader.read_to_end(&mut Vec::new()));
}

/// One uncompressed tar layer carrying `entries`, each a path and its content.
///
/// A path ending in `/` becomes a directory. `ocirender` reads whiteouts out
/// of ordinary entries — `.wh.<name>` deletes a sibling, `.wh..wh..opq` hides
/// everything a lower layer put in the same directory — so a deletion fixture
/// is written exactly as a real image writes one.
pub(crate) fn layer(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, content) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_mode(if path.ends_with('/') { 0o755 } else { 0o644 });
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        header.set_entry_type(if path.ends_with('/') {
            tar::EntryType::Directory
        } else {
            tar::EntryType::Regular
        });
        header.set_size(content.len() as u64);
        builder
            .append_data(&mut header, path, *content)
            .expect("a fixture layer is writable in memory");
    }
    builder.into_inner().expect("a fixture layer finishes")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixture is only worth anything if it is genuinely a registry, so
    /// this asserts the protocol surface directly rather than through the
    /// provider: the endpoints, the refusals, and the fact that a moved tag
    /// leaves the previous document reachable by its own digest.
    #[test]
    fn the_fixture_serves_the_distribution_endpoints_it_promises() {
        let registry = FixtureRegistry::start();
        let manifest = registry.publish_image(Some("v1"), vec![layer(&[("bin/tool", b"v1")])]);

        assert_eq!(get(&registry, "/v2/").0, 200);
        let (status, body) = get(
            &registry,
            &format!("/v2/{REPOSITORY}/manifests/{}", manifest.digest),
        );
        assert_eq!(status, 200);
        assert_eq!(
            body, manifest.bytes,
            "stored bytes are served verbatim, so a digest keeps naming them"
        );
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/manifests/v1")).1,
            manifest.bytes
        );

        assert_eq!(get(&registry, "/v2/other/manifests/v1").0, 404);
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/tags/list")).0,
            404
        );
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/manifests/absent")).0,
            404
        );
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/blobs/sha256:none")).0,
            404
        );

        // A registry conflates absence with denial, and the fixture must be
        // able to produce both so the refusal vocabulary can be tested
        // against them.
        registry.catalogue().refuse("/manifests/v1", 401);
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/manifests/v1")).0,
            401
        );

        // A moved tag: the tag names something new, and what it named before
        // is still reachable by its own digest — never reinterpreted.
        let moved = registry.publish_image(None, vec![layer(&[("bin/tool", b"v2")])]);
        registry.catalogue().retag("v1", &moved);
        registry.catalogue().refusals.clear();
        assert_eq!(
            get(&registry, &format!("/v2/{REPOSITORY}/manifests/v1")).1,
            moved.bytes
        );
        assert_eq!(
            get(
                &registry,
                &format!("/v2/{REPOSITORY}/manifests/{}", manifest.digest)
            )
            .1,
            manifest.bytes,
            "history is never reinterpreted by re-resolving a tag"
        );
        assert_ne!(manifest.digest, moved.digest);

        // And the two document shapes, which resolve through different paths.
        let index = registry.publish_index(Some("multi"), &manifest);
        assert_ne!(
            index.digest, manifest.digest,
            "an index and a platform manifest are two different immutable digests"
        );

        registry
            .catalogue()
            .corrupt(&sha256_of(b"absent"), b"different".to_vec());
        assert_eq!(
            get(
                &registry,
                &format!("/v2/{REPOSITORY}/blobs/{}", sha256_of(b"absent"))
            )
            .1,
            b"different"
        );

        // A request the fixture cannot even read a path out of is dropped.
        let mut malformed = TcpStream::connect(registry.address).expect("the fixture is listening");
        malformed.write_all(b"nonsense\r\n\r\n").expect("writable");
        drop(malformed);
    }

    /// A layer is a real tar, and a directory entry is a directory.
    #[test]
    fn a_fixture_layer_is_a_real_tar_archive() {
        let bytes = layer(&[("opt/", b""), ("opt/data", b"content")]);
        let mut archive = tar::Archive::new(bytes.as_slice());
        let entries: Vec<_> = archive
            .entries()
            .expect("a readable archive")
            .map(|entry| {
                let entry = entry.expect("a readable entry");
                (
                    entry.path().expect("a path").display().to_string(),
                    entry.header().entry_type(),
                    entry.size(),
                )
            })
            .collect();
        assert_eq!(entries[0].0, "opt/");
        assert_eq!(entries[0].1, tar::EntryType::Directory);
        assert_eq!(entries[1].0, "opt/data");
        assert_eq!(entries[1].2, 7);
    }

    /// One request against the fixture, as status and body.
    fn get(registry: &FixtureRegistry, path: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(registry.address).expect("the fixture is listening");
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
            registry.authority()
        )
        .expect("the fixture accepts a request");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).expect("a response");

        let head_end = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("a response has a head");
        let head = String::from_utf8_lossy(&response[..head_end]).into_owned();
        let status = head
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .expect("a status line");
        (status, response[head_end + 4..].to_vec())
    }
}
