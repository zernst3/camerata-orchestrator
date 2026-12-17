#!/usr/bin/env bash
# The one source of truth for the agent compile cache (#1361): the cargo flags, the cache key, the
# build commands and the size tiers. Both .github/workflows/agent-build.yml (restore only) and
# .github/workflows/agent-cache-warm.yml (the only saver) call it, so a flag change moves both
# jobs and cannot silently miss the cache. scripts/test-agent-build-cache.sh pins that neither
# workflow writes a flag, a key part or a build command of its own.
#
#   agent-build-cache-key.sh env                  NAME=VALUE lines: the cargo env the agent runs with
#   agent-build-cache-key.sh commands             the commands the warm build runs, one per line
#   agent-build-cache-key.sh outputs <work-dir>   key= and restore-keys<< lines for GITHUB_OUTPUT
#   agent-build-cache-key.sh fit <target-dir> <cap-mb> <names-file>
#                                                 shrink a target dir under the cap; line 1 is the tier
#
# Kept to bash 3.2.
set -euo pipefail

# Bump the version to start a new cache lineage (an old one then ages out on its own).
KEY_PREFIX="agent-cache-v1"

mode="${1:-}"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum | cut -d' ' -f1
  else
    shasum -a 256 | cut -d' ' -f1
  fi
}

case "$mode" in
  env)
    # These are the values the agent step passes under `env -i`, and the warm build's. A different
    # RUSTFLAGS is a different cargo fingerprint, so a cache built with other flags is all misses.
    echo "RUSTFLAGS=-D warnings"
    echo "CARGO_TERM_COLOR=always"
    echo "CI=true"
    ;;
  commands)
    # The two commands an agent runs most: compile every test binary, and clippy on all targets.
    echo "cargo test --locked --workspace --no-run"
    echo "cargo clippy --locked --workspace --all-targets"
    ;;
  outputs)
    work="${2:?usage: $0 outputs <work-dir>}"
    # The image tag is a hash of the Dockerfile, the toolchain file and the install scripts, so it
    # is the "image digest" part of the key. `tag` needs no docker.
    tag="$("${work}/scripts/in-test-image.sh" tag)"
    img="${tag#*:}"
    lock="$(sha_of < "${work}/Cargo.lock" | cut -c1-16)"
    if [ -f "${work}/rust-toolchain.toml" ]; then
      tool="$(sha_of < "${work}/rust-toolchain.toml" | cut -c1-16)"
    elif [ -f "${work}/rust-toolchain" ]; then
      tool="$(sha_of < "${work}/rust-toolchain" | cut -c1-16)"
    else
      echo "agent-build-cache-key: no rust-toolchain(.toml) in ${work}" >&2
      exit 1
    fi
    head_sha="$(git -C "$work" rev-parse HEAD)"
    base="${KEY_PREFIX}-${img}-${tool}-${lock}"
    echo "key=${base}-${head_sha}"
    # Same image, toolchain and lock first; then the same image and toolchain with any lock (cargo
    # recompiles only what the lock change touched).
    echo "restore-keys<<CAMERATA_EOF"
    echo "${base}-"
    echo "${KEY_PREFIX}-${img}-${tool}-"
    echo "CAMERATA_EOF"
    ;;
  fit)
    t="${2:?usage: $0 fit <target-dir> <cap-mb> <names-file>}"
    cap="${3:?cap in MiB}"
    names="${4:?names file}"
    [ -d "$t" ] || { echo "agent-build-cache-key: ${t} is not a directory" >&2; exit 1; }
    # The test home holds test debris, never a build input.
    rm -rf "${t:?}/home"
    size_mb() { echo $(( ($(du -sk "$t" | cut -f1) + 1023) / 1024 )); }
    tier=full
    if [ "$(size_mb)" -gt "$cap" ]; then
      # Tier 2: incremental state is the workspace's own and the biggest piece to go first.
      rm -rf "${t:?}/debug/incremental" "${t:?}/release/incremental"
      tier=no-incremental
    fi
    if [ "$(size_mb)" -gt "$cap" ]; then
      # Tier 3: dependency artifacts only; the workspace crates compile again on the agent run.
      while IFS= read -r n; do
        [ -n "$n" ] || continue
        u="$(printf '%s' "$n" | tr '-' '_')"
        for p in debug release; do
          rm -rf "${t:?}/${p:?}/deps/${u:?}-"* "${t:?}/${p:?}/deps/lib${u:?}-"* \
            "${t:?}/${p:?}/.fingerprint/${n:?}-"* "${t:?}/${p:?}/build/${n:?}-"* \
            "${t:?}/${p:?}/${n:?}" "${t:?}/${p:?}/${u:?}"
        done
      done < "$names"
      tier=deps-only
    fi
    if [ "$(size_mb)" -gt "$cap" ]; then
      # Tier 4: just the downloaded and unpacked crates; every dependency compiles again.
      rm -rf "${t:?}/debug" "${t:?}/release"
      tier=cargo-home-only
    fi
    echo "$tier"
    echo "size_mb=$(size_mb)"
    ;;
  *)
    echo "usage: $0 env | commands | outputs <work-dir> | fit <target-dir> <cap-mb> <names-file>" >&2
    exit 2
    ;;
esac
