# Plan review round 2 — `agent-plans/2026-09-09-project-identity.md`

**Plan:** `agent-plans/2026-09-09-project-identity.md` ("a project has a durable identity, carried by the provenance envelope")
**Snapshot:** plan read at `ef83086` on `plans/project-identity`, worktree `/home/sonic/Projects/Alex/giwri-projid`; the tree it must be true of is `c690984`. (`c690984` is *ahead* of `main`, not equal to it — `git merge-base --is-ancestor main c690984` succeeds and `git rev-parse main` → `c43adb8`. The plan branch's tree differs from `c690984` only in `agent-plans/`, so every measurement below was taken in this worktree and is a measurement of `c690984`'s crates.)
**Round:** 2 (round 1 record: `agent-plans/2026-09-09-project-identity-review-round-1.md`, immutable)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 15 new findings (4 blocking, 6 major, 5 minor), 2 questions. Of round 1's fifteen: 8 resolved, 4 dissolved, 3 partly resolved, 0 unresolved.

The mechanism change is the right one and round 1's attachment-point collapse is genuinely repaired. `AuthorityContext` is the envelope, it is written by exactly the nine families the plan names, the canonicalization really is single, and the citations round 1 corrected are now correct. The premise still survives.

What this round finds is that **the cut line the plan chose is not the line it describes**, in three separate directions. `CANONICAL_RECORD_SCHEMA` is not only the record-body layout version: it is also the version marker inside `normalized-definition`, `normalized-run-metadata`, `normalized-fault-overlay` and `elaborated-graph` — four *content identities* that have nothing to do with authority (N4). The bump does not refuse "every old body": the Waking family decodes at its own constant and sails through, while its sibling `WakingResult` is refused, so the cut is ragged *inside one atomicity group* — the precise thing the plan says it avoids (N5). And "there is no legitimate unattributed case going forward" is false in the tree today: `giwri-lore`'s legacy importer constructs a deliberately project-independent `AuthorityContext` so that two replicas importing one retired layout produce byte-identical bodies, and a required project member turns that convergence law into a same-identity/different-body integrity failure (N1).

Each of the three came from following a grep line into the code around it.

---

## Round 1 finding transitions

| finding | severity | verdict | evidence |
| --- | --- | --- | --- |
| F1 no `GraphInstance` record body to widen | blocking | **dissolved** | The attachment point is `AuthorityContext`. `grep -rn "RecordKind::GraphInstance" crates` still returns the same three declarative lines and no writer, but nothing in the plan acts on a GraphInstance body any more. `Does not implement` no longer names one. |
| F2 nothing reaches the GraphInstance by reference | blocking | **dissolved** | Same cause. The plan retains the true half in Q1 ("`InvocationCause::Workflow` names a graph instance but is never constructed in production"), which I re-verified: `grep -rn "InvocationCause::Workflow" crates` outside `authority_envelope.rs`/`principal.rs`/tests yields only the exhaustive match arm at `instance_recovery.rs:851`. |
| F3 the additive-widening precedent says the opposite | blocking | **resolved** | The evidence row now quotes `exec_records.rs:415` verbatim and *for* the bump rather than against it. I read `:413-419` in context: "Both are additive in *shape* and still a version bump, because the decoder claims them: a body written before them is refused rather than read as a Waking that happened to declare `never`". The plan's row is exact and the consequence is now accepted rather than denied. |
| F4 the six history families cannot be attributed | blocking | **resolved** | They are exactly the families the envelope reaches. `grep -rn 'writer\.authority("authority"' crates/giwri-history/src/*.rs` → `advance.rs:168`, `bloodline.rs:91`, `tether.rs:95`, `ritual_revision.rs:355`, `grimoire.rs:72`, `derivation.rs:91` — six, all present. |
| F5 `AuthorityContext` is the attachment point the plan never considered | major | **resolved** | It is now the plan's whole mechanism, and the freeze §3 reservation is quoted in "Why the envelope". |
| F6 "beside the Grimoire binding" is not a place | major | **resolved** | Decision 2 names `[project] id` explicitly. |
| F7 Q2 understates the `giwri.toml` change | major | **partly resolved** | Q2 now states the closed surface, equality acceptance, the pinned refusal, and the sibling plan's measured fixture cost, and recommends sequencing. But F7's recommendation was to *expand item 2.4 into the real item list*, and items 2.2/2.4 are still two single lines. The one thing that actually moves — the `project` domain version in `document.rs`'s `SCHEMA_TABLE`, `0.1.0` today — is named nowhere in the plan. Carried as N9. |
| F8 Q1 answerable from the snapshot; no path for already-initialized projects | major | **partly resolved** | The second half is closed by owner decision ("existing projects are edited in place; there is no migration command and none is wanted"), which is a legitimate `reject`. The first half was closed by substituting a generalization that is false in the tree — carried as N2 and N10. |
| F9 evidence row 2's "only rows" claim | minor | **dissolved** | The row is gone. |
| F10 evidence row 2 cites `:172` for text at `:147`/`:182` | minor | **resolved** | `:172` now appears only in checklist item 4.1 as a *section* reference, and `sed -n '172p' docs/history-identity-vocabulary.md` → `## Identity summary`. Correct usage. |
| F11 evidence row 9 cites `:111` for text at `:129` | minor | **resolved** | Both sites re-cited. `sed -n '129p'` → "The new Grimoire receives a new `GrimoireId`. … a separate authoritative provenance/correspondence fact records that Grimoire B … was forked or derived from Grimoire A / R12." Exact, in the evidence row and in decision 4. |
| F12 "the whole identity vocabulary" is narrower than `lib.rs:27-32` | minor | **partly resolved** | The overreaching framing is gone. The row still cites `lib.rs:27-32` for an "anywhere" claim — `sed -n '24,40p'` confirms `ContentRef` (`:24`), `ContentDigest` (`:25`) and `RecordId` (`:39`) are identities outside the range — and now leans the rest of the claim on "review round 1", which is a pointer to a review record rather than to the tree. Carried as N14. |
| F13 the `StdioFragment` analogy | minor | **dissolved** | The analogy is gone with decision 3's rewrite. |
| F14 Q3's `LogicalPath` precedent is not that split | minor | **resolved** | Q3 now says "`PrincipalId` and the identity vocabulary are in `giwri-domain::identity`, and `giwri-domain` parses its own identities rather than delegating", which is what the tree says: `crates/giwri-domain/src/identity.rs:94: define_id!(PrincipalId);`. |
| F15 "fourteen families" is the wrong count | minor | **resolved** | Replaced by "nine families", which I verified independently and which is right (see the verification table). |

