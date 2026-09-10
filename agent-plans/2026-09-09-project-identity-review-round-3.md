# Plan review round 3 — `agent-plans/2026-09-09-project-identity.md`

**Plan:** `agent-plans/2026-09-09-project-identity.md` ("a project has a durable identity, carried by the provenance envelope")
**Snapshot:** plan read at `af56b2f` on `plans/project-identity`, worktree `/home/sonic/Projects/Alex/giwri-projid`; the tree it must be true of is `c690984` (`main`), read in `/home/sonic/Projects/Alex/giwri-limits`
**Round:** 3 (rounds 1 and 2 immutable beside this file). Reviewed directly by the session that wrote the fold, at the owner's request, rather than by an independent agent.
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2
**Verdict:** `findings` — 6 new findings (1 blocking, 3 major, 2 minor), 0 new questions; one standing question is closed as a side effect (see P1). Round 2's fifteen dispositions: fourteen resolved, one partly (N3 — the item exists but misdescribes the work; P2).

The mechanism survives this round unchanged: required member on the one canonicalization, no schema constant moves, refusal by absence. What does not survive is the size of the deletion the fold accepted, and the size of the threading it budgeted — the first is much larger than the plan says, the second much smaller.

---

## New findings

### P1 — Deleting the importer reaches a CLI command, seven error variants, a store seam, two clone-triage markers and an open `DEFERRED.md` entry; the plan names one file and one docs section — **blocking**

`**Deletes:**` and item 2.5 name `crates/giwri-lore/src/legacy_import.rs` and the migration section of `docs/definition-revision-store.md`. `DEFERRED.md:91-97` already holds the removal entry for this importer, and its "What remains" line is the true inventory: "Delete `legacy_import.rs`, the `giwri ritual migrate` command, and the legacy branches of `LoreErrorKind` (`LegacyStoreAbsent`, `UnreadableLegacyStore`, `UnexpectedLegacyEntry`, `MalformedLegacyRecord`, `LegacyStorageKeyMismatch`, `MissingLegacyDefinition`, `LegacyDefinitionDigestMismatch`)". Measured on `c690984`:

- `giwri ritual migrate`: `crates/giwri-cli/src/ritual_command.rs:54-55` imports `ImportPlan, LegacyImport, import_legacy_layout`; `:577 migrate_payload`; `:968` the call; `:1724` its test; `crates/giwri-cli/src/cli.rs:519` the subcommand's help text. The plan's own Q1 narrowing lists the commands that resolve no project and does not mention that one command is being removed.
- `crates/giwri-lore/src/lore_error.rs`: 28 lines match `Legacy`.
- `crates/giwri-lore/src/lib.rs:42-55`: the crate doc explains the identity-derivation law in terms of the importer, and `pub use legacy_import::{LegacyImport, import_legacy_layout, legacy_layout_present}`.
- `crates/giwri-lore/src/lore_store.rs:418`: "This is the seam the one-way legacy importer admits through" — `LoreStore::admit`, a public method whose stated reason for existing is going. Outside `giwri-lore` itself, `grep -rn "\.admit(" crates/*/src` finds no caller of it but the importer (every other `.admit(` hit is a registry method), so it becomes dead public surface unless the plan keeps it deliberately; the plan must say which.
- `crates/giwri-history/src/record_body.rs:554` and `:635`: two `clone-accepted: owner-decision` markers whose open question is whether `giwri-lore`'s legacy decoder may share the live parser's cursor. **Deleting the importer answers that question** — the standing item "whether `giwri-lore` may depend on the `giwri-history` decoder" closes with it, and the two markers should be removed in the same change. The plan should claim this closure explicitly; it is the best argument the deletion has.
- `docs/definition-revision-store.md:40` and `:176` list `migrate` in the operation table, beyond the §"Migrating a pre-M2 project" section at `:266`. `CLAUDE.md:43` indexes the document as "one-way migration".
- `DEFERRED.md:91-97` itself must be closed, with this plan as the completing reference.

None of this is hard. All of it is unbudgeted, and a deletion that leaves the CLI command in place does not compile.

### P2 — Item 3.3 is mis-sized in the other direction: the history families have no authority-construction sites, and the threading is a parameter on three CLI constructors — **major**

Item 3.3 says "Thread the project to the history families' authority-construction sites … This is the largest single piece of work in the plan." Measured: the six history families construct no `AuthorityContext`. Every production context comes from two places in `giwri-cli` — `provenance.rs:27 authority_for`, wrapped by `invocation_authority` and `boundary_authority`, and `ritual_command.rs:693` — and is passed down. The consumers of `invocation_authority()` are `capture_command.rs:136`, `publish_command.rs:258-279,476`, `awaken_command.rs:472` and `provenance.rs:80,109`; each of those files already resolves the project (`read_anchored_project` / `ProjectConfig` appears 2, 2, 4 and 8 times respectively). So the work is: `authority_for` and its two wrappers and the `ritual_command` constructor take a `ProjectId`; nine call sites pass the one the `ProjectConfig` they already hold carries. That is mechanical. The warning not to re-open the `read_anchored_project` seam is right and survives; the size estimate does not.

