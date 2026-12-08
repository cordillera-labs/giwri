# Plan: Project overview and recent activity

**Date:** 2026-12-07
**Status:** Complete
**Scope:** Make project-state commands orient users with the resolved root, recent invocations, available Ritual documents, and a dedicated Capture classification view.
**Does not implement:** Execution semantics, registry concurrency changes, or changes to durable record identity.

1. [x] Add `giwri capture status` while preserving the existing Capture classification report.
2. [x] Make `giwri status` summarize Capture health, recent GraphInstances, Ritual documents, and the resolved absolute root.
3. [x] Add `giwri list runs|rituals`; bare `invoke` lists Rituals, bare `report` lists recent GraphInstances, and human invoke/report output includes useful GraphInstance IDs.
4. [x] Update CLI help and getting-started docs; project resolution and explicit `--project` precedence are unchanged.
5. [x] Validate command parsing, status output, absent-store behavior, Ritual discovery, CLI compilation, and diff whitespace.

Validation: focused `giwri-cli` unit tests passed; `cargo check -p giwri-cli` and `git diff --check` passed. The full CLI library suite was started but stopped after unrelated execution/overlay tests failed while another workspace-wide test process was running.
