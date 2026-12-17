#!/usr/bin/env bash
# script-test-runner: linux
# Text and behavior tests for the agent compile cache (#1361). The cache is an untrusted transport:
# the agent job restores one exact key and checks it against a digest the warm workflow published
# as an artifact of its own run, so an entry an agent saved with the runtime token never reaches a
# later run. Also pinned: the agent job only restores, the warm workflow only saves, every cache
# action is pinned by commit SHA and both jobs take the cargo flags, the key parts and the build
# commands from scripts/agent-build-cache-key.sh.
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
cm="$(awk '/^  cache-manifest:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$A")"
[ -n "$cm" ] || fail "no cache-manifest job"

# agent_job_has_no_cache_save: only the restore-only action, never the plain action (it saves in its
# post step) and never cache/save.
printf '%s\n' "$agent" | grep -Eiq 'uses: actions/cache/restore@[0-9a-f]{40}( |$)' || fail "agent job has no SHA-pinned actions/cache/restore"
printf '%s\n' "$agent" | grep -Eiq 'actions/cache@' && fail "agent job uses the plain actions/cache (it saves in its post step)"
printf '%s\n' "$agent" | grep -Eiq 'actions/cache/save' && fail "agent job uses actions/cache/save"
printf '%s\n' "$agent" | grep -i 'uses: actions/cache' | grep -vqi 'actions/cache/restore@' && fail "agent job uses a cache action other than restore"
# No other job of agent-build.yml touches a cache.
[ "$(grep -ci 'actions/cache' "$A")" -eq 1 ] || fail "agent-build.yml names a cache action more than once"

# The cache is an untrusted transport: the agent job restores EXACTLY the key a trusted job read
# from the warm run's manifest, with no restore-keys fallback.
printf '%s\n' "$agent" | grep -Eiq 'restore-keys' && fail "agent job has a restore-keys fallback"
printf '%s\n' "$agent" | grep -Eq 'key: *\$\{\{ *needs\.cache-manifest\.outputs\.key' || fail "the agent job's restore key is not the manifest's key"
printf '%s\n' "$agent" | grep -Eq 'needs: *\[ *gate, *cache-manifest *\]' || fail "agent job does not need the cache-manifest job"
# The verify step runs after the restore and before the agent starts, and it uses the trusted script.
r="$(printf '%s\n' "$agent" | grep -n 'actions/cache/restore' | head -1 | cut -d: -f1)"
v="$(printf '%s\n' "$agent" | grep -n 'agent-build-cache-key.sh" verify' | head -1 | cut -d: -f1)"
g="$(printf '%s\n' "$agent" | grep -n -- '- name: Run the agent' | head -1 | cut -d: -f1)"
[ -n "$v" ] || fail "agent job has no verify step"
[ "$r" -lt "$v" ] || fail "the verify step is not after the restore"
[ "$v" -lt "$g" ] || fail "the verify step is not before Run the agent"
printf '%s\n' "$agent" | grep -q 'trusted/scripts/agent-build-cache-key.sh" verify' || fail "verify does not run the trusted copy of the script"

# The manifest job: no key, no environment, actions: read only, reads the warm run's artifact, and
# a failure never stops the build (the steps continue on error).
cmperms="$(printf '%s\n' "$cm" | awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' | sed 's/^ *//' | sort | tr '\n' ' ')"
[ "$cmperms" = "actions: read " ] || fail "cache-manifest permissions are not exactly actions: read (got: $cmperms)"
printf '%s\n' "$cm" | grep -Eq 'secrets\.|environment:' && fail "cache-manifest names a secret or an environment"
printf '%s\n' "$cm" | grep -q 'agent-cache-warm.yml' || fail "cache-manifest does not read the warm workflow's runs"
printf '%s\n' "$cm" | grep -Eq -- '--branch main' || fail "cache-manifest does not limit itself to warm runs on main"
printf '%s\n' "$cm" | grep -Eq -- '--status success' || fail "cache-manifest does not limit itself to successful warm runs"
printf '%s\n' "$cm" | grep -q 'agent-build-cache-key.sh" manifest-read' || fail "cache-manifest does not validate the manifest through the script"
printf '%s\n' "$cm" | grep -q 'continue-on-error: true' || fail "cache-manifest steps do not continue on error"
printf '%s\n' "$agent" | grep -Eq "if: .*always\(\) && needs\.gate\.result == 'success'" || fail "agent job does not run when the manifest job is skipped or failed"

