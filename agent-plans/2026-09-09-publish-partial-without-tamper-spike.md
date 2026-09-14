# Spike: reproducing the partial-publish outcome without a tamper hook

**Date:** 2026-09-09
**Settles:** D5 of `agent-plans/2026-09-09-anchored-walk-to-threshold.md`
**Branch:** `spike/publish-partial-without-tamper` at `40833b4` (local; this file is the record)
**Snapshot:** `c690984`

Dispatched to answer one question: whether `publish.rs`'s
`a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established`
can force its outcome from real filesystem state rather than from the
`#[cfg(test)]` `AFTER_MKDIR` hook, which cannot cross the crate boundary the
relocation introduces.

---

# Spike: can `publish.rs`'s partial-directory test drop the `AFTER_MKDIR` tamper hook?

**Date:** 2026-09-09
**Branch:** `spike/publish-partial-without-tamper` (from `c690984`)
**Question:** can `a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established`
(`crates/giwri-engine/src/publish.rs:7943`) be produced without
`crate::anchored_walk::AFTER_MKDIR`, using only real filesystem state?

## Verdict: viable with caveats

- The **test's assertions about publish accounting** — `Ok`, `keyword() == "partial"`,
  `created()` containing `destination/src`, and `src` really standing there — are
  reproducible from ordinary filesystem state with no hook. A working replacement is
  below; it passes, and it fails under mutation.
