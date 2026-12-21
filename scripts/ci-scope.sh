#!/usr/bin/env bash
# Decide whether this CI run is the light set or the full suite (#1047), and for the light set,
# which crates to build and test.
#
# Usage: scripts/ci-scope.sh [output-file]
#
# Appends five lines to the output file ($GITHUB_OUTPUT in CI; stdout when none is given):
#   mode=light|full
#   crates=<package names, space separated>      the light set's crates; empty for full
#   doc_crates=<the ones with a library target>  for `cargo test --doc`; empty for full
#   reason=<one sentence>
#   count=<the number of crates in the light set; 0 for full> (#1448: the review gate reads it from a step name)
# and prints what it found (the changed files and the crate list) for the job log.
#
# Inputs, from the environment:
#   CI_SCOPE_EVENT    github.event_name
#   CI_SCOPE_REF      github.ref
#   CI_SCOPE_MESSAGE  the pushed head commit's message
#   CI_SCOPE_BASE     the branch to diff against (default origin/feat/audit-report-export)
#
# The light set is only for a push to a cloud builder branch (`claude/**` or `cloud/**`), a
# dispatch with scope=light on `agent/**` (#1448) and a pull request push, whose ref is
# `refs/pull/<number>/merge` and whose base is the PR's base branch (#1529). Its
# crates are every workspace crate with a file changed since the merge base with the
# integration branch, every crate that depends on one of them (through normal and build
# dependencies, transitively) and every crate whose tests use one of them (a dev-dependency).
# A changed file outside the crates counts for each crate whose files name it (its path, its file
# name or its top folder as a quoted string), because tests read docs, scripts and fixtures
# by path.
#
# Fail closed: the answer is the full suite whenever the light set cannot be worked out. That is
# any other event or branch, the `[full ci]` marker in the commit message, a missing base or
# merge base, no change at all, a manifest cargo cannot read, a file under crates/ or tools/
# that is in no crate and any file that changes what every build or CI job runs (the root
# Cargo files, the toolchain pin, lint and deny config, .cargo/, .config/, .github/, the
# scripts/ci-* scripts and any file the CI workflow names). An unexpected error also gives the
# full suite: nothing is written until the whole answer is known, and every failure path writes
# mode=full. The script exits 0 on every path it controls, so the job only fails if bash itself
# does; then the workflow, seeing no `light`, runs the full suite.
#
# Reads only the checkout and the workspace manifests (`cargo metadata --no-deps --offline`):
# no network, no build.

set -uo pipefail

out="${1:-/dev/stdout}"
base_ref="${CI_SCOPE_BASE:-origin/feat/audit-report-export}"
event="${CI_SCOPE_EVENT:-}"
ref="${CI_SCOPE_REF:-}"
message="${CI_SCOPE_MESSAGE:-}"
input="${CI_SCOPE_INPUT:-}"
workflow=".github/workflows/ci.yml"

emit() { # mode crates doc_crates reason
  local reason
  reason="$(printf '%s' "$4" | tr '\r\n' '  ')"
  local count=0
  [ -z "$2" ] || count="$(printf '%s\n' $2 | wc -l | tr -d ' ')"
  echo "CI scope: $1. $reason"
  if [ "$1" = light ]; then
    echo "Crates to build and test: ${2:-(none)}"
    echo "Crates with doctests: ${3:-(none)}"
    echo "Crate count: $count"
  fi
  printf 'mode=%s\ncrates=%s\ndoc_crates=%s\nreason=%s\ncount=%s\n' "$1" "$2" "$3" "$reason" "$count" >> "$out"
}
full() { emit full "" "" "Full suite: $1"; exit 0; }

# --- event, branch and marker: anything but a plain push to a cloud builder branch is full ---
# An agent branch (agent/**) gets the light set only from a dispatch with the exact input scope=light
# (publish asks for it). The commit message is never read there: builders write those messages, so a
# [full ci] marker would let a builder choose its own cost. A hand-started run defaults to full.
# scope=light on any other ref, or on any other event, is ignored.
agent_light=no
if [ "$input" = light ]; then
  case "$event:$ref" in
    workflow_dispatch:refs/heads/agent/?*) agent_light=yes ;;
    *) full "scope=light is only honoured for a dispatch on an agent/** branch, not '${event:-unknown}' on ${ref:-no ref}." ;;
  esac
