# Terminology design principle

**Status:** accepted documentation/style principle  
**Scope:** deciding when GIWRI should introduce project-specific or lore-derived vocabulary into the public technical surface

GIWRI already has a substantial vocabulary. Some of it is intentionally unusual because the unusual term protects a distinction that common software terminology tends to collapse. Other concepts are best served by ordinary engineering language.

The rule is:

> **GIWRI terminology should be weird only when the weirdness protects a useful distinction. Familiar engineering concepts keep familiar names.**

Equivalently:

> **Lore terminology earns its place by protecting a useful semantic distinction. Familiar engineering concepts keep familiar names when those names are already precise.**

This is not a ban on humor or setting language. It is a vocabulary-budget rule for the actual tool, schema, CLI, and normative architecture.

## Terms that earn their cost

Project-specific terms are justified when they make otherwise easy-to-confuse operations or identities visibly different.

Examples include:

- **Summon / Activation / Waking** — declared executable template, semantic visit, and physical attempt are distinct things. Calling all three a task/run/job would obscure retry, reuse, and recurrence semantics.
- **Grimoire / RitualRevision / Bloodline / Scion / TetherResolution** — GIWRI's workflow-history authority model is not Git's branch and revision-pointer semantics. The vocabulary discourages accidental import of the wrong authority assumptions.
- **Vigil** — a durable human/authority waiting boundary is more specific than a generic pause.
- the persistence/state-transition suite **Preserve / Record / Capture / Materialize / Publish** — these deliberately separate operations that other systems often flatten into a single save or write. The terms need not all be lore words; what matters is that the distinction remains explicit.

The metaphor is valuable where it creates a conceptual speed bump against collapsing separate operations.

## Terms that should remain ordinary

Do not rename a familiar primitive merely because an in-universe analogy exists.

Examples that should normally keep ordinary engineering names include:

- Runtime;
- input and output;
- stdin, stdout, stderr;
- bytes, text, JSON, collection, tree;
- capability;
- secret;
- timeout;
- environment;
- process;
- network;
- sandbox.

For example, a Runtime may have a perfectly good lore analogy to aether, but **Runtime** already communicates the intended engineering concept. Calling it Aether would add vocabulary without protecting a new distinction.

## Test for introducing a new GIWRI term

Before introducing a lore-derived or GIWRI-specific public term, ask:

1. Does an ordinary engineering term already describe the concept accurately?
2. Would using the ordinary term encourage readers or implementers to collapse two GIWRI concepts that must remain distinct?
3. Does the new term make an invariant, authority boundary, lifecycle distinction, or identity class easier to remember?
4. Will the term appear often enough that the learning cost is repaid?

If the answer to (1) is yes and the answer to (2) and (3) is no, keep the ordinary term.

## Documentation posture

Normative documents should define project-specific terms precisely on first use and avoid multiplying synonyms. Lore analogies may appear in explanatory prose, examples, or quotations when useful, but they must not silently become a second technical vocabulary.

This document decides *whether* a project-specific term should exist; [`lore.md`](lore.md) governs *how* GIWRI's thematic prose is written once a term does, so the two authorities are complementary and a change to either should be checked against the other.

The goal is a tool that is memorable without becoming a vocabulary exam.
