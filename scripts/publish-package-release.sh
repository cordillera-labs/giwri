#!/usr/bin/env bash
# Publish built packages to the GitHub Release their ref names.
#
#   main             -> `continuous`, a prerelease each main build replaces
#   release/<line>   -> `release-<line>`, the distribution build of that line,
#                       replaced by the line's next build
#   release/latest   -> also `v<version>`, when that version has no tag yet
#   v<version> tag   -> that tag's own release
#
# A `v<version>` release is published once, with the version's section of
# CHANGELOG.md as its notes. So moving `release/latest` to a revision with a
# new version releases it, and no tag has to be pushed by hand.
#
# Release files do not count toward the account-wide Actions storage quota,
# which has failed uploads in every repository on the account when full.
#
# Usage: publish-package-release.sh <package> [<package> ...]
#
# Requires `gh` authenticated with `contents: write`, and GITHUB_REPOSITORY,
# GITHUB_REF and GITHUB_SHA set.

set -euo pipefail

if [ "$#" -eq 0 ]; then
    echo "usage: $0 <package> [<package> ...]" >&2
    exit 2
fi

: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY must be set}"
: "${GITHUB_REF:?GITHUB_REF must be set}"
: "${GITHUB_SHA:?GITHUB_SHA must be set}"

repo=(--repo "$GITHUB_REPOSITORY")
notes="Built from ${GITHUB_SHA}."

exists() { gh release view "$1" "${repo[@]}" >/dev/null 2>&1; }

# The version of the first package, as `giwri_<version>-<revision>_<arch>.deb`
# states it.
package_version() {
    local name
    name="$(basename "$1")"
    name="${name#giwri_}"
    echo "${name%-*}"
}

# Print version $1's release notes, or fail when CHANGELOG.md has none.
version_notes() {
    local changes
    changes="$(awk -v heading="## $1" '
        $0 == heading { found = 1; next }
        /^## / { found = 0 }
        found' "${GIWRI_CHANGELOG:-CHANGELOG.md}")"
    if [ -z "${changes//[[:space:]]/}" ]; then
        echo "CHANGELOG.md has no '## $1' section" >&2
        return 1
    fi
    printf '%s\n\n%s\n' "$changes" "$notes"
}

# The version tag this build releases as well, or empty.
release_tag=
release_notes=
release_version() {
    [ -n "$release_tag" ] || return 0
    gh release create "$release_tag" "$@" "${repo[@]}" \
        --target "$GITHUB_SHA" --title "GIWRI ${release_tag}" --latest --notes "$release_notes"
}

case "$GITHUB_REF" in
    refs/heads/main)
        tag=continuous
        title="Continuous build of main"
        channel=(--prerelease)
        ;;
    refs/heads/release/*)
        line="${GITHUB_REF#refs/heads/release/}"
        tag="release-${line//\//-}"
        title="GIWRI ${line}"
        channel=(--latest)
        if [ "$line" = latest ]; then
            version="$(package_version "$1")"
            # A tag without a release is one pushed by hand, whose own build
            # publishes it.
            if gh api "repos/${GITHUB_REPOSITORY}/git/ref/tags/v${version}" >/dev/null 2>&1; then
                echo "v${version} is already tagged; only the rolling package is updated"
            else
                release_notes="$(version_notes "$version")"
                release_tag="v${version}"
            fi
        fi
        ;;
    refs/tags/v*)
        tag="${GITHUB_REF#refs/tags/}"
        if exists "$tag"; then
            echo "release ${tag} is already published; a version is not replaced" >&2
            exit 1
        fi
        version="${tag#v}"
        for package in "$@"; do
            case "$(basename "$package")" in
                "giwri_${version}-"*) ;;
                *)
                    echo "$(basename "$package") is not version ${version}: set the workspace version before tagging" >&2
                    exit 1
                    ;;
            esac
        done
        tagged_notes="$(version_notes "$version")"
        gh release create "$tag" "$@" "${repo[@]}" \
            --verify-tag --title "GIWRI ${tag}" --notes "$tagged_notes"
        exit 0
        ;;
    *)
        echo "${GITHUB_REF} names no release" >&2
        exit 1
        ;;
esac

if ! exists "$tag"; then
    gh release create "$tag" "$@" "${repo[@]}" \
        --target "$GITHUB_SHA" --title "$title" --notes "$notes" "${channel[@]}"
    release_version "$@"
    exit 0
fi

# Rerunning an old build must not put an old package back in the channel.
order="$(gh api "repos/${GITHUB_REPOSITORY}/compare/${tag}...${GITHUB_SHA}" --jq .status)"
if [ "$order" = behind ]; then
    echo "${tag} already holds a newer build than ${GITHUB_SHA}; nothing published"
    exit 0
fi

gh release upload "$tag" "$@" "${repo[@]}" --clobber

# A file name carries the package version, so a version bump leaves the
# previous package beside the new one.
assets="$(gh release view "$tag" "${repo[@]}" --json assets --jq '.assets[].name')"
while IFS= read -r asset; do
    [ -n "$asset" ] || continue
    current=no
    for package in "$@"; do
        [ "$(basename "$package")" != "$asset" ] || current=yes
    done
    [ "$current" = yes ] || gh release delete-asset "$tag" "$asset" "${repo[@]}" --yes
done <<<"$assets"

gh api -X PATCH "repos/${GITHUB_REPOSITORY}/git/refs/tags/${tag}" \
    -f "sha=${GITHUB_SHA}" -F force=true >/dev/null
gh release edit "$tag" "${repo[@]}" --title "$title" --notes "$notes" "${channel[@]}"
release_version "$@"
