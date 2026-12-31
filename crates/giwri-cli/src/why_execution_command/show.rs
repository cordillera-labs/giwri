//! `giwri show`: what each step of a recorded run kept, and the kept bytes.
//!
//! Every fact here is one `why` already reads: a step's tries and their
//! streams from its `WakingResult`s, the values of a step that reused another's
//! from its resolution, a Capture's tree, and a Gather's delivered directory.
//! What was not kept says so in the words `why` gives. Nothing is written,
//! repaired or recorded by asking.

use super::overlay::{InstanceView, instance_view};
use super::{Recorded, attempt_stream_statement, map_record_storage, stream_statement};
use crate::awaken_command::path_key;
use crate::cli_error::GiwriError;
use crate::exec_error::{ExecError, ExecErrorKind};
use crate::verdict::step_name;
use giwri_domain::{ActivationId, ContentDigest, DigestDomain, LogicalPath, RecordId, WakingId};
use giwri_engine::{ProjectAnchor, RecordedSlot, StdioFacts, StreamFact, Waking};
use giwri_protocol::{OverlayActivation, mapped_name};
use giwri_store::StoreError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;

const LOCATION: &str = "show";

/// The most of one value the headed view prints.
const PRINTED_BYTES: usize = 64 * 1024;

/// The most files of one directory the headed view lists.
const LISTED_FILES: usize = 200;

/// Which one of a step's outputs a selector names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Output {
    /// A slot, or `slot/path` for a file inside a directory.
    Slot(String),
    Stdout,
    Stderr,
}

impl Output {
    /// The output's name, and the path inside it.
    fn parts(&self) -> (&str, Option<&str>) {
        match self {
            Self::Slot(named) => match named.split_once('/') {
                Some((slot, path)) => (slot, Some(path)),
                None => (named, None),
            },
            Self::Stdout => (STDOUT, None),
            Self::Stderr => (STDERR, None),
        }
    }

    const fn is_slot(&self) -> bool {
        matches!(self, Self::Slot(_))
    }
}

const STDOUT: &str = "stdout";
const STDERR: &str = "stderr";

/// What `show` was asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Asked<'a> {
    pub(crate) graph_instance: &'a str,
    pub(crate) step: Option<&'a str>,
    pub(crate) output: Option<Output>,
    pub(crate) attempt: Option<u32>,
}

/// What `show` answers with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shown {
    /// A report, for a person or a program.
    Text(String),
    /// One output's exact bytes, and what a reader must be told of them.
    Bytes {
        bytes: Vec<u8>,
        note: Option<&'static str>,
    },
}

/// The steps of one run, by visit path, then in the order data flows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSteps {
    pub graph_instance: String,
    pub steps: Vec<ShownStep>,
}

/// One admitted Summon, expansion site or Gather, and what it kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownStep {
    /// The name `giwri show` takes for it: `fix#3/test`, `part[div.py]`.
    pub step: String,
    /// Its `Activation`, `ExpansionInstance` or `GatherResolution`.
    pub record: String,
    pub node: String,
    /// Its visit path, empty at the root.
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `active`, `held` or `settled`.
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outcomes: Vec<String>,
    /// Why it ended so, where no try of its own says it: a boundary's
    /// refusal, or a collection with no membership.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The keys an expansion site admitted, in the collection's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<String>,
    /// The try whose outputs these are; absent for a step that ran nothing.
    #[serde(default, rename = "try", skip_serializing_if = "Option::is_none")]
    pub attempt: Option<ShownTry>,
    /// The `ActivationResolution` its result was substituted from, when it
    /// reused an earlier one and so ran nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reused_from: Option<String>,
    pub outputs: Vec<ShownOutput>,
}

