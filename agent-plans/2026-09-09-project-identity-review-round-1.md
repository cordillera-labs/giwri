# Plan review round 1 — `agent-plans/2026-09-09-project-identity.md`

**Plan:** `agent-plans/2026-09-09-project-identity.md` ("a project has a durable identity, and observations say which project they were for")
**Snapshot:** `c690984` (`main`) for the tree; plan read at `8b127fb` on `plans/project-identity`, worktree `/home/sonic/Projects/Alex/giwri-projid`
**Round:** 1 (no prior rounds for this plan)
**Process:** `agent-plans/2026-08-29-plan-review-process-plan.md` §2 (prose; `workflows/plan-review/PROCESS.md` does not exist)
**Verdict:** `findings` — 15 findings (4 blocking, 4 major, 7 minor), 4 questions.

The plan's **premise survives the hardest attack available**: I searched every crate and every document for anything that identifies a project and found nothing. `[project] name` is annotated in the repository's own example as "human label; not a GIWRI identity" (`crates/giwri-definition/src/project.rs:387`), and `[project] id` is currently a *pinned refusal* (`:1026`). The motivation is real and the irreversibility argument is correct.

What does not survive is the **attachment point**, and it fails in a way that invalidates three of the plan's five decisions. There is no `GraphInstance` record. There is no `GraphInstance` *body*. Nothing in the workspace mints a `GraphInstanceId` during execution, and no durable record carries one. The plan proposes to "widen the GraphInstance body additively" with a member, and to assert that "a body written before the widening decodes without migration", against a record family that consists of one enum variant and a test asserting the family is always empty. Consequently the "everything beneath it reaches it by reference" claim is not merely incomplete — it is empty, and the six history families the plan's own *Unblocks* line exists to serve can never reach it at all.

Separately, the plan's precedent for additive widening says, in the source it cites, the opposite of what the plan claims it says.

---

## Findings

### F1 — There is no `GraphInstance` record body to widen

**Severity:** blocking

**Defect.** Decision 3 and checklist items 3.1 and 1.6 all act on "the GraphInstance body". No such body exists. `RecordKind::GraphInstance` is a declared family with no struct, no encoder, no decoder and no writer anywhere in the workspace. The only non-declarative use of the kind in the entire tree is a test asserting the family is *empty*.

**Evidence.** Every occurrence of the kind:

```
$ rg -n "RecordKind::GraphInstance" crates/ -g '*.rs'
crates/giwri-domain/src/record.rs:299:            (RecordKind::GraphInstance, "graph_instance"),
crates/giwri-domain/src/record.rs:357:                Standing::Family(RecordKind::GraphInstance),
crates/giwri-engine/src/capture.rs:1104:            RecordKind::GraphInstance,
```

`record.rs:299` is the kind→keyword table, `:357` is the conformance inventory, and `capture.rs:1104` is inside this assertion:

```
crates/giwri-engine/src/capture.rs:1102:        // Standalone: no execution identity was created, because none exists to
crates/giwri-engine/src/capture.rs:1103:        // create. Every execution record family is empty.
crates/giwri-engine/src/capture.rs:1104:            RecordKind::GraphInstance,
```

Every other identifier containing `GraphInstance` in the workspace is either `GraphInstanceId` (the identity type), `ExecErrorKind::GraphInstanceAdmission` (an error), or prose. Measured:

```
$ rg -n "GraphInstance" crates/ -g '*.rs' | rg -v "GraphInstanceId" | rg -v "GraphInstanceAdmission|graph_instance_admission"
```
returns only `record.rs` (5 lines), doc comments, and test names.

Nor is a `GraphInstanceId` minted during a run. The admission path produces an `AdmissionCapture { observation: RecordId, tree: ContentDigest }` (`crates/giwri-cli/src/awaken_command.rs:435-438`) and the file never names the identity type:

```
$ rg -n "GraphInstanceId" crates/giwri-cli/src/awaken_command.rs
(no output)
```

**Recommendation:** `fix`, and the fix is structural rather than a wording change. Either (a) the plan absorbs the minting of the `GraphInstance` record family — its identity, its body, its members, its atomicity group, its `*_RECORD_SCHEMA` — which is a large freeze-relevant slice of its own and would make this plan two plans; or (b) the plan is sequenced behind a prerequisite plan that mints it, and says so in `Consumes`; or (c) the attachment point moves to something that exists (see F5). Option (c) is the one I would recommend, because it also resolves F2, F3 and F4 at once. Whichever is chosen, checklist item 1.6 ("A GraphInstance body written before the widening decodes without migration") cannot be written first as a red test, because there is no body and no decoder for it to be red against.

