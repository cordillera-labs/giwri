# Plan: Nix Runtime definitions GIWRI owns — package-list sources, snapshotted local flakes, and an opt-in project store

**Date:** 2026-12-04
**Status:** Not Started
**Scope:** Reframe the Nix provider around one law: GIWRI must be able to *reproduce* a Runtime realization, and need not *retain* it. Realized store outputs become discardable cache. What GIWRI keeps durably is the exact input it asked Nix to evaluate. The primary Nix source becomes a definition GIWRI owns: a pinned nixpkgs revision plus a package list, rendered by GIWRI into a plain (non-flake) Nix expression under `.giwri/`. The content pin of the fetched nixpkgs tree is recorded by GIWRI on first resolution. The existing installable form stays as an escape hatch. A remote reference is passed through. A local flake is snapshotted into the CAS and evaluated from an engine-private materialization via `path:`, never from the working tree, so Nix's git semantics stop reaching GIWRI. Store location gets one opt-in project setting: the system store by default, or a project-local chroot store under `.giwri/`. The setting stays outside every identity. The plan also owns the truncated `nix_installable_unrealized` refusal: every Nix refusal must name something an operator can rerun, stay within `PROVIDER_TEXT_LIMIT`, and still never record Nix's own text.
**Consumes:** M2.3 N0–N8 (`agent-plans/2026-08-27-m2.3-nix-runtime-provider-plan.md`, `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md`); the 2026-12-03 installable-base rule (`agent-plans/2026-12-03-sandbox-home-etc-and-installable-base.md` §2.3); the provider-cache reclamation verb (`agent-plans/2026-09-02-provider-cache-reclamation.md`); the Capture walk's `preserve_subtree` and `materialization_cache` primitives; the pre-1.0 schema policy (#178).
**Unblocks:** dogfooding GIWRI on itself with a Nix Runtime declared inline in the Ritual, inside a git checkout that carries no flake; users without a system-wide Nix store.
**Does not implement:** shipping, downloading or installing Nix; OCI changes; multi-system or cross builds; overlays, custom derivations or non-nixpkgs packages in the package-list form (those stay with the escape hatch); a reconciliation verb for divergent nixpkgs pins; running Nix garbage collection; a GUI; anything in `agent-plans/2026-12-04-dogfood-prerequisites.md` (Summon `scratch` ceiling, the Nix CA-bundle default, `capture_unmapped` wording).

---

## 0. The first law: reproduce, don't retain

> **A Runtime realization is cache. The durable thing is the exact input GIWRI handed the provider, recorded well enough that the same realization can be rebuilt from history alone.**

Every design choice below is checked against this law. The check is written beside each choice as **Law check**.

The law already exists in weaker forms, and this plan builds on them. Reclamation already treats realized outputs as releasable residue whose reconstructibility is "reference-level" (`retention-residency-and-archive-semantics.md` §7.3, owner decision 2026-09-03). What the law adds is a requirement about the *reference*. It must be exact, and it must be recorded. Today it is neither for a local flake. The authored string `./runtime#toolchain` names whatever the working tree held when Nix looked, as seen through git's index. Once the realization is released, history cannot say what that was.

Consequences that hold for every form:

1. **What Nix evaluated is preserved in the CAS and named by the result.** For a package list this is the generated expression file. For a local flake it is the snapshot tree. It is small, it is evidence, and it is retained with the `RuntimeResolutionResult` that names it. It is never cache.
2. **What Nix produced is cache.** This covers store outputs, held roots, and materialized copies of preserved inputs under `.giwri/runtime/`. Each may be deleted at any time. The next authoritative operation rebuilds it from (1).
3. **Identity never depends on where the cache lives.** The realization identity is the logical output store path (`/nix/store/<hash>-<name>`). A Runtime-definition identity is a function of the Ritual text alone.

---

## 1. Owner decisions this plan designs within (2026-12-04)

1. Reproduce, don't retain (§0).
2. GIWRI uses Nix as a tool and is not beholden to its behaviour. Nix's git semantics must stop leaking in (dogfood observations: an untracked flake is invisible and refused as `nix_installable_unrealized`, the whole repository's tracked files are copied to the store, and a dirty tree warns).
3. The primary Runtime source is a definition GIWRI owns: a pinned nixpkgs revision, a package list, and optionally `allowUnfree`. GIWRI generates the expression under `.giwri/`. A plain expression is preferred over a flake. The nixpkgs content pin is recorded by GIWRI, not authored.
4. The escape hatch `source = { nix = "<installable>" }` stays. A remote reference is passed through. A local flake is snapshotted (content-addressed, like a Capture) and evaluated via `path:`.
5. The system store is the default. A project-local chroot store under `.giwri/` is opt-in. A `nix` binary is still required. Store location is host/project policy, not Runtime identity.
6. The CA-bundle default belongs to the dogfood-prerequisites plan. The truncated-refusal bug belongs to this one.

---

## 2. Design

### 2.1 The three forms at a glance

| Form | Authored | What Nix evaluates | Runtime-definition identity | Preserved provider input | Realization identity |
| --- | --- | --- | --- | --- | --- |
| **Package set** (new, primary) | `source.nix = { nixpkgs = "<rev>", packages = [...] }` | a GIWRI-generated plain expression, materialized under `.giwri/runtime/nix-inputs/` and passed with `--file` | the normalized authored record (rev, package *set*, `allow_unfree` only when `true`) | the generated expression file (CAS file digest) | realized output store path (strong, unchanged) |
| **Local flake** (escape hatch; slice B changes its meaning) | `source.nix = "./runtime#toolchain"` | `path:<materialized snapshot>#toolchain` | the authored string (unchanged) | the snapshot of the flake directory (CAS tree digest) | realized output store path (strong, unchanged) |
| **Remote installable** (escape hatch) | `source.nix = "github:o/r/<rev>#x"` | the authored string, passed through | the authored string (unchanged) | none | realized output store path (strong, unchanged) |