/// One try of a step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownTry {
    /// Its place among the step's tries, from one.
    pub number: usize,
    /// How many were made.
    pub made: usize,
    pub waking: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disposition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// One slot or stream of a step.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownOutput {
    /// The slot's name, or `stdout` or `stderr`.
    pub name: String,
    /// Whether it is a slot, which may itself be named `stdout`.
    pub slot: bool,
    /// The identity of its value, or of a stream's first part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The identity of a stream's last part, when its middle was not kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
    /// How many bytes are kept; absent for a directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Every file of a directory, by path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<ShownFile>>,
    /// The slot whose value a stream is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_of: Option<String>,
    /// Why there is nothing to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_kept: Option<String>,
}

/// One file of a directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownFile {
    pub path: String,
    pub kind: String,
    pub content: String,
    /// Its size; absent when its bytes are no longer stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// What a value whose bytes the store does not hold says.
const GONE: &str = "its bytes are no longer in this project's store";

fn refusal(kind: ExecErrorKind) -> GiwriError {
    GiwriError::from(ExecError::new(LOCATION, kind))
}

fn stored<T>(result: Result<T, StoreError>) -> Result<T, GiwriError> {
    map_record_storage(result, LOCATION)
}

/// Answers `giwri show`.
///
/// # Errors
///
/// Returns [`GiwriError`] when the history cannot be read, when the run, step,
/// try or output does not exist, when a selector does not name one value, or
/// when that value was not kept.
pub(crate) fn run_show_anchored(
    json: bool,
    anchored: &ProjectAnchor,
    asked: &Asked<'_>,
) -> Result<Shown, GiwriError> {
    let recorded = Recorded::read(LOCATION, anchored)?;
    let view = instance_view(&recorded, asked.graph_instance, LOCATION, anchored.path())?;
    let mut steps = steps(&recorded, &view)?;
    if let Some(text) = asked.step {
        steps = named(steps, text)?;
    }
    let single = steps.len() == 1 && asked.step.is_some();
    if (asked.output.is_some() || asked.attempt.is_some()) && !single {
        return Err(refusal(ExecErrorKind::AmbiguousStep {
            step: asked.step.unwrap_or_default().to_owned(),
            steps: names(&steps),
        }));
    }
    if single {
        let step = &mut steps[0];
        if let Some(number) = asked.attempt {
            choose_try(&recorded, &view, step, number)?;
        }
        if let Some(output) = &asked.output {
            return selected(&recorded, step, output);
        }
        for output in &mut step.outputs {
            output.list_files(&recorded)?;
        }
    }
    let answer = RunSteps {
        graph_instance: view.id.to_string(),
        steps,
    };
    if json {
        let text = crate::execute::render_success(true, Vec::new(), answer, render_steps);
        return Ok(Shown::Text(text));
    }
    Ok(Shown::Text(if single {
        render_step(&recorded, &answer.steps[0])?
    } else {
        render_steps(&answer)
    }))
}

fn names(steps: &[ShownStep]) -> Vec<String> {
    steps.iter().map(|step| step.step.clone()).collect()
}

/// The steps `text` names: a record identity, or a name as [`step_name`]
/// spells it, with or without its key and the visits around it. A name that
/// leaves out the visit means the latest.
fn named(steps: Vec<ShownStep>, text: &str) -> Result<Vec<ShownStep>, GiwriError> {
    let matches = |step: &ShownStep| {
        let full = step_name(&step.node, &step.scope, None);
        let base =
            |text: &str| text == step.node || text == full || full.ends_with(&format!("/{text}"));
        step.record == text
            || base(text)
            || step.key.as_ref().is_some_and(|key| {
                [format!("[{key}]"), mapped_name("", key)]
                    .iter()
                    .any(|key| text.strip_suffix(key.as_str()).is_some_and(base))
            })
    };
    let known = names(&steps);
    let mut found: Vec<ShownStep> = steps.into_iter().filter(matches).collect();
    let Some(latest) = found.last().map(|step| step.scope.clone()) else {
        return Err(refusal(ExecErrorKind::UnknownStep {
            step: text.to_owned(),
            steps: known,
        }));
    };
    found.retain(|step| step.scope == latest);
    Ok(found)
}