What *is* the largest piece is the one item 3.4 names — 76 canonical-byte fixture sites across 24 files — plus a cost the plan does not count: `AuthorityContext::new` has 26 test-side call sites across 11 files (engine, history, definition, domain, lore), every one of which must mint or share a `ProjectId` once `new` takes one. The plan should carry that number.

### P3 — Q2's fallback version is wrong under the documented rule: a required key is a minor bump, not a patch — **major**

`crates/giwri-definition/src/grammar/documents.rs:19-21`: "a breaking change to the surface the minor while the major is 0, and a backward-compatible addition the patch". `[project] id` is required — decision 2 has projects edited in place because a manifest without it is refused, and decision 3 needs it present to construct the envelope. A previously valid `giwri.toml` stops being accepted, which is the definition of breaking. So if this plan goes first it takes `0.4.0`, not `0.3.2`, and the capture-allowlist plan's bump becomes `0.5.0`. If the two ride together, one `0.4.0` covers both, which strengthens the plan's own sequencing recommendation. Item 2.4 should state the number that follows from the rule rather than defer to Q2.

### P4 — Q4 is closed in the text and still open in the checklist and Risks — **major**

Q4 reads "answered, and closed by the importer's deletion". Item 1.2 still says "Answer Q4 by measurement … whether an added optional member disturbs any of them" (and the member is required, not optional). Risks opens with "**Q4 is the expensive one.** … Phase 1 settles it before phase 3 exists." Either the question is closed and both the item and the risk paragraph go, or it is open and the Q4 text is wrong. The measurement in the Q4 text is sound (the reuse key's `envelope` member is the execution envelope, `reuse_key.rs:206-247`), so the item and the risk are the residue.

### P5 — `giwri init` already writes the `[project]` table; item 2.3 should say what changes — **minor**

`crates/giwri-cli/src/init_command.rs:36-50` writes `giwri_schema = "{SCHEMA_VERSION}"` and `[project] name = "{name}"` from a template. Minting is one generated line in that template plus a test that two inits differ. The plan's phrasing ("`giwri init` mints one and writes it") reads as if the command needed a writer; it does not.

### P6 — The copy law's test witnesses only that a file copies — **minor**

Item 1.5 asserts that a byte-for-byte copy yields the same `ProjectId`. Since the identity is a line in `giwri.toml`, that is a property of `cp`, not of GIWRI; the test cannot fail without the parser failing. The law is worth stating; the assertion that carries weight is the second half of the item — that observations recorded from each copy attribute to one project — and the item should be reduced to that, so the test is not mistaken for evidence of a mechanism.

---

## What was verified and held

- Exactly five non-test `AuthorityContext::new` sites, as the plan says: `provenance.rs:27`, `ritual_command.rs:693`, `authority_envelope.rs:499` (decoder), `history_probe.rs:32` (`#[cfg(test)]` module, `giwri-lore/src/lib.rs:51-52`), `legacy_import.rs:545`. Every engine and history site is below its file's `#[cfg(test)]` line; `history_fixture` is `#[cfg(test)]` at `giwri-history/src/lib.rs:48-49`.
- `authority_envelope(` is called from `boundary_failure.rs`, `capture.rs`, `publish.rs` and `record_body.rs` only; the six history families reach it through `record_body`'s writer. Nine families holds.
- `grep -c AuthorityContext exec_records.rs` → 0.
- Absent optional members are not emitted (`authority_envelope.rs:275-286`); `required_text` and `optional_text` are distinct reader accessors (`:318-326`).
- `project.rs:1025-1026` uses `id = 1` as the unknown-key sample, incidental as claimed.
- `document.rs:409`: acceptance is equality with `SCHEMA_VERSION`.
- `read_anchored_project` exists at `crates/giwri-cli/src/project_resolution.rs:188`.

## Convergence assessment

Blocking 4 → 1, findings 15 → 6, second-order share 3 of 6 (P1, P4 and P2's sizing were created by the round-2 fold; P3, P5, P6 were present in every version). The mechanism has now been stable across one full round, which is the first time in this plan's history. Recommend no further independent round: P1 is an inventory the fold can take from `DEFERRED.md:97` directly, and the rest is bookkeeping. Ready to authorize once P1 and P3 are folded and Q2's sequencing is decided.