**Net: 8 resolved, 4 dissolved, 3 partly resolved, 0 unresolved.** No finding is reopened. The three partials are carried as N2, N9, N10 and N14 rather than as reopenings, because in each case the defect round 1 described was closed and the residual is a different one.

---

## New findings

### N1 — The legacy importer builds a deliberately project-independent authority, and a required member breaks its replica-convergence law

**Severity:** blocking

**Defect.** The plan's whole case for *required* rather than optional is one sentence: "there is no legitimate unattributed case going forward … an observation with no project is not a state the system can reach, only a state old bytes are in." There is such a case, it is production code, it is reached by a command the plan's own `Consumes` list points at (`docs/definition-revision-store.md` — "one-way migration"), and it is unattributed **on purpose**.

`giwri-lore`'s legacy importer derives every record identity from the retired layout's UUIDs and builds a fixed `AuthorityContext` so that the *bodies* match too. The module states why: two replicas importing one retired past must produce byte-identical history, or the migration mints two histories for one past. A required `project: ProjectId` forces that constructor to name a project. Whatever it names, one of the plan's own laws breaks:

- name the importing project → two projects importing one retired layout produce **the same record identities with different bodies**, which is the same-identity/different-body integrity failure `giwri-history` and `giwri-lore` both enforce;
- name a fixed sentinel → the required member does not carry "every authority-bearing observation names the project it was made for", which is the guarantee the plan says an `Option` could never provide.

**Evidence.** The constructor and its stated reason:

```
crates/giwri-lore/src/legacy_import.rs:536 /// The deterministic authority context an imported observation carries.
crates/giwri-lore/src/legacy_import.rs:545 fn legacy_authority(observation: Uuid) -> AuthorityContext {
crates/giwri-lore/src/legacy_import.rs:546     AuthorityContext::new(
crates/giwri-lore/src/legacy_import.rs:547         ObservationTimestamp::new(observed_millis(observation), ClockQuality::Unknown),
```

The module doc, `:18-20`:

```
//! Copied authoritative facts must reconverge idempotently, which means two
//! replicas importing the same retired layout have to produce the *same*
//! history — same identities, same record bodies, byte for byte.
```

and `:35-36`: "The record *bodies* must match too, and a body carries an authority context."

The law is a test, and it imports into **two different store roots**:

```
crates/giwri-lore/src/legacy_import.rs:1197 /// The decentralized law: copied observations reconverge. Two replicas
crates/giwri-lore/src/legacy_import.rs:1201 fn two_replicas_importing_one_retired_layout_converge() {
crates/giwri-lore/src/legacy_import.rs:1208     let elsewhere = TempDir::new().unwrap();
crates/giwri-lore/src/legacy_import.rs:1209     let mut second = LoreStore::initialize(elsewhere.path()).unwrap();
crates/giwri-lore/src/legacy_import.rs:1213-1216 assert_eq!(one, two, "identical identities and identical record bodies, byte for byte");
```

`bodies()` at `:1220-1231` compares `revision.to_canonical_bytes()`, so the authority envelope is inside the compared bytes. And the refusal it would trip is a real one, in two places:

```
crates/giwri-history/src/history_error.rs:65  /// One record identity is already absorbed with a different body.
crates/giwri-history/src/history_validation.rs:319 /// different body is the integrity failure, because one identity naming two
crates/giwri-lore/src/lore_store.rs:1908 fn records_reconverge_by_identity_and_refuse_a_divergent_body() {
```

Note also that decision 4 makes this reachable *within one lineage*: a declared fork mints a new `ProjectId`, so a project forked before running `giwri ritual migrate` and its original would import the same retired layout to the same derived identities under two project ids.

**Recommendation:** `fix`, and the fix is a design decision, not a wording change. The options are (a) the member is `Option<ProjectId>` after all, with `None` meaning "this fact was not made *for* a project" rather than "old bytes" — which is a truthful distinction the legacy importer already needs and which the plan dismissed without knowing this case existed; (b) the project attribution lives outside the envelope for derived-identity records, i.e. the envelope is not in fact the one carrier; (c) the importer names a reserved constant identity and the plan states plainly that the required-member guarantee has one documented exception. (a) is the one I would recommend: the plan's argument against `Option` was that absence would describe only discarded data, and that argument does not survive this finding. Whichever is chosen, `legacy_import.rs` belongs in `Consumes` and an item belongs in phase 3.

---

### N2 — "Every command resolves a project before doing anything" is false, and the mechanism it cites does not apply to six of the nine families

**Severity:** major

**Defect.** The sentence carries the required-member decision: "Every command resolves a project before doing anything — `crates/giwri-cli/src/execute.rs` holds the anchor once and every stage receives it — so an observation with no project is not a state the system can reach." Both halves fail.

Three of the nine subcommands never resolve a project: `validate`, `inspect`, and the *static* form of `why` take a Ritual document path and treat `--project` as an optional `giwri.toml`. And the cited anchor mechanism is the *Capture* path only. The `ritual` family — which writes all six history families — goes through `resolve_project`, which resolves the anchor and then **throws it away**, returning a bare `PathBuf`.

**Evidence.** The dispatch, with the three that fall through to the document path:

```
crates/giwri-cli/src/execute.rs:169         Command::Validate { file } => (file, DocumentCommand::Validate),
crates/giwri-cli/src/execute.rs:170         Command::Inspect { file } => (file, DocumentCommand::Inspect),
crates/giwri-cli/src/execute.rs:182             WhyTarget::Static(question) => (file, DocumentCommand::Why(question)),
```

and the project is optional for them:

```
crates/giwri-cli/src/execute.rs:204     if let Some(project_path) = &cli.project {
```

The anchor claim, at the one place it is true:

