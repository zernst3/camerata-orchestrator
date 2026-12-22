#!/usr/bin/env bash
# Shell test of the test image's pins (#1105): reads ci/test-image/ and the install scripts and
# fails when something that decides a pixel or a click is left floating. It builds nothing and
# needs no docker. What it checks:
#   - the base image is pinned by a real digest (not a tag, not the all-zero placeholder);
#   - packages come from a dated archive snapshot, never the live archive;
#   - the locale and the time zone are fixed, and the image carries its version marker and the
#     Chrome path the harness reads;
#   - the Chrome build the image installs is the one the baselines were approved with, and each
#     CPU has a SHA-256 and an MD5 pinned (the arm64 SHA-256 may not be a placeholder);
#   - typst has a pinned SHA-256 for arm64 (not a placeholder);
#   - rustup-init is fetched by a versioned URL and checked against a SHA-256 written in the
#     Dockerfile (the toolchain itself is pinned by version only; docs/UI_TESTING.md says so);
#   - the fonts: the Dockerfile installs the UI's bundled Inter and JetBrains Mono files with their
#     licenses (the very files crates/ui/src/fonts.rs embeds), and its fontconfig rules send
#     sans-serif, system-ui and serif to Inter and monospace to JetBrains Mono (#1105, story 1b);
#   - every file the Dockerfile copies is one scripts/in-test-image.sh puts in its context;
#   - the Chrome wrapper keeps the pid (exec) and turns the browser sandbox off only there.
#
#   scripts/test-test-image-pins.sh
#
# Kept to bash 3.2 (macOS).
set -u
root="$(cd "$(dirname "$0")/.." && pwd)"
docker_file="${root}/ci/test-image/Dockerfile"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  failures=$((failures + 1))
}
zeros="$(printf '0%.0s' $(seq 1 64))"

scenario="base-image-digest"
from="$(grep -E '^FROM ' "$docker_file" | head -n 1)"
case "$from" in
  *@sha256:*) ;;
  *) fail "the base image is not pinned by a digest: $from" ;;
esac
digest="${from##*@sha256:}"
[ "${#digest}" -eq 64 ] && [ -z "${digest//[0-9a-f]/}" ] || fail "the base digest is not 64 hex digits: $digest"
[ "$digest" != "$zeros" ] || fail "the base digest is still the all-zero placeholder"
[ "$(grep -cE '^FROM ' "$docker_file")" -eq 1 ] || fail "more than one FROM: every stage needs its own pin"

scenario="packages-from-a-snapshot"
grep -q 'snapshot.ubuntu.com' "$docker_file" || fail "apt does not read the snapshot service"
grep -Eq '^ARG APT_SNAPSHOT=[0-9]{8}T[0-9]{6}Z$' "$docker_file" || fail "no dated APT_SNAPSHOT"
grep -q 'archive.ubuntu.com\|ports.ubuntu.com' "$docker_file" && fail "the live archive is named in the Dockerfile"

scenario="fixed-environment"
grep -q 'LANG=C.UTF-8' "$docker_file" || fail "LANG is not C.UTF-8"
grep -q 'LC_ALL=C.UTF-8' "$docker_file" || fail "LC_ALL is not C.UTF-8"
grep -q 'TZ=UTC' "$docker_file" || fail "TZ is not UTC"
grep -q 'CAMERATA_TEST_IMAGE=${IMAGE_VERSION}' "$docker_file" || fail "the image does not carry its version marker"
grep -q 'CAMERATA_CHROME=/usr/local/bin/chrome-in-image' "$docker_file" || fail "CAMERATA_CHROME is not the wrapper"
grep -q ':latest' "$docker_file" && fail "a :latest tag"

