#!/usr/bin/env bash
# One home for the question "which markdown files does GIWRI treat as
# documentation?", so the CI docs-only classifier and the prose rules cannot
# drift apart on the answer.
#
# The question has two consumers that need it in two shapes: scripts/ci-classify.sh
# tests one path at a time (a predicate), and scripts/rules-check.sh hands the
# set to `git grep` (pathspecs). Both shapes are stated here, once, beside each
# other, so a change to one is made in sight of the other.
#
# This file is sourced, not executed. It defines names and does nothing else,
# so it must not set shell options or read arguments: its callers own both.

# The prose set, as git pathspecs: every markdown file the repository rules
# scan.
#
# `:(glob)*.md` is root-level only. The `:(glob)` magic switches git to
# wildmatch with WM_PATHNAME, under which `*` stops at `/`; the default
# pathspec's `*` does not, which is why the second entry is spelled
# `docs/*.md` and already reaches `docs/<sub>/x.md` without a `**`. A glob
# rather than a list of filenames is the point: a markdown file added at the
# repository root later is in scope the day it appears, with nobody having to
# remember to name it here.
#
# `agent-plans/` and `design/prototypes/` are deliberately outside this set:
# plans quote the tools and terminology they discuss, while interactive design
# prototypes are disposable visual references rather than prose subject to the
# repository's documentation rules.
giwri_docs_pathspecs=(':(glob)*.md' 'docs/*.md')

# The same prose set as a predicate over one repository-relative path, plus
# two classes that are safe for the CI fast path even though they are not prose:
# `agent-plans/*.md` and `design/prototypes/**`.
#
# A plan cannot change a build. Likewise, files under design/prototypes/ are
# intentionally isolated interactive design studies and are not inputs to the
# GIWRI core, desktop application, packaging, or tests. Prototype-only changes
# therefore should not spend self-hosted runner time rebuilding and testing the
# core. They still pass through the lightweight repository-rules job; this is
# deliberately a classifier decision rather than an Actions `paths-ignore`,
# because a skipped required workflow can leave its required check pending.
#
# Matching remains extension-scoped for prose at every depth: `docs/x.md` and
# `docs/sub/x.md` alike. Prototype files are path-scoped instead, regardless of
# extension, because HTML/CSS/JS assets are the substance of those studies.
giwri_is_docs_path() {
  local path="$1"
  case "$path" in
    design/prototypes/*) return 0 ;;
    */*)
      case "$path" in
        docs/*.md | agent-plans/*.md) return 0 ;;
        *) return 1 ;;
      esac
      ;;
    *.md) return 0 ;;
    *) return 1 ;;
  esac
}