---

### F2 — Nothing "reaches the GraphInstance by reference"; no durable record carries a `GraphInstanceId`

**Severity:** blocking

**Defect.** Decision 3's whole economy — "One additive member there attributes the entire tree beneath it by reference, rather than widening fourteen families with the same fact" — requires that the records beneath a run name the run's `GraphInstanceId`. None does. The single durable carrier of a `GraphInstanceId` is the `AuthorityEnvelope`'s `InvocationCause::Workflow` variant, and that variant is **never constructed in production code**.

**Evidence.** The one place a `GraphInstanceId` becomes canonical bytes:

```
crates/giwri-definition/src/authority_envelope.rs:235:        InvocationCause::Workflow {
crates/giwri-definition/src/authority_envelope.rs:246:                "graph_instance".to_owned(),
crates/giwri-definition/src/authority_envelope.rs:247:                CanonicalJson::string(graph_instance.to_string()),
```

`graph_instance` appears as a canonical member name nowhere else:

```
$ rg -n "graph_instance" crates/ -g '*.rs' | rg -v "mod tests|assert|//"
crates/giwri-history/src/history_fixture.rs:73  (a test fixture)
crates/giwri-definition/src/authority_envelope.rs:236,246,247,445,449,451,540
crates/giwri-domain/src/principal.rs:298,672,722,727,733
crates/giwri-cli/src/error_code.rs:203,1059      (an error keyword)
crates/giwri-cli/src/awaken_command.rs:1774      (a function call, no id)
```

and the CLI's one provenance constructor builds only the other two causes:

```
crates/giwri-cli/src/provenance.rs:45:        InvocationCause::Direct {
crates/giwri-cli/src/provenance.rs:65:        InvocationCause::Boundary {
```

`InvocationCause::Boundary` carries `continuation` and `activation` and no graph reference (`authority_envelope.rs:254-261`). So no record written by any command today names a graph instance, and an attribution placed on a `GraphInstance` would attribute nothing.

**Recommendation:** `fix`. The plan must state, per record family, the reference chain by which that family reaches the attributed record — and measure it, not assert it. Checklist item 3.3 ("Confirm no other family needs it, by reference: every record beneath a GraphInstance reaches it") is currently a confirmation of something false; as written, executing it honestly would fail the plan.

---

### F3 — The additive-widening precedent the plan cites states the opposite of what the plan claims

**Severity:** blocking

**Defect.** Evidence row 8 reads "`Waking` widened additively with `policy` and `key`", and the *Risks* section leans on it: "The widening here is additive and the precedent is established". The source that owns that precedent says, in as many words, that an additive-in-shape widening is *still a version bump* and that a pre-widening body is *refused rather than read*. The plan therefore cites the repository's own counter-example as its supporting example, and checklist item 1.6 asserts a property the cited precedent explicitly declines to claim.

**Evidence.** The Waking family's layout doc comment, at `c690984`:

```
crates/giwri-engine/src/exec_records.rs:413:/// Version 4 adds the declared reuse `policy` and, for every attempt whose
crates/giwri-engine/src/exec_records.rs:414:/// Runtime identity was strong enough to compare, the exact-reuse `key` its
crates/giwri-engine/src/exec_records.rs:415:/// execution contract derives. Both are additive in *shape* and still a
crates/giwri-engine/src/exec_records.rs:416:/// version bump, because the decoder claims them: a body written before them
crates/giwri-engine/src/exec_records.rs:417:/// is refused rather than read as a Waking that happened to declare `never`
crates/giwri-engine/src/exec_records.rs:418:/// and compute no key.
```

The mechanism behind that is the closed-body law. A decoder that `required`s the new member fails an old body with `MissingMember`; the reason `policy` is required is at `exec_records.rs:770` (`reader.named("reuse_policy", ...)`). And a *new* body reaching an *old* decoder fails the other way:

```
crates/giwri-engine/src/record_encoding.rs:260:    fn close(self) -> Result<(), RecordDecodeError> {
crates/giwri-engine/src/record_encoding.rs:265:            if !claimed[index] {
crates/giwri-engine/src/record_encoding.rs:266:                return Err(RecordDecodeError::UnclaimedMember(name.clone()));
```

reached from `of_record_schema` at `:214`, after a hard equality gate on the family schema at `:210-212`.