/// Every step of the run, each once however many of its lineages hold it.
fn steps(recorded: &Recorded, view: &InstanceView) -> Result<Vec<ShownStep>, GiwriError> {
    let mut steps = Vec::new();
    for branch in &view.overlay.branches {
        for activation in &branch.activations {
            steps.push(activation_step(recorded, view, activation)?);
        }
        steps.extend(branch.expansions.iter().map(|expansion| ShownStep {
            disposition: Some(expansion.disposition.clone()),
            detail: expansion.detail.clone(),
            members: expansion.members.clone(),
            ..ShownStep::settled(&expansion.expansion, &expansion.site, &expansion.scope)
        }));
        let gathers = recorded.populations.gathers.iter().filter_map(|gather| {
            let id = gather.id().to_string();
            let cohort = branch.cohorts.iter().find(|cohort| cohort.result == id)?;
            Some((gather.parts().delivery, cohort))
        });
        for (delivery, cohort) in gathers {
            steps.push(ShownStep {
                disposition: Some(giwri_domain::Disposition::Resolved.key().to_owned()),
                outcomes: cohort.outcomes.clone(),
                outputs: vec![ShownOutput::slot(recorded, "population", delivery)?],
                ..ShownStep::settled(&cohort.result, &cohort.group, &cohort.scope)
            });
        }
    }
    let mut seen = BTreeSet::new();
    steps.retain(|step| seen.insert(step.record.clone()));
    // Within a visit, in the order the tree reads.
    let ranks = crate::run_tree::dataflow_ranks(&view.topology);
    let place = |step: &ShownStep| ranks[step.node.as_str()];
    steps.sort_by(|left, right| {
        path_key(&left.scope)
            .cmp(&path_key(&right.scope))
            .then_with(|| place(left).cmp(&place(right)))
            .then_with(|| (&left.node, &left.key).cmp(&(&right.node, &right.key)))
    });
    Ok(steps)
}

impl ShownStep {
    /// A settled step of no Activation, with nothing kept.
    fn settled(record: &str, node: &str, scope: &str) -> Self {
        Self {
            step: step_name(node, scope, None),
            record: record.to_owned(),
            node: node.to_owned(),
            scope: scope.to_owned(),
            key: None,
            state: "settled".to_owned(),
            disposition: None,
            outcomes: Vec::new(),
            detail: None,
            members: Vec::new(),
            attempt: None,
            reused_from: None,
            outputs: Vec::new(),
        }
    }
}

fn activation_step(
    recorded: &Recorded,
    view: &InstanceView,
    activation: &OverlayActivation,
) -> Result<ShownStep, GiwriError> {
    let key = activation.member.as_ref().map(|member| member.key.clone());
    let result = activation.result.as_ref();
    let mut step = ShownStep {
        step: step_name(&activation.node, &activation.scope, key.as_deref()),
        key,
        state: activation.state.clone(),
        disposition: result.map(|result| result.disposition.clone()),
        outcomes: result
            .and_then(|result| result.outcomes.clone())
            .unwrap_or_default(),
        reused_from: activation.reused_from.clone(),
        ..ShownStep::settled(&activation.activation, &activation.node, &activation.scope)
    };
    let tries = tries(recorded, view, &step);
    if let Some(last) = tries.last() {
        step.show_try(recorded, last, tries.len(), tries.len())?;
        return Ok(step);
    }
    let id = activation_id(&step);
    step.detail = recorded
        .boundary_failures
        .iter()
        .find(|failure| failure.activation() == id)
        .map(|failure| failure.refusal().to_owned());
    let fate = result.map(|result| result.fate.as_str());
    // A Capture's tree is the value of its one slot, whose name the pinned
    // definition gives.
    if let Some(capture) = recorded
        .captures
        .iter()
        .find(|capture| Some(capture.id().to_string().as_str()) == fate)
    {
        for slot in view.pinned.slots_of(&activation.node) {
            step.outputs
                .push(ShownOutput::slot(recorded, slot, capture.tree())?);
        }
    }
    // A step that reused another's result made no try, and has its values.
    if let Some(resolution) = recorded
        .snapshot
        .iter()
        .find(|record| Some(record.id().to_string().as_str()) == fate)
        .filter(|record| record.id().kind() == giwri_domain::RecordKind::ActivationResolution)
    {
        let body = stored(recorded.content().load(&resolution.digest()))?;
        let slots = giwri_engine::recorded_slot_values(&body)
            .expect("the resolution decoded when the history was read");
        for (slot, value) in slots {
            step.outputs
                .push(ShownOutput::slot(recorded, slot.as_str(), value)?);
        }
    }
    Ok(step)
}

