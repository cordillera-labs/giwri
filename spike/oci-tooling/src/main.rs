//! THROWAWAY SPIKE for GIWRI Milestone 2.2, step O0. **Not production code.**
//!
//! It answers exactly the three O0 questions and nothing else:
//!
//! 1. can a maintained pure-Rust crate composition resolve an OCI reference to
//!    an exact immutable manifest digest, acquire it, and materialize a rootfs
//!    directory **without launching a container**;
//! 2. does the resulting rootfs actually contain runnable userspace with the
//!    layers correctly applied;
//! 3. what does the tooling do when a resolution is interrupted part-way —
//!    the §6 RuntimeResolution replay question.
//!
//! The composition under test is:
//!
//! ```text
//! oci-client   resolve reference -> index digest -> platform manifest digest
//!              authenticated read-only blob acquisition, sha256-verified
//!      |
//!      v
//! blob cache   content-addressed by layer digest, written via a temp file and
//!              an atomic rename (this spike's own 20 lines, standing in for the
//!              provider cache GIWRI would own)
//!      |
//!      v
//! ocirender    layer merge: whiteouts, opaque whiteouts, hardlink promotion,
//!              PAX headers -> rootfs directory
//! ```
//!
//! Subcommands:
//!
//! - `resolve <ref>`               — reference -> digests only, no blob traffic
//! - `pull <ref> <workdir>`        — full resolve + acquire + materialize
//! - `inspect <rootfs>`            — prove the rootfs is runnable userspace
//! - `cachestat <workdir>`         — what survived an interruption
//!
//! Run with `GIWRI_SPIKE_DELAY_MS` set to slow blob acquisition down so an
//! external `kill -9` lands inside it.

use anyhow::{Context, Result, bail};
use oci_client::client::{ClientConfig, ClientProtocol};
use oci_client::manifest::{OciDescriptor, OciImageManifest};
use oci_client::secrets::RegistryAuth;
use oci_client::{Client, Reference};
use ocirender::{ImageSpec, LayerMeta, StreamingPacker};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("resolve") => resolve_only(&args[2]).await,
        Some("pull") => pull(&args[2], Path::new(&args[3])).await,
        Some("inspect") => inspect(Path::new(&args[2])),
        Some("cachestat") => cachestat(Path::new(&args[2])),
        _ => bail!("usage: resolve <ref> | pull <ref> <workdir> | inspect <rootfs> | cachestat <workdir>"),
    }
}

/// Anonymous unless the ambient Docker config knows the registry.
///
/// This is the whole of the O0 authentication question: the adapter reads a
/// credential from *somewhere engine-private* and hands it to the client as a
/// value. The spike's "somewhere" is `~/.docker/config.json` via
/// `docker_credential`; GIWRI's would be its own engine-private store, and the
/// call shape does not change.
fn auth_for(reference: &Reference) -> RegistryAuth {
    let registry = reference.resolve_registry();
    match docker_credential::get_credential(registry) {
        Ok(docker_credential::DockerCredential::UsernamePassword(user, pass)) => {
            eprintln!("[auth] basic credential for {registry} from docker config");
            RegistryAuth::Basic(user, pass)
        }
        Ok(docker_credential::DockerCredential::IdentityToken(token)) => {
            eprintln!("[auth] identity token for {registry} from docker config");
            RegistryAuth::Bearer(token)
        }
        Err(_) => {
            eprintln!("[auth] anonymous for {registry}");
            RegistryAuth::Anonymous
        }
    }
}

fn client() -> Client {
    Client::new(ClientConfig {
        protocol: ClientProtocol::Https,
        // Left at the default `current_platform_resolver`, which is the point:
        // platform selection is the tooling's, and the adapter records what it
        // chose rather than choosing for it.
        ..ClientConfig::default()
    })
}

