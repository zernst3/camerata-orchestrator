#!/usr/bin/env bash
# The one source of truth for the agent compile cache (#1361): the cargo flags, the cache key, the
# build commands, the size tiers and the integrity check. Both .github/workflows/agent-build.yml
# (restore and verify only) and .github/workflows/agent-cache-warm.yml (the only saver) call it, so
# a flag change moves both jobs and cannot silently miss the cache. scripts/test-agent-build-cache.sh
# pins that neither workflow writes a flag, a key part or a build command of its own.
#
# The cache is an UNTRUSTED transport. The agent is root on its runner and can reach the Actions
# runtime token, so it can save a cache entry on its own ref (main). The warm run therefore
# publishes {key, digest} as an artifact of its own run (which another run cannot write), and the
# agent job restores that exact key, recomputes the digest and keeps the tree only when it matches.
#
#   agent-build-cache-key.sh env                  NAME=VALUE lines: the cargo env the agent runs with
#   agent-build-cache-key.sh commands             the commands the warm build runs, one per line
#   agent-build-cache-key.sh nonce                32 hex characters from the system's random source
#   agent-build-cache-key.sh outputs <work-dir> <nonce>
#                                                 key= and feat-sha= lines for GITHUB_OUTPUT
#   agent-build-cache-key.sh fit <target-dir> <cap-mb> <names-file>
#                                                 shrink a target dir under the cap; line 1 is the tier
#   agent-build-cache-key.sh digest <dir>         content digest: names, modes, symlink targets, bytes
#   agent-build-cache-key.sh manifest-write <file> <key> <digest>
#   agent-build-cache-key.sh manifest-read <file> strict parse; prints key= and digest= lines
#   agent-build-cache-key.sh verify <dir> <restore-outcome> <cache-hit> <key> <digest>
#                                                 keep <dir> only when its digest is <digest>; else
#                                                 delete it. Prints markdown for the run summary and
#                                                 exits 0, except when a bad tree could not be deleted.
#
# Kept to bash 3.2 (the tests run on a Mac too).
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

valid_key() { printf '%s\n' "$1" | grep -Eq '^agent-cache-v[0-9]+-[A-Za-z0-9]+-[0-9a-f]{16}-[0-9a-f]{16}-[0-9a-f]{40}-[0-9a-f]{32}$'; }
valid_digest() { printf '%s\n' "$1" | grep -Eq '^[0-9a-f]{64}$'; }

