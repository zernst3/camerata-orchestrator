#!/usr/bin/env bash
# script-test-runner: linux
# Every .github/workflows/*.yml must parse as YAML. GitHub reads a file that does not parse as a run
# with ZERO jobs ("This run likely failed because of a workflow file issue"), so a push that broke
# one would fail its checks in a way no job log explains (#1448: an unquoted `run: echo "a: b"` is a
# plain scalar with ": " in it, and the whole of ci.yml stopped parsing).
#
# The parser is ruby's YAML (on the Mac and on the macOS runner), or python3's yaml when ruby is
# missing; with neither the test fails, so it can never pass by not looking. A self-check first
# feeds the parser one file known to be broken and one known to be good: a parser that accepts
# everything (or refuses everything) fails here.
#
# WORKFLOW_DIR (default: this repository's .github/workflows) lets a test point it at a folder.
# Kept to bash 3.2.
set -euo pipefail
# python3 must not write byte-code into the tree (a dirty tree refuses client inspections); every
# script that runs python3 says so (scripts/test-python-bytecode.sh checks it).
export PYTHONDONTWRITEBYTECODE=1
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="${WORKFLOW_DIR:-$here/.github/workflows}"
fail() { echo "FAIL: $1" >&2; exit 1; }

parse_one() { # file -> status 0 when it parses; the parser's complaint on stderr
  if command -v ruby > /dev/null 2>&1; then
    ruby -ryaml -e 'YAML.load_file(ARGV[0])' "$1"
  elif command -v python3 > /dev/null 2>&1 && python3 -c 'import yaml' > /dev/null 2>&1; then
    python3 -c 'import sys, yaml; yaml.safe_load(open(sys.argv[1]))' "$1"
  else
    echo "no YAML parser: install ruby or python3 with yaml" >&2
    return 99
  fi
}

tmp="$(mktemp -d)"
printf 'name: ok\njobs:\n  a:\n    steps:\n      - run: echo hi\n' > "$tmp/good.yml"
printf 'name: bad\njobs:\n  a:\n    steps:\n      - name: x\n        run: echo "Crates in the light set: 4"\n' > "$tmp/bad.yml"
rc=0; parse_one "$tmp/good.yml" > /dev/null 2>&1 || rc=$?
[ "$rc" -ne 99 ] || fail "no YAML parser on this machine"
[ "$rc" -eq 0 ] || fail "the self-check: a good file did not parse"
if parse_one "$tmp/bad.yml" > /dev/null 2>&1; then fail "the self-check: a file with an unquoted ': ' in a plain scalar parsed"; fi

checked=0
check_dir() { # folder -> status 0 when every .yml in it parses; the first complaint on stderr
  local f out
  checked=0
  for f in "$1"/*.yml; do
    [ -e "$f" ] || continue
    checked=$((checked + 1))
    if ! out="$(parse_one "$f" 2>&1)"; then
      echo "$(basename "$f") does not parse as YAML (GitHub would run it with zero jobs): $(printf '%s' "$out" | head -n 1 | cut -c1-240)" >&2
      return 1
    fi
  done
  [ "$checked" -ge 1 ] || { echo "no workflow file found in $1" >&2; return 1; }
}

# the folder check itself must catch a broken file among good ones
mkdir "$tmp/folder"; cp "$tmp/good.yml" "$tmp/folder/a.yml"; cp "$tmp/bad.yml" "$tmp/folder/b.yml"
if check_dir "$tmp/folder" 2> /dev/null; then fail "the self-check: a folder with a broken workflow file passed"; fi
mkdir "$tmp/empty"
if check_dir "$tmp/empty" 2> /dev/null; then fail "the self-check: a folder with no workflow file passed"; fi

[ -d "$dir" ] || fail "no workflow folder at $dir"
check_dir "$dir" || fail "a workflow file does not parse"
echo "OK: ${checked} workflow files parse as YAML"
