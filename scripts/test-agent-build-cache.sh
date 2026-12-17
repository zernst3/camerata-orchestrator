#!/usr/bin/env bash
# script-test-runner: linux
# Text and behavior tests for the agent compile cache (#1361): the agent job only restores, the
# warm workflow only saves, every cache action is pinned by commit SHA, and both jobs take the
# cargo flags, the key parts and the build commands from scripts/agent-build-cache-key.sh.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
A="$root/.github/workflows/agent-build.yml"
Wm="$root/.github/workflows/agent-cache-warm.yml"
S="$root/scripts/agent-build-cache-key.sh"
D="$root/docs/AGENT_BUILDS.md"
fail() { echo "FAIL: $1" >&2; exit 1; }

[ -f "$A" ] || fail "no agent-build.yml"
[ -f "$Wm" ] || fail "no .github/workflows/agent-cache-warm.yml"
[ -f "$S" ] || fail "no scripts/agent-build-cache-key.sh"

agent="$(awk '/^  agent:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$A")"
[ -n "$agent" ] || fail "no agent job"

# agent_job_has_no_cache_save: only the restore-only action, never the plain action (it saves in its
# post step) and never cache/save.
printf '%s\n' "$agent" | grep -Eq 'uses: actions/cache/restore@[0-9a-f]{40}( |$)' || fail "agent job has no SHA-pinned actions/cache/restore"
printf '%s\n' "$agent" | grep -Eq 'actions/cache@' && fail "agent job uses the plain actions/cache (it saves in its post step)"
printf '%s\n' "$agent" | grep -Eq 'actions/cache/save' && fail "agent job uses actions/cache/save"
printf '%s\n' "$agent" | grep 'uses: actions/cache' | grep -vq 'actions/cache/restore@' && fail "agent job uses a cache action other than restore"
# The restore runs before the agent starts.
r="$(printf '%s\n' "$agent" | grep -n 'actions/cache/restore' | head -1 | cut -d: -f1)"
g="$(printf '%s\n' "$agent" | grep -n -- '- name: Run the agent' | head -1 | cut -d: -f1)"
[ "$r" -lt "$g" ] || fail "the restore is not before Run the agent"
# No other job of agent-build.yml touches a cache.
[ "$(grep -c 'actions/cache' "$A")" -eq 1 ] || fail "agent-build.yml names a cache action more than once"

# The warm workflow: runs on main by dispatch and schedule, saves only, holds no key and no agent.
grep -Eq '^  workflow_dispatch:' "$Wm" || fail "warm workflow has no workflow_dispatch"
grep -Eq '^  schedule:' "$Wm" || fail "warm workflow has no schedule"
grep -Eq '^  (push|pull_request|pull_request_target|issues|issue_comment):' "$Wm" && fail "warm workflow has an untrusted trigger"
grep -Eq 'uses: actions/cache/save@[0-9a-f]{40}( |$)' "$Wm" || fail "warm workflow has no SHA-pinned actions/cache/save"
grep -Eq 'actions/cache@' "$Wm" && fail "warm workflow uses the plain actions/cache"
grep -Eq 'secrets\.|environment:|ANTHROPIC|OPENROUTER|claude|agent-pilot' "$Wm" && fail "warm workflow names a secret, an environment, a model key or claude"
grep -Eq -- '--append-system-prompt|CLAUDE_CODE|anthropic-ai' "$Wm" && fail "warm workflow has an agent step"
# trusted_job_saves_only_from_feat_head: the checked-out code is feat's head, and the only save is
# of the cache path.
grep -q 'ref: feat/audit-report-export' "$Wm" || fail "warm workflow does not check out feat's head"
grep -Eq 'ref: *\$\{\{ *inputs' "$Wm" && fail "warm workflow checks out an input-chosen ref"
[ "$(grep -c 'actions/cache/save@' "$Wm")" -eq 1 ] || fail "warm workflow must save exactly once"
wperms="$(awk '/^permissions:/{f=1;next} f&&/^[a-z]/{exit} f' "$Wm" | sed 's/^ *//' | grep -v '^#' | grep -v '^$' | sort | tr '\n' ' ')"
[ "$wperms" = "contents: read " ] || fail "warm workflow permissions are not exactly contents: read (got: $wperms)"
grep -Eq '^    permissions:' "$Wm" && { jp="$(awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' "$Wm" | sed 's/^ *//' | sort | tr '\n' ' ')"; [ "$jp" = "contents: read " ] || fail "warm job permissions are not exactly contents: read (got: $jp)"; }
grep -q 'work/target/test-image' "$Wm" || fail "warm workflow does not save work/target/test-image"