So there is exactly one shape in which "a pre-widening body decodes without migration" is true: the new member is read through `optional_member` (`record_encoding.rs:296-298`), whose doc comment states the condition — "Absence is an answer rather than a failure". And that is precisely what the freeze document refuses for a fact of this kind: `exec_records.rs:418-421` says inventing an absent authorial declaration "would put a fabricated authorial declaration into a value the engine treats as observed". An optional project attribution has the same defect: absence would mean *both* "written by a build that predates the member" and, under Q1's other branch, "no project" — one spelling for two facts, in a family whose decoder is closed precisely so that cannot happen.

**Recommendation:** `fix`. Replace the row and the risk paragraph with what was measured, and decide the consequence: an attribution that is required is a schema bump and refuses pre-bump bodies, which is legitimate pre-freeze but is *not* what the plan currently promises. Note also that the one genuinely no-migration precedent in the freeze document is a different shape — `ActivationResolution.basis` widened its *value spelling*, not its member set (`docs/persistence-schema-freeze-requirements.md:47`) — and citing that instead would be honest but would not license adding a member.

---

### F4 — The six history families cannot be attributed at all, and they are what the plan's `Unblocks` line is about

**Severity:** blocking

**Defect.** Decision 3 names exactly one exception to "everything reaches a GraphInstance": standalone Capture. It is not the only one. The six history-authority families — `Grimoire`, `RitualRevision`, `TetherResolution`, `Bloodline`, `BloodlineAdvance`, `GrimoireDerivation` — are recorded by `giwri ritual …` under a `Direct` cause, are Grimoire-owned rather than run-owned, and have no graph instance above them by construction. This matters more than an omission, because the plan's stated *Unblocks* is "shared-Grimoire residency — a store several projects reach, which cannot be designed until runs in it can be told apart". A Grimoire holds history records. Those are exactly the records the chosen attachment point cannot reach.

**Evidence.** Each of the six writes `authority` and nothing that references a run:

```
$ rg -n 'writer\.authority\("authority"' crates/giwri-history/src/*.rs
crates/giwri-history/src/advance.rs:168
crates/giwri-history/src/bloodline.rs:91
crates/giwri-history/src/tether.rs:95
crates/giwri-history/src/ritual_revision.rs:355
crates/giwri-history/src/grimoire.rs:72
crates/giwri-history/src/derivation.rs:91
```

The complete member set of a `RitualRevision` body:

```
crates/giwri-history/src/ritual_revision.rs:324:        writer.text("id", location.clone());
crates/giwri-history/src/ritual_revision.rs:325:        writer.text("grimoire", self.grimoire.to_string());
crates/giwri-history/src/ritual_revision.rs:335:        writer.nest("ancestry", ancestry);
crates/giwri-history/src/ritual_revision.rs:337:        writer.text("document_snapshot", self.document_snapshot.to_string());
crates/giwri-history/src/ritual_revision.rs:349:        writer.nest("normalized", normalized);
crates/giwri-history/src/ritual_revision.rs:355:        writer.authority("authority", &self.authority);
```

And a Grimoire is explicitly not owned by a project — the plan's own cited line:

```
docs/definition-revision-store.md:66:A Grimoire is a portable historical entity. It floats across projects: a project
docs/definition-revision-store.md:67:**consumes** one and never owns its identity.
```

So the brief's test case — a `RitualRevision` recorded in a Grimoire consumed by three projects — has no answer under this plan, and checklist item 3.3's disjunction ("either standalone or a defect") would classify six frozen families as defects.