```
crates/giwri-cli/src/execute.rs:321     // The project is resolved *and held* once, here, and the anchor is what
crates/giwri-cli/src/execute.rs:322     // every stage below receives.
crates/giwri-cli/src/execute.rs:324     match crate::project_resolution::resolve_anchored_project(cli.project.as_deref()) {
```

and the `ritual` family discarding it:

```
crates/giwri-cli/src/project_resolution.rs:39 pub fn resolve_project(explicit: Option<&Path>) -> Result<PathBuf, GiwriError> {
crates/giwri-cli/src/project_resolution.rs:40     resolve_anchored_project(explicit).map(|anchored| anchored.path().to_path_buf())
crates/giwri-cli/src/ritual_command.rs:777     let root = crate::project_resolution::resolve_project(project)?;
```

The substance the plan wants — that no *authority-bearing observation* is recorded without a project — is not established by this sentence and is falsified elsewhere by N1. The three read-only commands record nothing, so they do not break the design; they break the argument.

**Recommendation:** `fix`. State the narrow claim the tree supports — every command that records an authority-bearing observation resolves a project first — and note that it is a claim about three of the nine subcommands plus `awaken`, not about "every command". Then reconcile it against N1.

---

### N3 — The six history families have no project at their authority-construction site, and reaching one either re-opens a TOCTOU seam or is unbudgeted plumbing

**Severity:** blocking

**Defect.** Checklist item 3.1 says a required member means "no call site can forget". The problem is the opposite one: several call sites have nothing to give it, and getting one is not free.

`ritual_command::invocation_authority(note)` is the constructor for all six history families and takes only the operation note. To supply a `ProjectId` it must read and parse `giwri.toml`. It cannot do that safely today, because `resolve_project` has already discarded the `ProjectAnchor`, and reading the manifest by pathname is exactly the seam `read_anchored_project` exists to close. Separately, `resolve_anchored_project` only checks that the marker is *readable*; nothing on the `ritual` path parses it. So four of eight `ritual` subcommands gain a new refusal (malformed manifest) on a path that today needs only a marker.

**Evidence.** The constructor, with no project in scope:

```
crates/giwri-cli/src/ritual_command.rs:683 fn invocation_authority(note: Option<&str>) -> Result<AuthorityContext, GiwriError> {
```

called at `:827`, `:871`, `:912`, `:936` (`track`, `record`, `snapshot`, `import`), each of which then does `LoreStore::initialize(project_root)` / `::open(project_root)` with a bare path.

The marker is checked, never parsed:

```
crates/giwri-cli/src/project_resolution.rs:135     let anchored = ProjectAnchor::open(&root)
crates/giwri-cli/src/project_resolution.rs:137     if anchored.read(PROJECT_MANIFEST).is_err() {
```

and the rule the workaround would break:

```
crates/giwri-cli/src/project_resolution.rs:177 /// Reads and parses `giwri.toml` *through* the held root.
crates/giwri-cli/src/project_resolution.rs:179 /// The project's own statement of what may be observed has to come from the
crates/giwri-cli/src/project_resolution.rs:180 /// project that is about to be observed. Reading it by pathname would let the
crates/giwri-cli/src/project_resolution.rs:181 /// authority and the content come from two different directories
```

That last sentence is about this exact hazard, in these exact words: *the authority and the content coming from two different directories*.

The same question applies, less sharply, to the engine side: `boundary_authority` is reached through `awaken_command.rs:676-677` from a per-run struct holding `continuation` and `executor_instance`; a project id has to join that struct or be threaded to it. `publish_command.rs` calls `invocation_authority()` at five sites and does not parse the manifest today either.

**Evidence (construction sites).** `grep -rn "AuthorityContext::new" crates` → 30 sites; the non-test ones are `provenance.rs:27`, `ritual_command.rs:693`, `history_probe.rs:32`, `legacy_import.rs:545`, `authority_envelope.rs:499` (the decoder). Of those five, one is a decoder, one is a fixture, one (N1) must not have a project, and two need plumbing that no checklist item performs.

**Recommendation:** `fix`. Add an item that names the plumbing: `resolve_project` returning the anchor (or `ritual_command` moving to `resolve_anchored_project` + `read_anchored_project`), and the resulting new refusal on `ritual track/record/snapshot/import`. This is where the required-member decision's real cost is, and phase 3 currently prices it at four lines.

---

### N4 — `CANONICAL_RECORD_SCHEMA` is not only the record-body layout version; it is inside four content identities

**Severity:** blocking

**Defect.** "**So the breaking cut is one constant.** … the work is in the fixtures that pin canonical bytes rather than in hunting per-family numbers." The constant is not confined to record bodies. It is also the `schema` member of the *normalized document* records and of the *elaborated graph* record — four values that are content identities of authored material and have nothing to do with provenance. Bumping it changes every `DocumentIdentity` and every elaborated-graph digest in the system, and does so to announce a change to the authority envelope, which is not a change to document normalization at all.

**Evidence.** One shared marker:

```
crates/giwri-definition/src/document_normalization.rs:279 pub(crate) fn schema_marker() -> (String, CanonicalJson) {
crates/giwri-definition/src/document_normalization.rs:280     member("schema", CanonicalJson::integer(CANONICAL_RECORD_SCHEMA))
```

used by three normalized records and by the elaborated graph:

```
crates/giwri-definition/src/document_normalization.rs:175   (normalized_ritual_record)
crates/giwri-definition/src/document_normalization.rs:234   (normalized_fault_overlay_record)
crates/giwri-definition/src/document_normalization.rs:274   (normalized_run_metadata_record)
crates/giwri-definition/src/elaborated_graph.rs:112         (elaborated_graph_record)
```

each of which is digested as an identity:

```
crates/giwri-definition/src/document_identity.rs:156         DigestDomain::NormalizedDefinition,
crates/giwri-definition/src/document_identity.rs:157         &normalized_ritual_record(document),
crates/giwri-definition/src/elaborated_graph.rs:174 pub fn elaborated_graph_digest(graph: &ValidatedRitual) -> ContentDigest {
crates/giwri-definition/src/elaborated_graph.rs:176     DigestDomain::ElaboratedGraph,
```

and `normalized-definition` is the semantic content identity every `RitualRevision` carries:

