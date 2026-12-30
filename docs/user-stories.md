# GIWRI user stories

**Status:** product/use-case framing  
**Purpose:** explain what GIWRI should make materially easier for real users, and connect those goals to the architecture already defined elsewhere. This document is not a normative execution specification and should not override the technical semantics in the linked architecture documents.

GIWRI is easy to misread as “another workflow manager.” That description misses the main product value.

GIWRI combines several capabilities that are usually split across unrelated tools:

- declarative workflow execution;
- exact immutable input/output state;
- incremental reuse;
- durable execution/provenance history;
- branching and comparison of experimental state;
- preservation of failed and negative evidence;
- versioned workflow definitions and project/data state;
- later archival/tiered physical storage without changing logical identity;
- longitudinal measurement of workflow behavior;
- experimental treatment of the workflow/agent graph itself.

The result is closer to **version control for experimental computation plus an execution engine**, with an empirical research layer over the workflow graph.

The user stories below are intended to answer a practical question:

> **What can a user do with GIWRI that would otherwise be fragile, expensive, difficult to reproduce, or difficult to study?**

---

## User story 1 — Correct an old scientific analysis without reconstructing the entire experiment by hand

### The situation

A researcher performed a large bioinformatics or scientific analysis several years ago.

At the time, the work was reproducible in the informal sense that the necessary pieces existed somewhere:

- raw data on one server;
- large intermediate files on another volume or backup;
- shell commands in terminal history or notes;
- scripts spread across several repositories or directories;
- environment/setup instructions that were mostly complete;
- a final analysis directory containing a mixture of generated data, manually edited files, and copied results;
- perhaps a Git history for some code, but not for the complete experimental state.

Years later, an algorithmic mistake is discovered in one middle step.

The scientific question is straightforward: correct that step and recompute the downstream analysis.

The practical problem is not straightforward. Before any science can happen, someone may spend days or weeks reconstructing the exact state that originally existed:

```text
find the correct raw inputs
find the correct versions of scripts
recover deleted or archived intermediates
reconstruct command-line flags
rebuild tool environments
work out which similarly named output directory was authoritative
verify that intermediate data came from the intended upstream run
avoid accidentally overwriting the historical result while rebuilding it
```

The experiment may be *mostly* preserved while still being extremely expensive to reproduce.

### The GIWRI goal

With GIWRI, the original GraphInstance should permanently connect:

```text
exact Ritual revision
exact project/source state
exact immutable input data
exact resolved Activation inputs
runtime/tool/configuration evidence
intermediate immutable outputs
final outputs
failed/negative evidence where retained
execution provenance
```

The workflow definition and the data states it consumed and produced are therefore part of one inspectable historical graph rather than separate piles of files and scripts.

If the old raw/intermediate payload is too large for the developer's machine, later storage-tier support may allow the payload to be archived remotely while preserving the same logical object identity and provenance. Conceptually, user-facing porcelain may eventually support operations such as:

```text
giwri embalm <logical-object>   # archive/preserve remotely before local eviction
giwri exhume <logical-object>   # restore archived payload locally
```

The exact CLI is not frozen. The architecture requirement is that physical location/tiering must not change logical identity or historical meaning.

### Reanalysis

Suppose step 14 of the old Ritual used an incorrect normalization algorithm.

The desired user experience is approximately:

```text
edit/fix step 14 in the Ritual
run the revised Ritual
```

GIWRI can then determine from immutable dataflow and reuse semantics that:

```text
steps 1–13
    exact inputs + compatible execution semantics
    -> exact reuse where permitted

archived upstream/intermediate data
    not local
    -> storage layer retrieves/verifies as necessary
    -> ordinary Materialize before dependent Waking starts

step 14
    changed execution semantics
    -> execute

steps downstream of 14
    changed resolved inputs
    -> recompute as required

unaffected independent branches
    -> reuse or remain untouched
```

The old flawed result remains preserved as historical evidence. The corrected analysis becomes a new descendant history rather than overwriting what originally occurred.

