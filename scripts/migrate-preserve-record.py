from pathlib import Path
import re

ROOT_FILES = [Path("README.md"), Path("DEFERRED.md")]
ROOT_FILES += sorted(Path("docs").rglob("*.md"))
ROOT_FILES += sorted(Path("crates").rglob("*.rs"))

WORD_REPLACEMENTS = [
    (r"\bUncommittable\b", "Unidentifiable"),
    (r"\buncommittable\b", "unidentifiable"),
    (r"\bCommittable\b", "Identifiable"),
    (r"\bcommittable\b", "identifiable"),
    (r"\bCommitted\b", "Recorded"),
    (r"\bcommitted\b", "recorded"),
    (r"\bCommitting\b", "Recording"),
    (r"\bcommitting\b", "recording"),
    (r"\bCommits\b", "Records"),
    (r"\bcommits\b", "records"),
    (r"\bCommit\b", "Record"),
    (r"\bcommit\b", "record"),
]

# Standard external phrases should not be mistranslated into GIWRI vocabulary.
# Prefer neutral wording where possible; the actual Git hook name is restored.
PRE_REPLACEMENTS = [
    ("Git commits", "Git revisions"),
    ("Git commit", "Git revision"),
    ("git commits", "git revisions"),
    ("git commit", "git revision"),
    ("commit SHA", "revision SHA"),
    ("commit hash", "revision hash"),
    ("two-phase commit", "two-phase transactional protocol"),
    ("pre-commit", "__GIWRI_PRE_COMMIT_HOOK__"),
]

VALUE_REPLACEMENTS = [
    ("recorded immutable content", "preserved immutable content"),
    ("record immutable content", "preserve immutable content"),
    ("recording immutable content", "preserving immutable content"),
    ("recorded immutable values", "preserved immutable values"),
    ("record immutable values", "preserve immutable values"),
    ("recording immutable values", "preserving immutable values"),
    ("recorded immutable payload", "preserved immutable payload"),
    ("record immutable payload", "preserve immutable payload"),
    ("recorded content bytes", "preserved content bytes"),
    ("record content bytes", "preserve content bytes"),
    ("record novel immutable objects", "preserve novel immutable objects"),
    ("recorded finite collection", "preserved finite collection"),
    ("record finite collection", "preserve finite collection"),
    ("recorded collection value", "preserved collection value"),
    ("record collection value", "preserve collection value"),
    ("recorded collection values", "preserved collection values"),
    ("record collection values", "preserve collection values"),
    ("recorded artifacts", "preserved artifacts"),
    ("record artifacts", "preserve artifacts"),
]

for path in ROOT_FILES:
    if not path.exists():
        continue
    text = path.read_text()
    for old, new in PRE_REPLACEMENTS:
        text = text.replace(old, new)
    for pattern, replacement in WORD_REPLACEMENTS:
        text = re.sub(pattern, replacement, text)
    text = text.replace("__GIWRI_PRE_COMMIT_HOOK__", "pre-commit")
    for old, new in VALUE_REPLACEMENTS:
        text = text.replace(old, new)
    # Verb agreement for common authority-producing subjects.
    text = text.replace("projection records", "projection is recorded")
    text = text.replace("membership records", "membership is recorded")
    text = text.replace("decomposition result records", "decomposition result is recorded")
    text = text.replace("known subset records", "known subset is recorded")
    text = text.replace("11 activations record", "11 activations are recorded")
    path.write_text(text)

# CLI and store API.
ritual = Path("crates/giwri-cli/src/ritual_command.rs")
text = ritual.read_text().replace("store.record(", "store.record_revision(")
ritual.write_text(text)

lore_store = Path("crates/giwri-lore/src/lore_store.rs")
text = lore_store.read_text().replace("pub fn record(", "pub fn record_revision(")
lore_store.write_text(text)

cli = Path("crates/giwri-cli/src/cli.rs")
text = cli.read_text().replace("not a recorded contract", "not a frozen contract")
cli.write_text(text)