# A digest over every entry: its name, its mode, a symlink's target and a file's bytes, in sorted
# order. A name with a newline and any special file (fifo, socket, device) make it fail, so it
# cannot be fooled by a name that forges a line, and a cache holds only files, folders and links.
digest_of() {
  local d="$1" body hasher
  [ -d "$d" ] || return 1
  if [ -n "$(find "$d" -name $'*\n*' -print -quit)" ]; then return 1; fi
  if [ -n "$(find "$d" ! -type f ! -type d ! -type l -print -quit)" ]; then return 1; fi
  if command -v sha256sum > /dev/null 2>&1; then hasher=(sha256sum); else hasher=(shasum -a 256); fi
  body="$(
    cd "$d"
    echo "modes"
    if stat -c '%a' . > /dev/null 2>&1; then
      find . -print0 | LC_ALL=C sort -z | xargs -0 stat -c '%a %n'
    else
      find . -print0 | LC_ALL=C sort -z | xargs -0 stat -f '%Lp %N'
    fi
    echo "links"
    find . -type l -exec sh -c 'for p; do printf "%s -> %s\n" "$p" "$(readlink "$p")"; done' sh {} + | LC_ALL=C sort
    echo "files"
    find . -type f -exec "${hasher[@]}" {} + | LC_ALL=C sort
  )" || return 1
  printf '%s\n' "$body" | sha_of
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
  nonce)
    od -An -N16 -tx1 /dev/urandom | tr -d ' \n'
    echo
    ;;
  outputs)
    work="${2:?usage: $0 outputs <work-dir> <nonce>}"
    nonce="${3:?usage: $0 outputs <work-dir> <nonce>}"
    if ! printf '%s\n' "$nonce" | grep -Eq '^[0-9a-f]{32}$'; then
      echo "agent-build-cache-key: the nonce must be 32 hex characters" >&2
      exit 1
    fi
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
    # The nonce is known only to the warm run that saves, so no other run can take this key first.
    echo "key=${KEY_PREFIX}-${img}-${tool}-${lock}-${head_sha}-${nonce}"
    echo "feat-sha=${head_sha}"
    ;;
  fit)
    t="${2:?usage: $0 fit <target-dir> <cap-mb> <names-file>}"
    cap="${3:?cap in MiB}"
    names="${4:?names file}"
    [ -d "$t" ] || { echo "agent-build-cache-key: ${t} is not a directory" >&2; exit 1; }
    if [ ! -s "$names" ]; then
      echo "agent-build-cache-key: the names file ${names} is empty; refusing to guess the workspace crates" >&2
      exit 1
    fi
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
      # The names file lists every package name and every target name (a test binary is named after
      # its test file, a [[bin]] or [lib] can be renamed).
      while IFS= read -r n; do
        [ -n "$n" ] || continue
        u="$(printf '%s' "$n" | tr '-' '_')"
        for p in debug release; do
          rm -rf "${t:?}/${p:?}/deps/${u:?}-"* "${t:?}/${p:?}/deps/lib${u:?}-"* \
            "${t:?}/${p:?}/.fingerprint/${n:?}-"* "${t:?}/${p:?}/.fingerprint/${u:?}-"* \
            "${t:?}/${p:?}/build/${n:?}-"* "${t:?}/${p:?}/build/${u:?}-"* \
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
  digest)
    d="${2:?usage: $0 digest <dir>}"
    if ! out="$(digest_of "$d")"; then
      echo "agent-build-cache-key: cannot digest ${d} (missing, a name with a newline or a special file)" >&2
      exit 1
    fi
    echo "$out"
    ;;
  manifest-write)
    f="${2:?usage: $0 manifest-write <file> <key> <digest>}"
    key="${3:?key}"
    dig="${4:?digest}"
    valid_key "$key" || { echo "agent-build-cache-key: malformed key" >&2; exit 1; }
    valid_digest "$dig" || { echo "agent-build-cache-key: malformed digest" >&2; exit 1; }
    printf 'key=%s\ndigest=%s\n' "$key" "$dig" > "$f"
    ;;
  manifest-read)
    f="${2:?usage: $0 manifest-read <file>}"
    [ -f "$f" ] || { echo "agent-build-cache-key: no manifest at ${f}" >&2; exit 1; }
    [ "$(wc -l < "$f" | tr -d ' ')" -eq 2 ] || { echo "agent-build-cache-key: the manifest is not exactly two lines" >&2; exit 1; }
    l1="$(sed -n 1p "$f")"
    l2="$(sed -n 2p "$f")"
    case "$l1" in key=*) ;; *) echo "agent-build-cache-key: manifest line 1 is not key=" >&2; exit 1 ;; esac
    case "$l2" in digest=*) ;; *) echo "agent-build-cache-key: manifest line 2 is not digest=" >&2; exit 1 ;; esac
    valid_key "${l1#key=}" || { echo "agent-build-cache-key: malformed key in the manifest" >&2; exit 1; }
    valid_digest "${l2#digest=}" || { echo "agent-build-cache-key: malformed digest in the manifest" >&2; exit 1; }
    echo "$l1"
    echo "$l2"
    ;;
  verify)
    d="${2:?usage: $0 verify <dir> <restore-outcome> <cache-hit> <key> <digest>}"
    outcome="${3:-}"
    hit="${4:-}"
    key="${5:-}"
    want="${6:-}"
    started="$(date +%s)"
    why=""
    kept=false
    if [ -z "$key" ] || [ -z "$want" ]; then
      why="no manifest (the warm run's artifact is missing, expired or unreadable)"
    elif [ "$outcome" != success ]; then
      why="the restore step did not succeed (${outcome:-unknown})"
    elif [ "$hit" != true ]; then
      why="restore miss (no entry for the exact key)"
    elif ! got="$(digest_of "$d")"; then
      why="digest mismatch: the restored tree could not be digested (a special file or an odd name)"
    elif [ "$got" != "$want" ]; then
      why="digest mismatch: the restored tree is not what the warm run saved"
    else
      kept=true
    fi
    echo "### Agent compile cache"
    if [ "$kept" = true ]; then
      size_kb="$(du -sk "$d" | cut -f1)"
      echo "- result: hit, digest verified against the warm run's manifest"
      echo "- key: \`${key}\`"
      echo "- restored size: $(( size_kb / 1024 )) MiB"
    else
      echo "- result: cold build, ${why}"
      if [ -n "$key" ]; then echo "- key asked for: \`${key}\`"; fi
      # Whatever was restored is deleted, never used.
      rm -rf "${d:?}"
      if [ -e "$d" ]; then
        echo "agent-build-cache-key: could not delete the unverified cache at ${d}; failing the run rather than starting the agent on it" >&2
        exit 1
      fi
    fi
    echo "- verify time: $(( $(date +%s) - started )) s"
    ;;
  *)
    echo "usage: $0 env | commands | nonce | outputs <work-dir> <nonce> | fit <target-dir> <cap-mb> <names-file> | digest <dir> | manifest-write <file> <key> <digest> | manifest-read <file> | verify <dir> <outcome> <hit> <key> <digest>" >&2
    exit 2
    ;;
esac
