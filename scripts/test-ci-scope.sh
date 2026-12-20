#!/usr/bin/env bash
# Shell test for ci-scope.sh (#1047), run in a throwaway repository with a small Cargo workspace
# under a temp folder. Needs git, jq and cargo (cargo only reads the manifests, offline). Leaves
# the temp folder.
#
# The workspace, and the edges the light set follows:
#   a      lib, no workspace deps
#   b      lib, depends on a
#   c      lib, dev-depends on b      (b's change reaches c's tests, not c's dependents)
#   d      lib, depends on c
#   e      bin only, depends on a      (tested, but has no doctests)
#   f      lib, its source names docs/F.md
#   tools/t lib, its source names scripts/other.sh
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
S="$here/ci-scope.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/ci-scope-test.XXXXXX")" && pwd -P)"
repo="$base/repo"
mkdir "$repo"
cd "$repo"
git init -q -b main
git config user.email t@example.test
git config user.name t
fail() { echo "FAIL: $1" >&2; exit 1; }

lib() { # name dir [dependency lines...]
  local name="$1" dir="$2"; shift 2
  mkdir -p "$dir/src"
  { printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n' "$name"; printf '%s\n' "$@"; } > "$dir/Cargo.toml"
  echo "pub fn $name() {}" > "$dir/src/lib.rs"
}
cat > Cargo.toml <<'EOF'
[workspace]
resolver = "2"
members = ["crates/a", "crates/b", "crates/c", "crates/d", "crates/e", "crates/f", "tools/t"]
EOF
lib a crates/a
lib b crates/b '[dependencies]' 'a = { path = "../a" }'
lib c crates/c '[dev-dependencies]' 'b = { path = "../b" }'
lib d crates/d '[dependencies]' 'c = { path = "../c" }'
echo '// notes' > crates/d/src/notes.rs
mkdir -p crates/e/src
printf '[package]\nname = "e"\nversion = "0.1.0"\nedition = "2021"\n[dependencies]\na = { path = "../a" }\n' > crates/e/Cargo.toml
echo 'fn main() {}' > crates/e/src/main.rs
lib f crates/f
echo 'pub const DOC: &str = "docs/F.md";' >> crates/f/src/lib.rs
lib t tools/t
echo 'pub const SCRIPT: &str = "scripts/other.sh";' >> tools/t/src/lib.rs
mkdir -p docs scripts .github/workflows .config
echo f > docs/F.md
echo g > docs/G.md
echo 'echo other' > scripts/other.sh
echo 'echo thing' > scripts/ci-thing.sh
echo 'echo ci-new' > scripts/ci-new.sh
printf 'jobs:\n  x:\n    steps:\n      - run: ./scripts/thing-the-workflow-runs.sh\n' > .github/workflows/ci.yml
echo 'echo used by ci' > scripts/thing-the-workflow-runs.sh
echo '[profile.default]' > .config/nextest.toml
echo '# lock' > Cargo.lock
git add -A
git commit -q -m base
git branch feat/audit-report-export

out="$base/out.txt"
log="$base/log.txt"
# scope EVENT REF [MESSAGE] [BASE]: runs the script and loads mode, crates, doc_crates, reason.
scope() {
  : > "$out"
  CI_SCOPE_EVENT="$1" CI_SCOPE_REF="$2" CI_SCOPE_MESSAGE="${3:-a commit}" \
    CI_SCOPE_BASE="${4:-feat/audit-report-export}" "$S" "$out" > "$log" 2>&1 \
    || fail "ci-scope.sh exited non-zero (it must fail closed by printing mode=full): $(cat "$log")"
  [ "$(grep -c '^mode=' "$out")" = 1 ] || fail "expected exactly one mode line, got: $(cat "$out")"
  mode="$(sed -n 's/^mode=//p' "$out")"
  crates="$(sed -n 's/^crates=//p' "$out")"
  doc_crates="$(sed -n 's/^doc_crates=//p' "$out")"
  reason="$(sed -n 's/^reason=//p' "$out")"
  [ -n "$reason" ] || fail "no reason line: $(cat "$out")"
}
# change BRANCH-SUFFIX: a fresh cloud branch at the base, for the next change.
change() { git checkout -q -B "claude/$1" feat/audit-report-export; }
commit() { git add -A; git commit -q -m "$1"; }
push_scope() { scope push refs/heads/claude/x "${1:-a commit}"; }
want_light() { # crates doc_crates context
  [ "$mode" = light ] || fail "$3: expected light, got $mode ($reason)"
  [ "$crates" = "$1" ] || fail "$3: expected crates '$1', got '$crates'"
  [ "$doc_crates" = "$2" ] || fail "$3: expected doc_crates '$2', got '$doc_crates'"
}
want_full() { # context
  [ "$mode" = full ] || fail "$1: expected full, got $mode (crates '$crates')"
  [ -z "$crates" ] || fail "$1: a full run names no crate list, got '$crates'"
}

# --- crate changes: the crate, the crates that depend on it and the tests that use it ---
change leaf; echo '// x' >> crates/a/src/lib.rs; commit leaf
push_scope
want_light "a b c e" "a b c" "a change in a leaf crate"
grep -q 'a b c e' "$log" || fail "the log does not print the crate list: $(cat "$log")"

change top; echo '// x' >> crates/d/src/lib.rs; commit top
push_scope
want_light "d" "d" "a change in a crate nothing depends on"

change dev; echo '// x' >> crates/c/src/lib.rs; commit dev
push_scope
want_light "c d" "c d" "a change in a dev-dependency target"

change tool; echo '// x' >> tools/t/src/lib.rs; commit tool
push_scope
want_light "t" "t" "a change in a workspace member outside crates/"

change rename; git mv crates/d/src/notes.rs crates/f/src/notes.rs; commit rename
push_scope
want_light "d f" "d f" "a file moved between crates counts for both"

change two; echo '// x' >> crates/f/src/lib.rs; commit one
echo '// y' >> crates/e/src/main.rs; commit two
push_scope
want_light "e f" "f" "every commit since the merge base counts, not only the last"

# --- files outside the crates: the crates that name them, or the full suite ---
change doc; echo more >> docs/F.md; commit doc
push_scope
want_light "f" "f" "a doc a crate names"

change doc2; echo more >> docs/G.md; commit doc2
push_scope
want_light "" "" "a doc no crate names"

change script; echo more >> scripts/other.sh; commit script
push_scope
want_light "t" "t" "a script a crate names"

for path in Cargo.toml Cargo.lock rust-toolchain.toml .config/nextest.toml .github/workflows/ci.yml \
  scripts/ci-thing.sh scripts/ci-new.sh scripts/thing-the-workflow-runs.sh; do
  change global; echo '# x' >> "$path"; commit global
  push_scope
  want_full "a change to $path"
done

change newcrate; mkdir -p crates/zzz; echo x > crates/zzz/new.rs; commit newcrate
push_scope
want_full "a file under crates/ in no workspace member"

change broken; echo 'this is not toml [' >> crates/a/Cargo.toml; commit broken
push_scope
want_full "a manifest cargo cannot read"

# --- branch, event and marker ---
change leaf2; echo '// x' >> crates/a/src/lib.rs; commit leaf2
scope push refs/heads/cloud/x
want_light "a b c e" "a b c" "a cloud/ branch"
for ref in refs/heads/feat/gate-1 refs/heads/feat/audit-report-export refs/heads/main refs/heads/fix/x \
  refs/heads/claudex refs/heads/feat/claude/x refs/tags/claude/x; do
  scope push "$ref"
  want_full "a push to $ref"
done
# a pull request push (#1529): the light set, diffed against the PR's base, the same set a cloud push gets
scope pull_request refs/pull/1/merge
want_light "a b c e" "a b c" "a pull request"
scope pull_request refs/pull/1/merge "Fix the thing [full ci]"
want_light "a b c e" "a b c" "a pull request ([full ci] is read only from a push)"
for ref in refs/heads/claude/x refs/pull/1/head refs/pull//merge refs/pull/1x/merge; do
  scope pull_request "$ref"
  want_full "a pull request on $ref"
done
scope workflow_dispatch refs/heads/claude/x
want_full "a run asked for by hand"
scope "" refs/heads/claude/x
want_full "no event name"
for message in "Fix the thing [full ci]" "Fix the thing

[FULL CI]"; do
  push_scope "$message"
  want_full "the commit message marker"
done

# --- agent branches (#1448): the light set only for a dispatch with scope=light on agent/** ---
agent_scope() { CI_SCOPE_INPUT="${1-light}" scope workflow_dispatch "${2:-refs/heads/agent/story-1}" "${3:-a commit}"; }
change agentleaf; echo '// x' >> crates/a/src/lib.rs; commit agentleaf
agent_scope light
want_light "a b c e" "a b c" "a dispatch with scope=light on an agent branch"
grep -q 'a b c e' "$log" || fail "the agent light run does not print the crate list: $(cat "$log")"
grep -qx 'count=4' "$out" || fail "the agent light run does not write count=4: $(cat "$out")"
grep -qx 'Crate count: 4' "$log" || fail "the agent light run does not print the crate count: $(cat "$log")"
# an empty answer on an agent ref is full, never light with no crate (#1448); a cloud branch keeps its old answer
change agentdoc; echo more >> docs/G.md; commit agentdoc
agent_scope light
want_full "an agent dispatch whose change reaches no crate"
grep -qx 'count=0' "$out" || fail "a full answer does not write count=0: $(cat "$out")"
push_scope
want_light "" "" "a cloud push whose change reaches no crate is still light"
grep -qx 'count=0' "$out" || fail "a light answer with no crate does not write count=0: $(cat "$out")"
git checkout -q -B claude/agentleaf-again feat/audit-report-export; echo '// x' >> crates/a/src/lib.rs; commit leaf-again
git checkout -q -B agent/story-1 claude/agentleaf-again
agent_scope light refs/heads/agent/story-1 "Fix the thing [full ci]"
want_light "a b c e" "a b c" "[full ci] on an agent branch is ignored"
agent_scope light refs/heads/agent/story-1 "Fix the thing

[FULL CI]"
want_light "a b c e" "a b c" "[FULL CI] on an agent branch is ignored"
for input in full "" LIGHT light-ish " light"; do
  agent_scope "$input"
  want_full "an agent dispatch with scope='$input'"
done
for ref in refs/heads/feat/audit-report-export refs/heads/main refs/heads/feat/gate-1 refs/heads/claude/x refs/heads/cloud/x \
  refs/heads/agentx/y refs/heads/agent/ refs/heads/feat/agent/x refs/tags/agent/x refs/pull/1/merge; do
  agent_scope light "$ref"
  want_full "scope=light on $ref"
done
CI_SCOPE_INPUT=light scope push refs/heads/agent/story-1
want_full "a push with scope=light set on an agent ref"
CI_SCOPE_INPUT=light scope pull_request refs/heads/agent/story-1
want_full "a pull request with scope=light set on an agent ref"
# every fail-closed case still gives full on an agent ref
for path in Cargo.toml Cargo.lock .github/workflows/ci.yml scripts/ci-thing.sh scripts/thing-the-workflow-runs.sh; do
  change agentglobal; echo '# x' >> "$path"; commit agentglobal
  agent_scope light
  want_full "an agent dispatch with a change to $path"
done
change agentnew; mkdir -p crates/zzz; echo x > crates/zzz/new.rs; commit agentnew
agent_scope light
want_full "an agent dispatch with a file under crates/ in no workspace member"
change agentbroken; echo 'this is not toml [' >> crates/a/Cargo.toml; commit agentbroken
agent_scope light
want_full "an agent dispatch with a manifest cargo cannot read"
git checkout -q -B agent/same feat/audit-report-export
agent_scope light
want_full "an agent dispatch with no change since the merge base"
: > "$out"
CI_SCOPE_INPUT=light CI_SCOPE_EVENT=workflow_dispatch CI_SCOPE_REF=refs/heads/agent/story-1 CI_SCOPE_MESSAGE=x CI_SCOPE_BASE=origin/no-such-branch "$S" "$out" > "$log" 2>&1 || fail "ci-scope.sh exited non-zero"
grep -q '^mode=full' "$out" || fail "an agent dispatch with a base that is not there was not full: $(cat "$out")"

# a pull request fails closed the same way (#1529)
change pr-ci; echo 'x' >> .github/workflows/ci.yml; commit pr-ci
scope pull_request refs/pull/1/merge
want_full "a pull request that changes the workflow"
change pr-none; echo 'g2' >> docs/G.md; commit pr-none
scope pull_request refs/pull/1/merge
want_light "" "" "a pull request that reaches no crate"
scope pull_request refs/pull/1/merge "a commit" origin/no-such-branch
want_full "a pull request whose base is not there"

# --- the base: missing, or no change at all ---
scope push refs/heads/claude/x "a commit" origin/no-such-branch
want_full "a base that is not there"
git checkout -q -B claude/same feat/audit-report-export
push_scope
want_full "no change since the merge base"

# --- outside a git checkout ---
cd "$base"
scope push refs/heads/claude/x
want_full "not a git checkout"

# --- the workflow text (#1448): the input, the scope job's condition, the heavy jobs and govern ---
WF="$here/../.github/workflows/ci.yml"
[ -f "$WF" ] || fail "no ci.yml at $WF"
job_block() { awk -v j="  $1:" '$0 == j { p = 1; next } p && /^  [a-z0-9-]+:$/ { exit } p' "$WF"; }
inputs_block="$(awk '/^  workflow_dispatch:/ { p = 1; next } p && /^[a-z]/ { exit } p' "$WF")"
printf '%s\n' "$inputs_block" | grep -q 'scope:' || fail "workflow_dispatch has no scope input"
printf '%s\n' "$inputs_block" | grep -q 'default: full' || fail "the scope input does not default to full"
printf '%s\n' "$inputs_block" | grep -q -- '- light' || fail "the scope input has no light value"
printf '%s\n' "$inputs_block" | grep -q -- '- full' || fail "the scope input has no full value"
scope_job="$(job_block scope)"
printf '%s\n' "$scope_job" | grep -q "github.event_name == 'workflow_dispatch'" || fail "the scope job does not run for a dispatch"
printf '%s\n' "$scope_job" | grep -q "inputs.scope == 'light'" || fail "the scope job's condition does not read inputs.scope"
printf '%s\n' "$scope_job" | grep -q "startsWith(github.ref, 'refs/heads/agent/')" || fail "the scope job's condition does not name agent/**"
printf '%s\n' "$scope_job" | grep -q 'CI_SCOPE_INPUT: ${{ inputs.scope }}' || fail "the scope job does not pass the input to ci-scope.sh"
# a pull request (#1529): the scope job runs for it and diffs against the PR's own base branch
printf '%s\n' "$scope_job" | grep -qF "|| (github.event_name == 'pull_request')" || fail "the scope job does not run for a pull request"
printf '%s\n' "$scope_job" | grep -qF "CI_SCOPE_BASE: \${{ github.event_name == 'pull_request' && format('origin/{0}', github.base_ref) ||" || fail "the scope job does not diff a pull request against its base branch"
for j in rehearsal export-scale strict-frontier; do
  blk="$(job_block "$j")"
  for part in "startsWith(github.ref, 'refs/heads/feat/gate-')" "github.ref == 'refs/heads/main'" "github.event_name == 'pull_request'" "github.event_name == 'workflow_dispatch'"; do
    printf '%s\n' "$blk" | grep -qF "$part" || fail "the $j job's condition lacks: $part"
  done
done
govern="$(job_block govern)"
# the crate count reaches the review gate through a step name of the light job (a job's steps are in the jobs API)
printf '%s\n' "$scope_job" | grep -q 'count: ${{ steps.scope.outputs.count }}' || fail "the scope job does not output the crate count"
job_block changed-crates | grep -qF -- 'name: "Light set crates: ${{ needs.scope.outputs.count }}"' || fail "the changed-crates job has no step named with the crate count"
# the decision is scripts/ci-govern.sh (tested with fixtures by scripts/test-ci-govern.sh); the step only feeds it
printf '%s\n' "$govern" | grep -q './scripts/ci-govern.sh' || fail "govern does not run scripts/ci-govern.sh"
for v in 'RESULTS: ${{ toJSON(needs) }}' 'MODE: ${{ needs.scope.outputs.mode }}' 'EVENT: ${{ github.event_name }}' 'REF: ${{ github.ref }}'; do
  printf '%s\n' "$govern" | grep -qF "$v" || fail "govern does not pass $v to ci-govern.sh"
done
printf '%s\n' "$govern" | grep -q 'HEAVY' && fail "govern still decides the heavy jobs in the workflow"

echo "ci-scope tests passed in $base"
