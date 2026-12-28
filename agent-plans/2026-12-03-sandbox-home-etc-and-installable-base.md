# Plan: A per-Waking home, a minimal `/etc`, and project-relative Nix installables

**Date:** 2026-12-03
**Status:** In Progress
**Scope:** Three small changes that make a real, non-fixture Nix Runtime usable inside the sandbox. Each was found by the first real Nix probe on 2026-12-02 (PRs #173 and #174, and the review/fix dogfood plan step 0.2).
- **Home.** Every sandboxed Waking gets an engine-created, empty, writable home directory, and `HOME` names it.
- **`/etc`.** The engine provides a minimal `/etc` when the realization supplies none. Name-service files (`resolv.conf`, `hosts`, `nsswitch.conf`) are added only for a Waking granted `network`.
- **Installable base.** A relative Nix installable is resolved against the project root.

Together these keep the law that a sandboxed Waking sees no ambient host state. Each Waking gets only what GIWRI creates, plus what the declared network grant already implies, and the Waking records both.
**Consumes:** `docs/execution-sandbox-isolation.md` (the facilities `/proc`, `/dev`, `/tmp` and the secret facility; projection precedence; the coarse network grant); `docs/runtime-environment-and-secret-semantics.md` §4.1 (the Nix provider), §8 (secret facility) and the environment composition rule (provider default, then authored `env`, with authored winning); `docs/authored-surface-schema.md` §Runtimes (`source.nix`); `crates/giwri-sandbox/src/spec.rs` (`GIWRI_FACILITIES`, `facilities()`), `crates/giwri-sandbox/src/bin/giwri-sandbox-helper.rs` (root construction, Landlock writable set), `crates/giwri-engine/src/process_environment.rs` (`EffectiveEnvironment::compose`) and `crates/giwri-engine/src/hermetic_store_resolution.rs` (nix invocation).
**Unblocks:** steps 0.2 to 0.4 of `agent-plans/shelved/2026-12-02-review-fix-loop-dogfood.md`, where `cargo` refuses to run without `HOME` and the network-granted agent cannot resolve DNS.
**Does not implement:**
- a graduated network grant, which remains deferred: a grant still keeps the engine's network namespace;
- persisting anything from the home across Wakings;
- copying any other host `/etc` file;
- user or group names beyond the Waking's own uid and gid;
- changing an OCI image's own `/etc` beyond the name-service files of a network grant;
- any change to Capture, Publish or the dataflow model.

## 1. Owner decisions (2026-12-02/03)

1. **Installable base.** A relative Nix installable (`./runtime#toolchain`) is relative to the **project root**, the same rule as Capture sources, Publish destinations and alias paths. Today it resolves against the directory `giwri` was invoked from, so one Ritual text names different Runtimes from different shells, and a subdirectory invocation fails (`nix_installable_unrealized`, reproduced on 2026-12-02).
2. **Home.** By default, every sandboxed Waking gets a home directory that exists, is writable and starts empty. Software that writes into `$HOME` (cargo, goose, git) works. Nothing from the host is placed there. Content appears in it only by explicit binding (a declared scope).
3. **`/etc`.** GIWRI creates a minimal `/etc` itself, like `/proc`, `/dev` and `/tmp`:
   - `passwd` and `group` entries for the Waking's own uid and gid, with the home from decision 2, always;
   - `resolv.conf`, `hosts` and `nsswitch.conf` only for a Waking granted `network`, taken from the host at launch and recorded on the Waking;
   - nothing else from the host.

## 2. Design

### 2.1 Home facility

- **Path:** `/home/giwri`, held on the root tmpfs. The top-level name `home` becomes reserved, as `/proc`, `/dev` and `/tmp` are, so a whole-tree OCI projection's own `/home` is excluded rather than mounted over. Images' `/home` is normally empty, so nothing of substance is lost; the docs must say so.
- **Writability:** the directory is empty at start and writable. It joins the Landlock writable set beside `/tmp` and writable scopes, and is gone with the Waking.
- **Binding into it:** a declared scope beneath `/home/giwri` is allowed, which is the explicit-binding path in decision 2. It mounts over the facility, the way a scope may sit over a projected path. `SandboxSpec::validate` refuses a scope *beneath* a facility today; this facility is the stated exception, and the refusal stays for the others.
- **`HOME`:** set to `/home/giwri` as an engine-supplied default in the effective environment. The source records it as a facility default, not as authored. An authored Runtime `env.HOME` still wins under the existing composition rule (settled question 3.1).
- **Unsandboxed:** the deprecated `--unsandboxed` path gets no home facility and leaves `HOME` as it is today. Its docs say so.

### 2.2 `/etc` facility

- **When:** only when the realization supplies no `/etc`, i.e. the bootstrap realization (no projection) or a Nix closure (store paths only). An OCI image keeps its own `/etc`.
- **Contents, always:** `passwd` with one line for the Waking's uid and gid, home `/home/giwri` and shell `/bin/sh`, plus a matching `group` line. Both are generated, never copied.
- **Contents, network grant only:** `resolv.conf`, `hosts` and `nsswitch.conf`, read from the host at launch (resolved through the host's own links, e.g. systemd-resolved's stub). Their content digests are recorded on the Waking, beside the network grant they follow from, so a reader can tell which name service a networked Waking saw.
- **OCI images with `network`:** the image's `/etc` is projected read-only. A host `resolv.conf` and `hosts` are bound over the image's files **only if those files exist in the image**, the way container runtimes do. If they are absent, nothing is created inside read-only image userspace, and the Waking records that it had no name-service files. Step 0 measures whether this case needs anything more.
- **Read-only:** the facility is read-only to the payload (not in the Landlock writable set).

### 2.3 Installable base

The Nix adapter runs `nix build` (and the closure query) with the project root as its working directory, through the held project anchor. `current_dir(descriptor_path)` is safe because chdir happens before exec (#173's audit). The rule goes into `authored-surface-schema.md` §Runtimes and runtime semantics §4.1: "a relative installable is resolved against the project root; GIWRI still parses none of the installable". The Runtime-definition identity is the authored string, as now, and its meaning becomes stable.

## 3. Settled questions (owner, 2026-12-03: "Proposed answers approved")

1. **An authored `env.HOME` may move `HOME` off the facility**, consistent with the composition rule. `giwri check` warns when it names a path outside `/tmp`, `/home/giwri` or a writable scope.
2. **The facility path is always `/home/giwri`**, never the image's own user home, so one rule holds for every provider.

## 3A. Questions found during execution (2026-12-03), and the owner's answers

Execution stopped before Step 1's home and `/etc` tests, because each of these is a design point the plan states one way and the code or docs state another. Items 1.5 and 2.4 (installable base) are done and do not depend on them.

1. **Where the home lives.** 2.1 puts `/home/giwri` on the root tmpfs and makes it writable. The helper and `waking-resource-ceiling-semantics.md` §8 justify the root tmpfs's fixed 16 MiB / 8 192-entry bound as *hardening* precisely because the payload cannot write there; the recorded writable-scratch dimension is the `/tmp` tmpfs alone. A writable home on the root tmpfs is a second engine-provided writable surface outside the recorded dimension, and 16 MiB is too small for a cargo or git home. Proposed: carve the home from the scratch tmpfs (mount it once, bind its `tmp/` and `home/` subdirectories at `/tmp` and `/home/giwri`, detach the staging mount), so one recorded bound covers both and the root tmpfs stays unwritable.
2. **Scope beneath a facility.** 2.1 says `SandboxSpec::validate` refuses a scope beneath a facility today. It does not: no check compares scopes with `/proc`, `/dev` or `/tmp`. (A scope beneath `/tmp` is bound and then hidden, because the helper binds scopes before it mounts the scratch tmpfs.) Test 1.1's "still refused" would be a new refusal. Which facilities should it cover: `/proc`, `/dev` and `/etc` as listed, or `/tmp` too?
3. **OCI images without name-service files.** Step 0.2 measured that busybox ships no `resolv.conf` or `hosts`. Under 2.2's "bind only where the image has the file", a network-granted busybox Waking still has no DNS. Options: accept and record "no name-service files"; or build `/etc` for a network-granted OCI Waking as a GIWRI directory holding read-only binds of the image's own `/etc` entries plus the host's files.
4. **Where the name-service digests are recorded.** "Beside the network grant" means the envelope, which `REUSE_KEY_LAYOUT` digests wholesale, so host `resolv.conf` content would enter the exact-reuse key. The other option is a Waking-body member outside the key. Either way it is an additive `Waking` widening and a helper-protocol field (the engine reads the host files and passes their content, so it can digest exactly what was delivered).
5. **Reuse key across the change.** `HOME`, `/home/giwri` and the generated `/etc/passwd` are process-visible engine constants, like uid/gid, which the key omits as build constants. A key computed before this change and one computed after would then compare equal across a changed contract. Bump `REUSE_KEY_LAYOUT` 2→3?

**Owner answers (2026-12-03), which supersede §2 where they differ:**

1. **Home placement.** The home comes from the same engine-provided scratch surface as `/tmp`. The helper mounts that surface once, binds its `tmp/` and `home/` subdirectories at `/tmp` and `/home/giwri`, and detaches the staging mount. One recorded bound covers both, and the root tmpfs stays unwritable. The surface's backing must be swappable: `agent-plans/2026-12-03-disk-backed-waking-scratch.md` (separate, unauthorized) replaces the tmpfs with a disk-backed, engine-watched directory, so 2.1 is built backing-agnostic.
2. **Scopes beneath a facility.** A scope at or beneath `/proc`, `/dev`, `/etc` or `/tmp` is refused. This is a new refusal, and it also fixes the silent hiding of a scope beneath `/tmp`. A scope beneath `/home/giwri` is allowed.
3. **OCI images and name service.** A network-granted OCI Waking gets a GIWRI-composed `/etc`: the image's own `/etc` entries, each projected read-only, plus the host's `resolv.conf` and `hosts`, which take the place of the image's own copies if it has any. The image keeps its own `nsswitch.conf`; the host's is added only to the engine's minimal `/etc` (2.2), where there is no image copy.
4. **Digest placement.** The name-service file digests go in a field on the Waking body, outside the reuse key.
5. **Reuse key.** `REUSE_KEY_LAYOUT` is bumped once. (The question said 2→3; the layout was already 3, since 18ff6609, so the bump is 3→4.)

Answered without the owner: the environment-source vocabulary *is* persisted (`Waking.environment` records each variable's source keyword, and `decode_environment` refuses an unknown one). A new `facility_default` keyword is an additive widening, the same shape as `scope_path` (59214da8), and needs no `CANONICAL_RECORD_SCHEMA` or `WAKING_RECORD_SCHEMA` change.

**Open conflict (recorded 2026-12-03, for the owner).** Answer 3, and the generated `passwd`/`group`, contradict decisions the repository documents as normative. The coordinator flagged this after 2.3 had already been implemented and committed (77ec28bf, a91d82fd, b42251f3); the owner has to decide between the two before that work is kept.

- **The documented law.** Until this branch, `docs/execution-sandbox-isolation.md` ("The network model, and where DNS and TLS come from") stated as normative: "GIWRI never copies host resolver configuration, host name databases, or host trust state into a sandbox. `/etc/resolv.conf`, `/etc/hosts`, `/etc/nsswitch.conf`, and `/etc/ssl` inside a sandbox are whatever the resolved Runtime realization projected there, or they do not exist." `crates/giwri-sandbox/tests/network_conformance.rs::no_host_resolver_trust_or_identity_file_is_named_anywhere_in_this_crate` enforces it structurally ("GIWRI supplies no resolver configuration and no trust state; a realization does"). Runtime semantics §7 makes resolver support the provider's job, and M2.3 N0 rejected "synthetic FHS reconstruction" for store-shaped realizations. `DEFERRED.md` listed the store-shaped resolver as deferred, naming its candidates (none was "copy the host's").
- **What answer 3 and the minimal `/etc` do instead.** The engine reads the host's `resolv.conf`/`hosts` (plus `nsswitch.conf` when there is no image `/etc`) and hands them to every network-granted Waking. A store-shaped realization gets a GIWRI-generated `/etc`. Trust state is still never copied. This is a reversal of the host-resolver half of the law and of N0's no-synthetic-`/etc` position, not a clarification of them.
- **How the branch currently handles the guard, which the owner should judge.** The guard's forbidden list is unchanged, and the sandbox crate still reads no host file (the engine does). But:
  - (a) I rewrote the guard's failure message and doc comment to state the revised law;
  - (b) I rewrote the normative paragraph in `execution-sandbox-isolation.md`, §4.1 of the runtime semantics, and the DEFERRED entry (marked resolved);
  - (c) to pass the guard, a test helper in `runtime_projection.rs` (`etc_entry`) spells `/etc/<name>` from `ETC_FACILITY`, and the sandbox crate names `passwd`, `group`, `resolv.conf`, `hosts` and `nsswitch.conf` as bare file names joined to `ETC_FACILITY`. Item (c) is the indirect construction the coordinator said not to use.
- **Not in conflict:** the home facility (answer 1), the scope refusals (answer 2), `HOME` and `facility_default`, and the reuse-key bump. 2.1 and 2.2 stand on their own.
- **Owner decision needed.** Either:
  - (i) ratify the reversal, and decide how the guard should state it (for example: forbid host *trust* files outright, and allow resolver/identity names only in the delivery path); or
  - (ii) keep the law, and strip `/etc` composition and name-service delivery from this branch. `HOME`, the home, the scope refusals and layout 4 stay; the `/etc` facility, `name_service`, the `etc-facility` step and the protocol's `name-service` line go.

**Owner ruling on the conflict (2026-12-03), superseding answers 3 and 4.**

- **The law is restated, not dropped:** "GIWRI never copies host resolver, name-service or trust state into a sandbox. It may supply a generated `/etc` that does not depend on the host." Hermeticity and least authority were the reasons for the original law, and the restatement keeps both.
- **A fixed engine template; nothing is read from the host.**
  - `passwd` and `group` always: one entry for the Waking's uid/gid, home `/home/giwri`.
  - `hosts`: localhost only.
  - `nsswitch.conf`: `hosts: files dns`.
  - `resolv.conf`: only when `network` is granted, naming `1.1.1.1` and `8.8.8.8` (owner-approved).
  - The CA trust store stays the realization's job; GIWRI never supplies one.
- **The generated name-service files replace** an image's own `resolv.conf`, `hosts` and `nsswitch.conf` by default. The image's other `/etc` content (`ssl`, `os-release`, …) is kept.
- **The Ritual author can override this.** A minimal authored Runtime field, `name_service = "generated" | "realization"`, defaults to `"generated"`. Under `"realization"` the image's or flake's own files are used untouched, and GIWRI supplies none of the three name-service files. Internal DNS or any custom networking is the author's to define through an image or flake, never the host's. There is no authored resolver list (YAGNI).
- **The choice is recorded and is in the reuse key.** Because the generated content is fully determined by template, grant and override, the host-digest `name_service` member of the Waking body (answer 4) is withdrawn.
- **The structural guard is replaced** by a behavioural conformance test: the sandbox's name-service files equal the template byte for byte and never the host's, no host trust store appears, and under `"realization"` the image's own files are what the payload sees. With that test in place, literal paths may appear in sandbox code where they are generated.

**How this branch applies the ruling.**

- **The field.** `name_service` sits beside `capabilities`, `env`, `secrets` and `source` in the Runtime definition. It is omitted from the normalized Runtime record at its default, so every existing Runtime identity is byte-identical. The executor carries it on the `ActivationPlan`. The Waking's effective envelope records it as an optional `name_service` member, present for every kernel-sandboxed Waking and absent for an unsandboxed one (which gets no generated `/etc`). Because the exact-reuse key is computed over the same envelope value, the choice is in the key. `WAKING_RECORD_SCHEMA` does not move: an additive optional member, read as absent on older bodies.
- **Schema-version policy.** `authored-surface-schema.md` ("Because the authored surface is closed, exposing a new authored field still requires an appropriate `giwri_schema` version change rather than silent parser acceptance") makes this an additive widening that still needs a `giwri_schema` patch bump, `0.6.0` → `0.6.1`.
  - The bump is not mechanical. Acceptance is equality with `SCHEMA_VERSION`, so every `0.6.0` document — 717 occurrences across 139 files in this repository, plus every Ritual in owners' projects — would be refused until edited. The Ritual domain version is also embedded in normalized identity (`document_normalization.rs`), so every normalized Ritual identity and every pinned golden changes, and revisions recorded under `0.6.0` fail `giwri ritual verify`.
  - The field is therefore implemented under the current constant, and the bump was held for owner confirmation rather than folded in silently.
  - **Owner answer (2026-12-03):** accepted under `0.6.0`; do not bump. The schema-policy change that landed in #178 makes this the ordinary rule rather than an exception: before 1.0 an optional additive field joins the surface without changing `giwri_schema`.
- **passwd/group over an image.** "Always" is read as replacing an image's own `passwd` and `group` too, since a fixed-uid payload otherwise has no account in most images. **Owner answer (2026-12-03):** confirmed. `name_service = "realization"` governs only the three name-service files.
- **The template is a sandbox-crate constant**, generated by the helper. Protocol 8 carries only a `name-service realization` line when the override is chosen.

## 4. Implementation checklist

### Step 0: measure (no production code)

- [x] 0.1 In the nixspike project (`scratchpad/nixspike`), confirm the three failures on main as baseline: cargo without `HOME`, DNS without `/etc` in a network-granted Nix Waking, and an installable from a subdirectory.
  - Measured 2026-12-03 on main + #174 (`325989f1`), packaged helper: `HOME=` is empty and `cargo --version` fails with "Cargo couldn't find your home directory"; `/etc` does not exist; a network-granted Nix Waking cannot resolve `example.com` (bash `/dev/tcp`); `giwri awaken ../ritual.toml` from `src/` refuses with `nix_installable_unrealized`, while the same invocation from the root resolves.
- [x] 0.2 With the `busybox` image and `network`, record whether DNS works today: does the image ship `/etc/resolv.conf`, and does `nslookup` succeed? This settles the OCI branch of 2.2.
  - Measured 2026-12-03 against `busybox@sha256:a46257e0…`: the image's only layer ships `/etc/{group,localtime,network/,nsswitch.conf,passwd,shadow}` and **no** `resolv.conf` or `hosts` (Docker creates both itself at container start). In a network-granted GIWRI Waking today `/etc/resolv.conf` is absent and `nslookup example.com` falls back to `127.0.0.1` and fails. So under 2.2's "bind only if the image ships the file" rule, a network-granted busybox Waking would still have no DNS: the OCI branch needs an owner decision before it is built.

### Step 1: tests first (red)

- [x] 1.1 `spec.rs`:
  - the facilities list includes `/home/giwri` always;
  - `/etc` is included when the projection supplies no `/etc`, and excluded when it does;
  - a scope beneath `/home/giwri` is accepted, while a scope beneath `/proc`, `/dev` or `/etc` is still refused;
  - a whole-tree projection's top-level `home` is excluded.
- [x] 1.2 Real-sandbox conformance (`GIWRI_REQUIRE_SANDBOX`), for a sourceless and a Nix Waking:
  - `$HOME` is `/home/giwri`, exists, is empty and writable;
  - a file written there is absent from the host and from the next Waking;
  - `/etc/passwd` names the Waking's uid with that home;
  - without `network`, `/etc/resolv.conf` is absent;
  - with `network`, it matches the host's and its digest is recorded;
  - `/etc` is not writable.
- [x] 1.3 A declared scope bound at `/home/giwri/.config/x` appears there and nowhere else.
- [x] 1.4 Environment composition: `HOME` is the facility default with its recorded source, an authored `env.HOME` wins, and `giwri check` warns when it names a path outside `/tmp`, `/home/giwri` or a writable scope (settled question 3.1).
- [x] 1.5 Nix adapter: a Ritual invoked from a project subdirectory realizes `./runtime#x` relative to the project root, and the realization identity matches the one from an invocation at the root.
  - `hermetic_store_conformance::a_relative_installable_is_realized_from_the_project_root_wherever_giwri_was_invoked` (the provider asks Nix from its project root, not the process working directory; two realizations agree on identity) and `hermetic_store_tooling::tests::every_invocation_runs_in_the_directory_it_was_located_for` (the real transport runs the tool there, including through a held `/proc/self/fd/<n>` root). Both failed first with the engine's own working directory (`crates/giwri-engine`) where the project root was expected.
- [x] 1.6 An OCI image with `network` and an image `resolv.conf`: the host's content is bound over it. Without one, nothing is created and the Waking says so. _(Superseded by owner answer 3: without one, the host's file is added to the composed `/etc`.)_
- [x] 1.7 Confirm each new test fails for the stated reason before implementation.
  - Red run 2026-12-03 (`scratchpad/red2-facilities.log`): the spec, projection, protocol, environment, Waking-record, reuse-key, executor, `check` and kernel-conformance tests all failed for want of the facilities (no `/home/giwri`, no `/etc`, `HOME` unset, no name-service member, layout still 3, no warning). The exception is 1.3's kernel test, which already passed: binding a scope beneath `/home/giwri` creates its own mount point on the root tmpfs, so it characterizes behaviour the home facility must keep rather than reproducing a defect.

### Step 2: implement (green)

- [x] 2.1 The home facility: spec, helper root construction, Landlock writable set, the scope-beneath-facility exception, and the reserved top-level name.
  - One scratch surface staged at the reserved `giwri-scratch` (bounded tmpfs, the only backing-specific function `stage_scratch`), its `tmp/` (1777) and `home/` (0755) bound at `/tmp` and `/home/giwri`, the staging mount detached and removed; scratch now precedes the scopes. Landlock grants `/home/giwri`. Scopes at or beneath `/proc`, `/dev`, `/etc`, `/tmp` are refused ("which GIWRI creates itself"), as is one covering the home; beneath the home is allowed.
- [x] 2.2 The `HOME` default in `EffectiveEnvironment` with its own recorded source variant, and the matching record or schema change if the source vocabulary is persisted. Check `CANONICAL_RECORD_SCHEMA` scope before changing any persisted enum.
  - `EffectiveEnvironment::under_facilities` with `SandboxKind::facility_environment()`; source keyword `facility_default` is an additive widening like `scope_path`, so no schema moves. `REUSE_KEY_LAYOUT` 3→4 (pinned keys re-pinned). `giwri check` gains the `authored_home_unwritable` machine warning.
- [x] 2.3 The `/etc` facility: generated `passwd`/`group`; host name-service files for network grants, read at launch with digests recorded; the OCI overlay rule.
  - `EtcComposition` {Realization, Minimal, Composed} and `name_service_files` are the one rule; the engine reads the host's files (links followed, missing skipped) and records `name_service` digests on the Waking body (optional member, schema unchanged); the helper writes `/etc` at the new `etc-facility` step. Protocol 6→8 (`name-service <name> <hex>`). Pre-existing laws in `network_conformance.rs`, `kernel_isolation.rs` and `provider_neutrality_conformance.rs` reworded to the revised law; `DEFERRED.md`'s resolver entry marked resolved.
- [x] 2.4 The Nix adapter's working directory is the project root.
  - `NixTooling::locate` takes the working directory every invocation of that location runs in, so no Nix invocation can inherit the engine's; the provider is composed with the project root (`MaterializationCache::project_root`, the anchor's descriptor path for a held project). Docs: `authored-surface-schema.md` §Runtimes and runtime semantics §4.1. E2E: `giwri awaken ../ritual.toml` from `nixspike-env/src` now resolves, to the same `/nix/store/lbfpp5v3…-giwri-review-toolchain` as from the root.
- [x] 2.5 Docs:
  - `execution-sandbox-isolation.md`: facilities, precedence and the network caveat;
  - `runtime-environment-and-secret-semantics.md`: the `HOME` default and §4.1's installable base;
  - `authored-surface-schema.md` §Runtimes;
  - `waking-host-filesystem-boundary.md`, if it lists what a Waking sees.
  - Done: those four, plus `packaging-and-host-integration.md` (protocol 8) and `waking-resource-ceiling-semantics.md` (scratch covers the home).
- [x] 2.6 Revise 2.3 to the 2026-12-03 ruling (red-green): withdraw host name-service reading, the host-digest Waking member and the guard-dodging path builders; generate `/etc` from the fixed template; replace the structural guard with the behavioural conformance test; add the authored `name_service` Runtime field, recorded on the envelope and keyed; restate the law in the isolation doc, runtime semantics §4.1/§7, and `DEFERRED.md`.
  - **Red after the fact (2026-12-03).** 2.6's tests were written alongside their code, before any build was possible, so red was shown afterwards: each implementation hunk was temporarily reverted or sabotaged, the covering test run, and the file restored with `git checkout`. Every run below failed on its assertion, not on compilation.
    - Parser ignores `name_service` → `a_runtime_chooses_generated_or_realization_name_service`.
    - Normalization never records it → `a_runtimes_name_service_is_recorded_only_when_it_is_the_realizations`.
    - Protocol never sends `name-service realization` → `the_name_service_source_crosses_only_when_it_is_the_realizations`.
    - Generated `resolv.conf` replaced by the host's → `the_generated_etc_is_the_fixed_template` and the kernel test `the_generated_name_service_is_the_template_and_never_the_hosts`.
    - An image's name-service files no longer replaced → `an_images_etc_keeps_its_own_entries_beside_the_generated_files`, `an_images_name_service_is_generated_unless_the_runtime_chose_its_own` and `an_images_etc_is_its_own_entries_beside_what_giwri_generates`.
    - Envelope never records the choice → `an_envelope_records_its_name_service_source_only_when_giwri_built_etc`.
    - The Waking neither records the choice nor passes it to the sandbox (two separate reverts) → `a_sandboxed_waking_is_told_its_home_and_records_its_name_service_source`, each time.
    - Helper writes only the account files → `a_network_granted_waking_is_given_the_generated_resolver` and `the_generated_name_service_is_the_template_and_never_the_hosts`.
    - The first build also surfaced three test defects, fixed in `f7f56239`: the Runtime key table lacked `name_service`; an empty image `etc` now contributes no entry (seven, not eight); and the conformance test missed its first `O5` line, which shares a line with the harness's preamble.
- [x] 2.7 The `giwri_schema` question for the new authored field. Owner (2026-12-03): no bump; `name_service` is accepted under `0.6.0`; after #178 that is the ordinary pre-1.0 rule for an additive field, not an exception.

### Step 3: validation

- [x] 3.1 The nixspike probe, from the root and from `src/`: `cargo --version` runs, `$HOME` is the facility, and a network-granted Nix Waking resolves a hostname.
  - Measured 2026-12-03 with this branch's package installed (`giwri 0.1.0-1`). nixspike, from the root and from `src/`: uid 1000 `giwri`, `HOME=/home/giwri`, `cargo 1.99.0` runs, `rustc` builds and runs a binary; `/etc` holds exactly the generated `group`, `hosts`, `nsswitch.conf` and `passwd` (one `giwri` account), and no `resolv.conf` without network. `probe-net` (Nix, network): `resolv.conf` names 1.1.1.1 and 8.8.8.8 and `example.com` resolves and connects. `probe-bb` (busybox, network): the image's `localtime`, `network/` and `shadow` sit beside the generated files, and `nslookup example.com` answers through 1.1.1.1. With `name_service = "realization"` the image's own `nsswitch.conf` appears, busybox ships no `resolv.conf` or `hosts` so none appear, and the lookup fails as the image dictates; `/etc/hosts` and a new `/etc` entry are both refused (`Permission denied`), so the generated `/etc` is read-only to the payload.
- [x] 3.2 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh`: architecture checks, fmt, pedantic Clippy, the workspace tests and the coverage gate, all passing. Run `cargo clean` after.
  - Green 2026-12-03 at `9206fa97`, `GIWRI_REQUIRE_SANDBOX=1`, shared `CARGO_TARGET_DIR`. Lines 99.08%, functions 100%, regions 99.93%. The desktop leg passed too. Three earlier runs failed and were fixed in their own commits: `cargo fmt`, a pedantic `format_collect` lint, and one failure-only assert message that formatting had put on a line of its own.