**Recommendation:** `fix`. Either state that history-family attribution is an explicit non-goal and remove the shared-Grimoire claim from *Unblocks* (which guts the plan's motivation), or move the attachment point to the envelope those families already carry (F5).

---

### F5 — `AuthorityContext` is an existing shared attachment point the plan does not consider, and the freeze document already reserves the dimension

**Severity:** major

**Defect.** Decision 3 frames the choice as "one member on a GraphInstance" versus "widening fourteen families with the same fact". There is a third option the plan never names: `AuthorityContext`, one shared canonical envelope, written by all six history families *and* by Capture, Publish and BoundaryFailure through one encoder. Widening it is one member in one place and reaches every authority-bearing record — including the ones F4 shows the GraphInstance cannot. The freeze document also already reserves this dimension on that envelope.

**Evidence.** One encoder, many families:

```
crates/giwri-definition/src/authority_envelope.rs:200-270  (the one envelope encoder)
crates/giwri-history/src/record_body.rs:346:    pub(crate) fn authority(&mut self, name: &str, authority: &AuthorityContext) {
crates/giwri-engine/src/capture.rs:355:            member("authority", authority_envelope(&self.authority)?),
crates/giwri-engine/src/publish.rs, crates/giwri-engine/src/boundary_failure.rs  (both import authority_envelope)
```

And the reservation:

```
docs/persistence-schema-freeze-requirements.md:142:## 3. Actor/origin identity is distinct from executor identity
docs/persistence-schema-freeze-requirements.md:146:The persisted model needs a privacy-conscious actor/origin dimension capable of
  representing human initiator/author, agent/tool author, service origin,
  experiment/cohort ownership/labels, and provenance/trust origin independent of executor.
```

"experiment/cohort ownership/labels" is what a project attribution is for statistics, and §3 is in the plan's own `Consumes` list — so the plan read the section and did not reconcile against it.

**Recommendation:** `fix`. The plan must at minimum record why it is not the envelope. If it *is* the envelope, F1, F2 and F4 all close, and the widening becomes one member in one canonical encoder — but it also becomes a genuine cross-family schema question the plan would then have to price honestly.

---

### F6 — "Beside the Grimoire binding" is not a place; a project declares zero or many Grimoires, per Ritual alias

**Severity:** major

**Defect.** Decision 2 places the key "beside the Grimoire binding", and evidence row 4 asserts "A project already declares which Grimoire it consumes, by identity … bound in `giwri.toml` as `grimoire = "grimoire:…"`". There is no project-level Grimoire binding. `grimoire` is a key of the `[ritual.<alias>]` binding table; a project may declare none, or several naming different Grimoires. There is therefore no location the plan's phrase identifies, and an implementer reaching phase 2 has to choose one (top level? `[project]`?) without guidance.

**Evidence.** The grammar:

```
crates/giwri-definition/src/grammar/project_config.rs:8:    pub const KEYS: &[&str] = &[     (top level)
crates/giwri-definition/src/grammar/project_config.rs:24:    pub const KEYS: &[&str] = &[NAME];                       ([project])
crates/giwri-definition/src/grammar/project_config.rs:37:    pub const KEYS: &[&str] = &[INCLUDE, EXCLUDE];           ([capture])
crates/giwri-definition/src/grammar/project_config.rs:54:    pub const KEYS: &[&str] = &[PATH, GRIMOIRE, DEFAULT_BLOODLINE];  ([ritual.<alias>])
```

Zero and many are both ordinary states, pinned by tests:

```
crates/giwri-definition/src/project.rs:589:    fn a_project_that_consumes_no_grimoire_declares_no_binding() {
crates/giwri-definition/src/project.rs:604:            "[ritual.review]\npath = \"a.toml\"\ngrimoire = \"{one}\"\n\n[ritual.deploy]\npath = \"b.toml\"\ngrimoire = \"{two}\"\n"
```

**Recommendation:** `fix`. Name the table and the key explicitly — `[project] id` is the obvious candidate, which makes F7's collision with the existing pinned refusal a deliberate choice rather than a surprise.

---

### F7 — Q2 understates the change: `giwri.toml` is a closed surface, acceptance is equality, and `[project] id` is currently a pinned refusal

**Severity:** major

**Defect.** Q2 says "Adding a key is additive and would ordinarily be `0.3.2`", and checklist item 2.4 is one line: "The `giwri_schema` consequence, per Q2." Three measured facts make that far more than one line. (1) Every table in `giwri.toml` is closed; an unknown key is `UnknownKey`. (2) Acceptance of `giwri_schema` is *equality*, not compatibility, so any bump — additive or not — refuses every `giwri.toml` in existence. (3) One shared `SCHEMA_VERSION` is required by *every* authored file, so a bump re-spells every fixture in the workspace. The sibling plan measured exactly this cost for its own bump and the project-identity plan does not carry it.

**Evidence.** Closed surface, and the exact key already refused:

```
crates/giwri-definition/src/project.rs:1025:            ProjectConfig::parse("giwri_schema = \"0.3.1\"\n[project]\nname = \"p\"\nid = 1\n")
crates/giwri-definition/src/project.rs:1029:        assert_eq!(extra_project.location(), "project.id");
crates/giwri-definition/src/project.rs:1032:            &DefinitionErrorKind::UnknownKey("id".to_owned())
```

Equality, not compatibility:

```
crates/giwri-definition/src/document.rs:409:    if text != SCHEMA_VERSION {
crates/giwri-definition/src/grammar/documents.rs:23:pub const SCHEMA_VERSION: &str = "0.3.1";
docs/authored-surface-schema.md:108:The mapping table is **history, not parser dispatch**. A build accepts exactly its
  current `SCHEMA_VERSION`; … A different `giwri_schema` is a hard located error at the key
```

The cost, as the sibling plan measured it for its own identical-shaped bump:

```
agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:47: … One shared `SCHEMA_VERSION` is
  required by every authored file, Ritual documents included, so the bump re-spells every
  `giwri_schema = ` string in the workspace (hundreds of fixtures plus the four examples),
  not just the `giwri.toml` ones.
```

There is also a mechanical detail item 2.2 hides: the key must be added to `grammar/project_config.rs`'s `KEYS` array, and `project.rs`'s `body()` helper asserts "the exercised keys are not the declared grammar" (`project.rs:404-411`), so `every_declared_key()` must be updated in the same change or the suite fails.

**Recommendation:** `fix`. Expand item 2.4 into the real item list: the grammar constant, the `KEYS` array, `every_declared_key()`, the mapping-table row in `document.rs` *and* in `docs/authored-surface-schema.md`, the four `examples/*/giwri.toml`, and the workspace-wide `giwri_schema` re-spell. Note explicitly that `[project] id` is currently a pinned refusal whose test must be retargeted, so a reviewer sees the collision was intended.

---

### F8 — Q1 is answered by the snapshot, its answer contradicts the additive claim, and the plan has no path for projects that already ran `init`

**Severity:** major

**Defect.** Q1 asks "whether [standalone Capture] also exists with no `giwri.toml` around it". The tree answers this in one grep: no command runs without an initialized project root, `giwri capture` included. So attribution can be mandatory — which is the branch that destroys the "decodes without migration" claim (F3). Separately, and unaddressed anywhere: item 2.3 says "`giwri init` mints one and writes it", but `init` never overwrites an existing `giwri.toml`, so every project already initialized has no route to an id.

**Evidence.** The law, stated in the module that enforces it:

```
crates/giwri-cli/src/project_resolution.rs:3://! A project root is marked by its `giwri.toml` — the file `giwri init`
crates/giwri-cli/src/project_resolution.rs:4://! writes — and every command that touches project state requires one.
```

Standalone Capture is one of them:

```
crates/giwri-cli/src/execute.rs:320:fn dispatch_capture(cli: &Cli, out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
crates/giwri-cli/src/execute.rs:324:    match crate::project_resolution::resolve_anchored_project(cli.project.as_deref()) {
```

And `init` refuses an existing file:

```
crates/giwri-cli/src/init_command.rs:152://! directory, a `giwri.toml` already exists there (this command never
crates/giwri-cli/src/init_command.rs:153://! overwrites one), or the file could not be written.
```

**Recommendation:** `fix`. Close Q1 from the snapshot rather than deferring it "to before phase 2", state the consequence for F3, and add a checklist item for how an already-initialized project acquires an id — noting that whatever does it is the *second* writer of `giwri.toml`, which the `init` doc comment currently claims is the only one, and that item 2.3's "`init` is the one place that authors this file" is therefore about to stop being true.

---

### F9 — Evidence row 2's "only rows" claim is false

**Severity:** minor

**Defect.** "Chronicle and Quill are the only rows in that table with no ID type named" — three further rows name none.

**Evidence.** The whole table, `docs/history-identity-vocabulary.md:174-184`:

```
:177 | **Ritual** | authored workflow definition/content |
:179 | **normalized Ritual digest** | semantic content identity of the authored Ritual |
:181 | **Scion** | RitualRevision nominated by a resolved Bloodline frontier; … |
:182 | **Chronicle** | named maintained ProjectState history |
:183 | **Quill** | ProjectState revision currently nominated by one Chronicle |
:184 | **Strand** | execution-side traversal/path vocabulary |
```

`Ritual`, `Scion` and `Strand` also name no ID type.

**Recommendation:** `fix`. The load-bearing half of the row — Chronicle is a branch, not a project — holds; the "only" does not. Drop it.

---

### F10 — Evidence row 2 cites `:172`; the quoted text is at `:147` and `:182`

**Severity:** minor

**Evidence.**

```
$ sed -n '172p' docs/history-identity-vocabulary.md
## Identity summary
$ sed -n '147p;182p' docs/history-identity-vocabulary.md
A **Chronicle** is a named maintained history through immutable ProjectState history. …
| **Chronicle** | named maintained ProjectState history |
```

**Recommendation:** `fix` — re-cite.

---

### F11 — Evidence row 9 cites `:111`; the quoted text is at `:129`

**Severity:** minor

**Evidence.**

```
$ sed -n '111p' docs/history-identity-vocabulary.md
## Cross-Grimoire derivation and forking
$ sed -n '129p' docs/history-identity-vocabulary.md
The new Grimoire receives a new `GrimoireId`. Its root RitualRevision is a root of the new
Grimoire's ancestry graph … Instead, a separate authoritative provenance/correspondence fact
records that Grimoire B (or its root RitualRevision) was forked or derived from Grimoire A / R12.
```

Decision 4 repeats the `:111` citation, so the correction lands in two places.

**Recommendation:** `fix` — re-cite. The quoted substance is exact.

---

### F12 — Evidence row 1's "the whole identity vocabulary" is narrower than the lines cited

**Severity:** minor

**Defect.** `lib.rs:27-32` is the `identity` and `observation` re-exports only. `RecordId` (`:39`), `ContentRef` (`:24`) and `ContentDigest` (`:25`) are identities in the same file and outside the range, and `GrimoireId`/`BloodlineId`/`RitualRevisionId` live in `giwri-history` entirely.

**Evidence.** `crates/giwri-domain/src/lib.rs:24,25,27-32,39`; and

```
$ rg -c "GrimoireId" crates/ -g '*.rs'
crates/giwri-history/src/*  (9 files)
crates/giwri-definition/src/project.rs:1
```

The *material* claim — none of them names a project — I verified independently and it holds (see the verification table); the framing does not.

**Recommendation:** `fix`. State the search that was actually run rather than a line range that does not contain the whole subject.

---

### F13 — The `StdioFragment` analogy in decision 3 is misapplied

**Severity:** minor

**Defect.** "carries its own attribution for the same reason the `StdioFragment` family carries its own `RecordId`: a fact that belongs to no group cannot borrow one." Every one of the 27 families carries its own `RecordId`; that is the frozen construction law, not a property peculiar to `StdioFragment`. The freeze document's point about `StdioFragment` was that it must *not reuse* the `WakingId`.

**Evidence.**

```
docs/persistence-schema-freeze-requirements.md:44: It carries a `RecordId` of its own family
  that **references** the `WakingId` and never reuses it — one identity naming two bodies is the
  same-identity/different-body integrity failure this document forbids elsewhere
docs/persistence-schema-freeze-requirements.md:122: **Every independently created durable
  historical fact receives its own opaque UUIDv7.**
```

**Recommendation:** `fix`. The conclusion (standalone Capture needs its own attribution) is right; the analogy argues for nothing and invites a reader to think a shared identity was ever on the table.

---

### F14 — Q3's `LogicalPath` precedent is not the split it describes

**Severity:** minor

**Defect.** Q3 recommends "the type in `giwri-domain::identity` …, its parsing and its `giwri.toml` binding in `giwri-definition` … — the same split `LogicalPath` already has". `LogicalPath`'s parsing is in `giwri-domain`; `giwri-definition` only calls it.

**Evidence.**

```
crates/giwri-domain/src/path.rs:48:    pub fn new(value: impl AsRef<str>) -> Result<Self, LogicalPathError> {
crates/giwri-definition/src/reader.rs:120:        LogicalPath::new(self.string()?)
crates/giwri-definition/src/scope.rs:233:        let path = LogicalPath::new(node_body(value)).map_err(CapturePatternError::Path)?;
```

The same is true of `RecordId`, whose `grimoire:<uuid>` parse is in `giwri-domain/src/record.rs` and which `giwri.toml` binds through `reader.rs`.

**Recommendation:** `fix`. The recommendation itself is probably right — parse in `giwri-domain` beside every other identity, bind in `giwri-definition` — but the plan should describe the precedent it is following correctly, because as written it tells the implementer to put the parser in the wrong crate.

---

### F15 — "fourteen families" is the wrong count

**Severity:** minor

**Defect.** Decision 3 weighs one member "rather than widening fourteen families". There are 27 record families. Fourteen is the number of *observation ids* counted in evidence row 1, which is a different set.

**Evidence.**

```
crates/giwri-domain/src/record.rs:117:    pub const ALL: [Self; 27] = [
```

**Recommendation:** `fix`. The argument gets stronger with the true number, not weaker.

---

## What was verified and held

| Plan claim | Verdict | Measurement |
|---|---|---|
| **No project identity exists anywhere in GIWRI** | **holds** — the plan's foundation survives an exhaustive attempt to falsify it | `rg -i "ProjectId\|project_id\|WorkspaceId\|workspace_id\|ProjectIdentity\|project identity" crates/ docs/` returns exactly one line, a comment (`crates/giwri-definition/src/document.rs:196`) using "project identity" to mean the identity of a *normalized project document* under a schema row, not an entity id. `[project]` has one key, `name`, and the repository's own example annotates it `# human label; not a GIWRI identity` (`project.rs:387`). `[project] id` is a pinned `UnknownKey` refusal (`project.rs:1026-1032`). Nothing in `giwri-domain`, `giwri-definition`, `giwri-engine`, `giwri-history`, `giwri-lore` or `giwri-store` names a project |
| The project root is erased before it reaches history | **holds, exact to the line** | `crates/giwri-engine/src/capture.rs:486:pub(crate) const PROJECT_ROOT_TOKEN: &str = "<project_root>";` |
| Every durable identity is UUIDv7, by one shared check | **holds, exact to the line** | `crates/giwri-domain/src/observation.rs:33:pub(crate) fn validate_observation_uuid(value: Uuid) -> Result<Uuid, ObservationIdError>`, and the frozen law at `docs/persistence-schema-freeze-requirements.md:122` |
| Fourteen observation ids are exported at `lib.rs:28-32` | **holds** | `ActivationId, AttentionId, CaptureObservationId, ExecutionContinuationId, ExecutorInstanceId, ExpansionInstanceId, GateId, GraphInstanceId, IntermentEventId, MappedOccurrenceId, PromotionEventId, PublishAttemptId, ResurrectionEventId, WakingId` = 14 (`ObservationIdError` is an error, correctly not counted) |
| Identity must survive copy and merge — `execution-identity-and-environment.md:339` | **holds, exact to the line** | `:339:Graph-instance and observation identities must remain unchanged when project histories are copied or merged.` and `:341:A copied run is the same run.` |
| Location-derived identity is refused for the executor — `:183` | **holds, exact to the line** | `:183:Because project state is decentralized and copyable, executor identity should not simply live inside cloneable project state in a way that causes a copied project to make two machines appear to be the same executor.` |
| A Grimoire floats across projects — `definition-revision-store.md:66` | **holds** | quoted in F4; the line is exact |
| Residency may not contaminate identity — freeze §5 | **holds** | `docs/persistence-schema-freeze-requirements.md:164:## 5. Physical placement and residency must not contaminate logical identity`, elaborated at `:166` |
| A non-additive absorption bumped `WAKING_RECORD_SCHEMA` 4→5 and refuses pre-bump bodies | **holds** | `docs/persistence-schema-freeze-requirements.md:44`; `crates/giwri-engine/src/exec_records.rs:436:pub const WAKING_RECORD_SCHEMA: i32 = 5;` and the layout comment at `:424-435` |
| The closed-body law: a body stating an unclaimed member is refused | **holds** | `record_encoding.rs:260-269` (`close`), reached from `of_record_schema:214`; three families exercise the refusal (`boundary_failure.rs:814`, `reuse_decision.rs:720`, `input_conflict.rs:1024`) |
| **A duplicated `ProjectId` across two replicas does NOT create a same-identity/different-body integrity failure** | **holds — the hypothesis I was asked to test is false** | The law is about *record* identity: `docs/causal-history-and-convergence-semantics.md:400:The same-identity/different-body law says one durable identity may never name two bodies … It does **not** apply here. Two Wakings recording one key are two independently created facts with two `UUIDv7` identities, each naming exactly one body.` A `ProjectId` would be a member *value*, and each replica's new observations get fresh UUIDv7s. `docs/decentralized-project-state.md:242-244` states the intended behaviour directly: "Independent executions of the same workflow revision on two replicas should create distinct graph-instance identities and merge naturally as independent observations." The plan's copy law is consistent with both documents |
| **Nothing else that a byte-for-byte copy duplicates is supposed to be unique** | **holds** | The one candidate is executor identity, and it is not persisted at all: `ExecutorInstanceId::generate()` is called fresh per invocation (`crates/giwri-cli/src/awaken_command.rs:1728`) and never written to project state, so a `cp -r` duplicates nothing machine-scoped. Nothing in the tree relies on a copied project being distinguishable |
| `giwri.toml` is a closed surface; unknown keys are refused | **holds** | `project.rs:481-512` exercises `stray = 1` at the top level and in `[project]`, `[capture]` and `[ritual.<alias>]`, all `DefinitionErrorKind::UnknownKey` |
| `giwri_schema` is `0.3.1` today | **holds** | `crates/giwri-definition/src/grammar/documents.rs:23` |
| The capture-allowlist plan moves `giwri.toml` to `0.4.0` with a deliberate breaking change | **holds** | `agent-plans/2026-09-05-capture-allowlist-and-unmapped-paths.md:5`, `:34`, `:47-48`; that plan is `Status: Not Started` |
| `ritual track` reports rather than writes | **holds** | `crates/giwri-cli/src/ritual_command.rs:36://! \`track\` therefore *reports* the stanza to add rather than writing it.`, with `tracking_establishes_a_history_and_reports_the_binding_to_declare` at `:1166` |
| `scripts/check.sh` runs the coverage gate at line 33 | **holds** | `scripts/check.sh:33:./scripts/coverage.sh` |
| `scripts/portable-check.sh` and `scripts/dylint.sh` exist and are not run by `check.sh` | **holds** | both present in `scripts/`; `check.sh:28-33` runs pre-commit tests, `ci-classify.test.sh`, clippy, the git floor, `cargo test --workspace --all-features`, and `coverage.sh`, and nothing else |
| The plan's non-goals are genuinely non-goals | **holds** | nothing in the checklist touches `PROJECT_ROOT_TOKEN`, `ExecutorInstanceId`, project-state schema, or a fork command |

---

## Questions

**Q1 — Should the attribution live on `AuthorityContext` rather than on a record family at all?** F5 is written as a finding because the plan did not consider the option, but the *choice* is the owner's. The envelope reaches all six history families, Capture, Publish and BoundaryFailure through one encoder; it is what freeze §3 already reserves an "experiment/cohort ownership/labels" dimension on; and it is the only surface in the tree that could answer "which project recorded this `RitualRevision`". Against it: widening one envelope changes the canonical bytes of nine families at once, which is a larger freeze event than one member on one family — larger, but it is the honest size of the question the plan is asking.

**Q2 — Does the `GraphInstance` record family need to be minted before this plan can exist at all?** F1 establishes that it does not exist; it does not establish whether minting it belongs here. Minting a record family — identity, body, members, atomicity group, schema constant, place in the 27-family conformance inventory — is a freeze-relevant slice comparable in size to this whole plan. If the owner wants the GraphInstance attachment point, I would expect a prerequisite plan and a `Consumes` line, not an absorbed phase.

**Q3 — What is the intended answer for a Grimoire consumed by three projects?** The brief's case has three defensible answers and the plan picks none: (a) history records carry no project attribution, because a Grimoire is deliberately project-independent (`definition-revision-store.md:66`) and attributing one would be the ownership relation the document refuses; (b) they carry the *recording* project, which is a provenance fact about who authored, not an ownership claim; (c) attribution is a projection built at query time from whichever project's `giwri.toml` names the Grimoire. (a) and (b) are both consistent with the documents; the plan needs to say which, because (a) means the `Unblocks` line has to be rewritten.

**Q4 — Does the copy law want a copy *detector*, given decision 5?** Decision 4 says a silent copy is "legible and recoverable" because it appears as one project with a confusing history. Decision 5 says attribution is not authorization. Between them there is a case neither covers: two live replicas of one project, both recording, both truthfully attributing to the same id, with nothing in the record saying they were different working copies. `docs/decentralized-project-state.md:224-234` requires that "each observation must retain enough context to distinguish relevant cohorts" and lists "machine/executor/environment identity where useful and safe" — which today is a freshly generated `ExecutorInstanceId` per invocation and so distinguishes nothing. Is the plan content that two replicas of one project are statistically indistinguishable, or is that a defect it should name?

---

## Convergence assessment

First round, so the trend numbers are baselines: 15 findings (4 blocking, 4 major, 7 minor), 4 questions, 0 premise failures, against a plan of 22 checklist items across 5 phases. Item count is small — well inside the reviewable range and nowhere near the split threshold — and that smallness is itself a signal, because the plan is small in proportion to what it *thinks* it is doing rather than to what it would actually have to do.

The findings do not scatter. **Four of the four blockers and one major (F1, F2, F3, F4, F5) are one decision**: decision 3, the attachment point. That decision rests on a record family that does not exist, references that are never written, and a precedent that says the opposite of what it is quoted as saying. The remaining ten are evidence hygiene of the class the sibling review line identified as dominant — citations recalled rather than re-measured (F9–F15) — plus two scope-pricing findings (F7, F8) that would each add real items.

The signal that matters is **findings per decision**: five against decision 3 in a single round is already the threshold the process treats as "the decision, not its implementation, is under review". So the recommendation is not *another round* on the plan as written. It is **question the decision**: the next fold should re-open where attribution attaches, with the `AuthorityContext` envelope (Q1) as the option the plan never priced, and should settle Q2 — whether a `GraphInstance` record family is a prerequisite plan — before any further wording work. Everything else in the plan is good: decisions 1, 4 and 5 are well argued, the copy law is right and I could not break it against either convergence document, and the premise is sound. If the attachment point moves to a surface that exists, most of this plan survives intact and the remaining findings are a fold's worth of re-citation.

No spike is needed. Every finding here was settled by reading the tree at `c690984`; nothing turns on an unmeasured mechanism.
