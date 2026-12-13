#!/usr/bin/env bash
# Prints a release's CHANGELOG.md section from the subjects of the commits since the last
# release, read from stdin: features (breaking changes included) and fixes, without the
# conventional-commit prefix. docs, ci and chore commits are left out: they do not change
# what users get.
#
# Usage: git log --format=%s v2026.1.0..HEAD | release-notes.sh 2026.2.0 2026-12-13
set -euo pipefail

version="$1"
date="$2"
subjects=$(cat)

section() { # title, pattern
  local lines
  lines=$(grep -E "$2" <<<"$subjects" | sed -E 's/^[a-z]+(\([^)]*\))?!?: */- /' || true)
  if [ -n "$lines" ]; then
    printf '\n### %s\n\n%s\n' "$1" "$lines"
  fi
}

echo "## v$version ($date)"
section Features '^(feat(\([^)]*\))?|[a-z]+(\([^)]*\))?!):'
section Fixes '^fix(\([^)]*\))?:'