# Normative state-transition vocabulary: Preserve values; Record facts.
state_path = Path("docs/state-transition-and-dataflow-semantics.md")
state = state_path.read_text()
state = state.replace(
    "Capture, Record, Materialize, Publish, merge/force publication, and mutable project-root safety",
    "Capture, Preserve, Record, Materialize, Publish, merge/force publication, and mutable project-root safety",
)
state = state.replace(
    "> **Record preserves immutable GIWRI state. Capture imports mutable filesystem state and records it. Materialize projects immutable state into a private Waking view. Publish applies selected immutable state to an external mutable filesystem. None implies another.**",
    "> **Preserve makes immutable values durable. Record makes historical facts authoritative. Capture composes preservation and recording when importing mutable filesystem state. Materialize projects immutable state into a private Waking view. Publish applies selected immutable state to an external mutable filesystem. Neither Preserve nor Record implies Publish.**",
)
section = re.compile(r"### Record\n\n.*?(?=\n### Capture\n)", re.S)
replacement = """### Preserve

**Preserve** means ensuring selected immutable semantic content is durably available under its logical content identity.

Preservation is about values, not success, approval, or historical observation. Successful outputs, failed candidate evidence, captured project trees, merge results, and other immutable values may all be preserved. Byte-identical values may share one physical representation while remaining referenced by distinct historical observations.

Preserve does **not** by itself assert that a workflow event occurred, select a value for downstream dataflow, or mutate an external filesystem.

### Record

**Record** means establishing an authoritative immutable historical fact or reference in GIWRI history.

Examples include:

- recording a terminal `WakingResult`;
- recording an `ActivationResolution`;
- recording a pre-Waking input-conflict fact and terminal disposition;
- recording a Capture observation/reference;
- recording a definition revision or provenance/effect observation.

A Record that names immutable values may become authoritative only after every referenced value is preserved. Recording does not mean successful workflow execution: failed Wakings and pre-Waking conflicts may record valuable authoritative evidence.

> **Preserve values before recording facts that name them.**

"""
state, count = section.subn(replacement, state, count=1)
if count != 1:
    raise SystemExit("state-transition: Preserve/Record section not found exactly once")
state = state.replace(
    "Capture observes a mutable filesystem state, canonicalizes it as immutable logical content, stores any novel content, and records a durable capture observation/reference.\n\nCapture therefore inherently includes record.",
    "Capture observes a mutable filesystem state, canonicalizes it as immutable logical content, preserves any novel content, and records a durable Capture observation/reference.\n\nCapture therefore inherently composes preservation and recording.",
)
state = state.replace(
    "Publish is an explicit effect. It is never implied by recording workflow output.",
    "Publish is an explicit effect. It is never implied by preserving output values or recording workflow results.",
)
state = state.replace("record RW", "preserve RW / record Capture")
state = state.replace("record R18", "preserve R18 / record merge result")
state = state.replace("Capture/record RW", "Capture RW")
state = state.replace(
    "R18 merge state recorded",
    "R18 merge state preserved; merge result recorded",
)
state = state.replace(
    "If the external mutation fails after `R18` was recorded, `R18` remains valid immutable state.",
    "If the external mutation fails after `R18` was preserved and the merge result was recorded, `R18` remains valid immutable state.",
)
state = state.replace(
    "standalone Capture records a manually edited project tree without a GraphInstance",
    "standalone Capture preserves a manually edited project tree and records the Capture observation without a GraphInstance",
)
state = state.replace(
    "merge Publish captures the current destination, records a successful merge result, and only then mutates the destination",
    "merge Publish captures the current destination, preserves the successful merged state, records the merge result, and only then mutates the destination",
)
state_path.write_text(state)

