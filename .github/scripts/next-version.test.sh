#!/usr/bin/env bash
# Tests next-version.sh and release-notes.sh. Run by CI before any release.
set -euo pipefail
dir=$(dirname "$0")
failures=0

expect() { # description, expected, actual
  if [ "$2" != "$3" ]; then
    echo "FAIL: $1: expected '$2', got '$3'"
    failures=$((failures + 1))
  fi
}

next() { # last tag, year, subjects...
  local last=$1 year=$2
  shift 2
  printf '%s\n' "$@" | bash "$dir/next-version.sh" "$last" "$year"
}

expect "first feat" 2026.1.0 "$(next "" 2026 'feat: overlay')"
expect "first fix" 2026.0.1 "$(next "" 2026 'fix: crash')"
expect "feat bumps minor, resets patch" 2026.4.0 "$(next v2026.3.2 2026 'fix: a' 'feat(ui): b')"
expect "fix bumps patch" 2026.3.3 "$(next v2026.3.2 2026 'fix(render): a' 'docs: b')"
expect "breaking change bumps minor" 2026.4.0 "$(next v2026.3.2 2026 'refactor!: ipc layout')"
expect "new year starts over" 2027.1.0 "$(next v2026.9.4 2027 'feat: a')"
expect "new year fix" 2027.0.1 "$(next v2026.9.4 2027 'fix: a')"
expect "nothing to release" "" "$(next v2026.3.2 2026 'docs: a' 'ci: b' 'chore(release): v2026.3.2')"
expect "feat inside a word is not a feat" "" "$(next v2026.3.2 2026 'docs: feature list')"

notes=$(printf '%s\n' 'feat(ui): font setting' 'fix: crash on resize' 'docs: readme' 'refactor!: ipc layout' \
  | bash "$dir/release-notes.sh" 2026.2.0 2026-12-13)
expected=$(cat <<'NOTES'
## v2026.2.0 (2026-12-13)

### Features

- font setting
- ipc layout

### Fixes

- crash on resize
NOTES
)
expect "release notes" "$expected" "$notes"
expect "notes without fixes" "$(printf '## v2026.1.0 (2026-12-13)\n\n### Features\n\n- a')" \
  "$(printf 'feat: a\n' | bash "$dir/release-notes.sh" 2026.1.0 2026-12-13)"

if [ "$failures" -gt 0 ]; then
  exit 1
fi
echo "release scripts: all tests passed"
