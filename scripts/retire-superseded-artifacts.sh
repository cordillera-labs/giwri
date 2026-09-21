#!/usr/bin/env bash
# Retire the Actions artifacts that a newer upload has superseded.
#
# An artifact name is a rolling slot: every run that uploads that name replaces
# what the name means, and the copy from three runs ago is dead weight. So the
# newest artifact of each name stays and the older ones go.
#
# A `release/<version>` branch is the exception. It names a version that stays
# referenceable, so its artifact stays whatever supersedes it. `release/latest`
# is NOT such a branch: it is the rolling channel, and its artifact is superseded
# by the next build on the same channel.
#
# This exists because artifacts accumulated: 118 packages reached 458 MB and
# exhausted the account-wide Actions storage quota. That quota is shared, so the
# upload step of every workflow in every repository on the account then failed
# whatever the workflow's own result was. Retention alone does not hold it — the
# default is 90 days, and the quota filled in three weeks.
#
# Usage: retire-superseded-artifacts.sh <name-prefix> [<name-prefix> ...]
#
# Requires `gh` authenticated with `actions: write`, and GITHUB_REPOSITORY set.

set -euo pipefail

if [ "$#" -eq 0 ]; then
    echo "usage: $0 <name-prefix> [<name-prefix> ...]" >&2
    exit 2
fi

: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY must be set}"

# Written to a file rather than piped, so the counters below stay in this shell
# rather than in a subshell a pipeline would create.
inventory="$(mktemp)"
trap 'rm -f "$inventory"' EXIT

# Newest first, so the first row of each name is the one to keep.
gh api --paginate "repos/${GITHUB_REPOSITORY}/actions/artifacts?per_page=100" \
    --jq '.artifacts[]
          | select(.expired == false)
          | "\(.created_at)\t\(.id)\t\(.name)\t\(.workflow_run.head_branch)"' \
    | sort -r > "$inventory"

retired=0
kept_newest=0
kept_release=0

for prefix in "$@"; do
    seen=""
    while IFS=$'\t' read -r created artifact_id name branch; do
        case "$name" in
            "${prefix}"*) ;;
            *) continue ;;
        esac

        case "$branch" in
            # The rolling channel is a development channel, so it is listed
            # before the versioned pattern that would otherwise match it.
            release/latest) ;;
            release/*)
                kept_release=$((kept_release + 1))
                continue
                ;;
        esac

        # The inventory is newest first, so the first row for a name is the
        # current occupant of that slot.
        case " ${seen} " in
            *" ${name} "*) ;;
            *)
                seen="${seen} ${name}"
                kept_newest=$((kept_newest + 1))
                continue
                ;;
        esac

        # A delete that fails does not fail the caller. The new artifact is
        # already uploaded by this point; a stale one costs storage rather than
        # correctness, and failing here would report a fault that did not happen.
        if gh api -X DELETE \
            "repos/${GITHUB_REPOSITORY}/actions/artifacts/${artifact_id}" >/dev/null 2>&1; then
            retired=$((retired + 1))
        else
            echo "::warning title=Artifact not retired::Could not delete ${name} (${artifact_id}) built from ${branch}."
        fi
    done < "$inventory"
done

echo "Retired ${retired} superseded artifact(s); kept ${kept_newest} current and ${kept_release} versioned release artifact(s)."