fn activation_id(step: &ShownStep) -> ActivationId {
    let record: RecordId = step
        .record
        .parse()
        .expect("the overlay names an Activation by its record");
    ActivationId::from_uuid(record.as_uuid()).expect("a record identity is a UUIDv7")
}

/// The tries of `step` that one of the run's lineages holds, in order.
fn tries<'a>(recorded: &'a Recorded, view: &InstanceView, step: &ShownStep) -> Vec<&'a Waking> {
    let mut tries = recorded.attempts_at(activation_id(step));
    tries.retain(|waking| {
        view.branches
            .iter()
            .any(|branch| branch.contains(waking.id()))
    });
    tries
}

/// Shows the try numbered `number` instead of the last.
fn choose_try(
    recorded: &Recorded,
    view: &InstanceView,
    step: &mut ShownStep,
    number: u32,
) -> Result<(), GiwriError> {
    let tries = match &step.attempt {
        Some(_) => tries(recorded, view, step),
        None => Vec::new(),
    };
    let index = usize::try_from(number).expect("a u32 fits a usize");
    let Some(waking) = index.checked_sub(1).and_then(|index| tries.get(index)) else {
        return Err(refusal(ExecErrorKind::UnknownTry {
            step: step.step.clone(),
            number,
            made: tries.len(),
        }));
    };
    step.show_try(recorded, waking, index, tries.len())
}

impl ShownStep {
    /// Makes this step's outputs those of `waking`, its try `number`.
    fn show_try(
        &mut self,
        recorded: &Recorded,
        waking: &Waking,
        number: usize,
        made: usize,
    ) -> Result<(), GiwriError> {
        let id: WakingId = waking.waking();
        let evidence = recorded.evidence_of(id);
        self.attempt = Some(ShownTry {
            number,
            made,
            waking: id.typed().to_string(),
            disposition: evidence.map(|evidence| evidence.disposition().key().to_owned()),
            detail: evidence
                .and_then(giwri_engine::WakingResultEvidence::detail)
                .map(|detail| detail.keyword().to_owned()),
            exit_code: evidence.and_then(giwri_engine::WakingResultEvidence::exit_code),
        });
        self.outputs.clear();
        for slot in evidence.map_or(&[][..], |evidence| evidence.candidates()) {
            self.outputs.push(match slot {
                RecordedSlot::Satisfied { slot, value, .. } => {
                    ShownOutput::slot(recorded, slot.as_str(), *value)?
                }
                RecordedSlot::Unsatisfied { slot, failure } => ShownOutput {
                    name: slot.to_string(),
                    slot: true,
                    not_kept: Some((*failure).to_owned()),
                    ..ShownOutput::default()
                },
            });
        }
        // A try that never reported may still have left what its streams said.
        let fragment = recorded
            .fragments
            .iter()
            .find(|fragment| fragment.waking() == id);
        let stdio: Option<&StdioFacts> = evidence
            .map(giwri_engine::WakingResultEvidence::stdio)
            .or_else(|| fragment.map(giwri_engine::StdioFragment::stdio));
        if let Some(stdio) = stdio {
            for (name, stream) in [(STDOUT, stdio.stdout()), (STDERR, stdio.stderr())] {
                let mut output = ShownOutput::stream(recorded, name, stream, &self.outputs)?;
                if let Some(evidence) = evidence.filter(|_| stream.head().is_none()) {
                    output.not_kept = Some(attempt_stream_statement(stream, evidence));
                }
                self.outputs.push(output);
            }
        }
        Ok(())
    }
}