### User outcome

The researcher spends time correcting the scientific error, not reconstructing the archaeology of the original experiment.

The useful promise is:

> **If the experiment was run through GIWRI and its required payloads remain retained, revisiting it years later should begin from the exact historical computation, not from a folder-reconstruction project.**

### Architecture exercised

This story depends on:

- immutable `ContentDigest` / Merkle state;
- exact resolved Activation inputs;
- definition revision pinning and lineage;
- exact substitution versus forced fresh execution;
- durable `ActivationResolution` history;
- Capture/Record/Materialize separation;
- content identity independent of physical storage location;
- future sparse/archive payload storage;
- retained historical evidence rather than destructive overwrite.

See:

- [`experimental-version-control.md`](experimental-version-control.md)
- [`state-transition-and-dataflow-semantics.md`](state-transition-and-dataflow-semantics.md)
- [`storage-and-execution-view-semantics.md`](storage-and-execution-view-semantics.md)
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md)

---

## User story 2 — Run destructive or highly parallel experiments without turning the working directory into shared mutable chaos

### The situation

An engineer wants to explore many alternatives from one starting project state:

```text
baseline source/project state R0
        |
        +-- implementation A
        +-- implementation B
        +-- implementation C
        +-- ...
        +-- implementation N
```

The alternatives may be produced by coding agents, optimizers, renderers, simulations, parameter sweeps, or ordinary deterministic programs.

In a conventional directory-oriented workflow, parallel alternatives can create substantial operational complexity:

- many copies/worktrees/directories must be managed;
- processes may accidentally share mutable files;
- cleanup can destroy evidence;
- “which directory was the winner?” becomes external bookkeeping;
- intermediate failures may overwrite or contaminate other branches;
- applying the selected result to the real project risks clobbering unrelated work.

### The GIWRI goal

GIWRI captures the starting state as immutable state and gives each mutable branch a private descendant.

```text
              R0
        /      |      \
      R1      R2      R3 ...
```

A branch cannot overwrite its sibling's state because mutable Waking state is private. Recorded descendants become immutable values.

Scoring or selection is ordinary graph computation. A selected result does not automatically change the user's working tree.

Only explicit Publish authority does that:

```text
parallel candidates
        |
score/select
        |
selected immutable R17
        |
Publish [safe | merge | force]
        |
mutable project root
```

Merge/force publication preserves displaced mutable state before destructive mutation.

### User outcome

Parallel experimentation becomes cheap conceptually even when it is wide physically:

> **Generate many descendants, keep the evidence, choose later, and make selection a separate decision from mutation of the real project.**

This is particularly important for agentic engineering, where speculative branches are expected rather than exceptional.

### Architecture exercised

- immutable shared parents;
- private mutable descendants;
- immutable graph dataflow;
- structural deduplication through Merkle state;
- explicit selection as computation;
- Capture/Publish mutable boundary;
- preservation-first `Publish --merge` / `--force`;
- engine-private CAS/history inaccessible to Wakings.

---

## User story 3 — Ask whether an agentic workflow has actually improved over months of operation

### The situation

A team has an agentic engineering workflow that has evolved organically.

It contains structures such as:

```text
planner
  -> parallel implementation agents
  -> cheap evaluator
  -> expensive evaluator
  -> repair loop
  -> fallback branch
  -> retry policies
  -> human gate
```

Over months, the graph changes:

- retry counts increase;
- prompts change;
- evaluators move;
- recovery branches are added;
- model versions change;
- some nodes are renamed or split;
- concurrency and resource policies evolve.

The workflow appears to work, but basic engineering questions are difficult to answer from logs and anecdotes:

- Did latency actually improve after the change?
- Does retry 3 recover anything?
- Which failure classes are worth retrying?
- Is the expensive evaluator buying enough quality to justify its cost?
- Does the repair loop usually converge on pass 1, pass 4, or never?
- Is a fallback branch still used?
- Did exposing prior failed attempts improve success rate or just reduce candidate diversity?
- Did a new model improve quality while increasing variance or cost?

