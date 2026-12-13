#!/usr/bin/env bash
# Prints the next version, YEAR.MINOR.PATCH (AGENTS.md §9), from the last release tag
# and the subjects of the commits since it, read from stdin, one per line.
# A feat (or any breaking change, "type!:") bumps MINOR, a fix bumps PATCH, and a new
# calendar year starts MINOR and PATCH over. Prints nothing when no commit is a feat or
# a fix, so docs, ci and chore merges open no release PR.
# Same rules as the maintainer's other project (leaf), so both version alike.
#
# Usage: git log --format=%s v2026.1.0..HEAD | next-version.sh v2026.1.0 2026
set -euo pipefail

last="${1#v}"
year="$2"
subjects=$(cat)

if grep -qE '^(feat(\([^)]*\))?|[a-z]+(\([^)]*\))?!):' <<<"$subjects"; then
  bump=minor
elif grep -qE '^fix(\([^)]*\))?:' <<<"$subjects"; then
  bump=patch
else
  exit 0
fi

IFS=. read -r last_year minor patch <<<"${last:-$year.0.0}"
if [ "$last_year" != "$year" ]; then
  minor=0
  patch=0
fi
if [ "$bump" = minor ]; then
  minor=$((minor + 1))
  patch=0
else
  patch=$((patch + 1))
fi
echo "$year.$minor.$patch"