# The warm workflow: runs on main by dispatch and schedule, saves only, holds no key and no agent.
grep -Eq '^  workflow_dispatch:' "$Wm" || fail "warm workflow has no workflow_dispatch"
grep -Eq '^  schedule:' "$Wm" || fail "warm workflow has no schedule"
grep -Eq '^  (push|pull_request|pull_request_target|issues|issue_comment):' "$Wm" && fail "warm workflow has an untrusted trigger"
grep -Eiq 'uses: actions/cache/save@[0-9a-f]{40}( |$)' "$Wm" || fail "warm workflow has no SHA-pinned actions/cache/save"
grep -Eiq 'actions/cache@' "$Wm" && fail "warm workflow uses the plain actions/cache"
grep -Eiq 'secrets\.|environment:|ANTHROPIC|OPENROUTER|claude|agent-pilot' "$Wm" && fail "warm workflow names a secret, an environment, a model key or claude"
grep -Eiq -- '--append-system-prompt|CLAUDE_CODE|anthropic-ai' "$Wm" && fail "warm workflow has an agent step"
# trusted_job_saves_only_from_feat_head: the checked-out code is feat's head, and the only save is
# of the cache path.
grep -q 'ref: feat/audit-report-export' "$Wm" || fail "warm workflow does not check out feat's head"
grep -Eq 'ref: *\$\{\{ *inputs' "$Wm" && fail "warm workflow checks out an input-chosen ref"
[ "$(grep -ci 'actions/cache/save@' "$Wm")" -eq 1 ] || fail "warm workflow must save exactly once"
wperms="$(awk '/^permissions:/{f=1;next} f&&/^[a-z]/{exit} f' "$Wm" | sed 's/^ *//' | grep -v '^#' | grep -v '^$' | sort | tr '\n' ' ')"
[ "$wperms" = "contents: read " ] || fail "warm workflow permissions are not exactly contents: read (got: $wperms)"
grep -Eq '^    permissions:' "$Wm" && { jp="$(awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' "$Wm" | sed 's/^ *//' | sort | tr '\n' ' ')"; [ "$jp" = "contents: read " ] || fail "warm job permissions are not exactly contents: read (got: $jp)"; }
grep -q 'work/target/test-image' "$Wm" || fail "warm workflow does not save work/target/test-image"
# An existing key is never proof the warm run saved it: no lookup-only skip, no cache-hit gate, and
# a nonce only this run knows is part of the key.
grep -Eiq 'lookup-only|cache-hit' "$Wm" && fail "warm workflow trusts an existing key (lookup-only or cache-hit)"
grep -Eq 'agent-build-cache-key.sh" nonce' "$Wm" || fail "warm workflow does not make a nonce for its key"
# The manifest is uploaded as the run's own artifact, only after a successful save, and holds a
# digest of the directory as saved.
wsave="$(grep -n 'actions/cache/save@' "$Wm" | head -1 | cut -d: -f1)"
wup="$(grep -n 'actions/upload-artifact@' "$Wm" | head -1 | cut -d: -f1)"
wdig="$(grep -n 'agent-build-cache-key.sh" digest' "$Wm" | head -1 | cut -d: -f1)"
wfit="$(grep -n 'agent-build-cache-key.sh" fit' "$Wm" | head -1 | cut -d: -f1)"
[ -n "$wup" ] || fail "warm workflow uploads no manifest"
[ -n "$wdig" ] || fail "warm workflow computes no digest"
[ "$wfit" -lt "$wdig" ] || fail "the digest is not computed after the size fit"
[ "$wdig" -lt "$wsave" ] || fail "the digest is not computed before the save"
[ "$wsave" -lt "$wup" ] || fail "the manifest is uploaded before the save"
wupblock="$(awk '/uses: actions\/upload-artifact@/{f=1} f' "$Wm")"
printf '%s\n' "$wupblock" | grep -Eq 'if: .*(success\(\)|!cancelled|always|failure)' && fail "the manifest upload can run after a failed save"
printf '%s\n' "$wupblock" | grep -q 'name: cache-manifest' || fail "the manifest artifact is not named cache-manifest"
grep -q 'agent-build-cache-key.sh" manifest-write' "$Wm" || fail "warm workflow does not write the manifest through the script"
# No step between the save and the upload runs anything that could save again.
grep -Eq 'ACTIONS_RUNTIME_TOKEN|ACTIONS_CACHE_URL' "$Wm" && fail "warm workflow touches the cache runtime directly"