### The GIWRI goal

GIWRI preserves execution evidence at the semantic boundaries needed for longitudinal comparison:

```text
Ritual revision / entity lineage
GraphInstance
Activation
Waking / retry
resolved immutable inputs
outcome
resource/timing evidence
control traversal
reuse/substitution decision
runtime/tool/model/environment cohort
```

Raw observations remain authoritative. Derived metrics can be rebuilt as analysis improves.

The user should be able to inspect cohorts such as:

```text
all executions of exact Ritual revision R37
all executions after evaluator E was moved
all corresponding Summon-lineage observations across R20..R52
model version M1 versus M2
retry=0 versus retry=1 recovery
workstation versus cluster cohorts
faulted versus organic failures
```

### User outcome

Agentic workflow tuning becomes engineering rather than folklore.

> **A graph policy should be defensible with historical evidence instead of surviving because nobody remembers why it was added.**

The user can perform a retrospective over real longitudinal operation before deciding what to change next.

### Architecture exercised

- rich immutable execution evidence;
- run identity separate from comparability fingerprints;
- executor/environment cohorts;
- workflow-definition and graph-entity lineage;
- retry versus revenance distinction;
- exact reuse records;
- raw observations separated from derived analytics.

See:

- [`empirical-agentic-graph-engineering.md`](research/empirical-agentic-graph-engineering.md)
- [`execution-identity-and-environment.md`](execution-identity-and-environment.md)
- [`workflow-definition-lineage.md`](workflow-definition-lineage.md)

---

## User story 4 — Treat the workflow/agent graph itself as the experimental subject

### The situation

Retrospective evidence reveals a question, but observational history cannot settle it.

For example:

- maybe retry 3 is useless, but it is only reached on unusually difficult cases;
- maybe a recovery branch is never used because its triggering failure is rare;
- maybe evaluator placement changes downstream quality;
- maybe twenty stochastic candidates improve quality compared with five, but at unacceptable cost;
- maybe providing failed prior attempts helps repair agents—or anchors them into the same mistakes.

These are causal/experimental questions about the graph architecture itself.

### The GIWRI goal

GIWRI should allow a higher-level research process to create explicit workflow treatments while the execution kernel remains semantically generic.

Examples include:

```text
control Ritual
    retry budget = 3

treatment Ritual
    retry budget = 1
```

or:

```text
control graph
    generator -> evaluator -> reviser

treatment graph
    generator -> reviser -> evaluator
```

or a deterministic fault campaign that exercises a normally rare recovery path.

The resulting executions preserve exact definitions, treatment/fault configuration, workload/input identity, outcome evidence, timing/resources, and traversal.

The analysis layer can then compare matched cohorts without pretending the scheduler itself knows what hypothesis is being tested.

### User outcome

The workflow changes from something that merely executes experiments into something that can **itself be experimentally engineered**.

This is the core EAGE framing:

> **GIWRI is an execution engine in which the workflow itself can be treated as an experimental system.**

A retry count, evaluator placement, recovery edge, recurrence budget, prompt fragment, or fan-out width becomes an engineering claim that can be measured and challenged.

### Architecture exercised

- immutable workflow-definition revisions;
- exact execution pinning;
- descriptive experiment metadata separate from executable configuration;
- reproducible fault campaigns;
- comparable execution cohorts;
- retained raw evidence;
- later simulation/counterfactual analysis outside the kernel.

See [`empirical-agentic-graph-engineering.md`](research/empirical-agentic-graph-engineering.md).

---

## User story 5 — Resume a huge experiment after interruption without turning “resume” into “start over”

### The situation

A scientific or agentic study creates thousands of independent or mapped activations.

```text
2,000 intended activations
1,173 resolved
827 unresolved
```

The workstation reboots, the cluster allocation expires, or the user intentionally stops execution.

A filesystem-oriented workflow may rely on heuristics such as “if output file exists, skip it,” which can become ambiguous after partial writes, changed inputs, or corrupted outputs.