**Why the definition identity of a local flake stays the authored string** (see owner question Q6). A Runtime-definition identity feeds the normalized-Ritual and elaborated-graph identities, and those must be functions of the document. If definition identity included a filesystem digest, the identity of the same Ritual text would change with the working tree. The snapshot digest is therefore recorded on each `RuntimeResolutionResult` as that operation's *provider input*. It answers "what did this resolution evaluate", which is the question the owner's identity concern is about. It also lets history explain drift: two results under one definition identity whose provider inputs differ are an edited flake. The strong realization identity stays the output path, and the exact-reuse key names only that (`runtime-environment-and-secret-semantics.md` §9). So an edited flake already misses reuse whenever its output changed, and `REUSE_KEY_LAYOUT` does not move.

### 2.2 Package-set grammar (slice A)

`source.nix` accepts either today's string or a table:

```toml
[ritual.runtime.toolchain.source.nix]
nixpkgs  = "0123456789abcdef0123456789abcdef01234567"   # exactly 40 lowercase hex: a commit, never a branch
packages = ["bashInteractive", "coreutils", "rustc", "cargo", "python3Packages.numpy"]
allow_unfree = true                                     # optional; default false
```

The inline spelling is `source = { nix = { nixpkgs = "…", packages = [ … ] } }`. The table sits under the existing `nix` tag rather than becoming a third tag beside `oci`/`nix`. A tag names a provider, and this is still the Nix provider. Q1 offers the owner's flat spelling as the alternative.

Validation is GIWRI's own, located at `ritual.runtime.<name>.source.nix.<key>`:

- `nixpkgs`: exactly 40 characters of `[0-9a-f]`. A branch name, a short SHA, or uppercase hex is refused, naming the rule. The revision is the pin; a branch is a mutable reference.
- `packages`: a non-empty list. Each entry is an attribute path of one or more `.`-separated components, and each component matches `[A-Za-z_][A-Za-z0-9_'-]*`. An entry is at most 128 characters and the list holds at most 256 entries. Both bounds are owner question Q13. A duplicate entry is a located error. The list is a **set**: authored order is not identity. `buildEnv` refuses colliding files rather than letting the first one win (measured in 0.2), so order carries no meaning to preserve.
- `allow_unfree`: a boolean. It joins the normalized record only when `true`, following the `name_service` precedent, so omitting it and spelling `false` are one contract.
- Any other key is refused as unknown on a closed surface.

The charset is the injection boundary for the generated expression (§2.3). Every component is additionally emitted as a Nix string literal, never spliced as code, so the two guards are independent.

**Schema.** The table form is an optional additive member under `0.6.0`. Every document accepted today is accepted with the same meaning, and every existing normalized record is byte-identical. Under #178 that is no version change.

**Law check.** The authored definition plus the recorded pin (§2.3) determine the generated expression exactly, and that expression is also preserved (§2.4). Reproduction needs nothing from the host's state at authoring time.

### 2.3 The generated expression and its content pin (slice A)

GIWRI renders one plain expression per (definition, pin). The rendering is a GIWRI constant with a layout number:

```nix
# Generated by GIWRI (nix-input layout 1). Engine-private; do not edit.
let
  nixpkgs = builtins.fetchTarball {
    url = "https://github.com/NixOS/nixpkgs/archive/<rev>.tar.gz";
    sha256 = "<recorded pin>";
  };
  pkgs = import nixpkgs { config = { allowUnfree = <bool>; }; overlays = [ ]; };
in pkgs.buildEnv {
  name = "giwri-runtime";
  paths = map (path: pkgs.lib.getAttrFromPath path pkgs) [ [ "bashInteractive" ] [ "python3Packages" "numpy" ] ];
}
```

- **Explicit `config` and `overlays = [ ]`** stop nixpkgs reading `~/.config/nixpkgs/{config.nix,overlays}`. This matters because the child is still handed `HOME`. `NIXPKGS_ALLOW_UNFREE` and `NIX_PATH` are already scrubbed by the child-environment law. No `<nixpkgs>` lookup path appears.
- **`system`** is left to nixpkgs' default. That default is the evaluating Nix's own `currentSystem`, which the result already records verbatim as `system`. Multi-system is a non-goal.
- **Packages are sorted** in the rendering, so equal definitions render equal bytes.
- **The nixpkgs source URL is a fixed constant** (Q4). A fork or mirror needs the escape hatch.

**How the pin is obtained (trust on first use, recorded in history).**

1. Before rendering, the provider asks the history whether a pin for this nixpkgs revision has already been recorded. The pin is a provenance fact (`nixpkgs-sha256`) on earlier successful Nix results whose `nixpkgs-rev` fact equals this revision, under *any* definition. The pin is a fact about the revision, not about one package list. The lookup is a derived projection over the registry, surveyed once per invocation through the existing `survey_provider_operations`. A pin obtained during the invocation is added to it in memory. Nothing mutable is kept on disk.
2. **No pin recorded.** After the `RuntimeResolution` is durable (prefetching downloads, so it is provider activity under §3.1 ordering law 1), the provider runs `nix-prefetch-url --unpack --name source --type sha256 <url>`. This is the same installation's own tool, taken from the directory `nix` was located in, exactly as `nix-store` is. The single base-32 line it prints is validated as 52 characters of Nix's base-32 alphabet and nothing else is read. `--name source` makes the prefetched path the one `fetchTarball` resolves to, so the tarball is not downloaded twice (measured in 0.3). The result records `nixpkgs-sha256-origin = fetched`.
3. **Exactly one pin recorded.** It is used, nothing is prefetched, and the result records `nixpkgs-sha256-origin = recorded`. When GitHub serves different content for that revision, Nix's own fixed-output check fails the build (`nix_installable_unrealized`). That is the truthful outcome, and nothing is silently re-pinned.
4. **Two or more distinct pins recorded for one revision.** This is preserved divergence. It only arises when two histories each pinned the revision independently and were merged. The provider refuses with `nix_source_pin_divergent`, naming the revision and the count, and never chooses by recency. No reconciliation verb is added (Q3 and `DEFERRED.md`).

