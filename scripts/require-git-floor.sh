#!/usr/bin/env bash
# Refuses a host whose Git is too old for the provenance observer's trust
# boundary, before anything expensive is built on it.
#
# crates/giwri-engine/src/git_provenance.rs (ATTRIBUTE_SOURCE_SINCE) records no
# provenance from a Git older than 2.43: below that floor the observer cannot
# tell Git where attributes come from, so it answers nothing rather than let an
# observed repository decide what runs. That is the right answer for the engine
# and the wrong host for its test suite, whose provenance tests exercise the
# observer against the host's real Git and hold it to answering. On such a host
# fourteen of them fail after a full instrumented build, which is a slow and
# misleading way to learn the host is unsuitable. Git is a host requirement
# named here and by bootstrap-dev.sh, the way node is, rather than something CI
# discovers is missing.
set -euo pipefail

floor_major=2
floor_minor=43

if ! command -v git >/dev/null 2>&1; then
  echo "git >= ${floor_major}.${floor_minor} is required and no git was found." >&2
  exit 2
fi

reported="$(git --version)"
version="${reported#git version }"
major="${version%%.*}"
rest="${version#*.}"
minor="${rest%%.*}"
if ! [[ "$major" =~ ^[0-9]+$ && "$minor" =~ ^[0-9]+$ ]]; then
  echo "git >= ${floor_major}.${floor_minor} is required; could not read a version from '${reported}'." >&2
  exit 2
fi
if (( major < floor_major || (major == floor_major && minor < floor_minor) )); then
  echo "git >= ${floor_major}.${floor_minor} is required (the provenance observer's attribute-source floor," >&2
  echo "see crates/giwri-engine/src/git_provenance.rs); this host has ${version}." >&2
  echo "On Ubuntu-derived hosts: sudo add-apt-repository ppa:git-core/ppa && sudo apt-get install git" >&2
  exit 2
fi