/// Reference -> exact immutable identity. Metadata reads only; no blob traffic.
async fn resolve_only(image: &str) -> Result<()> {
    let reference: Reference = image.parse().context("parsing the reference")?;
    let started = Instant::now();
    let (manifest, manifest_digest, list_digest) = client()
        .pull_image_manifest_and_list_digest(&reference, &auth_for(&reference))
        .await
        .context("resolving the reference")?;
    println!("reference            {reference}");
    println!("registry             {}", reference.resolve_registry());
    println!("repository           {}", reference.repository());
    println!("tag                  {:?}", reference.tag());
    println!("authored digest      {:?}", reference.digest());
    println!("index digest         {list_digest:?}");
    println!("manifest digest      {manifest_digest}");
    println!("config digest        {}", manifest.config.digest);
    println!("layers               {}", manifest.layers.len());
    for (index, layer) in manifest.layers.iter().enumerate() {
        println!(
            "  [{index}] {:<12} {:>10} bytes  {}",
            short(&layer.media_type),
            layer.size,
            layer.digest
        );
    }
    println!("elapsed              {:?}", started.elapsed());
    Ok(())
}

fn short(media_type: &str) -> String {
    media_type.rsplit('.').next().unwrap_or(media_type).to_string()
}

/// The full provider operation: resolve, acquire into a content-addressed
/// cache, then merge into a rootfs directory. No container is launched, no
/// container runtime is consulted, and no daemon is contacted.
async fn pull(image: &str, workdir: &Path) -> Result<()> {
    let blobs = workdir.join("blobs");
    let rootfs = workdir.join("rootfs");
    std::fs::create_dir_all(&blobs)?;

    let reference: Reference = image.parse().context("parsing the reference")?;
    let auth = auth_for(&reference);
    let client = client();

    let resolve_started = Instant::now();
    let (manifest, manifest_digest, list_digest) = client
        .pull_image_manifest_and_list_digest(&reference, &auth)
        .await
        .context("resolving the reference")?;
    let resolve_took = resolve_started.elapsed();
    println!("[resolve] index={list_digest:?} manifest={manifest_digest} in {resolve_took:?}");

    let acquire_started = Instant::now();
    let mut cache_hits = 0usize;
    let mut fetched_bytes = 0u64;
    let mut paths = Vec::new();
    for layer in &manifest.layers {
        let (path, hit) = acquire(&client, &reference, layer, &blobs).await?;
        if hit {
            cache_hits += 1;
        } else {
            fetched_bytes += layer.size.max(0).unsigned_abs();
        }
        paths.push(path);
    }
    let acquire_took = acquire_started.elapsed();
    println!(
        "[acquire] {} layers, {cache_hits} already cached, {fetched_bytes} bytes fetched, in {acquire_took:?}",
        manifest.layers.len()
    );

    // Materialization is deliberately non-resumable: a half-merged rootfs is
    // discarded and rebuilt, never resumed. See the spike document, §6.
    if rootfs.exists() {
        std::fs::remove_dir_all(&rootfs).context("discarding a previous rootfs")?;
    }
    std::fs::create_dir_all(&rootfs)?;

    let unpack_started = Instant::now();
    materialize(&manifest, &paths, &rootfs).await?;
    let unpack_took = unpack_started.elapsed();
    println!("[unpack] rootfs at {} in {unpack_took:?}", rootfs.display());

    println!("resolve_ms={} acquire_ms={} unpack_ms={} blob_bytes={} rootfs_bytes={}",
        resolve_took.as_millis(),
        acquire_took.as_millis(),
        unpack_took.as_millis(),
        tree_bytes(&blobs)?,
        tree_bytes(&rootfs)?,
    );
    Ok(())
}

