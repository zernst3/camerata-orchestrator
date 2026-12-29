#!/usr/bin/env bash
# script-test-runner: linux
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
# git repo that carries the repo's .gitignore leaves `git status --porcelain` empty.
#
# Hermetic: every git call runs with no global or system config, no config in the environment, an
# empty home and an empty XDG folder, so a caller's global ignore file, signing or hooks setting
# can neither make the test pass without the .gitignore lines nor fail it for no reason, and
# python runs without PYTHONDONTWRITEBYTECODE and PYTHONPYCACHEPREFIX. A mutant (the .gitignore
# without the byte-code lines, run under a hostile caller setup) must fail. Kept to bash 3.2
# (macOS).
set -u
HERE="$(cd "$(dirname "$0")/.." && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir "$T/empty-home" "$T/empty-xdg"
failures=0
fail() {
  echo "FAIL: $1" >&2
  failures=$((failures + 1))
}

# git with nothing of the caller's: no global, system or environment config, an empty home and XDG
# folder (git reads $XDG_CONFIG_HOME/git/ignore as a global ignore file whatever the config says).
run_git() {
  env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_CONFIG_COUNT -u GIT_CONFIG_PARAMETERS \
    -u GIT_TEMPLATE_DIR \
    GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null \
    HOME="$T/empty-home" XDG_CONFIG_HOME="$T/empty-xdg" \
    git -c user.email=t@example.com -c user.name=t -c commit.gpgsign=false \
    -c core.hooksPath=/dev/null "$@"
}

# check_ignore <gitignore file>: in a fresh throwaway repo that carries only that .gitignore, git
# ignores byte-code at every depth, and importing a python file by path leaves the tree clean.
# Prints a FAIL line per problem; exits non-zero when there is one.
check_ignore() {
  local d bad=0 path
  d="$(mktemp -d "$T/repo.XXXXXX")"
  (
    cd "$d" || exit 1
    run_git init -q . || { echo "FAIL: git init failed" >&2; exit 1; }
    cp "$1" .gitignore
    for path in scripts/__pycache__/x.cpython-314.pyc crates/foo/__pycache__/y.pyc stray.pyc; do
      run_git check-ignore -q "$path" || { echo "FAIL: git does not ignore $path" >&2; bad=1; }
    done
    mkdir scripts
    printf 'VALUE = 1\n' > scripts/mod.py
    run_git add -A && run_git commit -q -m base \
      || { echo "FAIL: the base commit of the throwaway repo failed" >&2; exit 1; }
    # `env -u`: a shell that already sets either variable must not hide the effect.
    env -u PYTHONDONTWRITEBYTECODE -u PYTHONPYCACHEPREFIX python3 -c 'import importlib.util as u; s = u.spec_from_file_location("mod", "scripts/mod.py"); m = u.module_from_spec(s); s.loader.exec_module(m)' \
      || { echo "FAIL: python3 could not import the file" >&2; exit 1; }
    dirty="$(run_git status --porcelain)"
    if [ -n "$dirty" ]; then
      echo "FAIL: importing a python file left the tree dirty: $dirty" >&2
      bad=1
    fi
    exit "$bad"
  )
}

# 1 and 3. The repo's own .gitignore, in a clean throwaway repo.
check_ignore "$HERE/.gitignore" || failures=$((failures + 1))

# 2. Every script test that runs python3 keeps it from writing byte-code.
for f in "$HERE"/scripts/test-*.sh; do
  [ "$f" = "$HERE/scripts/test-python-bytecode.sh" ] && continue
  if grep -q 'python3' "$f" && ! grep -q '^export PYTHONDONTWRITEBYTECODE=1' "$f"; then
    fail "$(basename "$f") runs python3 without 'export PYTHONDONTWRITEBYTECODE=1'"
  fi
done

# 4. The mutant: the .gitignore without the byte-code lines, run under a caller that does everything
#    that could hide the missing lines (a global ignore file through the config, through the
#    environment config and through the XDG default, and a python cache prefix). It must fail.
grep -v -E '^(__pycache__/|\*\.pyc)$' "$HERE/.gitignore" > "$T/gitignore-mutant"
if cmp -s "$HERE/.gitignore" "$T/gitignore-mutant"; then
  fail "the mutant .gitignore equals the real one: the byte-code lines are not where the test looks"
fi
mkdir -p "$T/hostile/git" "$T/hostile/pyc"
printf '__pycache__/\n*.pyc\n' > "$T/hostile/git/ignore"
printf '[core]\n\texcludesFile = %s\n' "$T/hostile/git/ignore" > "$T/hostile/.gitconfig"
if HOME="$T/hostile" XDG_CONFIG_HOME="$T/hostile" PYTHONPYCACHEPREFIX="$T/hostile/pyc" \
  GIT_CONFIG_GLOBAL="$T/hostile/.gitconfig" GIT_CONFIG_COUNT=1 \
  GIT_CONFIG_KEY_0=core.excludesFile GIT_CONFIG_VALUE_0="$T/hostile/git/ignore" \
  check_ignore "$T/gitignore-mutant" > /dev/null 2>&1; then
  fail "the mutant .gitignore (no byte-code lines) passed under a caller's global ignore file"
fi
# The real .gitignore still passes under the same caller.
if ! HOME="$T/hostile" XDG_CONFIG_HOME="$T/hostile" PYTHONPYCACHEPREFIX="$T/hostile/pyc" \
  GIT_CONFIG_GLOBAL="$T/hostile/.gitconfig" GIT_CONFIG_COUNT=1 \
  GIT_CONFIG_KEY_0=core.excludesFile GIT_CONFIG_VALUE_0="$T/hostile/git/ignore" \
  check_ignore "$HERE/.gitignore" > /dev/null 2>&1; then
  fail "the real .gitignore failed under a caller's global ignore file"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-python-bytecode: all checks passed"