# cache_actions_are_pinned_by_sha: every uses: in both files is a 40-hex pin, and the restore and
# the save are the same release of the action.
for f in "$A" "$Wm"; do
  bad="$(grep -E '^ *(- )?uses:' "$f" | grep -Ev '@[0-9a-f]{40}( |$)' || true)"
  [ -z "$bad" ] || fail "an action is not pinned by commit SHA in $f: $bad"
done
rs="$(grep -o 'actions/cache/restore@[0-9a-f]\{40\}' "$A" | cut -d@ -f2 | sort -u)"
ss="$(grep -o 'actions/cache/save@[0-9a-f]\{40\}' "$Wm" | cut -d@ -f2 | sort -u)"
[ -n "$rs" ] && [ "$rs" = "$ss" ] || fail "restore and save are not pinned to the same commit"

# The key parts, the flags and the commands come from the one script, in both jobs.
grep -q 'agent-build-cache-key.sh' "$A" || fail "agent-build.yml does not use the shared script"
grep -q 'agent-build-cache-key.sh' "$Wm" || fail "warm workflow does not use the shared script"
grep -Eq 'agent-build-cache-key.sh" *outputs' "$A" || fail "agent job does not take its key from the script"
grep -Eq 'agent-build-cache-key.sh" *outputs' "$Wm" || fail "warm workflow does not take its key from the script"
grep -Eq 'agent-build-cache-key.sh" *env' "$A" || fail "the agent step does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *env' "$Wm" || fail "the warm build does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *commands' "$Wm" || fail "the warm build does not take its commands from the script"
# No second copy of a flag or a key part in either file.
for f in "$A" "$Wm"; do
  grep -Eq 'RUSTFLAGS *=|-D warnings|hashFiles|agent-cache-v[0-9]' "$f" && fail "a flag or key part is written in $f instead of the shared script"
done
# The agent job's key step and the agent step both read the one script, so a change to it moves both.
grep -q 'key=' "$S" || fail "script prints no key output"

# The script itself.
envout="$("$S" env)"
printf '%s\n' "$envout" | grep -qx 'RUSTFLAGS=-D warnings' || fail "script env has no RUSTFLAGS=-D warnings (the agent step's value)"
printf '%s\n' "$envout" | grep -qx 'CARGO_TERM_COLOR=always' || fail "script env has no CARGO_TERM_COLOR=always"
cmds="$("$S" commands)"
printf '%s\n' "$cmds" | grep -q 'cargo test --locked --workspace --no-run' || fail "script commands lack the workspace test compile"
printf '%s\n' "$cmds" | grep -q 'cargo clippy --locked --workspace --all-targets' || fail "script commands lack clippy"

# outputs: a fixture work tree with a stub in-test-image.sh.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/w/scripts"
printf '#!/bin/sh\necho camerata-test-image:abc123\n' > "$tmp/w/scripts/in-test-image.sh"
chmod +x "$tmp/w/scripts/in-test-image.sh"
echo 'lock one' > "$tmp/w/Cargo.lock"
printf '[toolchain]\nchannel = "1.95.0"\n' > "$tmp/w/rust-toolchain.toml"
git -C "$tmp/w" init -q
git -C "$tmp/w" -c user.name=t -c user.email=t@t add -A
git -C "$tmp/w" -c user.name=t -c user.email=t@t commit -qm c
sha="$(git -C "$tmp/w" rev-parse HEAD)"
o1="$("$S" outputs "$tmp/w")"
printf '%s\n' "$o1" | grep -Eq "^key=agent-cache-v[0-9]+-abc123-[0-9a-f]{16}-[0-9a-f]{16}-${sha}$" || fail "key shape is wrong: $o1"
printf '%s\n' "$o1" | grep -q '^restore-keys<<' || fail "no restore-keys output"
nk="$(printf '%s\n' "$o1" | awk '/^restore-keys<</{f=1;next} /^CAMERATA_EOF$/{f=0} f' | wc -l | tr -d ' ')"
[ "$nk" -eq 2 ] || fail "expected 2 restore keys, got $nk"
printf '%s\n' "$o1" | awk '/^restore-keys<</{f=1;next} f' | head -1 | grep -q -- "-$" || fail "restore keys must be prefixes"
echo 'lock two' > "$tmp/w/Cargo.lock"
o2="$("$S" outputs "$tmp/w")"
[ "$(printf '%s\n' "$o1" | grep '^key=')" != "$(printf '%s\n' "$o2" | grep '^key=')" ] || fail "a changed Cargo.lock does not change the key"
echo 'x' >> "$tmp/w/rust-toolchain.toml"
o3="$("$S" outputs "$tmp/w")"
[ "$(printf '%s\n' "$o2" | grep '^key=')" != "$(printf '%s\n' "$o3" | grep '^key=')" ] || fail "a changed toolchain does not change the key"

