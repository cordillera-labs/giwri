# Plan: Invoke Rituals and explain the project workflow

**Date:** 2026-12-07
**Status:** In Progress
**Scope:** Replace the `awaken` CLI command with `invoke`, and explain Capture, private Waking views, and explicit publication in the CLI help and current instructions.
**Does not implement:** Changes to Capture, sandboxing, publishing, state layout, recorded identities, or execution behavior.

The user explicitly chose to replace `awaken` outright on 2026-12-07. A Ritual is invoked; a Waking is an individual Summon execution. Do not provide an `awaken` compatibility alias. Preserve historical names of internal functions and recorded data where they are not user-facing command vocabulary; changing implementation identifiers or history is not necessary to rename the CLI.

The dogfood session exposed a discoverability failure: command help does not say admission captures the initialized project and materializes private Waking views. Clarify the Capture grant, exclusion of `.git`, publication boundary, and how to inspect outcomes, without implying that filesystem isolation restricts network effects.

## Step 1: tests first

- [x] Add CLI parsing/help tests proving `invoke` works, `awaken` is rejected, existing options are unchanged, and the project workflow is discoverable. The focused test failed before implementation because `invoke` was not recognized.

## Step 2: implementation

- [x] Replace the public CLI command spelling, retain the execution behavior and protocol semantics, and correct user-facing references and runnable examples.
- [x] Update help, getting-started guidance and glossary; distinguish invocations from Wakings. All 30 CLI parser tests passed, including rejection of `awaken`.

## Step 3: validation

- [ ] Run repository architecture checks, formatting, pedantic Clippy with warnings denied, the complete workspace test suite as appropriate, and `scripts/coverage.sh`, fixing failures before marking complete.

The overlapping project-state guidance and presentation work is tracked in
`agent-plans/2026-12-08-human-cli-presentation-and-ritual-contract-status.md`.
Keep this plan In Progress until its shared repository validation is complete;
do not duplicate the validation checklist here.