```
crates/giwri-history/src/ritual_revision.rs:170     ritual: check("ritual", ritual, DigestDomain::NormalizedDefinition)?,
```

The module's own doc comment says the two are meant to move together — "the canonicalization version travels inside the digested bytes exactly as it does for normalized definition records" (`record_body.rs:29-30`) — but that is a statement that they *share* a version, not that an authority change is a normalization change. `docs/authored-surface-schema.md:102` makes the repository's discipline explicit for the neighbouring surface: each bump names exactly which domains moved and asserts the others are byte-identical. This bump moves a domain for no reason.

The fixture cost is also larger than "canonical bytes": `grep -rn '"schema":1' crates --include='*.rs' | wc -l` → **76**, across 24 files, and they are not all the same constant — `giwri-domain/src/tree.rs` and `giwri-store/src/tree_store.rs` are among them and neither names `CANONICAL_RECORD_SCHEMA`, so the sweep cannot be textual. `document_normalization.rs:789` pins `assert_eq!(CANONICAL_RECORD_SCHEMA, 1)` directly, and `document_identity.rs:374` pins a literal `normalized-definition:b3:5a967f…` digest that changes.

**Recommendation:** `fix`, and consider the cheaper alternative first. If the envelope needs its own version, the honest cut is a constant that means what changed — the nine envelope-bearing families' body layout — rather than one that also means "the authored document normalization changed". If `CANONICAL_RECORD_SCHEMA` stays the cut, the plan must say that it re-identifies every normalized document and every elaborated graph, price that, and record it in `docs/authored-surface-schema.md` as well as the freeze document.

---

### N5 — The cut is ragged, and it is ragged inside an atomicity group: the Waking survives it and `WakingResult` does not

**Severity:** major

**Defect.** "bumping a *workspace-wide* constant refuses every old body, including families whose content did not change. … that is not a cost — it is one coherent cut line across the store instead of a ragged edge where some families refuse and others do not." That is the opposite of what happens. The Waking — the one family the plan correctly identifies as having diverged — decodes against `WAKING_RECORD_SCHEMA`, so a `CANONICAL_RECORD_SCHEMA` bump leaves every pre-bump Waking body perfectly readable. Every other execution family is refused. The store is left holding runs whose Waking decodes and whose `WakingResult` does not.

**Evidence.** The Waking's own gate:

```
crates/giwri-engine/src/exec_records.rs:704         body_with_schema(WAKING_RECORD_SCHEMA, members)
crates/giwri-engine/src/exec_records.rs:722         BodyReader::of_record_schema(&body, WAKING_RECORD_SCHEMA, |reader| {
crates/giwri-engine/src/exec_records.rs:436 pub const WAKING_RECORD_SCHEMA: i32 = 5;
```

versus its siblings, which take the canonical gate:

```
crates/giwri-engine/src/record_encoding.rs:199         Self::of_record_schema(body, CANONICAL_RECORD_SCHEMA, read)
crates/giwri-engine/src/exec_records.rs:1697         BodyReader::of_record(&parsed_body, |reader| {
crates/giwri-engine/src/stdio_fragment.rs:129         let decoded = BodyReader::of_record(&parsed_body, |reader| {
crates/giwri-engine/src/reuse_decision.rs:296         BodyReader::of_record(&parsed_body, |reader| {
crates/giwri-engine/src/input_conflict.rs:276         BodyReader::of_record(&body, |reader| {
crates/giwri-engine/src/runtime_resolution.rs:260,400
crates/giwri-engine/src/input_resolution.rs:598
```

`grep -rn "of_record_schema" crates` returns exactly one non-canonical production caller: `exec_records.rs:722`.

The consequence for the checklist is concrete. Item 1.3 says "Assert that a body written at the previous schema is **refused**, per family". Executed honestly against the Waking, that assertion fails — a Waking body at schema 5 stays readable across the bump — and item 1.4 ("Confirm the schema cut is the single `CANONICAL_RECORD_SCHEMA` and that no family carrying the envelope has diverged") measures the wrong thing: it confirms the divergence does not touch the envelope, which is true, while the defect is that the divergence *does* touch the cut.

Note this also contradicts the plan's `Does not implement` line ("attribution on the execution record families … are not given one here"): the plan does not attribute them, but it does refuse all of them except the Waking.

**Recommendation:** `fix`. Replace the "one coherent cut line" paragraph with what the tree does, and either bump `WAKING_RECORD_SCHEMA` alongside it (making the cut real) or state that the Waking is deliberately left readable and say what a half-readable atomicity group means for `instance_recovery`. Item 1.3's "per family" needs the Waking named as the exception, or it is a red test that stays red.

---

### N6 — The fork law has nothing to test and nothing to implement

**Severity:** blocking

**Defect.** Checklist item 1.6 is a first-phase red test: "**The fork law:** a declared fork mints a new `ProjectId` and records a derivation fact naming the original; the original's records are unchanged." Nothing in phases 2, 3 or 4 implements either half. There is no fork command — the plan's `Does not implement` line excludes one explicitly — and there is no record family that carries a project-derivation fact. `GrimoireDerivation` derives Grimoires, not projects, and phase 3 adds one member to one envelope. An implementer writing item 1.6 first, as the repository's red-green rule requires, has nothing to make green.

**Evidence.** The plan's own exclusion, at `plan:8`: "**Does not implement:** … a fork command". The checklist in full — items 2.1-2.4 (type, key, `init`, schema), 3.1-3.4 (member, encoder, bump, freeze doc), 4.1-4.6 (documents) — contains no fork item. And the only derivation family in the tree is about Grimoires:

```
crates/giwri-history/src/derivation.rs:36     authority: AuthorityContext,
crates/giwri-domain/src/record.rs:123         Self::GrimoireDerivation,
```

**Recommendation:** `fix`. Either move the fork law from the failing-tests phase to the documents phase (decision 4 is a *law*, and a law with no mechanism is documented, not tested), or add the mechanism and accept that the plan grows a fork command. Item 1.5, the copy law, has the mirror-image weakness: "a project directory copied byte for byte yields the same `ProjectId`" is true of any file in the directory and tests the filesystem rather than GIWRI; the testable half is the second clause, "observations recorded from each copy attribute to the same project."

---

