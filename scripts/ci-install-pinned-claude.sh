#!/usr/bin/env bash
# Install the Claude Code of the workflows' pin into a new folder, for the "Isolation test" job of
# .github/workflows/script-tests.yml. Tested by scripts/test-ci-install-pinned-claude.sh.
#
#   scripts/ci-install-pinned-claude.sh <workflow file> <new folder>
#
# Reads CLAUDE_CODE_VERSION from the workflow file (agent-build.yml, the pin the agent build installs)
# and refuses anything that is not one exact version x.y.z: a range, a tag such as latest, a prefix,
# a prerelease, an empty value, no line or two lines. Then installs exactly that version with
# `npm install --prefix <new folder> --ignore-scripts` (no global install, no lifecycle script of any
# package), then runs the one script the package needs itself, install.cjs, its own postinstall, which
# puts the native binary in place (measured: with --ignore-scripts alone claude does not start). Then checks that the installed claude reports exactly that version, and,
# on GitHub Actions, writes CLAUDE_BIN=<path> to GITHUB_ENV for the next step. The folder must not
# exist: an older install is never reused. Downloads one npm package; needs no secret.
# Kept to bash 3.2.
set -eu

if [ "$#" -ne 2 ]; then
  echo "usage: $0 <workflow file> <new folder>" >&2
  exit 2
fi
wf="$1"
prefix="$2"
[ -f "$wf" ] || { echo "ci-install-pinned-claude: $wf is not a file" >&2; exit 1; }

lines="$(sed -n 's/^  CLAUDE_CODE_VERSION: "\(.*\)"$/\1/p' "$wf")"
count="$(printf '%s' "$lines" | grep -c '' || true)"
if [ -z "$lines" ] || [ "$count" -ne 1 ]; then
  echo "ci-install-pinned-claude: want exactly one CLAUDE_CODE_VERSION line in $wf, found $count" >&2
  exit 1
fi
pin="$lines"
if ! printf '%s\n' "$pin" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'; then
  echo "ci-install-pinned-claude: CLAUDE_CODE_VERSION '$pin' is not one exact version (x.y.z); refusing to install it" >&2
  exit 1
fi
if [ -e "$prefix" ]; then
  echo "ci-install-pinned-claude: $prefix already exists; the install goes into a new folder" >&2
  exit 1
fi

echo "Installing @anthropic-ai/claude-code@$pin into $prefix"
npm install --prefix "$prefix" --ignore-scripts --no-audit --no-fund "@anthropic-ai/claude-code@$pin"
pkg="$prefix/node_modules/@anthropic-ai/claude-code"
[ -f "$pkg/install.cjs" ] || { echo "ci-install-pinned-claude: $pkg/install.cjs is missing after the install" >&2; exit 1; }
node "$pkg/install.cjs"
bin="$prefix/node_modules/.bin/claude"
[ -x "$bin" ] || { echo "ci-install-pinned-claude: $bin is missing after the install" >&2; exit 1; }
installed="$("$bin" --version)"
echo "claude --version: $installed"
if [ "$installed" != "$pin (Claude Code)" ]; then
  echo "ci-install-pinned-claude: installed '$installed', expected '$pin (Claude Code)'" >&2
  exit 1
fi
if [ -n "${GITHUB_ENV:-}" ]; then
  echo "CLAUDE_BIN=$bin" >> "$GITHUB_ENV"
fi
echo "ok: Claude Code $pin at $bin"