**What this means for reuse and for another machine.**

- *Reuse on one machine.* An unchanged definition renders identical bytes. Nix finds the output already in the store, so a re-resolution is a cheap local `nix build`. Executor-local reuse (`HeldRuntimes`) and exact reuse are unchanged, because both key on the definition identity and the strong output path respectively.
- *Another machine with merged history.* The pin arrives with the history, so the other machine renders the same bytes, Nix verifies the downloaded nixpkgs against the pin, and the output path is the same. The realization is reproduced from history alone, which is the law.
- *Another machine with no shared history.* It pins on first use independently. If the two histories later merge and agree, nothing happens. If they disagree, step 4 surfaces it. A pin that is not shared is only as strong as GitHub serving one tree for one commit. An optional authored pin key would close that gap later as an additive change (Q2).

**Law check.** The pin is recorded before anything depends on it. The preserved expression (§2.4) carries it verbatim, so even a future change to the rendering template cannot alter what a historical result evaluated.

### 2.4 The preserved provider input (slices A and B)

`RealizationFacts` gains one optional, provider-neutral member, `provider_input: ContentDigest`. It names the CAS object holding exactly what the provider evaluated. The Nix provider is constructed with the project's content store, the same way it is already constructed with the project root. Inside `realize`, it:

1. renders the bytes (package set) or walks the flake directory (local flake, slice B), and preserves them to the CAS;
2. materializes the preserved object through `materialization_cache` under `.giwri/runtime/nix-inputs/<digest>` (`.nix` for a file, a directory for a tree);
3. points Nix at that materialization, so the bytes Nix evaluates are, by construction, the bytes preserved.

Preserve completes before the result is recorded, which satisfies Preserve-before-Record. `local_cas_reclamation::record_references` learns the member, so CAS reclamation retains it for as long as its result is retained. The member is absent for OCI and bootstrap realizations, and their record bodies stay byte-identical. Step 0.7 checks whether the realization decoder admits an optional member without a record-schema move. If it does not, the step applies `persistence-schema-freeze-requirements.md` and records the bump here.

The generic architecture scan must still pass. The member is named for what it is to *any* provider ("the exact input the provider was handed"), and nothing generic learns a Nix word.

### 2.5 Command surface (slice A, extended in slice B)

The frozen four-command surface (§4.1) becomes the following. GIWRI still supplies every option, and an authored string still reaches no option position:

| Purpose | Invocation |
| --- | --- |
| realize a package set | `nix --extra-experimental-features nix-command build --out-link <held root> --print-out-paths --option sandbox true --file <materialized input>.nix` |
| realize an installable | `nix --extra-experimental-features 'nix-command flakes' build --out-link <held root> --print-out-paths --no-write-lock-file --option sandbox true -- <installable>` (slice B: the local form is `path:<materialized snapshot>#<attr>` and adds `--no-update-lock-file`, see Q9) |
| pin nixpkgs (only when no pin is recorded) | `nix-prefetch-url --unpack --name source --type sha256 <fixed URL for rev>` |
| closure | `nix-store --query --requisites <output>` (unchanged) |
| provenance | `nix --extra-experimental-features nix-command config show system`, `nix --version` (unchanged otherwise) |
| (slice B, project store) | every invocation above additionally carries `--store <project store root>` |

- **`--file` and `--expr` used to be refused "by absence".** `--expr` stays absent. `--file` now appears, but only with a path GIWRI materialized from a preserved CAS object under `.giwri/`. The law is restated as: *no authored text reaches an option position, and every evaluated file is one GIWRI wrote and preserved*. `--impure`, `--update-input`, `--refresh` and substituter overrides remain unspellable.
- **`--extra-experimental-features` is stated by GIWRI** (Q5). Today flake enablement arrives through the account's `nix.conf` (`hermetic_store_tooling.rs`, "And never the ambient environment"), which is GIWRI being beholden to a host setting. The package-set form needs only `nix-command`. That answers decision 3's "don't require flakes" for the primary form. Every invocation using the new `nix` CLI still requires `nix-command`, and GIWRI now supplies it.
- **Working directory.** Every invocation keeps running from the project root, so the 2026-12-03 rule's mechanism stays. For the package-set and snapshot forms it no longer matters, because every path handed to Nix is engine-private.
- **No git semantics on any GIWRI-owned path.** `--file` evaluates a plain file, and `path:` explicitly selects Nix's non-git fetcher. Nix never sees the project's `.git`. The end-to-end probe asserts it (no dirty-tree warning, no repository copy in the store).

### 2.6 Refusals an operator can rerun (slice A)

