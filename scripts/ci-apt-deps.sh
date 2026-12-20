#!/usr/bin/env bash
# System packages the workspace needs to build on the Ubuntu CI runner: the desktop crate
# (GTK / WebKitGTK / tray / xdo) and the TLS and D-Bus bindings behind the OS keyring, plus
# CJK and emoji fonts so typst can render the multi-byte PDF text tests the way macOS does.
#
# A broken runner can fetch only some of its package lists: on one (#989) `apt-get update`
# fetched the packages.microsoft.com list alone, and the install then could not locate any of
# the Ubuntu packages (exit 100). So after each update the script checks that the Ubuntu
# archive is listed (`apt-cache policy` shows a candidate for one of its packages) and updates
# again, up to three more times with a short wait, before it fails with a message naming the
# runner fault. A failed install gets one more try after a fresh update. The install is never
# skipped: without these packages the build and the tests cannot run.
#
# Tested by scripts/test-ci-apt-deps.sh, which stubs apt-get on PATH.

set -euo pipefail

PACKAGES=(
  pkg-config
  libssl-dev
  libdbus-1-dev
  libgtk-3-dev
  libwebkit2gtk-4.1-dev
  libxdo-dev
  libayatana-appindicator3-dev
  librsvg2-dev
  fonts-noto-cjk
  fonts-noto-color-emoji
)
# A package only the Ubuntu archive carries: a candidate for it means the archive was fetched.
ARCHIVE_PROBE=libgtk-3-dev
# Updates after the first one, when the archive is missing.
UPDATE_RETRIES=3
# Seconds between updates. The shell test sets it to 0.
RETRY_WAIT_SECS="${CI_APT_RETRY_WAIT_SECS:-10}"

# apt's own retry of a failed fetch, passed to every apt-get call below (#1384). The same two
# numbers as the ARGs in ci/test-image/Dockerfile (scripts/test-test-image-pins.sh checks they
# match). apt waits longer between tries when Acquire::Retries::Delay is on.
APT_RETRIES="${APT_RETRIES:-5}"
APT_HTTP_TIMEOUT_SECONDS="${APT_HTTP_TIMEOUT_SECONDS:-30}"
APT_OPTS=(
  -o "Acquire::Retries=${APT_RETRIES}"
  -o "Acquire::Retries::Delay=true"
  -o "Acquire::http::Timeout=${APT_HTTP_TIMEOUT_SECONDS}"
  -o "Acquire::https::Timeout=${APT_HTTP_TIMEOUT_SECONDS}"
)

# The listing is read whole before it is searched: `apt-cache policy | grep -q` closes the pipe at
# the first match, the writer can die of SIGPIPE while it still has lines to write, and under
# pipefail that read as "no candidate" on a healthy archive (seen in the test image's build, #1105).
archive_listed() {
  local listing
  listing="$(apt-cache policy "$ARCHIVE_PROBE" 2>/dev/null)" || return 1
  grep -q '^ *Candidate: [^(]' <<< "$listing"
}

# Update until the Ubuntu archive is listed, or fail naming the runner fault.
update_until_archive_listed() {
  local attempt
  for ((attempt = 0; attempt <= UPDATE_RETRIES; attempt++)); do
    if ((attempt > 0)); then
      echo "ci-apt-deps: the Ubuntu archive is not in the package lists (no candidate for" \
        "$ARCHIVE_PROBE); updating again in ${RETRY_WAIT_SECS}s (retry $attempt of $UPDATE_RETRIES)" >&2
      sleep "$RETRY_WAIT_SECS"
    fi
    # A failed update is retried like an incomplete one; whether the archive is listed decides.
    sudo apt-get "${APT_OPTS[@]}" update || true
    if archive_listed; then
      return 0
    fi
  done
  echo "ci-apt-deps: runner fault: after $((UPDATE_RETRIES + 1)) runs of apt-get update the" \
    "Ubuntu archive is still not in this runner's package lists (apt-cache policy shows no" \
    "candidate for $ARCHIVE_PROBE), so the build packages cannot be installed. This is the" \
    "runner's apt sources or network, not the change under test: rerun the job." >&2
  exit 1
}

install_packages() {
  sudo apt-get "${APT_OPTS[@]}" install -y --no-install-recommends "${PACKAGES[@]}"
}

update_until_archive_listed
if ! install_packages; then
  echo "ci-apt-deps: apt-get install failed; updating the package lists and trying once more" >&2
  sleep "$RETRY_WAIT_SECS"
  update_until_archive_listed
  status=0
  install_packages || status=$?
  if ((status != 0)); then
    echo "ci-apt-deps: runner fault: apt-get install failed twice (exit $status), the second" \
      "time after a fresh update with the Ubuntu archive listed. See apt's messages above. If" \
      "this change did not touch the package list above, it is the runner's apt sources or" \
      "network, not the change under test: rerun the job." >&2
    exit "$status"
  fi
fi