- The **`"left exactly as it is"` refusal-message assertion is not reproducible**. That
  string is emitted only by the `!made_this` branch of `settle_fresh_directory`, and
  `made_this` cannot be made to answer `false` by any state a test can set up without a
  concurrent mutator (the hook's role) or privileges. Measured below.
- Losing the hook from `publish.rs` also loses **one behaviour**: the accounting of a
  `NodeCreation::Incomplete` *directory*. The replacement exercises the `Created::Fresh`
  arm instead. Demonstrated blind spot below, with the only honest alternative
  (descriptor exhaustion) measured and rejected as unusable.
- **No feature flag is needed on the destination crate.** `AFTER_MKDIR` has exactly one
  cross-module user, this test. The `!made_this` branch itself is already covered by
  `anchored_walk.rs`'s own in-module test
  `a_directory_replaced_between_its_creation_and_its_proof_is_not_given_a_mode`
  (`anchored_walk.rs:2132`), which travels with the module and keeps `#[cfg(test)]` reach
  inside whatever crate the module lands in.

## What `made_this` requires, and why real state cannot break it

```rust
let ours = made.st_uid == geteuid();
let same_filesystem = made.st_dev == here.st_dev;
let empty = fresh.entry_names()?.is_empty();
```

All three are kernel guarantees for a directory `mkdirat` has just created in `here`,
absent a racer. Probe `spike_probe_made_this_invariants` created a child through
`Directory::create_directory` under every parent state a test can arrange and reported
uid, dev and entries:

```
setfacl: Err(Os { code: 2, kind: NotFound, ... })          # not installed; ACLs add no entries anyway
plain-ext4:     create_directory=Ok(Fresh) euid=1000 child.uid=1000 parent.dev=64512 child.dev=64512 child.entries=[] mode=755
setgid:         create_directory=Ok(Fresh) euid=1000 child.uid=1000 parent.dev=64512 child.dev=64512 child.entries=[] mode=755
sticky:         create_directory=Ok(Fresh) euid=1000 child.uid=1000 parent.dev=64512 child.dev=64512 child.entries=[] mode=755
default-acl:    create_directory=Ok(Fresh) euid=1000 child.uid=1000 parent.dev=64512 child.dev=64512 child.entries=[] mode=755
tmpfs-/dev/shm: create_directory=Ok(Fresh) euid=1000 child.uid=1000 parent.dev=26    child.dev=26    child.entries=[] mode=755
```

- `ours`: `mkdirat` stamps the caller's fsuid. Nothing unprivileged changes that; setgid
  on the parent moves the *gid*, not the uid. Changing it would need an idmapped mount
  (a `mount` inside a user namespace) — this host does allow `unshare -Ur --mount`, but
  the mount is invisible outside the new namespace, `unshare(CLONE_NEWUSER)` fails
  `EINVAL` in the multithreaded test process, and `fork` is `unsafe` (forbidden
  workspace-wide). Not a test-reachable state.
- `same_filesystem`: a directory created through a parent descriptor lands on that
  parent's filesystem by construction. Only a mount could separate them, and mounts need
  the same namespace machinery.
- `empty`: a directory `mkdirat` just returned from holds nothing. Only a same-user
  concurrent mutator can change that — which
  `docs/boundary-summon-semantics.md` states is outside the threat model, and is exactly
  what `AFTER_MKDIR` simulates. (A lying filesystem — FUSE — could, but that means
  shipping a FUSE server as a test fixture.)

**Conclusion:** approach 3 in the brief is closed. `"left exactly as it is"` is
unreachable without the hook; approach 4 (mode denying traversal) never applies because
`mkdirat` itself needs `w+x` on the parent it succeeded through.

## Pre-existing state at the name (brief's approach 2) never reaches `Incomplete`

Probe `spike_probe_preexisting_state_at_the_name`:

```
symlink-to-dir:    create_directory=Err("File exists (os error 17)") created=Some(false)
file:              create_directory=Err("File exists (os error 17)") created=Some(false)
dangling-symlink:  create_directory=Err("File exists (os error 17)") created=Some(false)
```

Every one is `NodeCreation::Refused`, `created() == false` — and in a full publish the
pre-flight classifies these before `apply` ever runs, producing `refused_collision`, not
`partial`. Nothing at the name can produce a path this attempt established.

## What does work (brief's approach 1): a real refusal after the directory is made

`place_all` pushes the directory into `created` as soon as `create_directory` reports
`Fresh`, before anything beneath it is placed. So any honest refusal at the *next* step
yields the shape. The refusal used is a materialization-cache blockade: the expansion
directory for exactly the bytes of `src/lib.rs` is pre-occupied by a plain file, so
`fs::create_dir_all` on it fails `EEXIST`. It refuses that one value and nothing else the
tree holds — `README.md`, `run.sh` and the three symlinks are placed normally first.

Passing output:

```
running 1 test
test publish::tests::a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 870 filtered out; finished in 0.01s
```

Mutation (negative control) — `established` forced to `false` for a fresh directory:

```
thread '...' panicked at crates/giwri-engine/src/publish.rs:7978:9:
the directory this attempt brought about is established: Partial { created: [".../out/README.md",
".../out/absolute", ".../out/dangling", ".../out/relative", ".../out/run.sh"], refusal: ... }
test result: FAILED. 0 passed; 1 failed
```

### The replacement test

```rust
    /// A directory this attempt brought into existence is progress it keeps
    /// accounting for after something else stops the attempt.
    ///
    /// The refusal is real filesystem state rather than an injected one: the
    /// cache location the bytes of `src/lib.rs` have to expand into is already
    /// occupied by an ordinary file, so the one value cannot be produced. The
    /// walk has by then created `src`, and a partial that failed to name it
    /// would tell a recovery the destination was untouched — which is the
    /// point, whatever refused.
    #[test]
    fn a_directory_that_could_not_be_finished_is_still_a_path_this_attempt_established() {
        let store = store();
        let registry = MemoryRecordRegistry::new();
        let root = project();
        let workspace = TempDir::new().expect("a temporary workspace");
        let tree = source(&store, root.path());
        let destination = workspace.path().join("out");
        let cache = cache(workspace.path());

        // The bytes `src/lib.rs` holds, and the cache directory their expansion
        // must occupy. A plain file standing where that directory has to be
        // refuses exactly this one value and nothing else the tree holds.
        let value = store
            .preserve(DigestDomain::FileContent, b"pub fn main() {}\n")
            .expect("the fixture value preserves")
            .digest();
        let blocked = cache
            .root()
            .join("expanded")
            .join(giwri_store::physical_identity(&value).as_str());
        fs::create_dir_all(blocked.parent().expect("the expanded directory"))
            .expect("the cache directories");
        fs::write(&blocked, b"not a directory\n").expect("the blockade");

        let outcome = publish_safe(
            &tree,
            &destination,
            authority(),
            &store,
            &cache,
            &registry,
        )
        .expect("a partial attempt is still a recorded outcome");

        let reported = outcome.outcome();
        assert_eq!(reported.keyword(), "partial", "{reported:?}");
        assert!(
            reported.created().contains(&destination.join("src")),
            "the directory this attempt brought about is established: {reported:?}"
        );
        assert!(
            destination.join("src").is_dir(),
            "and it really is there, which is why saying so matters"
        );
        let refusal = reported.refusal().expect("a partial names its refusal");
        assert_eq!(refusal.path(), destination.join("src").join("lib.rs"));
        assert!(
            !destination.join("src").join("lib.rs").exists(),
            "nothing was placed in it, which is what a partial says"
        );
    }
```

It reaches into the cache layout (`expanded/<physical identity>`), which is a coupling the
hook version did not have. `MaterializationCache::root()` is already public and the layout
is exercised elsewhere, but a layout change would need this test updated.

## The blind spot, and why the honest alternative is unusable

Mutation: make an `Incomplete` directory no longer count as created
(`map_or_else(|_incomplete| false, ...)`). The replacement test **still passes** — it only
covers the `Fresh` arm:

```
spike_partial_after_a_freshly_created_directory_without_any_hook ... keyword=partial created=[..., ".../out/src"]   # still passes
headroom=4 open=4 keyword=partial created=6 refusal=Some((".../out/src", "Too many open files (os error 24)"))      # 7 -> 6
```

The only honest way to reach `NodeCreation::Incomplete` for a directory is to make
`settle_fresh_directory`'s `descend` fail after `mkdirat` succeeded — i.e. descriptor
exhaustion. It works, precisely: `spike_probe_descriptor_exhaustion` lowered
`RLIMIT_NOFILE` to `open_fds + headroom` around one publish:

```
headroom=2  keyword=partial created=1 refusal=(".../out",     "Too many open files")   src mode = absent
headroom=3  keyword=partial created=1 refusal=(".../out",     "Too many open files")   src mode = absent
headroom=4  keyword=partial created=7 refusal=(".../out/src", "Too many open files")   src mode = 0o700
headroom=5+ keyword=created created=8 refusal=None                                     src mode = 0o755
```

At `headroom=4` the created directory keeps mode `0o700` (`0o777 & ~umask 077`) rather
than `FRESH_DIRECTORY_MODE` `0o755` — proof the failure landed inside
`settle_fresh_directory` before `fchmod`, i.e. the genuine `Incomplete` path, with `src`
recorded in `created`.

It is nevertheless rejected:

1. `RLIMIT_NOFILE` is **process-wide**, and the test binary runs ~870 tests in parallel
   threads. Measured, running the publish suite with the probe at default parallelism:

   ```
   ---- publish::tests::the_verification_asks_about_removals_and_about_the_recorded_mode_bit stdout ----
   panicked at crates/giwri-engine/src/publish.rs:7091:14:
   a failed verification is still an outcome: Destination(Refusal { path: "/tmp/.tmpmQEpqr/flipped",
   message: "Too many open files (os error 24)" })
   test result: FAILED. 102 passed; 1 failed
   ```

2. The window is one descriptor wide (`headroom=4` and nothing else), so any change to how
   many descriptors the walk holds silently turns it into a pass-for-the-wrong-reason.
3. It needs the `resource` feature added to the `posix` (nix) dependency.

If the `Incomplete`-directory accounting must stay covered from `publish.rs`, the honest
options are a hook (feature-gated in the destination crate) or an injectable seam on the
walk — not real filesystem state. Note that line and function coverage of that arm does
not depend on it: `created.push(...)` is shared with the `Fresh` path, and
`NodeCreation::created` is called from `place_file_bytes`; only the behavioural assertion
is lost.

## Environment

- ext4 (`/`, dev 64512) for `TempDir`; tmpfs at `/dev/shm` (dev 26); euid 1000, unprivileged.
- `ulimit -n` soft = hard = 1048576. `unshare -Ur --mount` succeeds; `/dev/fuse` is
  world-writable and `fusermount3` is present — neither is reachable from an in-process
  multithreaded test without `fork`/`unsafe`.
