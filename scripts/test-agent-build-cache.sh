#!/usr/bin/env bash
# script-test-runner: linux
# Text and behavior tests for the agent compile cache (#1361). The compiled tree travels as the warm
# workflow's own run artifact, never through actions/cache: an agent run can write cache entries on
# main (it holds the Actions runtime token) and the cache action unpacks an archive before anything
# checks it, while an artifact can be written only by the run that made it. The agent job downloads
# that artifact, unpacks it into a staging folder and keeps it only when its digest equals the one
# in the warm run's manifest. Also pinned: both jobs take the cargo flags and the build commands from
# scripts/agent-build-cache-key.sh and every action is pinned by commit SHA.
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

# No cache action anywhere in either workflow, in any letter case: not a restore, not a save, not
# the plain action (which saves in its post step).
grep -Eiq 'actions/cache' "$A" && fail "agent-build.yml names actions/cache"
grep -Eiq 'actions/cache' "$Wm" && fail "the warm workflow names actions/cache"
grep -Eiq 'restore-keys|lookup-only|cache-hit' "$A" "$Wm" && fail "a cache key fallback or lookup is still in a workflow"

agent="$(awk '/^  agent:/{f=1;print;next} f&&/^  [a-z]/{exit} f' "$A")"
[ -n "$agent" ] || fail "no agent job"
grep -Eq '^  cache-manifest:' "$A" && fail "the cache-manifest job is still there"

# The agent job: gate decides whether it runs, and Cancel still stops it (no always()).
printf '%s\n' "$agent" | grep -Eq '^    needs: gate$' || fail "agent job does not simply need the gate"
printf '%s\n' "$agent" | grep -Eq '^    if:' && fail "the agent job has an if: that could change what Cancel does"
# The token: actions: read (to download another run's artifact) and contents: read, nothing more,
# and it is handed to the download step alone.
aperms="$(printf '%s\n' "$agent" | awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' | sed 's/^ *//' | sort | tr '\n' ' ')"
[ "$aperms" = "actions: read contents: read " ] || fail "agent permissions are not exactly actions: read and contents: read (got: $aperms)"
dl="$(printf '%s\n' "$agent" | awk '/- name: Download the compile cache/{f=1;print;next} f&&/^      - /{exit} f')"
[ -n "$dl" ] || fail "agent job has no Download the compile cache step"
printf '%s\n' "$dl" | grep -q 'GH_TOKEN: ${{ github.token }}' || fail "the download step has no token"
[ "$(printf '%s\n' "$agent" | grep -c 'github.token')" -eq 1 ] || fail "the token is given to more than the download step"
grep -Eq -- '--name compile-cache' "$S" && grep -Eq -- '--name cache-manifest' "$S" || fail "fetch does not download both artifacts"
printf '%s\n' "$dl" | grep -q 'continue-on-error: true' || fail "the download step can fail the build"
printf '%s\n' "$dl" | grep -q 'trusted/scripts/agent-build-cache-key.sh" fetch' || fail "the download does not run the trusted script"
inst="$(printf '%s\n' "$agent" | awk '/- name: Verify and unpack the compile cache/{f=1;print;next} f&&/^      - /{exit} f')"
[ -n "$inst" ] || fail "agent job has no verify and unpack step"
printf '%s\n' "$inst" | grep -q 'trusted/scripts/agent-build-cache-key.sh" install' || fail "the unpack does not run the trusted copy of the script"
printf '%s\n' "$inst" | grep -Eq 'if: *\$\{\{ *!inputs.smoke' || fail "the unpack step is not skipped on a smoke run"
# Order: image, download, unpack, then the agent. The unpack never needs the token.
printf '%s\n' "$inst" | grep -Eq 'GH_TOKEN|github.token' && fail "the unpack step holds the token"
a1="$(printf '%s\n' "$agent" | grep -n -- '- name: Build or load the test image' | head -1 | cut -d: -f1)"
a2="$(printf '%s\n' "$agent" | grep -n -- '- name: Download the compile cache' | head -1 | cut -d: -f1)"
a3="$(printf '%s\n' "$agent" | grep -n -- '- name: Verify and unpack the compile cache' | head -1 | cut -d: -f1)"
a4="$(printf '%s\n' "$agent" | grep -n -- '- name: Run the agent' | head -1 | cut -d: -f1)"
a5="$(printf '%s\n' "$agent" | grep -n -- '- name: Check the prebuilt test image' | head -1 | cut -d: -f1)"
[ -n "$a5" ] || fail "no Check the prebuilt test image step (#1449)"
[ "$a2" -lt "$a5" ] && [ "$a5" -lt "$a1" ] && [ "$a1" -lt "$a3" ] && [ "$a3" -lt "$a4" ] || fail "the order is not download, check the image, build or load the image, unpack, agent"
# #1449: the image check runs the trusted script and holds no token; the image step loads from the checked folder
chk="$(printf '%s\n' "$agent" | awk '/- name: Check the prebuilt test image/{f=1;print;next} f&&/^      - /{exit} f')"
printf '%s\n' "$chk" | grep -q 'trusted/scripts/agent-build-cache-key.sh" image-check' || fail "the image check does not run the trusted script"
printf '%s\n' "$chk" | grep -Eq 'GH_TOKEN|github.token' && fail "the image check holds the token"
printf '%s\n' "$chk" | grep -Eq 'if: *\$\{\{ *!inputs.smoke' || fail "the image check is not skipped on a smoke run"
imgstep="$(printf '%s\n' "$agent" | awk '/- name: Build or load the test image/{f=1;print;next} f&&/^      - /{exit} f')"
# the load, the delete and the rebuild are the trusted script's image-load mode, tested below with stubs
printf '%s\n' "$imgstep" | grep -q 'trusted/scripts/agent-build-cache-key.sh" image-load' || fail "the image step does not run the trusted image-load"
# a failed image-load or image-check must fail its step through the tee: both steps pin the shell
# (GitHub's bash default is -eo pipefail) and set pipefail themselves, each on its own
printf '%s\n' "$imgstep" | grep -Eq '^        shell: bash$' || fail "the image step does not pin shell: bash"
printf '%s\n' "$imgstep" | grep -q 'set -o pipefail' || fail "the image step does not set pipefail before the tee"
printf '%s\n' "$chk" | grep -Eq '^        shell: bash$' || fail "the image check step does not pin shell: bash"
# an old base has no in-test-image.sh: the check step answers build and the image step fails by name
printf '%s\n' "$chk" | grep -q 'set -o pipefail' || fail "the image check can hide a failing image-check behind tee"
printf '%s\n' "$chk" | grep -q 'in-test-image.sh' || fail "the image check does not look for the base's in-test-image.sh"
# The summary shows the download time and the verify time separately.
printf '%s\n' "$inst" | grep -q 'steps.download.outputs.seconds' || fail "the unpack step does not get the download time"