/// Content-addressed acquisition. A blob already present under its own digest
/// is trusted only after it is re-hashed; anything else is refetched.
///
/// The temp-file-plus-rename is the whole convergence argument: a cache entry
/// exists under its digest name only once its bytes are complete and verified,
/// so an interruption leaves a stray temp file rather than a short blob that a
/// later run would mistake for content.
async fn acquire(
    client: &Client,
    reference: &Reference,
    layer: &OciDescriptor,
    blobs: &Path,
) -> Result<(PathBuf, bool)> {
    let expected = layer
        .digest
        .strip_prefix("sha256:")
        .context("only sha256 layer digests are handled by this spike")?;
    let final_path = blobs.join(expected);

    if final_path.exists() {
        let actual = hash_file(&final_path)?;
        if actual == expected {
            println!("[acquire] cache hit  {}", layer.digest);
            return Ok((final_path, true));
        }
        println!("[acquire] cache entry {} FAILED verification; refetching", layer.digest);
        std::fs::remove_file(&final_path)?;
    }

    if let Ok(ms) = std::env::var("GIWRI_SPIKE_DELAY_MS") {
        tokio::time::sleep(std::time::Duration::from_millis(ms.parse().unwrap_or(0))).await;
    }

    let temp_path = blobs.join(format!("{expected}.partial.{}", std::process::id()));
    println!("[acquire] fetching   {} ({} bytes)", layer.digest, layer.size);
    let file = tokio::fs::File::create(&temp_path).await?;
    // `pull_blob` verifies the sha256 itself and errors on a mismatch. This
    // spike never reimplements that check on the acquisition path; the
    // re-hash above exists only to interrogate a *pre-existing* cache entry.
    client.pull_blob(reference, layer, file).await.context("pulling a layer blob")?;
    std::fs::rename(&temp_path, &final_path).context("publishing the cache entry")?;
    Ok((final_path, false))
}

fn hash_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Merge the acquired layers into a rootfs directory with `ocirender`.
///
/// Whiteouts, opaque whiteouts, hardlink promotion, and PAX long-name handling
/// all live inside the crate. Nothing about those algorithms is written here,
/// which is the §7 "small GIWRI adapter" criterion in practice.
async fn materialize(manifest: &OciImageManifest, paths: &[PathBuf], rootfs: &Path) -> Result<()> {
    let metas: Vec<LayerMeta> = manifest
        .layers
        .iter()
        .enumerate()
        .map(|(index, layer)| LayerMeta {
            index,
            media_type: layer.media_type.clone(),
        })
        .collect();
    let packer = StreamingPacker::new(metas, ImageSpec::Dir { path: rootfs.to_path_buf() }, None);
    // Newest first, as the crate documents for best throughput.
    for index in (0..paths.len()).rev() {
        packer.notify_layer_ready(index, paths[index].clone()).await?;
    }
    packer.finish().await?;
    Ok(())
}

/// Prove the rootfs is real, runnable userspace rather than a pile of files.
fn inspect(rootfs: &Path) -> Result<()> {
    for candidate in ["bin/busybox", "bin/sh", "bin/ls", "lib/ld-musl-x86_64.so.1", "etc/ssl/certs/ca-certificates.crt", "etc/os-release"] {
        let path = rootfs.join(candidate);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                let kind = if meta.is_symlink() {
                    format!("symlink -> {}", std::fs::read_link(&path)?.display())
                } else if meta.is_dir() {
                    "dir".to_string()
                } else {
                    "file".to_string()
                };
                println!("{:<44} {kind:<32} {} bytes", candidate, meta.len());
            }
            Err(_) => println!("{candidate:<44} ABSENT"),
        }
    }
    println!("entries at root      {:?}", read_names(rootfs)?);
    println!("rootfs bytes         {}", tree_bytes(rootfs)?);
    Ok(())
}

/// What an interrupted run left behind.
fn cachestat(workdir: &Path) -> Result<()> {
    let blobs = workdir.join("blobs");
    let rootfs = workdir.join("rootfs");
    let mut complete = 0;
    let mut partial = 0;
    if blobs.exists() {
        for entry in std::fs::read_dir(&blobs)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name.contains(".partial.") {
                partial += 1;
                println!("[partial] {name} ({} bytes)", entry.metadata()?.len());
            } else {
                let verified = hash_file(&entry.path())? == name;
                complete += 1;
                println!("[blob]    {name} verified={verified} ({} bytes)", entry.metadata()?.len());
            }
        }
    }
    println!("complete_blobs={complete} partial_blobs={partial}");
    println!("rootfs_exists={} rootfs_entries={:?}", rootfs.exists(), read_names(&rootfs).unwrap_or_default());
    Ok(())
}

fn read_names(dir: &Path) -> Result<Vec<String>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().to_string()))
        .collect();
    names.sort();
    Ok(names)
}

fn tree_bytes(dir: &Path) -> Result<u64> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut total = 0;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        total += if meta.is_dir() { tree_bytes(&entry.path())? } else { meta.len() };
    }
    Ok(total)
}