### N7 — The attribution-is-not-authorization witness names no mechanism, and a negative universal is not a unit test

**Severity:** major

**Defect.** Item 1.7: "a witness that no admission or access decision consults the attribution. It fails the moment something starts to." That is a statement about the absence of a call across the whole workspace, forever. It cannot be a `#[test]` in the ordinary sense, and the plan does not say what it is instead. The repository has two mechanisms for exactly this class of invariant — `scripts/rules-check.sh` and the dylint crate under `lints/` — and item 1.7 names neither, while item 5.1 runs `rules-check.sh` without having added a rule to it.

**Evidence.** Both mechanisms exist and are separate gates:

```
$ ls scripts/rules-check.sh scripts/dylint.sh
scripts/rules-check.sh
scripts/dylint.sh
```

`scripts/check.sh:28-33` runs `pre-commit.test.sh`, `ci-classify.test.sh`, clippy, the git floor, the workspace tests and `coverage.sh` — and not `dylint.sh` or `portable-check.sh`, which item 5.3 correctly says.

**Recommendation:** `fix`. Name the mechanism: a `rules-check.sh` rule refusing a read of the new accessor outside the encoder and the `why` projection is the cheapest form, and it is the form the repository already uses for "nothing may start doing X". If it is to be a test instead, say what it observes.

---

### N8 — Q4's framing looks in the wrong place; the equivalence that breaks is across replicas of one derived identity, not across records

**Severity:** major

**Defect.** Q4 asks "whether any *equivalence* — a reuse key, a correspondence check — compares envelopes across records". Both named candidates are the wrong ones, and the question as framed will be answered "no" by a competent implementer who then proceeds into N1.

The reuse key does **not** contain the authority envelope. Worse, it contains a member *called* `envelope`, which is the resource/execution envelope — so an implementer grepping for "envelope" in the key derivation will find a hit and may conclude the opposite of the truth in either direction.

The equivalence that actually breaks is not across records at all: it is one record identity, compared across two replicas or two imports, where the identity is *derived* rather than minted. That is `legacy_import` (N1), and it is the only place in the tree where a record identity is a function of its inputs rather than a fresh UUIDv7.

**Evidence.** The reuse key's full member set, read in context at `crates/giwri-engine/src/reuse_key.rs:206-247`: `command`, `environment`, `envelope`, `inputs`, `layout`, `runtime`, `secrets`, `slots`, optional `stdin`. No authority, no principal, no timestamp. Its version is its own constant, `REUSE_KEY_LAYOUT` (declared `:71`, written into the key at `:226`), independent of `CANONICAL_RECORD_SCHEMA`. The `envelope` member is `EnvelopeSummary::to_canonical_value` (`:221`), the execution envelope.

The correspondence check that *does* digest the body — and therefore the authority envelope — is registration:

```
crates/giwri-engine/src/instance_recovery.rs:1774 fn one_record_identity_with_two_body_digests_fails_closed() {
crates/giwri-engine/src/instance_recovery.rs:1786         IntegrityFailureKind::DivergentAdmission
```

which is safe for a minted identity (write and read agree within one record) and unsafe for a derived one.

**Recommendation:** `fix`. Re-aim Q4 at the question with a consequence: *which record identities are derived rather than minted, and does the envelope enter their bodies?* Record the reuse-key measurement as settled — it is, and the `envelope`/`AuthorityContext` name collision is worth one sentence so nobody re-derives it wrongly.

---

### N9 — The `giwri.toml` cost is still not carried, and the version that actually moves is never named

**Severity:** major

**Defect.** Round 1's F7 recommended expanding item 2.4 into the real item list. Items 2.2 and 2.4 are still one line each, and the plan's Q2 discusses only the umbrella `giwri_schema`. The umbrella is not the only version: `giwri.toml` has its own **project domain** version in the schema table, currently `0.1.0`, and adding a key moves *that*. It appears in the parser's `SCHEMA_TABLE` and in the published mapping table in `docs/authored-surface-schema.md`, whose accompanying prose states, per row, which domains moved and asserts the others are byte-identical. Neither is mentioned anywhere in the plan.

**Evidence.** The table, four columns:

```
docs/authored-surface-schema.md:88 | `giwri_schema` | ritual | fault_overlay | project |
docs/authored-surface-schema.md:97 | `0.3.1` | `0.3.1` | `0.0.1` | `0.1.0` |
```

and its parser side, nine rows:

```
crates/giwri-definition/src/document.rs:123 pub struct DomainSchemas {
crates/giwri-definition/src/document.rs:145 const SCHEMA_TABLE: &[(&str, DomainSchemas)] = &[
crates/giwri-definition/src/document.rs:390 const CURRENT_SCHEMAS: DomainSchemas = SCHEMA_TABLE[SCHEMA_TABLE.len() - 1].1;
```

The rest of F7's list is likewise still uncarried and still real: `every_declared_key()` at `crates/giwri-definition/src/project.rs:426`, feeding `a_manifest_spelling_every_declared_key_parses` at `:467` and `one_undeclared_key_in_any_closed_table_is_refused` at `:478`; four `examples/*/giwri.toml` (`ls examples/*/giwri.toml | wc -l` → `4`); and the workspace-wide re-spell, which I measured directly: `grep -rn giwri_schema --include='*.rs' --include='*.toml' --include='*.md' . | grep -v ./target | wc -l` → **320**.

**Recommendation:** `fix`. Expand items 2.2/2.4 into the measured list, and state the project-domain bump — `0.1.0` → `0.1.1`, a backward-compatible addition by the document's own rule — as its own item with its own mapping-table row and prose sentence.

---

### N10 — "What this reaches" states as settled the causal join Q1 defers, and the snapshot says the join does not exist

**Severity:** major

**Defect.** The plan's justification for not attributing execution records is a causal claim, stated flatly: "An operator ran `giwri` against this project; the admission Capture records that exercise of authority and names the project. A Waking is not an authority-bearing observation, it is a consequence of one." Q1 then asks whether the join is available and defers it to phase 1. But the snapshot already answers it, and the answer is no: the admission Capture is recorded with a `Direct` cause and therefore belongs to no Activation, and the codebase states in as many words that the cause is the *only* place that association lives.

So the plan is not carrying an open question — it is carrying a settled negative in its question section and its contradiction in its design section.

