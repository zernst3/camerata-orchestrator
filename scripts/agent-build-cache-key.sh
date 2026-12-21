#!/usr/bin/env bash
# The one source of truth for the agent compile cache (#1361): the cargo flags, the build commands,
# the size tiers and the integrity check. Both .github/workflows/agent-build.yml (download, verify
# and unpack only) and .github/workflows/agent-cache-warm.yml (the only job that builds and uploads
# the tree) call it, so a flag change moves both jobs and cannot silently miss the cache.
# scripts/test-agent-build-cache.sh pins that neither workflow writes a flag or a build command of
# its own.
#
# The compiled tree travels as an ARTIFACT of the warm run, never through actions/cache. The agent
# is root on its runner and can reach the Actions runtime token, so it can save cache entries on main
# and the cache action would unpack such an archive before anything checked it. An artifact can be
# written only by the run that made it. The warm run also uploads a manifest with the tree's digest;
# the agent job unpacks the tree into a staging folder and keeps it only when the digest matches.
#
#   agent-build-cache-key.sh env                  NAME=VALUE lines: the cargo env the agent runs with
#   agent-build-cache-key.sh commands             the commands the warm build runs, one per line
#   agent-build-cache-key.sh fit <target-dir> <cap-mb> <names-file>
#                                                 shrink a target dir under the cap; line 1 is the tier
#   agent-build-cache-key.sh digest <dir>         content digest: names, types, modes, link targets, bytes
#   agent-build-cache-key.sh file-sha <file>      the file's sha256
#   agent-build-cache-key.sh manifest-write <file> <feat-sha> <digest> <archive-sha256>
#   agent-build-cache-key.sh manifest-read <file> strict parse of exactly three lines; prints
#                                                 feat-sha=, digest= and archive-sha256=
#   agent-build-cache-key.sh pack <dir> <archive> the tree as a gzip tar (a zip artifact would drop
#                                                 the execute bits that build scripts need)
#   agent-build-cache-key.sh fetch <repo> <dest>  download the latest successful warm run's artifacts
#                                                 and its run id (needs GH_TOKEN with actions: read)
#   agent-build-cache-key.sh host-arch            this machine's architecture as arm64 or amd64
#   agent-build-cache-key.sh image-package <work-dir> <out-dir> <archive-dir>
#                                                 the warm run: the test image as a tar plus a three
#                                                 line manifest (tag, tar sha256, architecture) (#1449)
#   agent-build-cache-key.sh image-check <download-dir> <expected-tag> <runner-arch> <archive-dir>
#                                                 the agent job: keep the downloaded image tar (moved
#                                                 into <archive-dir>) only when the tag, the architecture
#                                                 and the sha256 all match; otherwise delete it and say
#                                                 the image is built. Prints markdown, exits 0.
#   agent-build-cache-key.sh install <archive> <manifest> <target-dir> <download-seconds>
#                                                 unpack into <target-dir>.staging, compare the
#                                                 digest, move into place on a match; otherwise
#                                                 delete everything and say why. Prints markdown for
#                                                 the run summary and exits 0, except when a bad tree
#                                                 could not be deleted.
#
# Kept to bash 3.2 (the tests run on a Mac too).
set -euo pipefail

mode="${1:-}"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum | cut -d' ' -f1
  else
    shasum -a 256 | cut -d' ' -f1
  fi
}

# Each value is matched whole, by bash: a grep would match any one line of it (a good first line let
# the rest through), and under pipefail a `grep -q` that stops early can fail the pipe. The pattern sits
# in a variable, unquoted on the right of =~, the form bash 3.2 and later read the same way.
valid_sha() { local re='^[0-9a-f]{40}$'; [[ "$1" =~ $re ]]; }
valid_digest() { local re='^[0-9a-f]{64}$'; [[ "$1" =~ $re ]]; }
valid_image_tag() { local re='^camerata-test-image:[0-9a-f]{16}$'; [[ "$1" =~ $re ]]; }
valid_arch() { local re='^[a-z0-9_]{3,12}$'; [[ "$1" =~ $re ]]; }
# The test image manifest (#1449): exactly tag=, tar-sha256= and arch=, each well formed.
image_manifest_read() { # file -> the three lines, or return 1
  local f="$1" l1 l2 l3
  [ -f "$f" ] && [ "$(wc -l < "$f" | tr -d ' ')" -eq 3 ] || return 1
  l1="$(sed -n 1p "$f")"; l2="$(sed -n 2p "$f")"; l3="$(sed -n 3p "$f")"
  case "$l1" in tag=*) ;; *) return 1 ;; esac
  case "$l2" in tar-sha256=*) ;; *) return 1 ;; esac
  case "$l3" in arch=*) ;; *) return 1 ;; esac
  valid_image_tag "${l1#tag=}" && valid_digest "${l2#tar-sha256=}" && valid_arch "${l3#arch=}" || return 1
  printf '%s\n%s\n%s\n' "$l1" "$l2" "$l3"
}