fi
# A pull request push (#1529; the workflow starts no pull_request run for a label): the light set on
# the PR's merge ref, nothing else. The full suite runs on the merge gate's branch, after a merge and
# by hand, and a paid review of a head that is not an agent's still requires it at the head.
pr_light=no
if [ "$agent_light" = no ] && [ "$event" = pull_request ]; then
  case "$ref" in
    refs/pull/*/merge)
      number="${ref#refs/pull/}"; number="${number%/merge}"
      case "$number" in
        '' | *[!0-9]*) full "$ref is not a pull request's merge ref (refs/pull/<number>/merge)." ;;
      esac
      pr_light=yes ;;
    *) full "$ref is not a pull request's merge ref (refs/pull/<number>/merge)." ;;
  esac
fi
if [ "$agent_light" = no ] && [ "$pr_light" = no ]; then
  [ "$event" = push ] || full "this is a '${event:-unknown}' run, not a push or a pull request."
  case "$ref" in
    refs/heads/claude/?* | refs/heads/cloud/?*) ;;
    *) full "$ref is not a cloud builder branch (claude/** or cloud/**)." ;;
  esac
  case "$(printf '%s' "$message" | tr '[:upper:]' '[:lower:]')" in
    *'[full ci]'*) full "the pushed commit's message asks for it with [full ci]." ;;
  esac
fi

# --- the changed files since the merge base ---
root="$(git rev-parse --show-toplevel 2>/dev/null)" || full "this is not a git checkout."
cd "$root" || full "cannot enter the checkout at $root."
root="$(pwd -P)"
git rev-parse --verify --quiet "$base_ref^{commit}" > /dev/null \
  || full "the base $base_ref is not in the checkout."
merge_base="$(git merge-base "$base_ref" HEAD 2>/dev/null)" \
  || full "no merge base between $base_ref and HEAD."
list="$(mktemp "${TMPDIR:-/tmp}/ci-scope.XXXXXX")" || full "cannot make a temp file."
if ! git diff --name-only --no-renames -z "$merge_base" HEAD > "$list" 2>/dev/null; then
  rm -f "$list"
  full "git diff against the merge base failed."
fi
changed=()
while IFS= read -r -d '' path; do
  changed+=("$path")
done < "$list"
rm -f "$list"
[ "${#changed[@]}" -gt 0 ] || full "no file changed since the merge base ${merge_base:0:12}."

echo "Merge base with $base_ref: $merge_base"
echo "Changed files (${#changed[@]}):"
printf '  %s\n' "${changed[@]:0:300}"
[ "${#changed[@]}" -le 300 ] || echo "  ... and $(( ${#changed[@]} - 300 )) more"

# --- the workspace: members, their folders and their library targets ---
meta="$(cargo metadata --no-deps --offline --format-version 1 2>/dev/null)" \
  || full "cargo cannot read the workspace manifests."
ws_root="$(printf '%s' "$meta" | jq -r '.workspace_root' 2>/dev/null)" \
  || full "cargo metadata gave no workspace root."
[ -n "$ws_root" ] && [ "$(cd "$ws_root" 2>/dev/null && pwd -P)" = "$root" ] \
  || full "the Cargo workspace root is not the root of the checkout."
names=()
dirs=()
while IFS=$'\t' read -r name dir; do
  case "$name" in
    '' | *[!A-Za-z0-9_-]*) full "a workspace package name is not a plain crate name: '$name'." ;;
  esac
  names+=("$name")
  dirs+=("$dir")
done < <(printf '%s' "$meta" | jq -r '.workspace_root as $r
  | .packages[] | [.name, (.manifest_path | ltrimstr($r + "/") | rtrimstr("/Cargo.toml"))] | @tsv')
[ "${#names[@]}" -gt 0 ] || full "cargo metadata listed no workspace package."

# The crate whose folder holds a path (the longest folder wins), or nothing.
crate_of() {
  local best="" best_len=0 i
  for i in "${!dirs[@]}"; do
    case "$1" in
      "${dirs[$i]}"/*)
        if [ "${#dirs[$i]}" -gt "$best_len" ]; then
          best="${names[$i]}"
          best_len="${#dirs[$i]}"
        fi
        ;;
    esac
  done
  printf '%s' "$best"
}

# --- each changed file: its crate, the crates that name it or the full suite ---
direct=()
for path in "${changed[@]}"; do
  case "$path" in
    Cargo.toml | Cargo.lock | rust-toolchain.toml | rust-toolchain | clippy.toml | .clippy.toml \
      | rustfmt.toml | .rustfmt.toml | deny.toml | .cargo/* | .config/* | .github/* | scripts/ci-*)
      full "$path changes what every build or CI job runs." ;;
  esac
  if [ -f "$workflow" ] && grep -qF -- "$path" "$workflow"; then
    full "$path is named by $workflow."
  fi
  crate="$(crate_of "$path")"
  if [ -n "$crate" ]; then
    direct+=("$crate")
    continue
  fi
  case "$path" in
    crates/* | tools/*) full "$path is under crates/ or tools/ but in no workspace crate." ;;
  esac
  terms=(-e "$path" -e "${path##*/}")
  case "$path" in
    */*) terms+=(-e "\"${path%%/*}\"") ;;
  esac
  readers=()
  hits="$(git grep -l -F "${terms[@]}" -- "${dirs[@]}" 2>/dev/null)"
  grep_status=$?
  [ "$grep_status" -le 1 ] || full "searching the crates for $path failed."
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    reader="$(crate_of "$hit")"
    [ -n "$reader" ] && readers+=("$reader")
  done <<< "$hits"
  if [ "${#readers[@]}" -gt 0 ]; then
    readers_sorted="$(printf '%s\n' "${readers[@]}" | sort -u | tr '\n' ' ')"
    echo "  $path is named by: ${readers_sorted% }"
    direct+=("${readers[@]}")
  else
    echo "  $path is named by no crate"
  fi
done

if [ "${#direct[@]}" -eq 0 ]; then
  # An agent round that reaches no crate tested nothing: the review cannot tell it from a real light
  # run, so it gets the full suite (#1448). A cloud branch keeps its old answer.
  [ "$agent_light" != yes ] || full "no crate has a changed file or names one, so a light set would test nothing on an agent branch."
  emit light "" "" "Light set: no crate has a changed file or names one, so no crate tests run."
  exit 0
fi

# --- dependents: through normal and build dependencies transitively, then one dev hop ---
direct_json="$(printf '%s\n' "${direct[@]}" | sort -u | jq -R . | jq -sc .)" \
  || full "could not list the changed crates."
echo "Crates changed directly: $(printf '%s' "$direct_json" | jq -r 'join(" ")')"
sets="$(printf '%s' "$meta" | jq -r --argjson changed "$direct_json" '
  [.packages[] | {name,
    lib: any(.targets[].kind[]; . == "lib" or . == "rlib" or . == "dylib" or . == "proc-macro"),
    deps: [.dependencies[] | select(.path != null) | {name, dev: (.kind == "dev")}]}] as $pkgs
  | def uses($set; $dev): [$pkgs[] | select(any(.deps[]; .dev == $dev and (.name as $n | any($set[]; . == $n)))) | .name];
    def grow($set): ($set + uses($set; false) | unique) as $next
      | if ($next | length) == ($set | length) then $set else grow($next) end;
  grow($changed) as $libs
  | ($libs + uses($libs; true) | unique) as $tested
  | [$tested | join(" "), ([$pkgs[] | select(.lib and (.name as $n | any($tested[]; . == $n))) | .name] | sort | join(" "))]
  | @tsv' 2>/dev/null)" || full "could not work out the dependent crates."
IFS=$'\t' read -r tested doc_tested <<< "$sets"
[ -n "$tested" ] || full "the dependent crate list came out empty."
count="$(printf '%s\n' $tested | wc -l | tr -d ' ')"
emit light "$tested" "${doc_tested:-}" \
  "Light set: ${#changed[@]} changed files reach $count crates (the changed ones, their dependents and the tests that use them)."