**Evidence.** The rule, in the module that reads it:

```
crates/giwri-engine/src/instance_recovery.rs:843 /// The cause is where the association lives — no second record family names
crates/giwri-engine/src/instance_recovery.rs:844 /// it — so this is the whole of "which Activation does this observation
crates/giwri-engine/src/instance_recovery.rs:845 /// belong to". A `direct` cause is a standalone or admission Capture and
crates/giwri-engine/src/instance_recovery.rs:846 /// belongs to none.
```

and the behaviour, pinned:

```
crates/giwri-cli/src/awaken_command.rs:4573         .filter(|record| caused_by(record.authority()).is_none())
crates/giwri-cli/src/awaken_command.rs:4575     assert_eq!(admission.len(), 1, "the admission Capture stays direct");
crates/giwri-cli/src/awaken_command.rs:4576     assert!(admission[0].authority().executor().is_none());
```

A boundary Capture *is* joinable — `InvocationCause::Boundary { continuation, activation }` (`awaken_command.rs:4584`) — but only exists if the Ritual declares a boundary Summon. A run that declares none produces execution records with no authority-bearing record reachable from them at all.

**Recommendation:** `fix`. Move the answer out of Q1 into the design section and state the limitation plainly: today an execution record joins to an attributed observation only through a boundary Capture/Publish, and a run with no boundary Summons has no join. Then Q1 becomes the real question — whether that is acceptable, or whether `InvocationCause::Workflow` should finally be constructed — which is the plan's own recommended branch and deserves to be the question rather than a footnote to one.

---

### N11 — The `giwri_schema` evidence row cites test-only code

**Severity:** minor

**Defect.** Evidence row: "`giwri_schema` is `0.3.1` | `crates/giwri-definition/src/project.rs:384`". That line is inside `#[cfg(test)] mod tests` and is a fixture string, not the constant. Round 1 supplied the production one and the fold cited a different, weaker source.

**Evidence.**

```
crates/giwri-definition/src/project.rs:375 #[cfg(test)]
crates/giwri-definition/src/project.rs:376 mod tests {
crates/giwri-definition/src/project.rs:383     /// The `giwri.toml` example of `docs/authored-surface-schema.md`.
crates/giwri-definition/src/project.rs:384     const EXAMPLE: &str = r#"giwri_schema = "0.3.1"
```

The production constant:

```
crates/giwri-definition/src/grammar/documents.rs:23 pub const SCHEMA_VERSION: &str = "0.3.1";
```

**Recommendation:** `fix` — re-cite. The value is right; the source is not one that could be wrong-and-still-pass.

---

### N12 — "written through a single site" is wrong twice

**Severity:** minor

**Defect.** "There is one workspace-wide `CANONICAL_RECORD_SCHEMA`, written through a single site — `crates/giwri-engine/src/record_encoding.rs:65`". `:65` is inside `body_with_schema` and does not name the constant; `:60` does. And it is not a single site: the plan's own next sentence points at the history side, and there is a third the plan does not mention.

**Evidence.**

```
crates/giwri-engine/src/record_encoding.rs:59 pub(crate) fn body(members: Vec<(String, CanonicalJson)>) -> Vec<u8> {
crates/giwri-engine/src/record_encoding.rs:60     body_with_schema(CANONICAL_RECORD_SCHEMA, members)
crates/giwri-engine/src/record_encoding.rs:65     members.push(member("schema", CanonicalJson::integer(schema)));
```

All three writers:

```
crates/giwri-engine/src/record_encoding.rs:60
crates/giwri-history/src/record_body.rs:301
crates/giwri-definition/src/document_normalization.rs:280
```

The third is N4.

**Recommendation:** `fix` — say "three writers, one constant", which is both true and the sentence N4 needs anyway.

---

### N13 — Two off-by-one citations in the schema paragraph

**Severity:** minor

**Evidence.**

```
$ grep -n "CanonicalJson::integer(CANONICAL_RECORD_SCHEMA)" crates/giwri-history/src/record_body.rs
301:            CanonicalJson::integer(CANONICAL_RECORD_SCHEMA),
$ grep -n "if schema == i64::from(CANONICAL_RECORD_SCHEMA)" crates/giwri-history/src/record_body.rs
443:        if schema == i64::from(CANONICAL_RECORD_SCHEMA) {
```

The plan cites `:300` and `:442`. Its third citation in the same sentence, `:1076`, is exact:

```
1076:        let wrong = read(br#"{"schema":2}"#).expect_err("a future layout is not this one");
```

**Recommendation:** `fix` — re-cite.

---

### N14 — Review residue above the cut, and a review round cited as evidence

**Severity:** minor

**Defect.** §2's separation rule: the plan's last top-level section is `## Review history`, and above it "no finding id, round number, probe label, record path, or 'see Review history' appears". The plan has no `## Review history` section at all, and four evidence rows plus a design paragraph carry the review record inside the executable half. A mechanical strip would leave the rows pointing at nothing.

There is a second problem with the same text: "verified in review round 1" is not evidence. Round 1's verification table is a claim by a reviewer; the plan's evidence column is supposed to be citable material a later reader can check against the tree. Two of the four rows are about facts I re-measured and confirmed (see the verification table below), but the *form* is what §2's "cite evidence it has not read" rule exists to prevent.

**Evidence.** Four rows in "What is established" whose evidence column reads "verified in review round 1" or "independently re-attacked … in review round 1": the no-project-identity row, the `[project] id` row, the duplicated-`ProjectId` row, and the nothing-else-a-copy-duplicates row. And the superseded-route narrative, at `plan:16`: "An earlier version of this plan attached attribution to the `GraphInstance` record instead. That was wrong three ways, and the corrections are the reason this version exists".

**Recommendation:** `fix`. Add a trailing `## Review history` section, move the superseded-route paragraph and the round references into it, and replace the four evidence cells with the file:line each fact actually rests on — round 1's own verification table supplies all four.

---

### N15 — Item 1.2 still says "optional"

**Severity:** minor

**Defect.** "Answer Q4 by measurement: enumerate every digest and equivalence that includes an authority envelope, and record whether an added **optional** member disturbs any of them." The member is required, by owner decision on the same day. Stale text from the pre-cutover draft, and it matters: an *optional* member that is absent changes no bytes, while a required one changes every body, so the measurement the item asks for is not the measurement the plan needs.