# The warm workflow: runs on main by dispatch and schedule, holds no key and no agent.
grep -Eq '^  workflow_dispatch:' "$Wm" || fail "warm workflow has no workflow_dispatch"
grep -Eq '^  schedule:' "$Wm" || fail "warm workflow has no schedule"
grep -Eq '^  (push|pull_request|pull_request_target|issues|issue_comment):' "$Wm" && fail "warm workflow has an untrusted trigger"
grep -Eiq 'secrets\.|environment:|ANTHROPIC|OPENROUTER|claude|agent-pilot' "$Wm" && fail "warm workflow names a secret, an environment, a model key or claude"
grep -Eiq -- '--append-system-prompt|CLAUDE_CODE|anthropic-ai' "$Wm" && fail "warm workflow has an agent step"
grep -q 'ref: feat/audit-report-export' "$Wm" || fail "warm workflow does not check out feat's head"
grep -Eq 'ref: *\$\{\{ *inputs' "$Wm" && fail "warm workflow checks out an input-chosen ref"
wperms="$(awk '/^permissions:/{f=1;next} f&&/^[a-z]/{exit} f' "$Wm" | sed 's/^ *//' | grep -v '^#' | grep -v '^$' | sort | tr '\n' ' ')"
[ "$wperms" = "contents: read " ] || fail "warm workflow permissions are not exactly contents: read (got: $wperms)"
grep -Eq '^    permissions:' "$Wm" && { jp="$(awk '/^    permissions:/{f=1;next} f&&/^    [a-z]/{exit} f' "$Wm" | sed 's/^ *//' | sort | tr '\n' ' ')"; [ "$jp" = "contents: read " ] || fail "warm job permissions are not exactly contents: read (got: $jp)"; }
grep -Eq 'ACTIONS_RUNTIME_TOKEN|ACTIONS_CACHE_URL' "$Wm" && fail "warm workflow touches the cache runtime directly"
# The tree and the manifest are artifacts of this run, uploaded in that order (the manifest marks a
# complete upload) with a short retention. An upload that fails fails the run (no continue-on-error).
[ "$(grep -c 'actions/upload-artifact@' "$Wm")" -eq 4 ] || fail "warm workflow must upload exactly four artifacts (tree, test image, image manifest, manifest)"
grep -q 'name: compile-cache' "$Wm" || fail "no compile-cache artifact"
grep -q 'name: cache-manifest' "$Wm" || fail "no cache-manifest artifact"
grep -q 'name: test-image$' "$Wm" || fail "no test-image artifact (#1449)"
grep -q 'name: test-image-manifest$' "$Wm" || fail "no test-image-manifest artifact (#1449)"
grep -q 'continue-on-error' "$Wm" && fail "a warm step continues on error"
grep -Eq 'retention-days: *3$' "$Wm" || fail "artifact retention is not 3 days"
[ "$(grep -Ec 'retention-days: *3$' "$Wm")" -eq 4 ] || fail "all four artifacts need the 3 day retention"
# The image is saved by the trusted script after the tree and before the last manifest, which still marks a complete run.
wimg="$(grep -n 'agent-build-cache-key.sh" image-package' "$Wm" | head -1 | cut -d: -f1)"
wimgup="$(grep -n 'name: test-image$' "$Wm" | head -1 | cut -d: -f1)"
wimgman="$(grep -n 'name: test-image-manifest$' "$Wm" | head -1 | cut -d: -f1)"
[ -n "$wimg" ] || fail "the warm workflow does not package the image with the trusted script"
[ "$wimg" -lt "$wimgup" ] && [ "$wimgup" -lt "$wimgman" ] && [ "$wimgman" -lt "$(grep -n 'name: cache-manifest' "$Wm" | head -1 | cut -d: -f1)" ] || fail "the image is not packaged, uploaded, then its manifest, all before the cache manifest"
grep -q 'CAMERATA_TEST_IMAGE_ARCHIVE_DIR' "$Wm" || fail "the warm image step does not keep the image tar"
grep -q 'if-no-files-found: error' "$Wm" || fail "an empty upload does not fail"
wfit="$(grep -n 'agent-build-cache-key.sh" fit' "$Wm" | head -1 | cut -d: -f1)"
wdig="$(grep -n 'agent-build-cache-key.sh" digest' "$Wm" | head -1 | cut -d: -f1)"
wpack="$(grep -n 'agent-build-cache-key.sh" pack' "$Wm" | head -1 | cut -d: -f1)"
wup1="$(grep -n 'name: compile-cache' "$Wm" | head -1 | cut -d: -f1)"
wman="$(grep -n 'agent-build-cache-key.sh" manifest-write' "$Wm" | head -1 | cut -d: -f1)"
wup2="$(grep -n 'name: cache-manifest' "$Wm" | head -1 | cut -d: -f1)"
washa="$(grep -n 'agent-build-cache-key.sh" file-sha' "$Wm" | head -1 | cut -d: -f1)"
[ -n "$washa" ] || fail "the warm workflow does not take the archive's sha256"
[ "$wpack" -lt "$washa" ] && [ "$washa" -lt "$wup1" ] || fail "the archive sha256 is not taken after pack and before the upload"
grep -q 'ARCHIVE_SHA256' "$Wm" || fail "the manifest does not get the archive sha256"
[ -n "$wfit" ] && [ -n "$wdig" ] && [ -n "$wpack" ] && [ -n "$wman" ] || fail "warm workflow lacks fit, digest, pack or manifest-write"
[ "$wfit" -lt "$wdig" ] && [ "$wdig" -lt "$wpack" ] && [ "$wpack" -lt "$wup1" ] && [ "$wup1" -lt "$wman" ] && [ "$wman" -lt "$wup2" ] || fail "the warm order is not fit, digest, pack, upload the tree, write the manifest, upload the manifest"
wuptext="$(awk '/uses: actions\/upload-artifact@/{f=1} f' "$Wm")"
printf '%s\n' "$wuptext" | grep -Eq 'if: ' && fail "an upload step has a condition, so it could run after a failure"