# Control/execution ordering law and places where a blanket verb swap would
# collapse the value/fact distinction.
control_path = Path("docs/control-execution-semantics.md")
control = control_path.read_text()
control = control.replace(
    "The kernel executes a pinned graph definition, resolves activations, assigns physical Wakings, enforces declared execution/control semantics, manages private state, records terminal results, and records authoritative execution facts.",
    "The kernel executes a pinned graph definition, resolves activations, assigns physical Wakings, enforces declared execution/control semantics, manages private state, preserves eligible immutable values, and records authoritative execution facts.",
)
control = control.replace(
    "> **Write authority before action; write content before references.**",
    "> **Record authority before action; preserve content before recording references.**",
)
control = control.replace(
    "## Success result record, failure evidence, and scratch are distinct",
    "## Successful values, failure evidence, and authoritative records are distinct",
)
control = control.replace(
    "> **Record means durable preservation, not successful execution.**",
    "> **Preservation makes values durable; recording makes terminal facts authoritative. Neither means successful execution.**",
)
control = control.replace(
    "A failed Waking may therefore record valuable evidence without becoming a successful Activation resolution, and a pre-Waking input conflict may record valuable conflict evidence without creating a Waking at all.",
    "A failed Waking may therefore preserve valuable evidence and record its terminal facts without becoming a successful Activation resolution; a pre-Waking input conflict may likewise record valuable conflict evidence without creating a Waking at all.",
)
control = control.replace(
    "- **Capture** observes mutable filesystem state and records immutable content/history.",
    "- **Capture** observes mutable filesystem state, preserves its immutable content, and records the Capture observation/history.",
)
control = control.replace(
    "Ordinary output record never implies Publish.",
    "Preserving output values or recording result facts never implies Publish.",
)
control = control.replace(
    "Merge Publish captures the current destination, computes/records the merge result, and only then mutates the external root.",
    "Merge Publish captures the current destination, computes and preserves the merged value, records the merge result, and only then mutates the external root.",
)
control_path.write_text(control)

# Storage boundary document must teach both operations explicitly.
storage_path = Path("docs/storage-and-execution-view-semantics.md")
storage = storage_path.read_text()
storage = storage.replace(
    "- **Record** establishes authoritative immutable GIWRI history.\n- **Capture** imports mutable filesystem state and records it.",
    "- **Preserve** makes immutable semantic values durably available under their content identities.\n- **Record** establishes authoritative immutable historical facts/references.\n- **Capture** imports mutable filesystem state by preserving its content and recording the observation.",
)
storage = storage.replace(
    "> **An object existing in physical storage does not mean GIWRI recorded it as a result. Record requires an authoritative immutable reference from project history.**",
    "> **Object presence alone proves neither preservation nor an authoritative result. Preserve requires the durability contract; Record requires an authoritative historical reference.**",
)
storage = storage.replace(
    "## 13. Terminal harvesting and record",
    "## 13. Terminal harvesting, preservation, and recording",
)
storage = storage.replace(
    "> **Record means durable preservation of selected terminal information, not successful execution.**",
    "> **Preserve makes selected terminal values durable; Record makes the terminal facts that reference them authoritative. Neither means successful execution.**",
)
storage = storage.replace(
    "A failed Waking may therefore record valuable immutable evidence without becoming a successful Activation resolution.",
    "A failed Waking may therefore preserve valuable immutable evidence and record its terminal facts without becoming a successful Activation resolution.",
)
storage = storage.replace(
    "- Capture turns mutable filesystem state into recorded immutable state.",
    "- Capture turns mutable filesystem state into preserved immutable values plus a recorded Capture observation.",
)
storage = storage.replace(
    "- Publish applies recorded immutable state to an external mutable filesystem.",
    "- Publish applies preserved immutable state to an external mutable filesystem.",
)
storage = storage.replace(
    "- recording an output never implicitly publishes it.",
    "- preserving an output or recording its result never implicitly publishes it.",
)
storage_path.write_text(storage)

# Technical spec public vocabulary.
tech_path = Path("docs/technical-spec.md")
tech = tech_path.read_text()
tech = tech.replace(
    "for the normative dataflow, retry/reuse, Capture, Record, Materialize, and Publish semantics.",
    "for the normative dataflow, retry/reuse, Capture, Preserve, Record, Materialize, and Publish semantics.",
)
tech = tech.replace(
    "## Capture, Record, Materialize, and Publish",
    "## Capture, Preserve, Record, Materialize, and Publish",
)
tech = tech.replace(
    "- **Record** — establish selected information as authoritative immutable GIWRI history.\n- **Capture** — observe mutable filesystem state, canonicalize it as immutable content, and record that observation/state. Capture inherently records and may be used standalone without a Ritual.",
    "- **Preserve** — make selected immutable semantic values durably available under their content identities.\n- **Record** — establish authoritative immutable historical facts/references.\n- **Capture** — observe mutable filesystem state, canonicalize and preserve it as immutable content, and record the Capture observation. Capture composes preservation and recording and may be used standalone without a Ritual.",
)
tech = tech.replace(
    "- **Publish** — apply selected immutable content to an external mutable filesystem such as the ordinary project root. Publish is an explicit effect and is never implied by record.",
    "- **Publish** — apply selected immutable content to an external mutable filesystem such as the ordinary project root. Publish is an explicit effect and is implied by neither preservation nor recording.",
)
tech = tech.replace(
    "## Terminal harvesting and authoritative record",
    "## Terminal harvesting, preservation, and authoritative recording",
)
tech = tech.replace(
    "> **Record means durable preservation of selected terminal information, not successful execution.**",
    "> **Preserve makes selected terminal values durable; Record makes terminal facts authoritative. Neither means successful execution.**",
)
tech = tech.replace(
    "A failed Waking may therefore record useful immutable evidence without resolving its activation successfully.",
    "A failed Waking may therefore preserve useful immutable evidence and record its terminal facts without resolving its activation successfully.",
)
tech = tech.replace(
    "[Capture, Record, Materialize, and Publish](#capture-record-materialize-and-publish)",
    "[Capture, Preserve, Record, Materialize, and Publish](#capture-preserve-record-materialize-and-publish)",
)
tech_path.write_text(tech)