Today a refusal detail renders the full argument vector, including `--out-link <absolute engine path>/<uuid>`. That exceeds the 256-character `PROVIDER_TEXT_LIMIT`, and `stated_text` cuts it mid-command. The replacement keeps the credential law exactly as it is in `hermetic_store_resolution.rs` ("a refusal detail is GIWRI's own words"; Nix's standard error is never read) and changes the shape:

- A Nix refusal states **atoms**, each bounded *by construction* for worst-case input:
  - `status`: `exited <n>` or the interruption wording;
  - `invocation`: the options GIWRI passed, with the held root rendered as `--no-link` (an operator rerun must not create a root in engine storage) and no paths beyond fixed ones;
  - `installable`: what Nix was asked to evaluate, project-relative. That is `.giwri/runtime/nix-inputs/<digest>.nix`, `path:.giwri/runtime/nix-inputs/<digest>`, or the authored remote string, which the grammar already bounds at 256;
  - `attribute`, for the local-flake form only.
- **The operator-facing command is composed, not stored.** The CLI renders `cd <project root> && nix <invocation> … <installable>[#<attribute>]` from those facts at display time, with the absolute project path it already knows. The durable record stays bounded and host-path-free. The operator gets an exact, runnable command.
- `nix_tooling_unavailable` names every probed path. Those paths move into one fact per probe, so the same bound holds.
- A test drives every Nix refusal code with worst-case inputs: a 256-character installable, a long project root, and the longest digest paths. It asserts that no fact reaches `stated_text`'s truncation, and it asserts the absence of the held-root path and of anything the tool printed.

### 2.7 Local flake snapshot (slice B)

`source.nix = "<installable>"` is classified by one GIWRI rule, and nothing else of the installable grammar is parsed:

- **Local**: begins with `./`, or is `.`/`.#…`. The path part (before the first `#`) is project-relative. It may not contain a `..` component, must name a directory inside the project root that holds `flake.nix`, and must be covered by the effective `[capture].include` grant (Q8; the same rule `[ritual.<alias>].path` already follows). A Capture-grant miss is reported at `giwri check` and at admission.
- **Refused local spellings** (Q10): an absolute path, `path:…`, `git+file:…`, `file:…`, and `..`-escaping paths. Each is a located error naming the `./` form and the package-set form. An absolute path is one host's filesystem. `git+file:` is exactly the git semantics decision 2 removes.
- **Remote**: everything else (`github:`, `https:` tarballs, registry aliases such as `nixpkgs#hello`) is passed through unchanged. A remote reference reproduces only as well as the reference pins itself, and §4.1 already says so. Recording Nix's locked URL for a floating remote reference is a possible follow-up (Q15), not this plan.

At resolution, under the durable `RuntimeResolution`, the provider walks the flake directory with the Capture walk's `preserve_subtree`. That is the one canonical tree-identity path; there is no second hashing or encoding (CLAUDE.md, shared invariants). It then materializes the tree (§2.4) and evaluates `path:<materialization>#<attr>`. An untracked `flake.nix` is therefore visible, nothing outside the flake directory is copied, and a dirty tree is not a concept. `HeldRuntimes` reuse within one executor keeps using the first snapshot for the rest of that continuation. A later invocation snapshots again, and an edit is a new provider input recorded on a new result (Q7).

`--no-update-lock-file` (Q9) makes Nix itself refuse a flake whose lock file is missing or incomplete. GIWRI still parses no lock file. The refusal is Nix's own judgment, so a local flake's inputs are pinned whenever it realizes, and that is what lets the snapshot reproduce.

**Breaking.** The meaning of an accepted relative installable changes. Untracked files become visible, a flake that reached `../` through the git tree stops working, and some spellings that were accepted are now refused. Under #178 that is the pre-1.0 minor: the Ritual domain moves `0.4.0 → 0.5.0` and `giwri_schema` moves to the next minor (`0.7.0`, or whatever is next when slice B lands). There is no migration and no versioned parser. **Lineage:** revisions authored under `0.6.0` stay linked to their successors. Their historical results keep the provenance they recorded, which is lower-fidelity provenance (no provider input), never a lineage break.

### 2.8 Store location (slice B)

```toml
# giwri.toml
[nix]
store = "project"   # "system" (default) | "project"
```

- **`"project"`** keeps a Nix chroot store at `.giwri/runtime/nix-store/`. The logical store directory stays `/nix/store`. Physical paths live under `.giwri/runtime/nix-store/nix/store/`. Every invocation carries `--store <that root>`.
- **Out of every identity.** The store location is not part of Runtime-definition identity, because it is not in the Ritual. It is not part of realization identity, because the logical output path is the same under either store: same derivation, same logical store directory. It is not part of the exact-reuse key. A provenance fact `realization-store = system|project` records it. **Law check:** the same definition reproduces the same outputs whichever store builds them, which is the property that lets the location stay out of identity. The end-to-end probe measures it.
- **Projection.** `UserspaceProjection` already takes a source and a target, and the OCI provider uses distinct ones. A chroot-store member is projected *from* its physical path *to* its logical path. Links are reproduced with their logical targets, and `available()` checks the physical path. `NixRealization::projected`'s current "source and target are the same path" becomes "the target is the logical store path; the source is where this store keeps it". The `PATH` contribution remains `<logical output>/bin`.
- **Unsandboxed** (Q12). An unconfined payload cannot see a chroot store's members at `/nix/store/…`, because there is no projection. So a project-store realization run with `--unsandboxed` is refused before launch with `nix_store_unprojected`, rather than handed a `PATH` that names nothing. This is the first coupling of the `source × confinement` matrix, and it comes from project policy, not from the Runtime.
- **Build isolation.** A chroot store has no daemon, so the forced `--option sandbox true` settles it. The `/etc/nix` attestation still runs; it is harmless and fail-closed.
- **Garbage collection** remains Nix's job. Releasing a held root works as today, through `giwri reclaim runtime-cache`. Collecting the project store is `nix store gc --store …`, run by the operator, and is named in the docs only (Q14).
- **Schema.** `[nix]` is an optional additive table on the project domain, so there is no version change.

### 2.9 Composition with the dogfood-prerequisites plan

That plan sets `SSL_CERT_FILE`/`NIX_SSL_CERT_FILE` by default when the realized output carries `etc/ssl/certs/ca-bundle.crt`. A package set listing `cacert` produces exactly that file through `buildEnv` (its `pathsToLink` default is `/`), so the default fires through that plan's single rule. This plan adds **no** package-list-specific branch: inferring from the list would be a second rule that could disagree with the first. Two composition obligations land here:

1. In slice B, the CA-bundle presence check must ask the *physical* path when the store is project-local. The variable's value stays the logical path. Slice B's tests cover it if that plan has landed first; if this plan lands first, that plan's tests inherit the rule.
2. The end-to-end probe includes `cacert` in its package list, and asserts that a network-granted Waking validates TLS with no authored `env`.

Neither plan blocks the other.

### 2.10 Scale

The pin lookup surveys recorded provider operations once per invocation. That is O(recorded results), and the same survey reclamation already runs. It fits within present-scale choices in `FUTURE_SCALING_CONCERNS.md`. No new trigger is introduced, and no store-layout concern is touched.

---

## 3. Documents this plan must amend

- `docs/runtime-environment-and-secret-semantics.md`
  - §3 and §3.1: add the first law (§0). Restate "locked Nix inputs" as one of three forms of exactness, and add the package-set form to the re-resolution bullets.
  - §4.1: the frozen command surface (§2.5); "refused by absence" restated; GIWRI states `--extra-experimental-features`; "renders the exact command GIWRI ran" replaced by §2.6; preserved provider input; nixpkgs pin acquisition, recording and divergence; local-flake snapshot and lock enforcement; store location; logical versus physical store path; the unsandboxed refusal.
  - §9: provider input is a fourth identity-adjacent fact, distinct from definition identity and realization identity.
  - §14: the frozen list gains the law and the forms.
- `docs/authored-surface-schema.md` — §Runtimes `source.nix` table form and its validation. Slice B: the 2026-12-03 relative-installable paragraph (the meaning of a local installable, the refused spellings, "identity stays the authored string, whose meaning is now stable" corrected), a new schema-row note, `giwri.toml` `[nix] store`, and the four-combination paragraph (the unsandboxed and project-store coupling).
- `docs/execution-identity-and-environment.md` — the Runtime-definition paragraph (around line 73) and the Milestone 2.3 paragraph (around line 83): provider input versus definition versus realization.
- `docs/retention-residency-and-archive-semantics.md` §7.3 — provider inputs are retained evidence, not cache. Materializations under `nix-inputs/` and a project store are cache. "Reconstructible from its authored source" becomes "from its recorded provider input, where one exists". The `reconstruction` column gains the package-set case.
- `docs/payload-release-and-cremation-semantics.md` §7.1 — a provider input is neither payload nor cache residency, and cache release never touches it.
- `docs/execution-sandbox-isolation.md` — the package-store projection paragraph: a member's source may differ from its logical target (chroot store).
- `docs/technical-spec.md` (around line 648) and `docs/roadmap.md` (M2.3 entries) — one line each naming the package-set form.
- `docs/persistence-schema-freeze-requirements.md` — only if 0.7 finds the realization-facts decoder closed.
- `agent-plans/2026-09-01-m2.3-n0-nix-tooling-spike.md` — a dated note that the "V1 source restriction" (one locked flake installable) and the four-command surface are superseded by this plan. The N0 record is otherwise left as written.
- `DEFERRED.md` — divergent-pin reconciliation; recording a locked URL for floating remote references (if Q15 defers); a host-local override of `[nix] store` (if Q11 defers it).

## 4. Existing text that conflicts with the owner decisions

1. **§4.1 "The command surface is frozen"** (four invocations; `--file`/`--expr` refused by absence) conflicts with decision 3, because a GIWRI-generated expression needs `--file`, and recording a pin needs `nix-prefetch-url`.
2. **`authored-surface-schema.md`'s [Settled 2026-12-03] relative-installable rule** says "Runtime-definition identity stays the authored string, whose meaning is now stable". That is false under git semantics: the meaning depends on the index, untracked files and dirt. This conflicts with decisions 2 and 4.
3. **§4.1 and `hermetic_store_resolution.rs`: "`nix_installable_unrealized` renders the exact command GIWRI ran"** and "what an operator does … is run the rendered command, which is exact". In practice the rendering includes the engine out-link and is truncated at 256 characters (decision 6).
4. **N0's V1 source restriction**, "one locked, pure flake installable", conflicts with decision 3's non-flake primary form.
5. **`hermetic_store_tooling.rs`: flake enablement "arrives through the account's configuration, not through an option GIWRI passes"** leaves GIWRI dependent on a host Nix setting. That cuts against decision 2. Q5 resolves it.
6. **`authored-surface-schema.md`: the `source × confinement` matrix "admits, refuses nothing among, and does not couple any of the four combinations"**. A project-local store (decision 5) cannot serve an unsandboxed payload (Q12).
7. **`NixRealization::projected` and §4.1: projection "source and target are the same path, which is the point"**. Decision 5's chroot store needs a physical source distinct from the logical target.
8. **`retention-residency-and-archive-semantics.md` §7.3: a provider cache is "reconstructible from its authored source"**. Under decision 1, an authored local-flake string is not an exact source. Reconstruction must come from the recorded provider input.

## 5. Owner questions (each with a recommendation)

- **Q1 — Spelling.** Use `source.nix = { nixpkgs, packages, allow_unfree }` (the table under the existing provider tag), or the flat `source = { nixpkgs = …, packages = … }`? *Recommend the nested form.* A tag keeps naming a provider, and the closed one-tag rule stays as it is.
- **Q2 — Authored pin.** Should an optional `nixpkgs_sha256` key be added now, for portability without shared history? *Recommend no* (YAGNI). History-recorded trust on first use meets decision 3, and the key is a later additive change.
- **Q3 — Divergent pins.** Refuse with `nix_source_pin_divergent` and defer a reconciliation verb? *Recommend yes.* The case needs two independent histories plus GitHub serving different trees for one commit.
- **Q4 — Fixed nixpkgs URL.** Use `github.com/NixOS/nixpkgs/archive/<rev>.tar.gz` with no mirror setting? *Recommend yes.* A fork is the escape hatch.
- **Q5 — GIWRI states `--extra-experimental-features`.** *Recommend yes* (decision 2). It removes the last host-config dependency for enabling features and supersedes the documented trust in the account's `nix.conf` *for feature enablement only*.
- **Q6 — Local-flake identity.** Keep Runtime-*definition* identity as the authored string and record the snapshot digest as the result's provider input (this plan), rather than putting the snapshot in definition identity (the owner's tentative "snapshot digest plus attribute")? *Recommend this plan's split.* Definition identity must stay a function of the Ritual text (§2.1). The provider input carries the snapshot, and the output path already keys reuse.
- **Q7 — Snapshot timing.** Snapshot at each executor's first resolution (this plan), or once at GraphInstance admission? *Recommend per resolution.* It mirrors a mutable OCI tag, every result records what it evaluated, and admission would have to learn about Runtime sources.
- **Q8 — Capture grant.** Must the flake directory lie within `[capture].include`? *Recommend yes.* Preserving it into history is a persistent filesystem crossing, and Capture owns those.
- **Q9 — Lock enforcement.** Use `--no-update-lock-file` for local snapshots, so Nix refuses an unlocked flake? *Recommend yes,* inside slice B's breaking row. Without it a snapshot does not pin its inputs, which fails decision 1.
- **Q10 — Refused local spellings.** Refuse absolute paths, `path:`, `git+file:`, `file:` and `..` escapes? *Recommend yes.*
- **Q11 — Where `store` lives.** In `giwri.toml` (`[nix] store`), committed and shared? Or host-local, since one collaborator's lack of system Nix is not the project's policy? *Recommend `giwri.toml`* (decision 5's lean), with a host-local override deferred until someone needs it.
- **Q12 — Unsandboxed with a project store.** Refuse with `nix_store_unprojected`? *Recommend yes.* The alternative is a `PATH` that names nothing.
- **Q13 — Bounds.** At most 256 packages, and at most 128 characters per attribute path? *Recommend these.* Both are generous for real environments and keep the expression and records small.
- **Q14 — GC of the project store.** GIWRI never runs Nix GC, and the docs name `nix store gc --store …`. *Recommend yes* (non-goal).
- **Q15 — Floating remote references.** Record Nix's locked URL (`nix flake metadata --json`) on the result in a follow-up, or leave remote reproducibility to the author? *Recommend a follow-up* with a `DEFERRED.md` entry. It needs a JSON schema GIWRI would have to track.

## 6. Non-goals

- Shipping, downloading, installing or updating Nix; a `nix` binary stays a host prerequisite, located as today (`GIWRI_NIX`, then the installed profiles).
- Any OCI provider change.
- Multi-system or cross builds, and remote builders.
- Overlays, custom derivations, `override`/`overrideAttrs`, or non-nixpkgs packages in the package-set form (the escape hatch serves these).
- Running Nix garbage collection; a GIWRI-side Nix store manager.
- Parsing Nix lock files, flake metadata, or Nix's standard error.
- Admitting `git+https:`/`git+ssh:` inputs (still outside the contract; no `PATH` is passed).
- A reconciliation verb for divergent pins.
- A GUI, or new `why`/inspection CLI surfaces beyond rendering the rerun command.
- Anything owned by `agent-plans/2026-12-04-dogfood-prerequisites.md`.

---

## 7. Implementation checklist

The plan lands as **two slices, strictly in order**. Each is red-green on its own and ends in its own validation gate. **Slice A** (package-set source, preserved provider input, rerunnable refusals, GIWRI-stated feature flags) is additive and needs no schema bump. **Slice B** (local-flake snapshot, refused local spellings, lock enforcement, project-local store) carries the breaking Ritual-domain row and an additive project-domain table. Slice B depends on slice A's `provider_input` member and refusal atoms. Owner answers to Q1–Q5 and Q13 gate slice A. Q6–Q12 and Q14–Q15 gate slice B.

### Step 0 — Pre-implementation measurements (Nix host; no code)

- [ ] 0.1 On `main`, reproduce the four dogfood failures as baseline in a fresh `git init` checkout: an untracked `./runtime` flake refused with `nix_installable_unrealized`; a committed flake causing the whole repository's tracked files to be copied to the store; the dirty-tree warning; and the refusal detail truncated at 256 characters. Record the exact output.
- [ ] 0.2 Under `env -i HOME=$HOME`, `nix --extra-experimental-features nix-command build --file <hand-written §2.3 expression>` realizes a `buildEnv` with `bin/` against an account `nix.conf` that enables no features. Confirm that two packages shipping one file path fail with a collision (the set semantics of §2.2), and that explicit `config`/`overlays` ignore a planted `~/.config/nixpkgs/config.nix`.
- [ ] 0.3 `nix-prefetch-url --unpack --name source --type sha256 <url>` prints one 52-character base-32 line equal to the `sha256` that `fetchTarball` then accepts, and the following build does not download the tarball again.
- [ ] 0.4 Neither `--file` nor `path:` on a path inside a git checkout consults git: no dirty-tree warning, untracked files visible to `path:`, and only the named directory copied to the store.
- [ ] 0.5 (slice B) `--no-update-lock-file` refuses a flake with no `flake.lock` and accepts a locked one, with no lock file written.
- [ ] 0.6 (slice B) `nix build --store <root>` (chroot store, unprivileged, `--option sandbox true`) substitutes and builds. `--out-link` registers a root under `<root>/nix/var/nix/gcroots/auto`. `nix-store --store <root> --query --requisites` prints *logical* `/nix/store` paths. `nix-prefetch-url --store <root>` works. The same definition yields the same output path in the system store and in the chroot store.
- [ ] 0.7 Read `RealizationFacts::decode` and `BodyReader`. Decide whether an optional `provider_input` member needs a record-schema move, and record the answer in §2.4.

### Slice A

#### Step 1 — Tests first (red)

Grammar and identity (`giwri-grammar`, `giwri-ritual`):
- [ ] 1.1 The table form parses (`nixpkgs`, `packages`, `allow_unfree`), and the inline and standalone-table spellings normalize to one record. A pinned normalized-record fixture is added for the table form.
- [ ] 1.2 Each of the following is a located refusal at its key: a revision that is not 40 lowercase hex (a branch name, a 12-character SHA, uppercase); an empty `packages`; a duplicate entry; a component with `"`, `$`, `\`, a space, a leading digit, or an empty component (`a..b`); the count or length bounds exceeded; a non-boolean `allow_unfree`; an unknown key.
- [ ] 1.3 Invariants: package order is not identity; `allow_unfree = false` and omitting it give one identity; every existing string-form and no-source normalized-record fixture is byte-identical; `giwri_schema` stays `0.6.0`.

Expression rendering (engine, pure):
- [ ] 1.4 The rendering is a pinned byte fixture for a fixed definition and pin. It is sorted, every component is a string literal, and `config`/`overlays` are explicit. Equal definitions render equal bytes. A property test over admitted components finds no `"`, `\` or `${` reaching code position.

Pin lifecycle (scripted `NixTooling`):
- [ ] 1.5 With no recorded pin, prefetch runs only after the authority exists, its argv is the frozen one, and the result records `nixpkgs-rev`, `nixpkgs-sha256`, and `nixpkgs-sha256-origin = fetched`.
- [ ] 1.6 With one recorded pin (under a *different* definition with the same revision), nothing is prefetched and the result records `nixpkgs-sha256-origin = recorded`. A second resolution in one invocation reuses the in-memory pin.
- [ ] 1.7 Two distinct recorded pins give `nix_source_pin_divergent`, and no build is invoked. A prefetch failure gives `nix_source_unfetchable`. A malformed prefetch answer (two lines, wrong length or alphabet) is refused rather than parsed.

Command surface and provider input:
- [ ] 1.8 The package-set realization argv is the frozen one, with `--extra-experimental-features nix-command`, `--file <.giwri/runtime/nix-inputs/<digest>.nix>`, and no `--`, `--impure` or `--expr`. The installable form gains only the feature flag. The provenance invocations gain the flag.
- [ ] 1.9 A successful package-set result carries `provider_input`. The CAS holds exactly the bytes at the materialized path Nix was given. A tampered materialization is replaced from the CAS before evaluation. `record_references` counts the member, so a CAS reclamation plan does not offer it. OCI and bootstrap result bodies are byte-identical to their pinned fixtures.

Refusals:
- [ ] 1.10 Every Nix refusal code, driven with worst-case inputs, states only atoms within `PROVIDER_TEXT_LIMIT` with no truncation. None contains the held-root path. The CLI renders a rerun command from the atoms, and a test executes that rendering against a scripted `nix` from the project root to show it is the GIWRI invocation minus the held root.
- [ ] 1.11 The credential conformance (`hermetic_store_least_authority_conformance.rs`) extends to the prefetch tool: a child echoing a credential-bearing URL on standard error while failing leaves no trace of it in any record.

Reuse and identity (invariants that must not regress):
- [ ] 1.12 Two Runtimes with one package set in different orders share a definition identity and `HeldRuntimes` reuse. The package-set realization identity is the strong output path. `REUSE_KEY_LAYOUT` stays `5`. The architecture scan still finds no Nix vocabulary in generic code.

Real-Nix conformance (`hermetic_store_conformance`, Nix host):
- [ ] 1.13 In a git checkout with no flake, a package-set Runtime realizes, the closure contains no copy of the repository, a second realization in a fresh process records `origin = recorded` with an identical output path, and a sandboxed Waking runs `bash`/`coreutils` from the closure.

#### Step 2 — Grammar, normalization, identity (green for 1.1–1.3)

- [ ] 2.1 Make `NixRuntimeSource` a two-armed type (installable | package set) in `giwri-grammar/src/runtime_source.rs`, with the validation of §2.2 and located errors.
- [ ] 2.2 `runtime_source_record` in `document_normalization.rs`: the package set as a sorted list, `allow_unfree` present only when `true`. The string arm is untouched.
- [ ] 2.3 `runtime_definition_identity` needs no new field. The exhaustive destructure stays as it is, and a comment records why the package set already arrives through `source`.

#### Step 3 — Provider: rendering, pin, provider input, command surface (green for 1.4–1.9, 1.12, 1.13)

- [ ] 3.1 Rendering module (Nix-exempt region beside `hermetic_store_resolution.rs`, added to the architecture scan's allowlist), with the layout-1 template.
- [ ] 3.2 `NixTool::NixPrefetchUrl`, taken from the located installation's directory. Frozen prefetch argv and the base-32 line validation.
- [ ] 3.3 Recorded-pin projection over `survey_provider_operations`, supplied to the Nix provider at construction, with in-invocation insert and divergence refusal.
- [ ] 3.4 `RealizationFacts.provider_input` (provider-neutral), encode and decode, `record_references`. The Nix provider gets the content store, preserves, then materializes through `materialization_cache` under `.giwri/runtime/nix-inputs/`.
- [ ] 3.5 `--extra-experimental-features` on every `nix` invocation, the `--file` realization, and the new refusal codes registered in the CLI error-code table.

#### Step 4 — Refusals and docs (green for 1.10–1.11)

- [ ] 4.1 Split Nix refusal details into the atoms of §2.6 (including per-probe facts for `nix_tooling_unavailable`), and add the CLI rerun rendering.
- [ ] 4.2 Amend the slice-A parts of every document listed in §3, the N0 supersession note, and the `DEFERRED.md` entries for Q3 (and Q15 if deferred).

#### Step 5 — Slice A validation

- [ ] 5.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (architecture checks, fmt, pedantic Clippy with `-D warnings`, the full workspace tests, and `scripts/coverage.sh`'s gate), run setsid-detached; then `scripts/dylint.sh` and `scripts/portable-check.sh`. Fix every failure.
- [ ] 5.2 End-to-end probe on the Nix host. Start from a fresh `git init` checkout with a committed `giwri.toml` and Ritual and no flake anywhere, with the Runtime `source.nix = { nixpkgs = <pinned rev>, packages = ["bashInteractive", "coreutils", "cacert", "curl"] }` and `network`. `giwri awaken` succeeds sandboxed with no `nix.conf` feature enablement. The result records the pin with `origin = fetched`, and a second run records `recorded` with an identical output path. Nix prints no dirty-tree warning. The repository is absent from the closure. A deliberately misspelled package yields a `nix_installable_unrealized` whose rendered rerun command, pasted from the project root, reproduces the failure. If the dogfood-prerequisites plan has landed, `curl https://…` validates TLS with no authored `env`.
- [ ] 5.3 Record the revision in this plan, then run `cargo clean` (worktree hygiene).

### Slice B

#### Step 6 — Tests first (red)

Grammar and schema:
- [ ] 6.1 Classification: `./runtime#x`, `.#x` and `./a/b#x` are local; `../x#a`, `./a/../b#c`, `/abs#a`, `path:./x#a`, `git+file:.#a` and `file:./x#a` are located refusals naming the alternatives; `github:o/r/<rev>#a`, `nixpkgs#hello` and `https://…/x.tar.gz` pass through byte-for-byte.
- [ ] 6.2 The schema row: the build accepts exactly the new `giwri_schema`, and `0.6.0` is the ordinary `unsupported_schema_version` refusal. Ritual fixtures are re-pinned for the domain version only. Fault-overlay and project normalized records are byte-identical.
- [ ] 6.3 A local flake directory outside `[capture].include` is refused at `giwri check` and at admission (Q8).

Snapshot:
- [ ] 6.4 The flake directory is preserved through `preserve_subtree`, and `provider_input` is its tree digest. Nix is invoked with `path:<.giwri/runtime/nix-inputs/<digest>>#<attr>` and `--no-update-lock-file`. An identical tree reuses the materialization. An edited flake in a later invocation gives a new provider input on a new result under the same definition identity. A missing directory or `flake.nix` gives `nix_flake_absent`.
- [ ] 6.5 Real Nix: in a git checkout, an **untracked** local flake realizes; nothing outside its directory reaches the store; a flake without a lock file is refused by Nix (Q9).

Project store:
- [ ] 6.6 `giwri.toml` `[nix] store`: `"system"`/`"project"`/omitted parse; anything else is a located `UnknownValue`; the project normalized record is unchanged when omitted.
- [ ] 6.7 Every invocation, prefetch included, carries `--store <.giwri/runtime/nix-store>` when the setting is `"project"`, and none otherwise. A `realization-store` provenance fact is recorded. Definition identity, realization identity and the reuse key are equal across the two settings (invariant).
- [ ] 6.8 Projection: each member's source is physical and its target logical; links are reproduced with logical targets; `available()` reads the physical path; `PATH` names the logical `bin`. If the dogfood-prerequisites plan has landed, its CA-bundle presence check reads the physical path.
- [ ] 6.9 `--unsandboxed` with a project-store realization is refused before launch with `nix_store_unprojected` (Q12).
- [ ] 6.10 `giwri reclaim runtime-cache plan|apply` groups and releases chroot-store held roots whose link targets are logical paths.
- [ ] 6.11 Kernel conformance (Nix host): a sandboxed Waking runs from a chroot-store closure, and the same definition realized under both settings gives the same output path.

#### Step 7 — Local snapshot (green for 6.1–6.5)

- [ ] 7.1 Installable classification in `giwri-grammar` with located errors. Capture-grant coverage check beside the `[ritual.<alias>].path` check.
- [ ] 7.2 Ritual-domain version bump in the single schema-version source (`agent-plans/2026-12-03-schema-version-single-source.md`), with the mapping-table row.
- [ ] 7.3 The snapshot, preserve and materialize path in the Nix provider; `path:` evaluation; `--no-update-lock-file`.

#### Step 8 — Project store (green for 6.6–6.11)

- [ ] 8.1 Project-domain `[nix] store` parsing and normalization, passed to `select_provider`.
- [ ] 8.2 Split the provider's store into a logical directory (`/nix/store`) and a physical root. `accept`, `closure`, `held_store` and `available` read the physical root. `projected` maps physical to logical. `--store` on every invocation.
- [ ] 8.3 The unsandboxed refusal and its CLI error code.

#### Step 9 — Docs

- [ ] 9.1 Amend the slice-B parts of every document listed in §3: the schema-row note, the four-combination paragraph, the sandbox projection paragraph, and §7.3 retention for project stores. Add `DEFERRED.md` for Q11 if deferred.

#### Step 10 — Final validation

- [ ] 10.1 `GIWRI_REQUIRE_SANDBOX=1 scripts/check.sh` (setsid-detached), `scripts/dylint.sh`, `scripts/portable-check.sh`. Fix every failure.
- [ ] 10.2 End-to-end probe on the Nix host. Repeat 5.2 unchanged; it must still pass. Then, in the same git checkout, add an **untracked** `./runtime/flake.nix` (with lock) used as `source.nix = "./runtime#toolchain"`: it realizes, and editing it gives a new `provider_input` on the next invocation. Then set `[nix] store = "project"`: the package-set Runtime realizes into `.giwri/runtime/nix-store/`, a sandboxed Waking runs from it, its output path equals the system-store one, and `--unsandboxed` is refused with `nix_store_unprojected`.
- [ ] 10.3 Set **Status: Complete** only after every non-deferred item above is ticked. Record the revision, then run `cargo clean`.