# A digest over every entry: its name, its type, its mode, a symlink's target and a file's bytes, in
# sorted order. A name or a link target with a newline and any special file (fifo, socket, device)
# make it fail, so a name cannot forge a line, and a cache holds only files, folders and links.
digest_of() {
  local d="$1" body hasher nl
  nl=$'\n'
  [ -d "$d" ] || return 1
  if [ -n "$(find "$d" -name "*${nl}*" -print -quit)" ]; then return 1; fi
  if [ -n "$(find "$d" ! -type f ! -type d ! -type l -print -quit)" ]; then return 1; fi
  if command -v sha256sum > /dev/null 2>&1; then hasher=(sha256sum); else hasher=(shasum -a 256); fi
  body="$(
    cd "$d"
    echo "modes"
    if stat -c '%F %a' . > /dev/null 2>&1; then
      find . -print0 | LC_ALL=C sort -z | xargs -0 stat -c '%F %a %n'
    else
      find . -print0 | LC_ALL=C sort -z | xargs -0 stat -f '%HT %Lp %N'
    fi
    echo "links"
    links="$(
      while IFS= read -r -d '' p; do
        t="$(readlink "$p")"
        if [[ "$t" == *"$nl"* ]]; then exit 1; fi
        printf '%s -> %s\n' "$p" "$t"
      done < <(find . -type l -print0) | LC_ALL=C sort
    )" || exit 1
    printf '%s\n' "$links"
    echo "files"
    find . -type f -exec "${hasher[@]}" {} + | LC_ALL=C sort
  )" || return 1
  printf '%s\n' "$body" | sha_of
}

