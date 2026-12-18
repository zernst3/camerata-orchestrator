#!/usr/bin/env bash
# Python byte-code must never dirty the working tree (#1385 follow-up). The server's build script
# records `CAMERATA_GIT_DIRTY=1` when `git status --porcelain` is not empty, and a client
# inspection refuses to start on a dirty build. An untracked `scripts/__pycache__/` left by a
# script that imports a python file made every later build dirty, so every click-through that
# starts a client inspection failed with "built with changes that are not committed".
#
#   scripts/test-python-bytecode.sh
#
# Checks: the root .gitignore ignores `__pycache__/` and `*.pyc`; every scripts/test-*.sh that
# runs python3 exports PYTHONDONTWRITEBYTECODE=1; and a real import of a python file in a throwaway
# git repo that carries the repo's .gitignore leaves `git status --porcelain` empty. Kept to bash 3.2
# (macOS).
set -u
HERE="$(cd "$(dirname "$0")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

# 1. The ignore rules, read by git itself (a rule in the wrong place or with the wrong shape fails).
for path in scripts/__pycache__/x.cpython-314.pyc crates/foo/__pycache__/y.pyc stray.pyc; do
  (cd "$HERE" && git check-ignore -q "$path") || fail "git does not ignore $path"
done

# 2. Every script test that runs python3 keeps it from writing byte-code.
for f in "$HERE"/scripts/test-*.sh; do
  [ "$f" = "$HERE/scripts/test-python-bytecode.sh" ] && continue
  if grep -q 'python3' "$f" && ! grep -q '^export PYTHONDONTWRITEBYTECODE=1' "$f"; then
    fail "$(basename "$f") runs python3 without 'export PYTHONDONTWRITEBYTECODE=1'"
  fi
done

# 3. The effect: a python file imported by path, in a repo with this .gitignore, leaves the tree
#    clean. This is what turned a build dirty before the ignore rule.
(
  cd "$T" || exit 1
  git init -q . && git config user.email t@example.com && git config user.name t
  cp "$HERE/.gitignore" .gitignore
  mkdir scripts
  printf 'VALUE = 1\n' > scripts/mod.py
  git add -A && git commit -q -m base
  # `env -u`: a shell that already sets PYTHONDONTWRITEBYTECODE must not hide the effect.
  env -u PYTHONDONTWRITEBYTECODE python3 -c 'import importlib.util as u; s = u.spec_from_file_location("mod", "scripts/mod.py"); m = u.module_from_spec(s); s.loader.exec_module(m)'
  dirty="$(git status --porcelain)"
  if [ -n "$dirty" ]; then
    echo "FAIL: importing a python file left the tree dirty: $dirty" >&2
    exit 1
  fi
) || failures=$((failures + 1))

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-python-bytecode: all checks passed"
