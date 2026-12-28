#!/usr/bin/env bash
# Install the Semgrep that Camerata pins, for the tests that run the real one.
#
# Those tests (their names start with `live_semgrep`) show what no fake can: which files Semgrep
# reads and what it leaves out. Under CI they fail where it is missing, so every CI job that runs
# the server's tests runs this first.
#
# Version and checksums are the product's own: crates/server/assets/semgrep/requirements.txt, with
# the pip options that pinned_tools::semgrep uses. pip refuses a file with another checksum, and
# then nothing is linked. Needs python3 with venv and pip (Ubuntu 24.04 has 3.12, the version the
# list was made for).
#
# It goes into a virtual environment of its own, with a link in /usr/local/bin (sudo where needed).
# CI_SEMGREP_DIR and CI_SEMGREP_BIN_DIR choose other places, also for the shell test
# (scripts/test-ci-install-semgrep.sh).

set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
REQUIREMENTS="$ROOT/crates/server/assets/semgrep/requirements.txt"
DIR="${CI_SEMGREP_DIR:-$HOME/.camerata-ci/semgrep}"
BIN_DIR="${CI_SEMGREP_BIN_DIR:-/usr/local/bin}"

wanted="$(sed -n 's/^semgrep==\([0-9.]*\).*/\1/p' "$REQUIREMENTS")"
if [ -z "$wanted" ]; then
  echo "ci-install-semgrep: no semgrep version in $REQUIREMENTS; nothing was installed." >&2
  exit 1
fi

python3 -m venv "$DIR"
"$DIR/bin/python" -m pip install --quiet --disable-pip-version-check \
  --require-hashes --only-binary=:all: --no-deps -r "$REQUIREMENTS"

# No request to the vendor for its newest version.
got="$(SEMGREP_ENABLE_VERSION_CHECK=0 "$DIR/bin/semgrep" --version)"
if [ "$got" != "$wanted" ]; then
  echo "ci-install-semgrep: installed '$got', wanted '$wanted'; it is not linked." >&2
  exit 1
fi
if [ -w "$BIN_DIR" ]; then
  ln -sf "$DIR/bin/semgrep" "$BIN_DIR/semgrep"
else
  sudo ln -sf "$DIR/bin/semgrep" "$BIN_DIR/semgrep"
fi
echo "ci-install-semgrep: semgrep $got"
