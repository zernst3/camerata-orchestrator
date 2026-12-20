#!/usr/bin/env bash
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
# Then two more checks a parse cannot make (#1458). The graph checks (scripts/check-workflow-graph.rb,
# needs ruby): a `needs:` entry that names no job, a `needs.<job>` or `steps.<id>` that points nowhere,
# an output the job does not declare, an unknown context and a bad expression each fail. And the `govern`
# job of ci.yml must call scripts/ci-govern.sh as its whole `run:` line: `|| true` after it would turn
# every red CI run green. Both have fixtures that must fail, so a checker that accepts everything fails
# here. Files named *.yml and *.yaml are all read (GitHub runs both).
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

graph_one() { # file -> status 0 when the graph checks find nothing; the findings on stderr
  command -v ruby > /dev/null 2>&1 || { echo "the graph checks need ruby" >&2; return 99; }
  ruby "$here/scripts/check-workflow-graph.rb" "$1"
}
# The one place ci-govern.sh may be called from: its whole `run:` line, nothing after it.
govern_call() { # file -> status 0 when every ci-govern.sh call in it is the bare call
  local n
  grep -q 'ci-govern\.sh' "$1" || return 0
  n="$(grep -c 'run: *\./scripts/ci-govern\.sh' "$1" || true)"
  [ "$n" -eq 1 ] || { echo "the govern job must call ./scripts/ci-govern.sh exactly once as a run: line (found $n)" >&2; return 1; }
  grep -Eq '^ +run: \./scripts/ci-govern\.sh *$' "$1" \
    || { echo "the govern call is not the bare \`run: ./scripts/ci-govern.sh\`: anything after it (|| true, a pipe, a second command) can hide a red run" >&2; return 1; }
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
  for f in "$1"/*.yml "$1"/*.yaml; do
    [ -e "$f" ] || continue
    checked=$((checked + 1))
    if ! out="$(parse_one "$f" 2>&1)"; then
      echo "$(basename "$f") does not parse as YAML (GitHub would run it with zero jobs): $(printf '%s' "$out" | head -n 1 | cut -c1-240)" >&2
      return 1
    fi
    if ! out="$(graph_one "$f" 2>&1)"; then
      echo "$(basename "$f") fails the graph checks: $(printf '%s' "$out" | head -n 3 | cut -c1-400)" >&2
      return 1
    fi
    if ! out="$(govern_call "$f" 2>&1)"; then
      echo "$(basename "$f"): $out" >&2
      return 1
    fi
  done
  [ "$checked" -ge 1 ] || { echo "no workflow file found in $1" >&2; return 1; }
}

# a workflow named *.yaml is read too: a broken one fails the folder
mkdir "$tmp/yamlonly"; cp "$tmp/bad.yml" "$tmp/yamlonly/c.yaml"
if check_dir "$tmp/yamlonly" 2> /dev/null; then fail "the self-check: a broken *.yaml file passed (only *.yml is read)"; fi
mkdir "$tmp/yamlgood"; cp "$tmp/good.yml" "$tmp/yamlgood/c.yaml"
check_dir "$tmp/yamlgood" 2> /dev/null || fail "the self-check: a good *.yaml file was refused"
[ "$checked" -eq 1 ] || fail "the self-check: a *.yaml file was not counted"

# the graph checks: each broken fixture must fail with its own message, and the good one must pass
graph_case() { # name expected-message-part sed-expression: the good fixture, broken by the sed expression
  sed "$3" "$tmp/g-good.yml" > "$tmp/g-$1.yml"
  cmp -s "$tmp/g-good.yml" "$tmp/g-$1.yml" && fail "the self-check: graph fixture $1 was not changed from the good one"
  if graph_one "$tmp/g-$1.yml" > "$tmp/g-$1.out" 2>&1; then fail "the self-check: graph fixture $1 passed"; fi
  grep -q -- "$2" "$tmp/g-$1.out" || fail "the self-check: graph fixture $1 failed for another reason: $(head -n 2 "$tmp/g-$1.out")"
}
GOOD_GRAPH='name: g
on:
  workflow_dispatch:
    inputs:
      scope:
        default: full
jobs:
  scope:
    runs-on: x
    outputs:
      mode: ${{ steps.s.outputs.mode }}
    steps:
      - id: s
        run: echo hi
  use:
    needs: scope
    if: ${{ !cancelled() && needs.scope.outputs.mode != '"'"'light'"'"' && inputs.scope == '"'"'full'"'"' }}
    runs-on: x
    steps:
      - run: echo ${{ needs.scope.outputs.mode }}
'
printf '%s' "$GOOD_GRAPH" > "$tmp/g-good.yml"
graph_one "$tmp/g-good.yml" > "$tmp/g-good.out" 2>&1 || fail "the self-check: the good graph fixture failed: $(cat "$tmp/g-good.out")"
graph_case missing-needs 'needs `nope`, which is not a job' 's/needs: scope/needs: [scope, nope]/'
graph_case unlisted-needs 'does not list `scope` in its needs' '/^    needs: scope$/d'
graph_case unknown-output 'is not an output of job `scope`' 's/needs\.scope\.outputs\.mode }}/needs.scope.outputs.nope }}/'
graph_case unknown-step 'names no step id' 's/steps\.s\.outputs\.mode/steps.gone.outputs.mode/'
graph_case unknown-context 'unknown context `foo`' 's/inputs\.scope ==/foo.scope ==/'
graph_case unknown-input 'is declared by no trigger' 's/inputs\.scope ==/inputs.other ==/'
graph_case bad-expression-operand 'bad expression' "s/ && inputs.scope == 'full' }}/ \&\& }}/"
graph_case bad-expression-paren 'bad expression' 's/if: ${{ !cancelled/if: ${{ (!cancelled/'
graph_case bad-expression-quote 'bad expression' "s/!= 'light'/!= 'light/"
graph_case bad-expression-function 'unknown function' 's/!cancelled()/!nothere()/'
graph_case unclosed-expression 'is never closed' 's/echo ${{ needs.scope.outputs.mode }}/echo ${{ needs.scope.outputs.mode/'

# the govern call: the bare line passes; `|| true`, a pipe or a second call fails
GOVERN='jobs:
  govern:
    runs-on: x
    steps:
      - name: Every blocking gate passed
        run: ./scripts/ci-govern.sh
'
printf '%s' "$GOVERN" > "$tmp/gov-good.yml"
govern_call "$tmp/gov-good.yml" > /dev/null 2>&1 || fail "the self-check: the bare govern call was refused"
for suffix in ' || true' ' | tee x' '; true' ' || exit 0'; do
  printf '%s' "${GOVERN%$'\n'}$suffix"$'\n' > "$tmp/gov-bad.yml"
  if govern_call "$tmp/gov-bad.yml" > /dev/null 2>&1; then fail "the self-check: a govern call followed by '$suffix' passed"; fi
done
printf '%s' "${GOVERN}        run: ./scripts/ci-govern.sh
" > "$tmp/gov-twice.yml"
if govern_call "$tmp/gov-twice.yml" > /dev/null 2>&1; then fail "the self-check: two govern calls passed"; fi

# the folder check itself must catch a broken file among good ones
mkdir "$tmp/folder"; cp "$tmp/good.yml" "$tmp/folder/a.yml"; cp "$tmp/bad.yml" "$tmp/folder/b.yml"
if check_dir "$tmp/folder" 2> /dev/null; then fail "the self-check: a folder with a broken workflow file passed"; fi
mkdir "$tmp/empty"
if check_dir "$tmp/empty" 2> /dev/null; then fail "the self-check: a folder with no workflow file passed"; fi

[ -d "$dir" ] || fail "no workflow folder at $dir"
check_dir "$dir" || fail "a workflow file does not parse or fails the graph checks"
echo "OK: ${checked} workflow files parse as YAML"