# cache_actions_are_pinned_by_sha: every uses: in all three files is a 40-hex pin, and the restore
# and the save are the same release of the action.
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
grep -Eq 'agent-build-cache-key.sh" *outputs' "$Wm" || fail "warm workflow does not take its key from the script"
grep -Eq 'agent-build-cache-key.sh" *env' "$A" || fail "the agent step does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *env' "$Wm" || fail "the warm build does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *commands' "$Wm" || fail "the warm build does not take its commands from the script"
grep -Eq 'agent-build-cache-key.sh" *digest' "$Wm" || fail "the warm build does not take its digest from the script"
printf '%s\n' "$agent" | grep -Eq 'agent-build-cache-key.sh" *verify' || fail "the agent job does not verify through the same script"
# No second copy of a flag, a key part or a build command in either file. RUSTFLAGS and the key
# prefix and the cargo commands may only live in the script. (CARGO_TERM_COLOR is also set as a
# workflow-wide display setting in agent-build.yml and never reaches the agent's env -i.)
for f in "$A" "$Wm"; do
  grep -Eq 'RUSTFLAGS *=|-D warnings|hashFiles|agent-cache-v[0-9]|cargo (test|clippy|build)' "$f" && fail "a flag, key part or command is written in $f instead of the shared script"
done
# The agent step fails closed when the shared env cannot be read (no silent run without RUSTFLAGS).
printf '%s\n' "$agent" | grep -q 'shared cargo env' || fail "the agent step has no fail-closed check for the shared cargo env"

# The script itself.
envout="$("$S" env)"
printf '%s\n' "$envout" | grep -qx 'RUSTFLAGS=-D warnings' || fail "script env has no RUSTFLAGS=-D warnings (the agent step's value)"
printf '%s\n' "$envout" | grep -qx 'CARGO_TERM_COLOR=always' || fail "script env has no CARGO_TERM_COLOR=always"
cmds="$("$S" commands)"
printf '%s\n' "$cmds" | grep -q 'cargo test --locked --workspace --no-run' || fail "script commands lack the workspace test compile"
printf '%s\n' "$cmds" | grep -q 'cargo clippy --locked --workspace --all-targets' || fail "script commands lack clippy"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
n1="$("$S" nonce)"
n2="$("$S" nonce)"
printf '%s' "$n1" | grep -Eq '^[0-9a-f]{32}$' || fail "nonce is not 32 hex characters"
[ "$n1" != "$n2" ] || fail "two nonces are equal"

# outputs: a fixture work tree with a stub in-test-image.sh.
mkdir -p "$tmp/w/scripts"
printf '#!/bin/sh\necho camerata-test-image:abc123\n' > "$tmp/w/scripts/in-test-image.sh"
chmod +x "$tmp/w/scripts/in-test-image.sh"
echo 'lock one' > "$tmp/w/Cargo.lock"
printf '[toolchain]\nchannel = "1.95.0"\n' > "$tmp/w/rust-toolchain.toml"
git -C "$tmp/w" init -q
git -C "$tmp/w" -c user.name=t -c user.email=t@t add -A
git -C "$tmp/w" -c user.name=t -c user.email=t@t commit -qm c
sha="$(git -C "$tmp/w" rev-parse HEAD)"
o1="$("$S" outputs "$tmp/w" "$n1")"
printf '%s\n' "$o1" | grep -Eq "^key=agent-cache-v[0-9]+-abc123-[0-9a-f]{16}-[0-9a-f]{16}-${sha}-${n1}$" || fail "key shape is wrong: $o1"
printf '%s\n' "$o1" | grep -q 'restore-keys' && fail "outputs still print restore keys"
printf '%s\n' "$o1" | grep -q "^feat-sha=${sha}$" || fail "outputs do not print the feat sha"
"$S" outputs "$tmp/w" 'not a nonce' > /dev/null 2>&1 && fail "outputs accepted a malformed nonce"
echo 'lock two' > "$tmp/w/Cargo.lock"
o2="$("$S" outputs "$tmp/w" "$n1")"
[ "$(printf '%s\n' "$o1" | grep '^key=')" != "$(printf '%s\n' "$o2" | grep '^key=')" ] || fail "a changed Cargo.lock does not change the key"
echo 'x' >> "$tmp/w/rust-toolchain.toml"
o3="$("$S" outputs "$tmp/w" "$n1")"
[ "$(printf '%s\n' "$o2" | grep '^key=')" != "$(printf '%s\n' "$o3" | grep '^key=')" ] || fail "a changed toolchain does not change the key"