# fit: the size tiers.
mk() { # <dir> : a fake target/test-image
  d="$1"; rm -rf "$d"; mkdir -p "$d/debug/deps" "$d/debug/.fingerprint" "$d/debug/build" "$d/debug/incremental" "$d/cargo-home/registry" "$d/home"
  head -c 3145728 /dev/zero > "$d/debug/incremental/inc.bin"
  head -c 1048576 /dev/zero > "$d/debug/deps/libmy_crate-abc123.rlib"
  head -c 1048576 /dev/zero > "$d/debug/deps/my_crate-abc123"
  head -c 1048576 /dev/zero > "$d/debug/deps/libserde-def456.rlib"
  mkdir -p "$d/debug/.fingerprint/my-crate-abc123" "$d/debug/build/my-crate-abc123" "$d/debug/.fingerprint/serde-def456"
  head -c 1048576 /dev/zero > "$d/cargo-home/registry/serde.crate"
  head -c 1048576 /dev/zero > "$d/home/junk"
}
names="$tmp/names"; printf 'my-crate\n' > "$names"
t="$tmp/t1"; mk "$t"
tier="$("$S" fit "$t" 100 "$names" | head -1)"
[ "$tier" = full ] || fail "an under-cap target should stay full (got $tier)"
[ ! -e "$t/home" ] || fail "fit left the test home in the cache"
[ -e "$t/debug/incremental/inc.bin" ] || fail "full tier removed the incremental dir"
t="$tmp/t2"; mk "$t"
tier="$("$S" fit "$t" 5 "$names" | head -1)"
[ "$tier" = no-incremental ] || fail "expected no-incremental (got $tier)"
[ ! -e "$t/debug/incremental" ] || fail "no-incremental kept incremental"
[ -e "$t/debug/deps/libmy_crate-abc123.rlib" ] || fail "no-incremental removed a workspace artifact"
t="$tmp/t3"; mk "$t"
tier="$("$S" fit "$t" 3 "$names" | head -1)"
[ "$tier" = deps-only ] || fail "expected deps-only (got $tier)"
[ ! -e "$t/debug/deps/libmy_crate-abc123.rlib" ] && [ ! -e "$t/debug/deps/my_crate-abc123" ] || fail "deps-only kept a workspace artifact"
[ ! -e "$t/debug/.fingerprint/my-crate-abc123" ] && [ ! -e "$t/debug/build/my-crate-abc123" ] || fail "deps-only kept a workspace fingerprint or build dir"
[ -e "$t/debug/deps/libserde-def456.rlib" ] && [ -e "$t/debug/.fingerprint/serde-def456" ] || fail "deps-only removed a dependency artifact"
t="$tmp/t4"; mk "$t"
tier="$("$S" fit "$t" 1 "$names" | head -1)"
[ "$tier" = cargo-home-only ] || fail "expected cargo-home-only (got $tier)"
[ ! -e "$t/debug" ] && [ -e "$t/cargo-home/registry/serde.crate" ] || fail "cargo-home-only is wrong"

# Every run: block of the warm workflow parses as bash.
td="$(mktemp -d)"
awk -v d="$td" '
  /^ *run: \|$/ { match($0, /^ */); ind = RLENGTH; n++; f = d "/run" n ".sh"; inrun = 1; next }
  inrun {
    match($0, /^ */)
    if ($0 ~ /^ *$/ || RLENGTH > ind) { print substr($0, ind + 1) > f; next }
    inrun = 0
  }
' "$Wm"
for f in "$td"/run*.sh; do
  [ -e "$f" ] || continue
  sed 's/\${{[^}]*}}/X/g' "$f" > "$f.x"
  bash -n "$f.x" || fail "bash -n failed on a warm run block ($f)"
done
[ "$(ls "$td"/run*.sh 2>/dev/null | wc -l)" -ge 3 ] || fail "warm run-block extraction found too few blocks"
rm -rf "$td"

# Docs.
grep -q '^## Compile cache' "$D" || fail "docs have no Compile cache section"
sec="$(awk '/^## Compile cache/{f=1;next} f&&/^## /{exit} f' "$D")"
for w in 'never saves' 'main' 'gh workflow run agent-cache-warm.yml' '10 GB' 'dependency'; do
  printf '%s\n' "$sec" | grep -q "$w" || fail "Compile cache docs lack: $w"
done
echo "OK: agent-build cache tests passed"