**Evidence.** Checklist item 1.2 versus item 3.1 ("`project: ProjectId` on `AuthorityContext`, **required**") and decision 3.

**Recommendation:** `fix` — one word.

---

## Load-bearing claims: what I verified, and what held

| Claim | Verdict | Measurement |
| --- | --- | --- |
| **"Nine families carry the envelope", and they are the six history families plus `capture`/`publish`/`boundary_failure`** | **holds, exactly** | `grep -rn 'writer\.authority("authority"' crates/giwri-history/src/*.rs` → `grimoire.rs:72`, `bloodline.rs:91`, `tether.rs:95`, `advance.rs:168`, `ritual_revision.rs:355`, `derivation.rs:91` — six. `grep -rn "authority_envelope(&self.authority)" crates/giwri-engine` → `capture.rs:355`, `publish.rs:986`, `boundary_failure.rs:205` — three. I checked the other side too: of the 27 families in `record.rs:117`, no other has a body writer that touches authority; `input_conflict`, `runtime_resolution`, `stdio_fragment`, `reuse_decision`, `input_resolution` and `exec_records` carry no `AuthorityContext` field, and `Promotion`, `Interment`, `Resurrection`, `ExecutionContinuation`, `ExpansionInstance` and `MappedOccurrence` have no writer at all (`grep -rn "RecordKind::<kind>" crates` outside `record.rs` returns nothing for each). Nine is right. |
| **`exec_records.rs` carries zero `AuthorityContext`** | **holds literally; the harder question has a different answer** | `grep -c "AuthorityContext" crates/giwri-engine/src/exec_records.rs` → `0`. But the Waking body is not provenance-free: it carries `executor` (`:665`), `authorized_at` (`:650`), `continuation` (`:652`) and `activation` (`:639`) — an executor identity and two record edges. So an execution record *is* attributable in principle, through the boundary Capture that shares its `continuation`/`activation` (`provenance.rs:57-70`). What it cannot reach is the *admission* Capture, which is `Direct` and belongs to no Activation — N10. |
| **"Every command resolves a project before acting"** | **does not hold** | `validate`, `inspect` and static `why` never resolve one (`execute.rs:169`, `:170`, `:182`; `--project` optional at `:204`), and the anchor mechanism the plan cites applies to `capture`/`publish`/`awaken`/recorded-`why`, not to the `ritual` family, which discards the anchor at `project_resolution.rs:40`. The three read-only commands record nothing, so the design survives; the argument does not. N2. |
| **`CANONICAL_RECORD_SCHEMA` is one workspace-wide constant** | **holds** | Declared once, `crates/giwri-definition/src/document_normalization.rs:106: pub const CANONICAL_RECORD_SCHEMA: i32 = 1;`. `grep -rn "_RECORD_SCHEMA: i32" crates` returns it and `WAKING_RECORD_SCHEMA` only. |
| **Only the Waking family has diverged via `body_with_schema`** | **holds** | `grep -rn "body_with_schema" crates` → the definition at `record_encoding.rs:64`, the canonical wrapper at `:59`, the import at `exec_records.rs:62`, and one caller: `exec_records.rs:704`. Matching read side: `grep -rn "of_record_schema" crates` → one non-canonical production caller, `exec_records.rs:722`. |
| **The Waking carries no authority envelope and is therefore untouched by this change** | **holds** | Its full member list, read at `exec_records.rs:626-706`, contains no `authority`. |
| **Bumping it refuses *every* old body** | **does not hold** | The Waking is refused by nothing, because it gates on its own constant. N5. |
| **Nothing depends on reading bodies at the current schema for compatibility** | **holds, including `legacy_import.rs`** | The legacy importer reads the retired M1 *JSON layout* (`legacy_import.rs:1-13`), not canonical record bodies; it has no `of_record`/`BodyReader::body` read path and no `CANONICAL_RECORD_SCHEMA` reference. `grep -rn "CANONICAL_RECORD_SCHEMA" crates` finds no compatibility branch anywhere: both readers are hard equality (`record_encoding.rs:235`, `record_body.rs:443`). The importer's dependency on the envelope is a *write* dependency, and it is N1. |
| **`[project] id` is refused only incidentally** | **holds** | `project.rs:1024-1033` is an error-catalogue test that samples a plausible key per table — `id` for `[project]`, `ignore` for `[capture]` — while the systematic closed-surface test at `:478-515` uses `stray` everywhere. There is no reservation comment and no doc-comment anywhere naming `id`. The plan's "give that test a different sample" is the right repair, with the addition that `every_declared_key()` (`:426`) must gain the key (N9). |
| **`AuthorityContext::new` takes exactly timestamp, principal, invocation; executor and message are builder-set options** | **holds, exact** | `crates/giwri-domain/src/principal.rs:392-400` (struct, both options `#[serde(skip_serializing_if)]`), `:404-416` (`pub const fn new`), `:421` (`with_executor`), `:428` (`with_message`). Note `new` is `const fn`; a `ProjectId` parameter should keep it so. |
| **An absent optional member is not emitted** | **holds, exact** | `crates/giwri-definition/src/authority_envelope.rs:275-286` — `if let Some(executor)` / `if let Some(message)`, each pushing only when present. |
| **There is one canonicalization of the envelope, and `read_authority` delegates to it** | **holds, exact** | `record_body.rs:339-341` carries the quoted sentence; `:812-817` is `read_authority` delegating to `read_authority_envelope`. The plan's `:813` is exact. |
| **Q4: does the envelope participate in a reuse key?** | **no** | `reuse_key.rs:206-247` — the full canonical member set is `command`, `environment`, `envelope`, `inputs`, `layout`, `runtime`, `secrets`, `slots`, optional `stdin`. `envelope` is `EnvelopeSummary` (the resource envelope), not `AuthorityContext`. Its version is `REUSE_KEY_LAYOUT` (`:71`, written at `:226`), independent of `CANONICAL_RECORD_SCHEMA`. |
| **Q4: does the envelope participate in a content identity or correspondence check?** | **yes, in two places, and one of them is dangerous** | Safe: a record body is content-digested and its digest compared to what finalization registered (`instance_recovery.rs:1774-1791`, `IntegrityFailureKind::DivergentAdmission` / `AdmissionBodyMismatched`) — consistent, because write and read agree within one minted identity. Dangerous: `legacy_import`'s derived identities, compared body-for-body across replicas (N1). Q4 asks the right kind of question and looks in the wrong two places (N8). |
| `PROJECT_ROOT_TOKEN` is erased before a record is written | **holds, exact** | `crates/giwri-engine/src/capture.rs:486: pub(crate) const PROJECT_ROOT_TOKEN: &str = "<project_root>";` |
| Identity must survive copy and merge; location-derived identity refused for the executor | **holds, both exact** | `docs/execution-identity-and-environment.md:339` "Graph-instance and observation identities must remain unchanged when project histories are copied or merged." `:183` "Because project state is decentralized and copyable, executor identity should not simply live inside cloneable project state…" |
| A duplicated `ProjectId` across replicas is not an integrity failure | **holds** | `docs/causal-history-and-convergence-semantics.md:400` scopes same-identity/different-body to record identity, verbatim as round 1 quoted it. Re-verified because N1 turns on the *other* side of the same law. |
| The `Waking` additive-in-shape precedent | **holds, exact** | `exec_records.rs:413-419`, read in full. |
| `docs/history-identity-vocabulary.md:129` fork pattern; `:172` identity summary | **hold, both exact** | `:129` is the forked-Grimoire paragraph; `:172` is the `## Identity summary` heading. |
| `PrincipalId` lives in `giwri-domain::identity` and `giwri-domain` parses its own identities | **holds** | `crates/giwri-domain/src/identity.rs:94: define_id!(PrincipalId);`, re-exported at `lib.rs:27`. Q3's recommendation is sound. |
| `check.sh` runs the coverage gate at `:33`; `portable-check.sh` and `dylint.sh` exist and are not in it | **holds, exact** | `scripts/check.sh:28-33`; both scripts present. Item 5.2 and 5.3 are correct. |