scenario="apt-retries-a-failed-fetch"
# The snapshot archive answered 500, 502, 503 and timeouts on 2026-12-17 and ended three agent
# builds (#1384). Every apt call in the image inherits a conf file written before the first one:
# a retry count, a timeout and apt's own delay between retries, each a build argument with a
# default. Losing any of them fails here.
retries_default="$(sed -n 's/^ARG APT_RETRIES=\([0-9][0-9]*\)$/\1/p' "$docker_file")"
timeout_default="$(sed -n 's/^ARG APT_HTTP_TIMEOUT_SECONDS=\([0-9][0-9]*\)$/\1/p' "$docker_file")"
[ -n "$retries_default" ] || fail "no ARG APT_RETRIES with a numeric default"
[ -n "$timeout_default" ] || fail "no ARG APT_HTTP_TIMEOUT_SECONDS with a numeric default"
[ "${retries_default:-0}" -ge 1 ] || fail "APT_RETRIES default is not at least 1"
[ "${timeout_default:-0}" -ge 1 ] || fail "APT_HTTP_TIMEOUT_SECONDS default is not at least 1"
grep -q '/etc/apt/apt.conf.d/80-retries' "$docker_file" || fail "no apt conf file /etc/apt/apt.conf.d/80-retries is written"
grep -q 'Acquire::Retries \\"${APT_RETRIES}\\"' "$docker_file" || fail "the conf file does not set Acquire::Retries from APT_RETRIES"
grep -q 'Acquire::Retries::Delay \\"true\\"' "$docker_file" || fail "the conf file does not turn on apt's delay between retries (Acquire::Retries::Delay)"
grep -q 'Acquire::http::Timeout \\"${APT_HTTP_TIMEOUT_SECONDS}\\"' "$docker_file" || fail "the conf file does not set Acquire::http::Timeout from APT_HTTP_TIMEOUT_SECONDS"
grep -q 'Acquire::https::Timeout \\"${APT_HTTP_TIMEOUT_SECONDS}\\"' "$docker_file" || fail "the conf file does not set Acquire::https::Timeout (the snapshot redirects to https)"
conf_line="$(grep -n '/etc/apt/apt.conf.d/80-retries' "$docker_file" | head -n 1 | cut -d: -f1)"
first_apt_line="$(grep -n 'apt-get' "$docker_file" | grep -v '^[0-9]*:#' | head -n 1 | cut -d: -f1)"
if [ -n "$conf_line" ] && [ -n "$first_apt_line" ]; then
  [ "$conf_line" -lt "$first_apt_line" ] || fail "the retry conf is written after the first apt-get (line $conf_line, apt-get at $first_apt_line)"
fi
# Fail closed: no fallback to another mirror when the retries run out.
grep -Eq 'Acquire::Retries[^ ]* +\\?"0' "$docker_file" && fail "the conf file turns retries off"
grep -q '|| apt-get\|apt-get .*|| true' "$docker_file" && fail "an apt-get in the Dockerfile falls back or ignores its failure"
# The runner-side script reads the same two defaults, so the image and the runner never drift.
deps="${root}/scripts/ci-apt-deps.sh"
grep -q "APT_RETRIES:-${retries_default}}" "$deps" || fail "ci-apt-deps.sh does not default APT_RETRIES to the Dockerfile's ${retries_default}"
grep -q "APT_HTTP_TIMEOUT_SECONDS:-${timeout_default}}" "$deps" || fail "ci-apt-deps.sh does not default APT_HTTP_TIMEOUT_SECONDS to the Dockerfile's ${timeout_default}"

scenario="chrome-matches-the-baselines"
approved="$(head -n 1 "${root}/crates/ui/tests/visual/baselines/CHROME_VERSION")"
grep -q "VERSION=\"\${CI_CHROME_VERSION:-${approved}}\"" "${root}/scripts/ci-install-chrome.sh" || fail "ci-install-chrome.sh does not pin ${approved}"
grep -q 'ci-install-chrome.sh' "$docker_file" || fail "the Dockerfile does not run ci-install-chrome.sh"
arm="$(sed -n '/aarch64 | arm64)/,/;;/p' "${root}/scripts/ci-install-chrome.sh")"
case "$arm" in *"SHA256=\"${zeros}\""*) fail "the arm64 Chrome SHA-256 is still the placeholder" ;; esac
case "$arm" in *'MD5="'*) ;; *) fail "no arm64 Chrome MD5" ;; esac

scenario="typst-pinned-for-arm64"
typst_arm="$(sed -n '/aarch64 | arm64)/,/;;/p' "${root}/scripts/ci-install-typst.sh")"
case "$typst_arm" in *"TYPST_SHA256=\"${zeros}\""*) fail "the arm64 typst SHA-256 is still the placeholder" ;; esac
grep -q 'ci-install-typst.sh' "$docker_file" || fail "the Dockerfile does not run ci-install-typst.sh"