/// How many bytes `digest` names, or `None` when the store has none.
fn size(recorded: &Recorded, digest: &ContentDigest) -> Result<Option<u64>, GiwriError> {
    stored(recorded.content().size(digest))
}

impl ShownOutput {
    fn slot(recorded: &Recorded, name: &str, value: ContentDigest) -> Result<Self, GiwriError> {
        let bytes = size(recorded, &value)?;
        Ok(Self {
            name: name.to_owned(),
            slot: true,
            content: Some(value.to_string()),
            bytes: bytes.filter(|_| value.domain() != DigestDomain::Tree),
            not_kept: bytes.is_none().then(|| GONE.to_owned()),
            ..Self::default()
        })
    }

    fn stream(
        recorded: &Recorded,
        name: &str,
        stream: &StreamFact,
        slots: &[Self],
    ) -> Result<Self, GiwriError> {
        let mut output = Self {
            name: name.to_owned(),
            content: stream.head().map(|digest| digest.to_string()),
            tail: stream.tail().map(|digest| digest.to_string()),
            ..Self::default()
        };
        if output.content.is_none() {
            output.not_kept = Some(stream_statement(stream));
            return Ok(output);
        }
        output.value_of = slots
            .iter()
            .find(|slot| slot.content == output.content)
            .map(|slot| slot.name.clone());
        for part in stream.head().iter().chain(&stream.tail()) {
            if size(recorded, part)?.is_none() {
                output.not_kept = Some(GONE.to_owned());
                return Ok(output);
            }
        }
        output.bytes = Some(stream.retained_bytes());
        Ok(output)
    }

    /// The kept value's identity.
    fn value(&self) -> Option<ContentDigest> {
        self.content
            .as_deref()
            .filter(|_| self.not_kept.is_none())
            .map(parsed)
    }

    fn is_directory(&self) -> bool {
        self.value()
            .is_some_and(|value| value.domain() == DigestDomain::Tree)
    }

    fn list_files(&mut self, recorded: &Recorded) -> Result<(), GiwriError> {
        if let Some(tree) = self.value().filter(|_| self.is_directory()) {
            self.files = Some(files(recorded, &tree)?);
        }
        Ok(())
    }