# Every uses: in both files is a 40-hex pin.
for f in "$A" "$Wm"; do
  bad="$(grep -E '^ *(- )?uses:' "$f" | grep -Ev '@[0-9a-f]{40}( |$)' || true)"
  [ -z "$bad" ] || fail "an action is not pinned by commit SHA in $f: $bad"
done

# The flags and the commands come from the one script, in both jobs.
grep -q 'agent-build-cache-key.sh' "$A" || fail "agent-build.yml does not use the shared script"
grep -Eq 'agent-build-cache-key.sh" *env' "$A" || fail "the agent step does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *env' "$Wm" || fail "the warm build does not take its cargo env from the script"
grep -Eq 'agent-build-cache-key.sh" *commands' "$Wm" || fail "the warm build does not take its commands from the script"
for f in "$A" "$Wm"; do
  grep -Eq 'RUSTFLAGS *=|-D warnings|cargo (test|clippy|build)' "$f" && fail "a flag or command is written in $f instead of the shared script"
done
printf '%s\n' "$agent" | grep -q 'shared cargo env' || fail "the agent step has no fail-closed check for the shared cargo env"

# The script itself.
envout="$("$S" env)"
printf '%s\n' "$envout" | grep -qx 'RUSTFLAGS=-D warnings' || fail "script env has no RUSTFLAGS=-D warnings (the agent step's value)"
printf '%s\n' "$envout" | grep -qx 'CARGO_TERM_COLOR=always' || fail "script env has no CARGO_TERM_COLOR=always"
cmds="$("$S" commands)"
printf '%s\n' "$cmds" | grep -q 'cargo test --locked --workspace --no-run' || fail "script commands lack the workspace test compile"
printf '%s\n' "$cmds" | grep -q 'cargo clippy --locked --workspace --all-targets' || fail "script commands lack clippy"
grep -Eq 'nonce|KEY_PREFIX|restore-keys' "$S" && fail "the script still has a cache key or nonce"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
sha="0123456789abcdef0123456789abcdef01234567"

# fetch: only a trusted warm run counts. A pull request run from a fork can name its branch main and
# change the workflow file, so a run is accepted only when its event is schedule or workflow_dispatch,
# its head repository is this repository, its path is the warm workflow's and its head branch is main.
# A stub gh (first on PATH) lists a fork's pull_request run FIRST and this repository's schedule run
# second. It logs every `run download`.
mkdir -p "$tmp/stubbin"
cat > "$tmp/stubbin/gh" <<'STUB'
#!/bin/sh
case "$1" in
  api) cat "$STUB_RUNS_JSON" ;;
  run)
    shift
    # `gh run list` (the old, unfiltered way) would return the newest successful run: the fork's.
    if [ "$1" = list ]; then echo 111; else
      echo "$*" >> "$STUB_LOG"
      # STUB_FAIL_IMAGE: the two test image artifacts cannot be downloaded (#1449)
      case "$*" in *"--name test-image"*) [ -z "${STUB_FAIL_IMAGE:-}" ] || exit 1 ;; esac
    fi
    ;;
esac
STUB
chmod +x "$tmp/stubbin/gh"
cat > "$tmp/runs-both.json" <<'JSON'
{"workflow_runs": [
 {"id": 111, "event": "pull_request", "head_branch": "main", "path": ".github/workflows/agent-cache-warm.yml", "head_repository": {"full_name": "stranger/fork"}},
 {"id": 222, "event": "schedule", "head_branch": "main", "path": ".github/workflows/agent-cache-warm.yml", "head_repository": {"full_name": "zernst3/camerata-orchestrator"}}
]}
JSON
cat > "$tmp/runs-fork-only.json" <<'JSON'
{"workflow_runs": [
 {"id": 111, "event": "pull_request", "head_branch": "main", "path": ".github/workflows/agent-cache-warm.yml", "head_repository": {"full_name": "stranger/fork"}}
]}
JSON
: > "$tmp/gh.log"
fo="$(PATH="$tmp/stubbin:$PATH" STUB_RUNS_JSON="$tmp/runs-both.json" STUB_LOG="$tmp/gh.log" "$S" fetch zernst3/camerata-orchestrator "$tmp/fetch-dest")" || fail "fetch failed with a trusted run in the list"
printf '%s\n' "$fo" | grep -q 'warm run: 222' || fail "fetch did not pick the trusted run 222 (got: $fo)"
[ "$(grep -c '^download ' "$tmp/gh.log")" -eq 4 ] || fail "fetch did not download the tree, its manifest, the test image and its manifest"
grep -q -- '--name test-image ' "$tmp/gh.log" || fail "fetch did not download the test image artifact"
[ "$(cat "$tmp/fetch-dest/run-id")" = 222 ] || fail "fetch did not record the run id"
grep -q '222' "$tmp/gh.log" || fail "a download does not name 222"
grep -q '111' "$tmp/gh.log" && fail "a download names the fork's run 111"
# the latest warm run has no usable test image artifacts (an old run, an expired artifact): the tree is
# still downloaded and the image check says the image is built
: > "$tmp/gh.log"
PATH="$tmp/stubbin:$PATH" STUB_FAIL_IMAGE=1 STUB_RUNS_JSON="$tmp/runs-both.json" STUB_LOG="$tmp/gh.log" "$S" fetch zernst3/camerata-orchestrator "$tmp/fetch-noimg" > /dev/null || fail "fetch failed because the image artifacts could not be downloaded (the tree must still come)"
grep -q -- '--name cache-manifest' "$tmp/gh.log" && grep -q -- '--name compile-cache' "$tmp/gh.log" || fail "the tree was not downloaded after the image artifacts failed"
nimg="$("$S" image-check "$tmp/fetch-noimg" "camerata-test-image:0123456789abcdef" arm64 "$tmp/arch-noimg")" || fail "image-check failed on a folder with no image"
printf '%s\n' "$nimg" | grep -qi 'missing' || fail "image-check on a folder with no image does not say missing: $nimg"
: > "$tmp/gh.log"
PATH="$tmp/stubbin:$PATH" STUB_RUNS_JSON="$tmp/runs-fork-only.json" STUB_LOG="$tmp/gh.log" "$S" fetch zernst3/camerata-orchestrator "$tmp/fetch-dest2" > /dev/null 2>&1 && fail "fetch accepted a run from a fork"
[ ! -s "$tmp/gh.log" ] || fail "fetch downloaded something after refusing the fork's run"