scenario="process-tools-installed"
# pgrep and pkill (the click-through cleanup tests use them) come from procps, which is listed so
# the image always has them, whatever the base carries.
grep -Eq '^ +.*procps( |$)' "$docker_file" || fail "procps (pgrep, pkill) is not in the image's package list"

scenario="rustup-init-pinned"
# rustup-init comes from a versioned URL with a SHA-256 written down here, never the moving
# "latest" file with a checksum from the same server.
ru_version="$(sed -n 's/^ARG RUSTUP_VERSION=\([0-9][0-9.]*\)$/\1/p' "$docker_file")"
ru_sha="$(sed -n 's/^ARG RUSTUP_INIT_SHA256_AARCH64=\([0-9a-f]*\)$/\1/p' "$docker_file")"
[ -n "$ru_version" ] || fail "no RUSTUP_VERSION pin (a version such as 1.29.3)"
[ "${#ru_sha}" -eq 64 ] || fail "no 64 hex digit RUSTUP_INIT_SHA256_AARCH64 pin"
[ "$ru_sha" != "$zeros" ] || fail "the rustup-init SHA-256 is the placeholder"
grep -q 'rustup/archive/${RUSTUP_VERSION}/' "$docker_file" || fail "rustup-init is not fetched from the versioned archive URL"
grep -q 'rustup/dist/' "$docker_file" && fail "rustup-init is fetched from the moving dist URL"
grep -q 'rustup-init.sha256' "$docker_file" && fail "the checksum is fetched from the same server as the binary"
grep -q 'sha256sum -c' "$docker_file" || fail "rustup-init is not checked against its pinned SHA-256"

scenario="toolchain-from-the-file"
grep -q 'rust-toolchain.toml' "$docker_file" || fail "the Dockerfile does not read rust-toolchain.toml"
grep -q 'ci-apt-deps.sh' "$docker_file" || fail "the Dockerfile does not use ci-apt-deps.sh"

scenario="bundled-fonts"
fonts_dir="${root}/crates/server/templates/fonts"
for f in Inter-Regular.ttf Inter-Italic.ttf Inter-SemiBold.ttf Inter-SemiBoldItalic.ttf JetBrainsMono-Regular.ttf Inter-OFL.txt JetBrainsMono-OFL.txt; do
  [ -f "${fonts_dir}/${f}" ] || fail "the bundled file ${f} is missing from crates/server/templates/fonts"
  grep -E '^COPY ' "$docker_file" | grep -q "$f" || fail "the Dockerfile does not install ${f}"
  grep -q "crates/server/templates/fonts/${f}" "${root}/scripts/in-test-image.sh" || fail "in-test-image.sh does not hash and send ${f}"
done
grep -q 'COPY fonts.conf /etc/fonts/local.conf' "$docker_file" || fail "the Dockerfile does not install the fontconfig rules"
grep -q 'ci/test-image/fonts.conf' "${root}/scripts/in-test-image.sh" || fail "in-test-image.sh does not hash and send fonts.conf"
conf="${root}/ci/test-image/fonts.conf"
for generic in sans-serif system-ui serif; do
  tr -d '\n' < "$conf" | grep -Eq "<family>${generic}</family> *<prefer><family>Inter</family></prefer>" || fail "fonts.conf does not send ${generic} to Inter"
done
tr -d '\n' < "$conf" | grep -Eq '<family>monospace</family> *<prefer><family>JetBrains Mono</family></prefer>' || fail "fonts.conf does not send monospace to JetBrains Mono"
grep -q 'fc-cache' "$docker_file" || fail "the Dockerfile does not rebuild the font cache"

scenario="copies-are-in-the-context"
for f in $(grep -E '^COPY ' "$docker_file" | sed 's/^COPY //; s/ \/[^ ]*$//'); do
  grep -q "$f" "${root}/scripts/in-test-image.sh" || fail "the Dockerfile copies $f but in-test-image.sh does not put it in the context"
done

scenario="chrome-wrapper"
wrapper="${root}/ci/test-image/chrome-in-image"
grep -q '^exec ' "$wrapper" || fail "the wrapper does not exec Chrome"
grep -q -- '--no-sandbox' "$wrapper" || fail "the wrapper does not say where the sandbox is off"
grep -rq -- '--no-sandbox' "${root}/crates/ui/tests" && fail "the tests start Chrome with --no-sandbox themselves"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-test-image-pins: all checks passed"