# digest: covers file bytes, file modes, symlink targets and names.
mkd() { # <dir>
  d="$1"; mkdir -p "$d/a/b"
  printf 'one' > "$d/a/f1"; printf 'two' > "$d/a/b/f2"
  chmod 644 "$d/a/f1" "$d/a/b/f2"
  ln -s f1 "$d/a/link"
}
mkd "$tmp/d1"; mkd "$tmp/d2"
g1="$("$S" digest "$tmp/d1")"
printf '%s' "$g1" | grep -Eq '^[0-9a-f]{64}$' || fail "digest is not 64 hex characters"
[ "$g1" = "$("$S" digest "$tmp/d2")" ] || fail "equal trees have different digests"
printf 'ONE' > "$tmp/d2/a/f1"
[ "$g1" != "$("$S" digest "$tmp/d2")" ] || fail "digest ignores a changed file byte"
mkd "$tmp/d3"; chmod 755 "$tmp/d3/a/f1"
[ "$g1" != "$("$S" digest "$tmp/d3")" ] || fail "digest ignores a changed file mode"
mkd "$tmp/d4"; ln -sf b/f2 "$tmp/d4/a/link"
[ "$g1" != "$("$S" digest "$tmp/d4")" ] || fail "digest ignores a changed symlink target"
mkd "$tmp/d5"; mv "$tmp/d5/a/f1" "$tmp/d5/a/f9"; ln -sf f9 "$tmp/d5/a/link"
[ "$g1" != "$("$S" digest "$tmp/d5")" ] || fail "digest ignores a renamed file"
mkd "$tmp/d6"; printf 'x' > "$tmp/d6/a/extra"
[ "$g1" != "$("$S" digest "$tmp/d6")" ] || fail "digest ignores an added file"
mkd "$tmp/d7"; mkfifo "$tmp/d7/a/pipe"
"$S" digest "$tmp/d7" > /dev/null 2>&1 && fail "digest accepted a fifo"

# manifest-write and manifest-read: strict.
key="agent-cache-v1-abc123-0123456789abcdef-0123456789abcdef-${sha}-${n1}"
"$S" manifest-write "$tmp/m1" "$key" "$g1"
mo="$("$S" manifest-read "$tmp/m1")"
printf '%s\n' "$mo" | grep -qx "key=${key}" || fail "manifest-read lost the key"
printf '%s\n' "$mo" | grep -qx "digest=${g1}" || fail "manifest-read lost the digest"
printf 'key=bad key\ndigest=%s\n' "$g1" > "$tmp/m2"
"$S" manifest-read "$tmp/m2" > /dev/null 2>&1 && fail "manifest-read accepted a key with a space"
printf 'key=%s\ndigest=xyz\n' "$key" > "$tmp/m3"
"$S" manifest-read "$tmp/m3" > /dev/null 2>&1 && fail "manifest-read accepted a short digest"
printf 'key=%s\ndigest=%s\nextra=1\n' "$key" "$g1" > "$tmp/m4"
"$S" manifest-read "$tmp/m4" > /dev/null 2>&1 && fail "manifest-read accepted an extra line"
"$S" manifest-read "$tmp/nonexistent" > /dev/null 2>&1 && fail "manifest-read accepted a missing file"

# verify: a restored tree is kept only when the digest matches; every other case deletes it, says why
# and exits 0.
vt="$tmp/v1"; mkd "$vt"
out="$("$S" verify "$vt" success true "$key" "$g1")"
[ -d "$vt" ] || fail "verify deleted a tree whose digest matches"
printf '%s\n' "$out" | grep -qi 'hit' || fail "verify does not report a hit"
vt="$tmp/v2"; mkd "$vt"; printf 'poison' > "$vt/a/f1"
out="$("$S" verify "$vt" success true "$key" "$g1")" || fail "verify failed the run on a mismatch"
[ ! -e "$vt" ] || fail "verify kept a tree whose digest does not match"
printf '%s\n' "$out" | grep -qi 'mismatch' || fail "verify does not say mismatch"
vt="$tmp/v3"; mkd "$vt"
out="$("$S" verify "$vt" success true "" "")" || fail "verify failed on a missing manifest"
[ ! -e "$vt" ] || fail "verify kept a tree with no manifest"
printf '%s\n' "$out" | grep -qi 'manifest' || fail "verify does not say the manifest is missing"
vt="$tmp/v4"; mkd "$vt"
"$S" verify "$vt" failure true "$key" "$g1" > /dev/null || fail "verify failed on a failed restore"
[ ! -e "$vt" ] || fail "verify kept a tree after a failed restore"
vt="$tmp/v5"; mkd "$vt"
"$S" verify "$vt" success false "$key" "$g1" > /dev/null || fail "verify failed on a restore miss"
[ ! -e "$vt" ] || fail "verify kept a tree after a restore miss"
vt="$tmp/v6"; mkd "$vt"; mkfifo "$vt/a/pipe"
"$S" verify "$vt" success true "$key" "$g1" > /dev/null || fail "verify failed on an unreadable tree"
[ ! -e "$vt" ] || fail "verify kept a tree it could not digest"
"$S" verify "$tmp/never-made" skipped false "" "" > /dev/null || fail "verify failed when nothing was restored"