# Delete a path and fail loudly when it is still there.
delete_or_die() {
  rm -rf "${1:?}"
  if [ -e "$1" ]; then
    echo "agent-build-cache-key: could not delete ${1}; failing the run rather than starting the agent on an unverified cache" >&2
    exit 1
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
      echo "agent-build-cache-key: cannot digest ${d} (missing, a name or link target with a newline or a special file)" >&2
      exit 1
    fi
    echo "$out"
    ;;
  file-sha)
    f="${2:?usage: $0 file-sha <file>}"
    [ -f "$f" ] || { echo "agent-build-cache-key: ${f} is not a file" >&2; exit 1; }
    sha_of < "$f"
    ;;
  manifest-write)
    f="${2:?usage: $0 manifest-write <file> <feat-sha> <digest> <archive-sha256>}"
    fs="${3:?feat sha}"
    dig="${4:?digest}"
    asum="${5:?archive sha256}"
    valid_sha "$fs" || { echo "agent-build-cache-key: malformed feat sha" >&2; exit 1; }
    valid_digest "$dig" || { echo "agent-build-cache-key: malformed digest" >&2; exit 1; }
    valid_digest "$asum" || { echo "agent-build-cache-key: malformed archive sha256" >&2; exit 1; }
    printf 'feat-sha=%s\ndigest=%s\narchive-sha256=%s\n' "$fs" "$dig" "$asum" > "$f"
    ;;
  manifest-read)
    f="${2:?usage: $0 manifest-read <file>}"
    [ -f "$f" ] || { echo "agent-build-cache-key: no manifest at ${f}" >&2; exit 1; }
    [ "$(wc -l < "$f" | tr -d ' ')" -eq 3 ] || { echo "agent-build-cache-key: the manifest is not exactly three lines" >&2; exit 1; }
    l1="$(sed -n 1p "$f")"
    l2="$(sed -n 2p "$f")"
    l3="$(sed -n 3p "$f")"
    case "$l1" in feat-sha=*) ;; *) echo "agent-build-cache-key: manifest line 1 is not feat-sha=" >&2; exit 1 ;; esac
    case "$l2" in digest=*) ;; *) echo "agent-build-cache-key: manifest line 2 is not digest=" >&2; exit 1 ;; esac
    case "$l3" in archive-sha256=*) ;; *) echo "agent-build-cache-key: manifest line 3 is not archive-sha256=" >&2; exit 1 ;; esac
    valid_sha "${l1#feat-sha=}" || { echo "agent-build-cache-key: malformed feat sha in the manifest" >&2; exit 1; }
    valid_digest "${l2#digest=}" || { echo "agent-build-cache-key: malformed digest in the manifest" >&2; exit 1; }
    valid_digest "${l3#archive-sha256=}" || { echo "agent-build-cache-key: malformed archive sha256 in the manifest" >&2; exit 1; }
    echo "$l1"
    echo "$l2"
    echo "$l3"
    ;;
  pack)
    d="${2:?usage: $0 pack <dir> <archive>}"
    out="${3:?archive}"
    [ -d "$d" ] || { echo "agent-build-cache-key: ${d} is not a directory" >&2; exit 1; }
    # Level 1: the build output is mostly object files and the speed matters more than the last bytes.
    tar -cf - -C "$d" . | gzip -1 > "$out"
    ;;
  fetch)
    repo="${2:?usage: $0 fetch <repo> <dest>}"
    dest="${3:?dest}"
    # The latest successful run of the warm workflow that this repository's own trusted code made.
    # Runs from a pull_request are refused (a fork can name its branch main and change the workflow
    # file in its PR, so branch and file name alone prove nothing), and so is any other event or any
    # other head repository. Only a schedule or workflow_dispatch run of this repository, of the
    # warm workflow's own path, on main, is accepted.
    run_id="$(gh api "repos/${repo}/actions/workflows/agent-cache-warm.yml/runs?branch=main&status=success&per_page=30" \
      | jq -r --arg repo "$repo" '[.workflow_runs[]
          | select((.event == "schedule" or .event == "workflow_dispatch")
              and .head_repository.full_name == $repo
              and .path == ".github/workflows/agent-cache-warm.yml"
              and .head_branch == "main")] | .[0].id // empty')"
    case "$run_id" in
      '' | null | *[!0-9]*) echo "agent-build-cache-key: no successful warm run on main" >&2; exit 1 ;;
    esac
    echo "warm run: ${run_id}"
    mkdir -p "$dest"
    printf '%s\n' "$run_id" > "${dest}/run-id"
    # The prebuilt test image (#1449) comes first and may fail without costing the tree: image-check
    # sees a missing file and the build step builds the image as before.
    gh run download "$run_id" --repo "$repo" --name test-image-manifest --dir "${dest}/image-manifest" || true
    gh run download "$run_id" --repo "$repo" --name test-image --dir "${dest}/image" || true
    gh run download "$run_id" --repo "$repo" --name cache-manifest --dir "${dest}/manifest"
    gh run download "$run_id" --repo "$repo" --name compile-cache --dir "${dest}/tree"
    ;;
  install)
    archive="${2:?usage: $0 install <archive> <manifest> <target-dir> <download-seconds>}"
    manifest="${3:?manifest}"
    target="${4:?target dir}"
    dl_seconds="${5:-0}"
    staging="${target}.staging"
    started="$(date +%s)"
    why=""
    kept=false
    feat=""
    want=""
    delete_or_die "$staging"
    if ! mo="$("$0" manifest-read "$manifest" 2> /dev/null)"; then
      why="no usable manifest (the warm run's artifact is missing, expired or malformed)"
    elif [ ! -f "$archive" ]; then
      why="no archive (the warm run's tree artifact is missing or expired)"
    else
      feat="$(printf '%s\n' "$mo" | sed -n 's/^feat-sha=//p')"
      want="$(printf '%s\n' "$mo" | sed -n 's/^digest=//p')"
      want_asum="$(printf '%s\n' "$mo" | sed -n 's/^archive-sha256=//p')"
      # The archive's own sha256 first: nothing reads or unpacks an archive that is not the one the
      # warm run uploaded and recorded.
      if [ "$(sha_of < "$archive")" != "$want_asum" ]; then
        why="the archive is not the one the warm run uploaded (archive sha256 mismatch)"
      elif ! listing="$(tar -tzf "$archive" 2> /dev/null)"; then
        why="the archive could not be read"
      elif grep -Eq '(^/|(^|/)\.\.(/|$))' <<< "$listing"; then
        why="the archive names a path outside its folder (unsafe)"
      else
        mkdir -p "$staging"
        if ! tar -xzf "$archive" -C "$staging" -p --no-same-owner 2> /dev/null; then
          why="the archive could not be unpacked"
        elif ! got="$(digest_of "$staging")"; then
          why="digest mismatch: the unpacked tree could not be digested (a special file or an odd name)"
        elif [ "$got" != "$want" ]; then
          why="digest mismatch: the unpacked tree is not what the warm run digested"
        else
          kept=true
        fi
      fi
    fi
    delete_or_die "$target"
    echo "### Agent compile cache"
    if [ "$kept" = true ]; then
      mkdir -p "$(dirname "$target")"
      mv "$staging" "$target"
      size_kb="$(du -sk "$target" | cut -f1)"
      echo "- result: hit, digest verified against the warm run's manifest (feat ${feat})"
      echo "- size: $(( size_kb / 1024 )) MiB unpacked"
    else
      echo "- result: cold build, ${why}"
      # Whatever was downloaded or unpacked is deleted, never used.
      delete_or_die "$staging"
      rm -f "$archive" "$manifest"
    fi
    echo "- download time: ${dl_seconds} s"
    echo "- verify time (unpack and digest): $(( $(date +%s) - started )) s"
    ;;
  host-arch)
    case "$(uname -m)" in
      aarch64 | arm64) echo arm64 ;;
      x86_64 | amd64) echo amd64 ;;
      *) uname -m ;;
    esac
    ;;
  image-package)
    # The warm run: the image it just built or loaded, as a tar and a three line manifest (#1449).
    work="${2:?usage: $0 image-package <work-dir> <out-dir> <archive-dir>}"
    out="${3:?out dir}"
    adir="${4:?archive dir}"
    tag="$("${work}/scripts/in-test-image.sh" tag)"
    valid_image_tag "$tag" || { echo "agent-build-cache-key: the image tag '${tag}' is malformed" >&2; exit 1; }
    kept="${adir}/camerata-test-image-${tag#*:}.tar"
    mkdir -p "$out"
    if [ -f "$kept" ]; then
      cp "$kept" "${out}/test-image.tar"
    else
      docker save -o "${out}/test-image.tar" "$tag"
    fi
    arch="$(docker image inspect --format '{{.Architecture}}' "$tag")"
    valid_arch "$arch" || { echo "agent-build-cache-key: the image architecture '${arch}' is malformed" >&2; exit 1; }
    tsum="$(sha_of < "${out}/test-image.tar")"
    printf 'tag=%s\ntar-sha256=%s\narch=%s\n' "$tag" "$tsum" "$arch" > "${out}/image-manifest.txt"
    echo "### Test image saved for the agent builds"
    echo "- tag: ${tag}"
    echo "- size: $(( $(du -sk "${out}/test-image.tar" | cut -f1) / 1024 )) MiB"
    echo "- sha256: ${tsum}"
    echo "- architecture: ${arch}"
    ;;
  image-check)
    # The agent job: keep the downloaded image only when its tag is this base's own, its architecture
    # is this runner's and the tar is the one the manifest names. Anything else deletes it, so the
    # image step builds as before. Prints markdown for the run summary and exits 0.
    dl="${2:?usage: $0 image-check <download-dir> <expected-tag> <runner-arch> <archive-dir>}"
    want_tag="${3:?expected tag}"
    host="${4:?runner arch}"
    adir="${5:?archive dir}"
    valid_image_tag "$want_tag" || { echo "agent-build-cache-key: this base's image tag '${want_tag}' is malformed" >&2; exit 1; }
    itar="${dl}/image/test-image.tar"
    iman="${dl}/image-manifest/image-manifest.txt"
    run_id=""
    [ ! -f "${dl}/run-id" ] || run_id="$(head -c 20 "${dl}/run-id" | tr -cd '0-9')"
    placed="${adir}/camerata-test-image-${want_tag#*:}.tar"
    why=""
    if [ ! -f "$iman" ]; then
      why="the warm run's test image manifest is missing (no warm run, or its artifact expired)"
    elif [ ! -f "$itar" ]; then
      why="the warm run's test image tar is missing (its artifact expired or did not upload)"
    elif ! im="$(image_manifest_read "$iman")"; then
      why="the test image manifest is malformed"
    else
      m_tag="$(printf '%s\n' "$im" | sed -n 's/^tag=//p')"
      m_sum="$(printf '%s\n' "$im" | sed -n 's/^tar-sha256=//p')"
      m_arch="$(printf '%s\n' "$im" | sed -n 's/^arch=//p')"
      if [ "$m_tag" != "$want_tag" ]; then
        why="tag mismatch: the warm run's image is ${m_tag} and this base needs ${want_tag}"
      elif [ "$m_arch" != "$host" ]; then
        why="architecture mismatch: the warm run's image is ${m_arch} and this runner is ${host}"
      elif [ "$(sha_of < "$itar")" != "$m_sum" ]; then
        why="tar sha256 mismatch: the tar is not the one the warm run recorded"
      fi
    fi
    echo "### Prebuilt test image"
    if [ -z "$why" ]; then
      mkdir -p "$adir"
      mv "$itar" "$placed"
      printf '%s\n' "${run_id:-unknown}" > "${adir}/warm-run-id"
      echo "- result: ready from warm run ${run_id:-unknown} (tag ${want_tag}, sha256 ${m_sum}, ${host}); the image step loads it with no mirror call"
    else
      rm -f "$itar" "$iman" "$placed"
      echo "- result: build, ${why}. The test image is built from the mirror as before."
    fi
    ;;
  image-load)
    # The agent job's image step, in the base's own work tree (#1449). With a checked tar in <archive-dir>
    # the base's in-test-image.sh loads it. If that fails (the load, the marker or the tool check) the
    # loaded tag is removed, the folder is deleted and the image is built, so the build really builds.
    # A build that fails fails the step: a run never goes on without the test image.
    work="${2:?usage: $0 image-load <work-dir> <archive-dir>}"
    adir="${3:?archive dir}"
    script="${work}/scripts/in-test-image.sh"
    [ -f "$script" ] || { echo "agent-build-cache-key: ${script} is missing: this base predates the test container; dispatch from feat/audit-report-export and name this branch in a MERGE ROUND brief" >&2; exit 1; }
    if ls "$adir"/camerata-test-image-*.tar > /dev/null 2>&1; then
      warm_id="$(head -c 20 "${adir}/warm-run-id" 2> /dev/null | tr -cd '0-9' || true)"
      if (cd "$work" && CAMERATA_TEST_IMAGE_ARCHIVE_DIR="$adir" ./scripts/in-test-image.sh image); then
        rm -rf "$adir"
        echo "- test image: loaded from warm run ${warm_id:-unknown}"
        exit 0
      fi
      echo "the prebuilt test image did not load; falling back to a build"
      want_tag="$(cd "$work" && ./scripts/in-test-image.sh tag)"
      docker image rm -f "$want_tag" > /dev/null 2>&1 || true
      rm -rf "$adir"
      (cd "$work" && env -u CAMERATA_TEST_IMAGE_ARCHIVE_DIR ./scripts/in-test-image.sh image)
      echo "- test image: the prebuilt image did not load (falling back to a build from the mirror), built"
      exit 0
    fi
    (cd "$work" && env -u CAMERATA_TEST_IMAGE_ARCHIVE_DIR ./scripts/in-test-image.sh image)
    echo "- test image: built from the mirror"
    ;;
  *)
    echo "usage: $0 env | commands | fit <target-dir> <cap-mb> <names-file> | digest <dir> | manifest-write <file> <feat-sha> <digest> | manifest-read <file> | pack <dir> <archive> | fetch <repo> <dest> | install <archive> <manifest> <target-dir> <download-seconds> | host-arch | image-package <work-dir> <out-dir> <archive-dir> | image-check <download-dir> <expected-tag> <runner-arch> <archive-dir> | image-load <work-dir> <archive-dir>" >&2
    exit 2
    ;;
esac
