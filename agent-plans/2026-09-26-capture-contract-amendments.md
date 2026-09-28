# Capture contract amendments

**Date:** 2026-09-26
**Status:** Complete
**Scope:** Owner-confirmed resolutions of implementation and review findings in the Capture allowlist, unmapped-reporting, and status-classification plans. This note is authoritative where older plan text conflicts with the contracts below; the older review history remains historical context, not implementation direction.

## Refused admission writes no source bytes to CAS

When the effective unmapped policy is refuse, Capture stages payloads in an unlinked temporary file and keeps only object metadata and tree records in memory. If the walk observes any unmapped root, it drops the spool and returns refusal before any source payload or tree is committed to CAS and before any Capture record is admitted. If the walk is clean, the engine commits the staged values child-before-parent and proceeds with ordinary observation recording. This preserves one host traversal without retaining every selected payload in process memory.

This supersedes older descriptions of refusal as CAS-first admission with reclaimable orphan objects, as well as descriptions of staging all payload bytes in memory.

## Ritual bindings are ordinary granted content

giwri.toml is the only project-reserved Capture path. Each [ritual.<alias>].path is ordinary project content and must be included by the effective [capture].include grant. A binding never expands the grant; a binding outside it is a located parse refusal. Its ancestors are traversed only when needed to reach another included node. A Capture Summon must also select the path, so the grant and selection both authorize it.

This supersedes earlier plan text that made Ritual binding paths reserved, automatically captured, or exempt from the explicit grant. Historical exclude_covers_reserved discussion applies only to the fixed giwri.toml manifest.

## Status prunes unrelated unmapped trees

giwri status prunes an Unmapped node rather than listing its subtree. To decide whether an authored exclude beneath such a root matches, it may probe only that exclusion's authored path components. It does not enumerate siblings or read file/link contents. If a component is absent, inaccessible, or cannot be descended, descendant entries remain unknown and are not reported as unmatched. The classifier therefore avoids work proportional to unrelated unmapped trees while retaining the shallowest-unmapped-root report.

This supersedes earlier plan text requiring recursive name-only descent beneath every unmapped directory. Admission continues to prune unmapped roots without any such probes.

## Slice 1 bookkeeping

The Capture boundary-relation slice is complete and landed in commit 8612a0c. Its plan checklist and the parent slice table should record that completion; dependent slices were not blocked on unfinished implementation.