### The GIWRI goal

Resume reconstructs unresolved work from recorded facts under the exact pinned GraphInstance definition.

Completed Activation resolutions remain completed. Failed attempts remain evidence. Interrupted work lacking authoritative terminal records remains unresolved.

For mapped work, recorded expansion membership determines which semantic children exist rather than rerunning a producer and potentially discovering a different collection.

### User outcome

Large studies become interruptible without becoming disposable:

> **Stopping the scheduler does not erase the experiment's completed evidence or require the user to infer completion from directory contents.**

This is both an operational reliability feature and a prerequisite for large longitudinal studies.

---

# The three levels of GIWRI value

These stories can be grouped into three progressively stronger product claims.

## 1. Reproducible experimental computation

GIWRI should make it difficult for experimental state to become ambiguous or accidentally clobbered.

The user gets:

- exact immutable inputs and outputs;
- private mutable execution;
- exact dataflow provenance;
- incremental reuse;
- interruption/resume from recorded facts;
- safe parallel branches;
- explicit working-tree publication;
- long-term storage/tiering without changing logical identity.

The practical promise is:

> **The experiment remains a computation you can return to, not a folder you hope you can reconstruct.**

## 2. Longitudinal workflow engineering

Once execution evidence accumulates, the user can assess the workflow over time:

- latency distributions;
- retry recovery;
- failure classes;
- traversal frequencies;
- branch utility;
- resource/cost distributions;
- reuse effectiveness;
- environment/model cohorts;
- behavior before and after graph revisions.

The workflow becomes an inspectable engineered system with history.

## 3. Empirical Agentic Graph Engineering

Finally, the workflow itself becomes an experimental object.

The user can:

- create treatment graph revisions;
- ablate inherited structure;
- vary retries, recurrence, evaluators, prompts, resources, and fan-out;
- inject controlled failures;
- compare matched execution cohorts;
- eventually simulate counterfactual graph changes;
- test whether inherited workflow complexity has measurable value.

The practice is not merely “observe the workflow.” It is:

> **observe -> characterize -> perturb -> change -> observe again**

---

# Why this is more than another workflow manager

Many tools can schedule a DAG. Many tools can version source code. Many systems can store blobs. Experiment trackers can record selected metadata. Log platforms can aggregate execution logs.

GIWRI's intended value comes from treating these concerns as one causal system:

```text
workflow definition history
        +
exact immutable experimental state
        +
execution/dataflow history
        +
incremental reuse
        +
parallel branch preservation
        +
failed/negative evidence
        +
longitudinal graph measurements
        +
controlled graph experiments
```

That integration matters because experimental reproducibility is not just “the script exists” or “the raw data still exists.” The difficult part years later is recovering the **relationship** among the right scripts, inputs, intermediates, execution decisions, environments, outputs, and historical workflow meaning.

GIWRI's product thesis is that those relationships should be authoritative state created automatically while the experiment runs.

If that thesis works, the user should spend less time performing computational archaeology and more time doing the engineering or science that caused them to reopen the experiment in the first place.

---

# Scope and implementation posture

These are target user outcomes, not a claim that every capability belongs in minimal V1.

Minimal V1 should prove the architecture foundations that make these stories possible:

- immutable local CAS/Merkle state;
- exact execution/dataflow identity;
- private mutable execution views;
- safe Record boundaries;
- exact reuse where declared;
- durable execution/provenance records;
- definition pinning/history;
- engine-private authority boundaries;
- deterministic explanation of why work ran or reused.

Remote archive/tiered storage, distributed history synchronization, rich longitudinal analysis, controlled fault campaigns, cyclic agent control, simulator tooling, and other later capabilities may arrive after V1. Their future semantics should nevertheless be reserved by the architecture rather than retrofitted after incompatible assumptions have hardened.

The canonical semantic sources remain the technical architecture documents; this file exists to keep those mechanisms connected to concrete reasons a user would care.