# fit: the size tiers.
mk() { # <dir> : a fake target/test-image
  d="$1"; rm -rf "$d"; mkdir -p "$d/debug/deps" "$d/debug/.fingerprint" "$d/debug/build" "$d/debug/incremental" "$d/cargo-home/registry" "$d/home"
  head -c 3145728 /dev/zero > "$d/debug/incremental/inc.bin"
  head -c 1048576 /dev/zero > "$d/debug/deps/libmy_crate-abc123.rlib"
  head -c 1048576 /dev/zero > "$d/debug/deps/my_crate-abc123"
  head -c 1048576 /dev/zero > "$d/debug/deps/some_integration_test-abc123"
  head -c 1048576 /dev/zero > "$d/debug/deps/libserde-def456.rlib"
  mkdir -p "$d/debug/.fingerprint/my-crate-abc123" "$d/debug/build/my-crate-abc123" "$d/debug/.fingerprint/serde-def456"
  mkdir -p "$d/debug/.fingerprint/some_integration_test-abc123"
  head -c 1048576 /dev/zero > "$d/cargo-home/registry/serde.crate"
  head -c 1048576 /dev/zero > "$d/home/junk"
}
names="$tmp/names"; printf 'my-crate\nmy_crate\nsome_integration_test\n' > "$names"
t="$tmp/t1"; mk "$t"
tier="$("$S" fit "$t" 100 "$names" | head -1)"
[ "$tier" = full ] || fail "an under-cap target should stay full (got $tier)"
[ ! -e "$t/home" ] || fail "fit left the test home in the cache"
[ -e "$t/debug/incremental/inc.bin" ] || fail "full tier removed the incremental dir"
t="$tmp/t2"; mk "$t"
tier="$("$S" fit "$t" 7 "$names" | head -1)"
[ "$tier" = no-incremental ] || fail "expected no-incremental (got $tier)"
[ ! -e "$t/debug/incremental" ] || fail "no-incremental kept incremental"
[ -e "$t/debug/deps/libmy_crate-abc123.rlib" ] || fail "no-incremental removed a workspace artifact"
t="$tmp/t3"; mk "$t"
tier="$("$S" fit "$t" 3 "$names" | head -1)"
[ "$tier" = deps-only ] || fail "expected deps-only (got $tier)"
[ ! -e "$t/debug/deps/libmy_crate-abc123.rlib" ] && [ ! -e "$t/debug/deps/my_crate-abc123" ] || fail "deps-only kept a workspace artifact"
[ ! -e "$t/debug/deps/some_integration_test-abc123" ] || fail "deps-only kept an integration test binary named after its test file"
[ ! -e "$t/debug/.fingerprint/some_integration_test-abc123" ] || fail "deps-only kept an integration test fingerprint"
[ ! -e "$t/debug/.fingerprint/my-crate-abc123" ] && [ ! -e "$t/debug/build/my-crate-abc123" ] || fail "deps-only kept a workspace fingerprint or build dir"
[ -e "$t/debug/deps/libserde-def456.rlib" ] && [ -e "$t/debug/.fingerprint/serde-def456" ] || fail "deps-only removed a dependency artifact"
t="$tmp/t4"; mk "$t"
tier="$("$S" fit "$t" 1 "$names" | head -1)"
[ "$tier" = cargo-home-only ] || fail "expected cargo-home-only (got $tier)"
[ ! -e "$t/debug" ] && [ -e "$t/cargo-home/registry/serde.crate" ] || fail "cargo-home-only is wrong"
: > "$tmp/empty-names"
t="$tmp/t5"; mk "$t"
"$S" fit "$t" 3 "$tmp/empty-names" > /dev/null 2>&1 && fail "fit accepted an empty names file"
# The warm build builds the names file from every target, with a pipefail guard.
grep -q 'targets\[\]' "$Wm" || fail "the names file does not include every target name"
grep -q 'pipefail' "$Wm" || fail "the names pipeline has no pipefail"

# Every run: block of the warm workflow and of the manifest job parses as bash.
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
for w in 'never saves' 'main' 'gh workflow run agent-cache-warm.yml' '10 GB' 'dependency' 'digest' 'manifest' 'untrusted' 'residual' 'cold'; do
  printf '%s\n' "$sec" | grep -q "$w" || fail "Compile cache docs lack: $w"
done
echo "OK: agent-build cache tests passed"
