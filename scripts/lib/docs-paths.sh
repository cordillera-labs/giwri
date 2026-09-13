#!/usr/bin/env bash
# One home for the question "which markdown files does GIWRI treat as
# documentation?", so prose checks share one definition. CI dependency
# classification is intentionally separate: being non-core is not the same
# thing as being documentation.
#
# This file is sourced, not executed. It defines names and does nothing else,
# so it must not set shell options or read arguments: its callers own both.

# The prose set, as git pathspecs: every markdown file the repository rules
# scan. `:(glob)*.md` is root-level only; docs/*.md reaches markdown files at
# every depth under docs/ under git's ordinary pathspec behavior.
# Agent plans are deliberately outside the prose-rule set because they quote
# tools and terminology under discussion.
giwri_docs_pathspecs=(':(glob)*.md' 'docs/*.md')

# Predicate form used by prose-oriented tooling. Agent plans count as prose for
# callers that need that distinction, but design prototypes and application
# source do not: CI gate selection now has its own positive dependency model.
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