    /// This output as a sentence names it.
    fn spoken(&self) -> String {
        if self.slot {
            format!("slot {}", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// An identity this module wrote as text.
fn parsed(digest: &str) -> ContentDigest {
    digest.parse().expect("the text of a content identity")
}

/// Every file beneath the directory `tree`, by path.
fn files(recorded: &Recorded, tree: &ContentDigest) -> Result<Vec<ShownFile>, GiwriError> {
    let mut found = Vec::new();
    let mut open = vec![(String::new(), *tree)];
    while let Some((prefix, tree)) = open.pop() {
        for entry in stored(recorded.content().load_tree(&tree))?.entries() {
            let path = format!("{prefix}{}", entry.name());
            if entry.child().domain() == DigestDomain::Tree {
                open.push((format!("{path}/"), *entry.child()));
            } else {
                found.push(ShownFile {
                    path,
                    kind: entry.kind().to_string(),
                    content: entry.child().to_string(),
                    bytes: size(recorded, entry.child())?,
                });
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(found)
}

/// The exact bytes of the one value `asked` names.
fn selected(recorded: &Recorded, step: &ShownStep, asked: &Output) -> Result<Shown, GiwriError> {
    let (name, path) = asked.parts();
    let Some(output) = step
        .outputs
        .iter()
        .find(|output| output.slot == asked.is_slot() && output.name == name)
    else {
        return Err(refusal(ExecErrorKind::UnknownOutput {
            step: step.step.clone(),
            output: name.to_owned(),
            outputs: step.outputs.iter().map(ShownOutput::spoken).collect(),
        }));
    };
    let not_kept = |reason: &str| {
        refusal(ExecErrorKind::OutputNotKept {
            step: step.step.clone(),
            output: output.spoken(),
            reason: reason.to_owned(),
        })
    };
    if let Some(reason) = &output.not_kept {
        return Err(not_kept(reason));
    }
    let mut value = output.value().expect("a kept output has its value");
    if let Some(path) = path {
        value = inside(recorded, step, output, value, path)?;
    }
    if value.domain() == DigestDomain::Tree {
        return Err(refusal(ExecErrorKind::OutputIsDirectory {
            step: step.step.clone(),
            output: path.map_or_else(|| name.to_owned(), |path| format!("{name}/{path}")),
            files: files(recorded, &value)?
                .into_iter()
                .map(|file| file.path)
                .collect(),
        }));
    }
    let mut bytes = Vec::new();
    for part in [Some(value), output.tail.as_deref().map(parsed)]
        .into_iter()
        .flatten()
    {
        if size(recorded, &part)?.is_none() {
            return Err(not_kept(GONE));
        }
        bytes.extend(stored(recorded.content().load(&part))?);
    }
    Ok(Shown::Bytes {
        bytes,
        note: output.tail.as_ref().map(|_| GAP),
    })
}

/// What a stream whose middle is missing is accompanied by.
const GAP: &str = "the middle of this stream was not kept; what follows its first part is its end";

/// The value at `path` in the directory `output`.
fn inside(
    recorded: &Recorded,
    step: &ShownStep,
    output: &ShownOutput,
    tree: ContentDigest,
    path: &str,
) -> Result<ContentDigest, GiwriError> {
    let entry = match LogicalPath::new(path) {
        Ok(path) if output.is_directory() => stored(recorded.content().resolve_path(&tree, &path))?,
        _ => None,
    };
    entry.map(|entry| *entry.child()).ok_or_else(|| {
        refusal(ExecErrorKind::UnknownOutputPath {
            step: step.step.clone(),
            output: output.name.clone(),
            path: path.to_owned(),
        })
    })
}

/// A step's own line: its name, how it ended, and the outcomes it gave.
fn headline(step: &ShownStep) -> String {
    let attempt = step.attempt.as_ref();
    let made = attempt.map_or(1, |attempt| attempt.made);
    let ended = match attempt {
        // A try that was followed by another ended in its own way.
        Some(attempt) if attempt.number < made => attempt.disposition.as_ref(),
        _ => step.disposition.as_ref(),
    };
    let mut line = format!("{}  ", step.step);
    line.push_str(match ended {
        Some(disposition) => disposition,
        None => "running or interrupted: no result is recorded",
    });
    let why = attempt.and_then(|attempt| match (attempt.exit_code, &attempt.detail) {
        (Some(0) | None, Some(detail)) => Some(detail.clone()),
        (Some(0) | None, None) => None,
        (Some(code), _) => Some(format!("exit {code}")),
    });
    if let Some(why) = why {
        let _ = write!(line, " ({why})");
    }
    if !step.outcomes.is_empty() {
        let _ = write!(line, "  {}", step.outcomes.join(", "));
    }
    if let Some(attempt) = attempt.filter(|_| made > 1) {
        let _ = write!(line, "  try {} of {made}", attempt.number);
    }
    if step.reused_from.is_some() {
        line.push_str("  reused");
    }
    if !step.members.is_empty() {
        let keys: Vec<String> = step.members.iter().map(|key| escaped(key)).collect();
        let _ = write!(line, "  {} members: {}", keys.len(), keys.join(", "));
    }
    line
}

fn render_steps(run: &RunSteps) -> String {
    let lines: Vec<String> = run
        .steps
        .iter()
        .map(|step| {
            let kept: Vec<String> = step
                .outputs
                .iter()
                .filter(|output| output.not_kept.is_none() && output.value_of.is_none())
                .map(|output| match output.bytes {
                    Some(bytes) => format!("{} ({})", output.name, count(bytes, "byte")),
                    None => format!("{} (directory)", output.name),
                })
                .collect();
            if kept.is_empty() {
                headline(step)
            } else {
                format!("{}  {}", headline(step), kept.join(", "))
            }
        })
        .collect();
    lines.join("\n")
}

fn count(number: u64, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

fn render_step(recorded: &Recorded, step: &ShownStep) -> Result<String, GiwriError> {
    let mut text = headline(step);
    if let Some(detail) = &step.detail {
        let _ = write!(text, "\n\n{}", indented(&escaped(detail)));
    }
    if let Some(source) = &step.reused_from {
        text.push_str("\n\nNothing ran: this step reused an earlier result.");
        if let Some((run, activation)) = producing_run(recorded, source) {
            let _ = write!(
                text,
                " See the step that made it with `giwri show {run} {activation}`."
            );
        }
    }
    if step.outputs.is_empty() {
        text.push_str("\n\nIt kept no output.");
    }
    for output in &step.outputs {
        text.push_str("\n\n");
        render_output(recorded, output, &mut text)?;
    }
    Ok(text)
}

/// The run and the `Activation` that made the resolution `source`. A reuse is
/// recorded only beside its source, so a sound history always holds them.
fn producing_run(recorded: &Recorded, source: &str) -> Option<(RecordId, RecordId)> {
    let resolution = recorded
        .resolutions
        .iter()
        .find(|resolution| resolution.id().to_string() == source)?;
    let activation = recorded
        .activations
        .iter()
        .find(|activation| activation.activation_id() == resolution.activation())?;
    let continuation = recorded
        .continuations
        .iter()
        .find(|continuation| continuation.id() == activation.continuation())?;
    Some((continuation.graph_instance(), activation.id()))
}

fn render_output(
    recorded: &Recorded,
    output: &ShownOutput,
    text: &mut String,
) -> Result<(), GiwriError> {
    text.push_str(&output.spoken());
    if let Some(reason) = &output.not_kept {
        let _ = write!(text, ": not kept: {reason}");
        return Ok(());
    }
    if let Some(slot) = &output.value_of {
        let _ = write!(text, ": the bytes of slot '{slot}'");
        return Ok(());
    }
    if let Some(files) = &output.files {
        render_files(files, text);
        return Ok(());
    }
    let parts: Vec<ContentDigest> = [&output.content, &output.tail]
        .into_iter()
        .flatten()
        .map(|digest| parsed(digest))
        .collect();
    let flag = if output.slot {
        format!("--slot {}", output.name)
    } else {
        format!("--{}", output.name)
    };
    let _ = write!(
        text,
        "  {}",
        count(output.bytes.expect("a kept file has a size"), "byte")
    );
    for (place, part) in parts.iter().enumerate() {
        if place > 0 {
            let _ = write!(text, "\n  … {GAP}");
        }
        let bytes = stored(recorded.content().load(part))?;
        match std::str::from_utf8(&bytes) {
            // One part of a stream may begin or end inside a character.
            Err(_) if parts.len() == 1 => {
                let _ = write!(text, ", not text: {part}");
            }
            _ if bytes.is_empty() => {}
            _ => {
                text.push('\n');
                text.push_str(&printed(&bytes, &flag));
            }
        }
    }
    Ok(())
}

fn render_files(files: &[ShownFile], text: &mut String) {
    let _ = write!(text, "  directory, {}", count(files.len() as u64, "file"));
    for file in files.iter().take(LISTED_FILES) {
        let bytes = file
            .bytes
            .map_or_else(|| GONE.to_owned(), |bytes| count(bytes, "byte"));
        let _ = write!(text, "\n  {}  {bytes}", escaped(&file.path));
    }
    if files.len() > LISTED_FILES {
        let _ = write!(
            text,
            "\n  … {} more; `--json` lists every file",
            files.len() - LISTED_FILES
        );
    }
}

/// The first [`PRINTED_BYTES`] of `bytes`, indented so that no line of them
/// can pass for a line of the report, and how much was left out.
fn printed(bytes: &[u8], flag: &str) -> String {
    let mut end = bytes.len().min(PRINTED_BYTES);
    // Not inside a character: a continuation byte is `10xxxxxx`.
    while end < bytes.len() && bytes[end] & 0xc0 == 0x80 {
        end -= 1;
    }
    let text = String::from_utf8_lossy(&bytes[..end]);
    let mut printed = indented(&escaped(text.strip_suffix('\n').unwrap_or(&text)));
    if end < bytes.len() {
        let _ = write!(
            printed,
            "\n  … {} more; `{flag}` writes all of it",
            count((bytes.len() - end) as u64, "byte")
        );
    }
    printed
}

fn indented(text: &str) -> String {
    format!("  {}", text.replace('\n', "\n  "))
}

/// `text` with everything that could move a terminal's cursor, change its
/// state or reorder its line spelled out.
fn escaped(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        let reorders = matches!(
            character,
            '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        );
        if reorders || (character.is_control() && !matches!(character, '\n' | '\t')) {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::super::tests::{LINEAR, awaken, project, reopen};
    use super::*;

    /// A try that never reported may have left part of what it said, and that
    /// is shown for what it is: the step has no result.
    #[test]
    fn an_interrupted_try_shows_the_fragment_it_left() {
        use giwri_engine::{CaptureRetention, StdioFragment};

        let (root, ritual) = project(LINEAR);
        assert!(awaken(root.path(), &ritual, &[]));
        let mut reopened = reopen(root.path());
        let recorded = &mut reopened.recorded;
        let said = recorded.evidence[0].stdio().stdout().mode();
        assert_eq!(said, CaptureRetention::Diagnostic);
        // Any stored value will do as what the stream said.
        let waking = recorded.wakings[0].waking();
        let content = recorded.snapshot[0].digest();
        let stream = StreamFact::new(said, false, false, 9, 131_072, Some(content), None);
        recorded.evidence.clear();
        recorded.fragments.push(StdioFragment::new(
            RecordId::generate(giwri_domain::RecordKind::StdioFragment),
            waking,
            &StdioFacts::new(StreamFact::undrained(), stream),
        ));

        let mut step = ShownStep::settled("activation:1", "build", "");
        step.show_try(recorded, &recorded.wakings[0], 1, 1).unwrap();
        assert_eq!(step.attempt.as_ref().unwrap().disposition, None);
        assert_eq!(
            headline(&step),
            "build  running or interrupted: no result is recorded"
        );
        assert!(step.outputs[0].not_kept.is_some());
        assert_eq!(step.outputs[1].bytes, Some(9));
    }

    /// The cut is between characters, and says how much follows it.
    #[test]
    fn a_long_value_is_cut_between_characters() {
        let text = format!("{}é tail", "x".repeat(PRINTED_BYTES - 1));
        let printed = printed(text.as_bytes(), "--stdout");
        let (kept, rest) = printed.split_once("\n  … ").unwrap();
        assert_eq!(kept.len(), "  ".len() + PRINTED_BYTES - 1);
        assert_eq!(rest, "7 bytes more; `--stdout` writes all of it");
    }

    #[test]
    fn what_could_drive_or_reorder_a_terminal_is_spelled_out() {
        assert_eq!(
            escaped("a\tb\nc\r\u{7}\u{9b}2J\u{202e}é"),
            "a\tb\nc\\r\\u{7}\\u{9b}2J\\u{202e}é"
        );
    }

    #[test]
    fn a_long_directory_is_cut_and_a_missing_file_says_so() {
        let file = |number: usize| ShownFile {
            path: format!("f{number:03}"),
            kind: "file".to_owned(),
            content: String::new(),
            bytes: (number > 0).then_some(1),
        };
        let mut text = String::new();
        render_files(&(0..=LISTED_FILES).map(file).collect::<Vec<_>>(), &mut text);
        assert!(text.starts_with(&format!(
            "  directory, 201 files\n  f000  {GONE}\n  f001  1 byte\n"
        )));
        assert!(text.ends_with("\n  f199  1 byte\n  … 1 more; `--json` lists every file"));
    }
}
