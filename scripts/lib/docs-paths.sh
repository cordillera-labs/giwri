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
# `agent-plans/` is deliberately outside this set: plans quote the tools and
# terminology they discuss, including the banned VCS verb, and a plan cannot
# change any code check's inputs.
giwri_docs_pathspecs=(':(glob)*.md' 'docs/*.md')

# The same set as a predicate over one repository-relative path, plus
# `agent-plans/*.md`. The extra class is the one real difference between the
# two consumers and it is stated here rather than discovered later: a plan is
# prose for the purpose of *what CI needs to run* (nothing in a plan can
# change a build), while it is out of scope for the purpose of *what the prose
# rules read*, for the reason given above.
#
# Matching is extension-scoped at every depth: `docs/x.md` and
# `docs/sub/x.md` alike.
giwri_is_docs_path() {
  local path="$1"
  case "$path" in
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