# ---- the prebuilt test image (#1449): packaged by the warm run, checked and placed by the agent job
VER=0123456789abcdef
TAG="camerata-test-image:${VER}"
tsha() { if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
# mk_dl <dir> [tag] [arch] [sha override]: a download folder as `fetch` leaves it, with a good image tar
mk_dl() {
  local d="$1" t="${2:-$TAG}" a="${3:-arm64}" s="${4:-}"
  mkdir -p "$d/image" "$d/image-manifest"
  printf 'image bytes' > "$d/image/test-image.tar"
  printf '777\n' > "$d/run-id"
  [ -n "$s" ] || s="$(tsha "$d/image/test-image.tar")"
  printf 'tag=%s\ntar-sha256=%s\narch=%s\n' "$t" "$s" "$a" > "$d/image-manifest/image-manifest.txt"
}
# check_case <label> <expected substring of the reason>: runs image-check on $tmp/dl and wants a fall back
check_fell_back() {
  local label="$1" why="$2" out
  rm -rf "$tmp/arch"
  out="$("$S" image-check "$tmp/dl" "$TAG" arm64 "$tmp/arch")" || fail "$label: image-check exited non-zero (it must fall back, not fail): $out"
  printf '%s\n' "$out" | grep -qi -- "$why" || fail "$label: the summary does not say why ($why): $out"
  printf '%s\n' "$out" | grep -qi 'build' || fail "$label: the summary does not say the image is built: $out"
  ls "$tmp/arch"/*.tar > /dev/null 2>&1 && fail "$label: an image tar was placed anyway"
  [ ! -e "$tmp/dl/image/test-image.tar" ] || fail "$label: the downloaded tar was not deleted"
}
mk_dl "$tmp/dl"
rm -rf "$tmp/arch"
out="$("$S" image-check "$tmp/dl" "$TAG" arm64 "$tmp/arch")" || fail "a good image: image-check failed: $out"
[ -f "$tmp/arch/camerata-test-image-${VER}.tar" ] || fail "a good image was not placed where in-test-image.sh looks for it"
printf '%s\n' "$out" | grep -q 'warm run 777' || fail "a good image: the summary does not name the warm run: $out"
printf '%s\n' "$out" | grep -qF "$TAG" || fail "a good image: the summary does not show the tag: $out"
mk_dl "$tmp/dl" "camerata-test-image:fedcba9876543210"; check_fell_back "a tag mismatch" "tag"
mk_dl "$tmp/dl" "$TAG" arm64 "$(printf '%064d' 1)"; check_fell_back "a wrong sha256" "sha256"
mk_dl "$tmp/dl" "$TAG" amd64; check_fell_back "a wrong architecture" "architecture"
mk_dl "$tmp/dl"; rm -f "$tmp/dl/image/test-image.tar"; check_fell_back "a missing tar" "missing"
mk_dl "$tmp/dl"; rm -f "$tmp/dl/image-manifest/image-manifest.txt"; check_fell_back "a missing manifest" "missing"
mk_dl "$tmp/dl"; rm -rf "$tmp/dl/run-id" "$tmp/dl/image" "$tmp/dl/image-manifest"; mkdir -p "$tmp/dl/image"; printf 'x' > "$tmp/dl/image/test-image.tar"; check_fell_back "no warm run" "missing"
mk_dl "$tmp/dl"; printf 'tag=%s\narch=arm64\n' "$TAG" > "$tmp/dl/image-manifest/image-manifest.txt"; check_fell_back "a short manifest" "malformed"
mk_dl "$tmp/dl" "camerata-test-image:../../etc/x"; check_fell_back "a tag with a path in it" "malformed"
mk_dl "$tmp/dl"; printf 'tag=%s\ntar-sha256=%s\narch=arm64\nextra=1\n' "$TAG" "$(printf '%064d' 1)" > "$tmp/dl/image-manifest/image-manifest.txt"; check_fell_back "a manifest with a fourth line" "malformed"
# an old archive already in the folder is never kept when the check falls back
mk_dl "$tmp/dl" "camerata-test-image:fedcba9876543210"
mkdir -p "$tmp/arch"; printf 'stale' > "$tmp/arch/camerata-test-image-${VER}.tar"
"$S" image-check "$tmp/dl" "$TAG" arm64 "$tmp/arch" > /dev/null || fail "a fall back with a stale archive failed"
[ ! -e "$tmp/arch/camerata-test-image-${VER}.tar" ] || fail "a stale archive was left in the folder on a fall back"
# the runner's architecture, spelled the way the manifest does
want_arch() {
  case "$(uname -m)" in
    aarch64 | arm64) echo arm64 ;;
    x86_64 | amd64) echo amd64 ;;
    *) uname -m ;;
  esac
}
[ "$("$S" host-arch)" = "$(want_arch)" ] || fail "host-arch does not normalize uname -m"

# image-package: the warm run saves the image it used, with a manifest of its tag, sha256 and arch
mkdir -p "$tmp/wk/scripts" "$tmp/dstub"
printf '#!/bin/sh\n[ "$1" = tag ] && echo "%s"\n' "$TAG" > "$tmp/wk/scripts/in-test-image.sh"
chmod +x "$tmp/wk/scripts/in-test-image.sh"
cat > "$tmp/dstub/docker" <<'STUB'
#!/bin/sh
echo "$*" >> "$STUB_DOCKER_LOG"
case "$1 $2" in
  "image inspect") echo "${STUB_ARCH:-arm64}" ;;
  "save -o") printf 'saved image' > "$3" ;;
esac
STUB
chmod +x "$tmp/dstub/docker"
: > "$tmp/docker.log"; rm -rf "$tmp/pk" "$tmp/pkarch"
pout="$(PATH="$tmp/dstub:$PATH" STUB_DOCKER_LOG="$tmp/docker.log" "$S" image-package "$tmp/wk" "$tmp/pk" "$tmp/pkarch")" || fail "image-package failed: $pout"
[ -f "$tmp/pk/test-image.tar" ] || fail "image-package wrote no tar"
[ "$(wc -l < "$tmp/pk/image-manifest.txt" | tr -d ' ')" -eq 3 ] || fail "the image manifest is not three lines"
grep -qx "tag=${TAG}" "$tmp/pk/image-manifest.txt" || fail "the image manifest lacks the tag"
grep -qx "tar-sha256=$(tsha "$tmp/pk/test-image.tar")" "$tmp/pk/image-manifest.txt" || fail "the image manifest lacks the tar's sha256"
grep -qx 'arch=arm64' "$tmp/pk/image-manifest.txt" || fail "the image manifest lacks the architecture"
printf '%s\n' "$pout" | grep -qF "$TAG" || fail "the warm summary does not show the tag: $pout"
printf '%s\n' "$pout" | grep -qF "$(tsha "$tmp/pk/test-image.tar")" || fail "the warm summary does not show the sha256: $pout"
printf '%s\n' "$pout" | grep -qi 'size' || fail "the warm summary does not show the size: $pout"
grep -q '^save -o ' "$tmp/docker.log" || fail "the image was not saved when no tar was kept"
# a tar the image step already kept is used as is: no second docker save
: > "$tmp/docker.log"; rm -rf "$tmp/pk"; mkdir -p "$tmp/pkarch"; printf 'kept tar' > "$tmp/pkarch/camerata-test-image-${VER}.tar"
PATH="$tmp/dstub:$PATH" STUB_DOCKER_LOG="$tmp/docker.log" "$S" image-package "$tmp/wk" "$tmp/pk" "$tmp/pkarch" > /dev/null || fail "image-package with a kept tar failed"
grep -q '^save -o ' "$tmp/docker.log" && fail "image-package saved again although the tar was kept"
[ "$(cat "$tmp/pk/test-image.tar")" = "kept tar" ] || fail "image-package did not use the kept tar"
# an image that is not there, or an architecture that is not a plain word, fails the warm run
rm -rf "$tmp/pk"; : > "$tmp/docker.log"
PATH="$tmp/dstub:$PATH" STUB_DOCKER_LOG="$tmp/docker.log" STUB_ARCH='arm64 evil' "$S" image-package "$tmp/wk" "$tmp/pk" "$tmp/pkarch" > /dev/null 2>&1 && fail "image-package took an odd architecture"

# image-load: load the checked image, or delete it and build; never go on without a test image
mkdir -p "$tmp/lw/scripts" "$tmp/lstub"
cat > "$tmp/lw/scripts/in-test-image.sh" <<'STUB'
#!/bin/sh
# tag: the base's tag. image: with the archive folder set it is a load, without it a build.
[ "$1" = tag ] && { echo "$STUB_TAG"; exit 0; }
if [ -n "${CAMERATA_TEST_IMAGE_ARCHIVE_DIR:-}" ]; then
  echo "image load" >> "$STUB_LOG"
  [ -z "${STUB_LOAD_FAIL:-}" ] || exit 1
else
  echo "image build" >> "$STUB_LOG"
  [ -z "${STUB_BUILD_FAIL:-}" ] || exit 1
fi
STUB
chmod +x "$tmp/lw/scripts/in-test-image.sh"
cat > "$tmp/lstub/docker" <<'STUB'
#!/bin/sh
echo "docker $*" >> "$STUB_LOG"
STUB
chmod +x "$tmp/lstub/docker"
run_load() { # archive-dir-present(yes|no): the summary goes to $tmp/load.out, the stub log to $tmp/load.log
  : > "$tmp/load.log"; rm -rf "$tmp/larch"
  if [ "$1" = yes ]; then mkdir -p "$tmp/larch"; printf 'tar' > "$tmp/larch/camerata-test-image-${VER}.tar"; printf '777\n' > "$tmp/larch/warm-run-id"; fi
  PATH="$tmp/lstub:$PATH" STUB_TAG="$TAG" STUB_LOG="$tmp/load.log" "$S" image-load "$tmp/lw" "$tmp/larch" > "$tmp/load.out" 2>&1
}
run_load yes || fail "a good load failed: $(cat "$tmp/load.out")"
grep -q 'loaded from warm run 777' "$tmp/load.out" || fail "a good load does not say loaded from warm run 777: $(cat "$tmp/load.out")"
[ "$(cat "$tmp/load.log")" = "image load" ] || fail "a good load ran something else: $(cat "$tmp/load.log")"
[ ! -e "$tmp/larch" ] || fail "the checked tar is left on the runner after a good load"
STUB_LOAD_FAIL=1 run_load yes || fail "a failed load did not fall back to a build: $(cat "$tmp/load.out")"
[ "$(cat "$tmp/load.log")" = "image load
docker image rm -f $TAG
image build" ] || fail "a failed load did not run load, remove the loaded tag, build in that order: $(cat "$tmp/load.log")"
grep -q 'falling back' "$tmp/load.out" || fail "a failed load does not say it falls back: $(cat "$tmp/load.out")"
[ ! -e "$tmp/larch" ] || fail "the checked folder is left after a failed load"
STUB_LOAD_FAIL=1 STUB_BUILD_FAIL=1 run_load yes && fail "a failed load and a failed build went on without a test image"
STUB_BUILD_FAIL=1 run_load no && fail "a failed build went on without a test image"
[ "$(cat "$tmp/load.log")" = "image build" ] || fail "no checked image: the step did not simply build: $(cat "$tmp/load.log")"
run_load no || fail "a plain build failed: $(cat "$tmp/load.out")"
grep -q 'docker image rm' "$tmp/load.log" && fail "a plain build removed an image"
# the base has no in-test-image.sh: image-load fails by name
PATH="$tmp/lstub:$PATH" STUB_TAG="$TAG" STUB_LOG="$tmp/load.log" "$S" image-load "$tmp/nowork" "$tmp/larch" > "$tmp/nowork.out" 2>&1 && fail "image-load went on with no in-test-image.sh"
grep -q 'predates the test container' "$tmp/nowork.out" || fail "image-load with no script does not say the base predates the test container: $(cat "$tmp/nowork.out")"
grep -q 'dispatch from feat/audit-report-export' "$tmp/nowork.out" || fail "image-load with no script does not say to dispatch from feat"
grep -q 'MERGE ROUND' "$tmp/nowork.out" || fail "image-load with no script does not name the MERGE ROUND brief"

# smaller pins: a manifest with a bad sha or architecture shape is malformed; a bad tag is refused
mk_dl "$tmp/dl"; printf 'tag=%s\ntar-sha256=zzz\narch=arm64\n' "$TAG" > "$tmp/dl/image-manifest/image-manifest.txt"; check_fell_back "a manifest with a short sha256" "malformed"
mk_dl "$tmp/dl"; printf 'tag=%s\ntar-sha256=%s\narch=ARM 64\n' "$TAG" "$(printf '%064d' 1)" > "$tmp/dl/image-manifest/image-manifest.txt"; check_fell_back "a manifest with an odd architecture" "malformed"
mk_dl "$tmp/dl"; "$S" image-check "$tmp/dl" "not-a-tag" arm64 "$tmp/arch" > /dev/null 2>&1 && fail "image-check took a malformed expected tag"
printf '#!/bin/sh\necho not-a-tag\n' > "$tmp/lw/scripts/in-test-image-bad.sh"
mkdir -p "$tmp/lbad/scripts"; printf '#!/bin/sh\necho not-a-tag\n' > "$tmp/lbad/scripts/in-test-image.sh"; chmod +x "$tmp/lbad/scripts/in-test-image.sh"
PATH="$tmp/dstub:$PATH" STUB_DOCKER_LOG="$tmp/docker.log" "$S" image-package "$tmp/lbad" "$tmp/pkbad" "$tmp/pkarch" > /dev/null 2>&1 && fail "image-package took a malformed tag"
# the manifest file is deleted on a fall back too
mk_dl "$tmp/dl" "camerata-test-image:fedcba9876543210"
"$S" image-check "$tmp/dl" "$TAG" arm64 "$tmp/arch" > /dev/null || fail "a fall back failed"
[ ! -e "$tmp/dl/image-manifest/image-manifest.txt" ] || fail "the downloaded manifest is left after a fall back"

# digest: covers file bytes, file modes, entry types, symlink targets and names.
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
mkd "$tmp/d8"; ln -s "$(printf 'a\nb')" "$tmp/d8/a/nl"
"$S" digest "$tmp/d8" > /dev/null 2>&1 && fail "digest accepted a symlink target with a newline"
# A symlink and an empty folder of the same name and mode must not collide.
mkdir -p "$tmp/e1" "$tmp/e2"; ln -s x "$tmp/e1/n"; mkdir "$tmp/e2/n"
[ "$("$S" digest "$tmp/e1")" != "$("$S" digest "$tmp/e2")" ] || fail "a symlink and a folder digest the same"

# manifest-write and manifest-read: strict.
asha() { # <file> : the file's sha256
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}
as1="$(printf 'archive one' | { if command -v sha256sum > /dev/null 2>&1; then sha256sum; else shasum -a 256; fi; } | cut -d' ' -f1)"
"$S" manifest-write "$tmp/m1" "$sha" "$g1" "$as1"
mo="$("$S" manifest-read "$tmp/m1")"
printf '%s\n' "$mo" | grep -qx "feat-sha=${sha}" || fail "manifest-read lost the feat sha"
printf '%s\n' "$mo" | grep -qx "digest=${g1}" || fail "manifest-read lost the digest"
printf '%s\n' "$mo" | grep -qx "archive-sha256=${as1}" || fail "manifest-read lost the archive sha256"
printf 'feat-sha=%s\ndigest=xyz\narchive-sha256=%s\n' "$sha" "$as1" > "$tmp/m3"
"$S" manifest-read "$tmp/m3" > /dev/null 2>&1 && fail "manifest-read accepted a short digest"
printf 'feat-sha=nope\ndigest=%s\narchive-sha256=%s\n' "$g1" "$as1" > "$tmp/m2"
"$S" manifest-read "$tmp/m2" > /dev/null 2>&1 && fail "manifest-read accepted a bad feat sha"
printf 'feat-sha=%s\ndigest=%s\narchive-sha256=%s\nextra=1\n' "$sha" "$g1" "$as1" > "$tmp/m4"
"$S" manifest-read "$tmp/m4" > /dev/null 2>&1 && fail "manifest-read accepted an extra line"
printf 'feat-sha=%s\ndigest=%s\n' "$sha" "$g1" > "$tmp/m6"
"$S" manifest-read "$tmp/m6" > /dev/null 2>&1 && fail "a two-line manifest is accepted"
printf 'feat-sha=%s\ndigest=%s\narchive-sha256=zzz\n' "$sha" "$g1" > "$tmp/m7"
"$S" manifest-read "$tmp/m7" > /dev/null 2>&1 && fail "a bad archive-sha256 is accepted"
printf 'feat-sha=%s\narchive-sha256=%s\ndigest=%s\n' "$sha" "$as1" "$g1" > "$tmp/m8"
"$S" manifest-read "$tmp/m8" > /dev/null 2>&1 && fail "manifest-read accepted the lines in the wrong order"
"$S" manifest-read "$tmp/nonexistent" > /dev/null 2>&1 && fail "manifest-read accepted a missing file"
"$S" manifest-write "$tmp/m5" "$sha" "short" "$as1" > /dev/null 2>&1 && fail "manifest-write accepted a short digest"
# A value is checked whole: a good first line with more after it is not a sha or a digest (a per-line
# grep matched the first line and let the rest into the manifest).
"$S" manifest-write "$tmp/m9" "$sha
extra=1" "$g1" "$as1" > /dev/null 2>&1 && fail "manifest-write accepted a feat sha with a second line"
"$S" manifest-write "$tmp/m9" "$sha" "$g1
extra=1" "$as1" > /dev/null 2>&1 && fail "manifest-write accepted a digest with a second line"
"$S" manifest-write "$tmp/m5" "$sha" "$g1" "short" > /dev/null 2>&1 && fail "manifest-write accepted a short archive sha256"
"$S" manifest-write "$tmp/m5" "$sha" "$g1" > /dev/null 2>&1 && fail "manifest-write accepted no archive sha256"

# pack and install: the round trip keeps modes and the digest; every failure deletes and says why,
# and exits 0.
mkdir -p "$tmp/src/cargo-home" "$tmp/src/debug"
printf 'dep' > "$tmp/src/cargo-home/dep.crate"
printf '#!/bin/sh\necho hi\n' > "$tmp/src/debug/build-script"
chmod 755 "$tmp/src/debug/build-script"
ln -s ../cargo-home/dep.crate "$tmp/src/debug/link"
gs="$("$S" digest "$tmp/src")"
"$S" pack "$tmp/src" "$tmp/tree.tar.gz"
[ -s "$tmp/tree.tar.gz" ] || fail "pack made no archive"
"$S" manifest-write "$tmp/man" "$sha" "$gs" "$(asha "$tmp/tree.tar.gz")"
inst_run() { # <archive> <manifest> <target> : install deletes its inputs, so give it copies
  ia="$1"; im="$2"
  if [ -f "$1" ]; then cp "$1" "$tmp/in.archive"; ia="$tmp/in.archive"; fi
  if [ -f "$2" ]; then cp "$2" "$tmp/in.manifest"; im="$tmp/in.manifest"; fi
  "$S" install "$ia" "$im" "$3" 7
}
out="$(inst_run "$tmp/tree.tar.gz" "$tmp/man" "$tmp/work/target/test-image")" || fail "install failed on a good archive"
[ -d "$tmp/work/target/test-image" ] || fail "install did not leave the verified tree"
[ -x "$tmp/work/target/test-image/debug/build-script" ] || fail "install lost the execute bit"
[ -L "$tmp/work/target/test-image/debug/link" ] || fail "install lost the symlink"
[ "$("$S" digest "$tmp/work/target/test-image")" = "$gs" ] || fail "the installed tree digests differently"
printf '%s\n' "$out" | grep -qi 'hit' || fail "install does not report a hit"
printf '%s\n' "$out" | grep -qi 'download' || fail "install does not show the download time"
printf '%s\n' "$out" | grep -qi 'verify' || fail "install does not show the verify time"
printf '%s\n' "$out" | grep -qi 'MiB' || fail "install does not show the size"
[ ! -e "$tmp/work/target/test-image.staging" ] || fail "install left its staging folder"
# A tampered tree: one more file than the warm run digested. Its manifest carries the archive's own
# sha256, so the archive check passes and the tree digest is what refuses it.
cp -R "$tmp/src" "$tmp/bad"; printf 'poison' > "$tmp/bad/debug/evil"
"$S" pack "$tmp/bad" "$tmp/bad.tar.gz"
"$S" manifest-write "$tmp/manbad" "$sha" "$gs" "$(asha "$tmp/bad.tar.gz")"
out="$(inst_run "$tmp/bad.tar.gz" "$tmp/manbad" "$tmp/w2/target/test-image")" || fail "install failed the run on a mismatch"
[ ! -e "$tmp/w2/target/test-image" ] || fail "install kept a tree whose digest does not match"
[ ! -e "$tmp/w2/target/test-image.staging" ] || fail "install left staging after a mismatch"
printf '%s\n' "$out" | grep -qi 'digest mismatch' || fail "install does not say digest mismatch"
printf '%s\n' "$out" | grep -qi 'cold' || fail "install does not say cold build"
# An archive changed after the manifest was written: another tree packed, the old manifest reused.
out="$(inst_run "$tmp/bad.tar.gz" "$tmp/man" "$tmp/w2b/target/test-image")" || fail "install failed the run on an archive sha256 mismatch"
[ ! -e "$tmp/w2b/target/test-image" ] || fail "install kept a tree from an archive that is not the one uploaded"
[ ! -e "$tmp/w2b/target/test-image.staging" ] || fail "install unpacked an archive that is not the one uploaded"
printf '%s\n' "$out" | grep -qi 'archive sha256 mismatch' || fail "install does not report the archive sha256 mismatch"
# A byte appended to a copy of the good archive.
cp "$tmp/tree.tar.gz" "$tmp/appended.tar.gz"; printf 'x' >> "$tmp/appended.tar.gz"
out="$(inst_run "$tmp/appended.tar.gz" "$tmp/man" "$tmp/w2c/target/test-image")" || fail "install failed the run on an appended archive"
[ ! -e "$tmp/w2c/target/test-image" ] || fail "install kept a tree from an appended archive"
printf '%s\n' "$out" | grep -qi 'archive sha256 mismatch' || fail "an appended byte did not give an archive sha256 mismatch"
# A missing archive, a missing manifest and a bad manifest.
mkdir -p "$tmp/w3/target/test-image"; printf 'x' > "$tmp/w3/target/test-image/f"
out="$(inst_run "$tmp/none.tar.gz" "$tmp/man" "$tmp/w3/target/test-image")" || fail "install failed on a missing archive"
[ ! -e "$tmp/w3/target/test-image" ] || fail "install kept a tree after a missing archive"
printf '%s\n' "$out" | grep -qi 'archive' || fail "install does not say the archive is missing"
out="$(inst_run "$tmp/tree.tar.gz" "$tmp/none-man" "$tmp/w4/target/test-image")" || fail "install failed on a missing manifest"
[ ! -e "$tmp/w4/target/test-image" ] || fail "install kept a tree with no manifest"
printf '%s\n' "$out" | grep -qi 'manifest' || fail "install does not say the manifest is missing"
printf 'junk\n' > "$tmp/badman"
inst_run "$tmp/tree.tar.gz" "$tmp/badman" "$tmp/w5/target/test-image" > /dev/null || fail "install failed on a bad manifest"
[ ! -e "$tmp/w5/target/test-image" ] || fail "install kept a tree with a bad manifest"
# A corrupt archive, and an archive that names a path outside the folder.
printf 'not a tar' > "$tmp/corrupt.tar.gz"
inst_run "$tmp/corrupt.tar.gz" "$tmp/man" "$tmp/w6/target/test-image" > /dev/null || fail "install failed on a corrupt archive"
[ ! -e "$tmp/w6/target/test-image" ] || fail "install kept a tree from a corrupt archive"
# Traversal: the member is really named ../escape.txt (tar -P keeps it on GNU tar and bsdtar), the
# manifest carries the archive's real sha256 so the unsafe-path guard is what refuses it.
mkdir -p "$tmp/trav/in"; printf 'x' > "$tmp/trav/escape.txt"
( cd "$tmp/trav/in" && tar -czPf "$tmp/trav.tar.gz" ../escape.txt ) || fail "the traversal fixture could not be built"
tar -tzf "$tmp/trav.tar.gz" | head -1 | grep -q '^\.\./' || fail "the traversal fixture does not hold a ../ member"
"$S" manifest-write "$tmp/mantrav" "$sha" "$gs" "$(asha "$tmp/trav.tar.gz")"
out="$(inst_run "$tmp/trav.tar.gz" "$tmp/mantrav" "$tmp/w7/target/test-image")" || fail "install failed on a traversal archive"
[ ! -e "$tmp/w7/target/test-image" ] || fail "install kept a tree from a traversal archive"
[ ! -e "$tmp/w7/target/escape.txt" ] && [ ! -e "$tmp/w7/escape.txt" ] || fail "a traversal archive wrote outside the staging folder"
printf '%s\n' "$out" | grep -qi 'unsafe' || fail "install does not say the archive is unsafe"
# The same with a listing over 64 KiB and the unsafe entry first: a guard that pipes the listing into
# grep -q dies of SIGPIPE under pipefail and reads that as no match.
mkdir -p "$tmp/big/in/many"; printf 'x' > "$tmp/big/escape.txt"
i=0
while [ "$i" -lt 1500 ]; do
  printf 'y' > "$tmp/big/in/many/a-fairly-long-file-name-to-fill-the-listing-quickly-number-$i.txt"
  i=$((i + 1))
done
( cd "$tmp/big/in" && tar -czPf "$tmp/big.tar.gz" ../escape.txt many ) || fail "the large traversal fixture could not be built"
tar -tzf "$tmp/big.tar.gz" | head -1 | grep -q '^\.\./' || fail "the large fixture does not list the ../ member first"
[ "$(tar -tzf "$tmp/big.tar.gz" | wc -c | tr -d ' ')" -gt 65536 ] || fail "the large fixture listing is not over 64 KiB"
"$S" manifest-write "$tmp/manbig" "$sha" "$gs" "$(asha "$tmp/big.tar.gz")"
out="$(inst_run "$tmp/big.tar.gz" "$tmp/manbig" "$tmp/w8/target/test-image")" || fail "install failed on a large traversal archive"
[ ! -e "$tmp/w8/target/test-image" ] || fail "install kept a tree from a large traversal archive"
printf '%s\n' "$out" | grep -qi 'unsafe' || fail "install let a large traversal archive past the unsafe-path guard"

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
grep -q 'targets\[\]' "$Wm" || fail "the names file does not include every target name"
grep -q 'pipefail' "$Wm" || fail "the names pipeline has no pipefail"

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
for w in 'never saves' 'main' 'gh workflow run agent-cache-warm.yml' 'artifact' 'digest' 'manifest' 'untrusted' 'residual' 'cold' 'actions: read' '3 days'; do
  printf '%s\n' "$sec" | grep -q "$w" || fail "Compile cache docs lack: $w"
done
for w in 'prebuilt test image' 'image-check' 'tag' 'sha256' 'architecture' 'loaded from warm run' 'builds the image from the mirror'; do
  printf '%s\n' "$sec" | grep -q "$w" || fail "the prebuilt test image docs lack: $w"
done
printf '%s\n' "$sec" | grep -q 'actions/cache' && fail "the Compile cache docs still describe actions/cache as the transport"
echo "OK: agent-build cache tests passed"