---

## Questions

**Q1 — Is `Option<ProjectId>` in fact the right shape, now that a legitimate unattributed case exists?** N1 shows one: a fact imported from a retired layout was not made *for* a project, and saying so is truthful rather than a compatibility branch. The plan rejected `Option` on the argument that absence would only ever describe discarded data. That argument is gone. The remaining argument for required — "a member that may be absent cannot carry the guarantee" — is still real, but the guarantee it wants is "every observation *this build records for a project* names it", which a required member on a `ProjectAuthority` newtype, or an enum with an explicit `Imported` variant, carries at least as well and without forcing the importer to lie. Which does the owner want?

**Q2 — Should the cut be `CANONICAL_RECORD_SCHEMA` at all, or a new constant that means what changed?** N4 shows the constant is also the version of four content identities that this change does not touch. The repository's discipline for the neighbouring surface (`docs/authored-surface-schema.md:102`) is to name exactly which domains moved and assert the rest byte-identical; bumping this constant asserts the opposite. A second constant is more machinery, but it is the machinery the Waking already has (`WAKING_RECORD_SCHEMA`), and the plan's own evidence table treats that divergence as legitimate. Is the "one coherent cut" worth re-identifying every normalized document?

---

## Convergence assessment

| signal | reading |
| --- | --- |
| **Blocking findings per round** | 4 → 4. Flat. But the class changed completely: round 1's four were all one decision (the attachment point), and that decision is gone. This round's four are three independent measurement failures (N1, N4, N5) plus one checklist defect (N6). Flat-with-a-changed-class after a wholesale mechanism replacement is closer to "round 1 of a new plan" than to a plateau. |
| **New findings per round** | 15 → 15. Flat, same caveat. |
| **Second-order share** | **13 of 15.** Every finding except N7 and N9 cites text the fold wrote. That is far above §2's "roughly half" threshold — which is expected when the mechanism was replaced wholesale, and is therefore not the alarm it usually is. It becomes an alarm in round 3. |
| **Checklist item count** | 22 → 26. Grew by four, all tied to settled decisions. Stable; nowhere near a split. |
| **Premise failures** | Zero going out. Every round-1 premise I re-checked held, including the ones the fold rejected. Going *in*, three: the plan's own "every command resolves a project" (N2), "refuses every old body" (N5), and "no legitimate unattributed case" (N1) all failed against the snapshot. All three came from a grep line read without the surrounding code, which is the pattern §2's between-rounds step 1 exists to catch and which did not fire. |
| **Findings per decision** | Decision 3 (required member on the envelope) now carries N1, N2, N3, N8 and Q1 — five, which is above the threshold §2 names as "the decision, not its implementation, is under review". The *attachment point* is right; the **requiredness** is the part accreting findings. |
| **Unmeasured premises carried forward** | Zero. Nothing here needs a spike; every finding was settled by reading `c690984`. |

**Recommendation: question the decision — specifically the requiredness — then one more round.** The mechanism change was correct and the plan is in materially better shape than the count suggests: the envelope is the right carrier, the nine families are the right nine, the citations round 1 corrected stayed corrected, and no new evidence-hygiene class appeared beyond four one-line re-cites (N11-N13, N15).

Two things need an owner ruling before another fold is worth doing, and they are the two questions above. Requiredness is the first: N1 is not a defect in the plan's implementation, it is a case the owner's 2026-09-09 decision was taken without. The schema cut is the second: N4 and N5 together say the chosen constant is both too wide (four content identities) and too narrow (the Waking escapes it), which is an unusual combination and a strong signal that it is the wrong constant rather than a mis-priced one.

Everything else is a fold's work. N3 and N6 are checklist items that need writing, N9 is a list round 1 already enumerated, and N2, N7, N10 and N14 are paragraphs that need to say what the tree says.

The thing to watch in round 3 is whether the "one constant" simplification survives contact with N4. It was introduced by the last commit before this review (`ef83086`, "correct the schema cost — it is one constant, not a per-family sweep"), and it is the sentence that made the plan look cheap. If the answer to Q2 is a second constant, the plan gets slightly larger and considerably more honest, and the "one coherent cut line" paragraph should go rather than be repaired.