# Persistence freeze summary/lifecycle headings.
freeze_path = Path("docs/persistence-schema-freeze-requirements.md")
freeze = freeze_path.read_text()
freeze = freeze.replace(
    "- **Record** establishes authoritative immutable GIWRI history;\n- **Capture** imports mutable filesystem state and inherently records it; standalone Capture exists conceptually outside Ritual execution;",
    "- **Preserve** makes immutable semantic values durably available under their content identities;\n- **Record** establishes authoritative immutable historical facts/references;\n- **Capture** imports mutable filesystem state by preserving its content and recording the observation; standalone Capture exists conceptually outside Ritual execution;",
)
freeze = freeze.replace(
    "## 10. Record and result lifecycle — crash behavior settled",
    "## 10. Preservation, recording, and result lifecycle — crash behavior settled",
)
freeze = freeze.replace(
    "Capture is an observable mutable-to-immutable boundary operation that inherently records.",
    "Capture is an observable mutable-to-immutable boundary operation that inherently preserves the observed content and records the Capture observation.",
)
freeze_path.write_text(freeze)

# Older project-state documents should use the same split when they summarize
# the architecture rather than silently redefining Record as value storage.
for filename in ["docs/experimental-version-control.md", "docs/project-state-lineage-and-selection.md"]:
    path = Path(filename)
    text = path.read_text()
    text = text.replace(
        "- **Record** — establish authoritative immutable GIWRI state/history;\n- **Capture** — observe mutable filesystem state and record it as immutable state;",
        "- **Preserve** — make immutable semantic values durably available;\n- **Record** — establish authoritative historical facts/references;\n- **Capture** — observe mutable filesystem state, preserve it as immutable content, and record the Capture observation;",
    )
    path.write_text(text)

# Definition history command/API names and user-facing stable error vocabulary.
required = {
    Path("crates/giwri-cli/src/cli.rs"): ["RitualCommand::Record", "ritual.record"],
    Path("crates/giwri-cli/src/ritual_command.rs"): ["RitualRecordPayload", "run_record", "recorded:"],
    Path("crates/giwri-lore/src/lore_store.rs"): ["pub fn record_revision"],
    Path("crates/giwri-lore/src/lore_error.rs"): ["UnidentifiableDocument"],
    Path("crates/giwri-cli/src/error_code.rs"): ["unidentifiable_document"],
}
for path, needles in required.items():
    text = path.read_text()
    for needle in needles:
        if needle not in text:
            raise SystemExit(f"{path}: missing migrated token {needle!r}")

# The only surviving use in authored code/docs should be Git's literal hook
# name. The migration workflow itself is outside this scan.
remaining = []
pattern = re.compile(r"\bcommit(?:ted|ting|s)?\b|uncommittable|committable", re.I)
for path in ROOT_FILES + [Path("CONTRIBUTING.md")]:
    if not path.exists():
        continue
    for lineno, line in enumerate(path.read_text().splitlines(), 1):
        if pattern.search(line) and "pre-commit" not in line:
            remaining.append(f"{path}:{lineno}:{line}")
if remaining:
    raise SystemExit("unexpected legacy vocabulary remains:\n" + "\n".join(remaining))
