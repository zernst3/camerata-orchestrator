# The pinned test image for the click-throughs and the visual check (#1105, stories 1a and 1c).
#
# Linux arm64 (it runs natively on an Apple silicon Mac through Docker or Colima, and on GitHub's
# arm64 Linux runners). Everything that decides a pixel or a click is fixed here: the base image by
# digest, the packages by an archive snapshot date, the locale, the time zone, the fonts (the two
# bundled families below, and the packages listed in scripts/ci-apt-deps.sh for any other glyph), the browser (Chrome for Testing, version and
# checksums in scripts/ci-install-chrome.sh) and the Rust toolchain (rust-toolchain.toml).
#
# Built by scripts/in-test-image.sh, which gives it a context holding only the files copied
# below (so nothing else in the repository reaches the image) and tags it with the hash of those
# files. Never run `docker build` on it by hand: the image would carry no marker and no tag the
# script knows. Window sizes and the device scale factor are fixed by the tests themselves
# (1440x1000 and --force-device-scale-factor=1), not by the image.
#
# The base image: the digest below is the multi-platform index of ubuntu:24.04 (checked against
# Docker Hub on 2026-12-14: the same digest, listing a linux/arm64 manifest), so the arm64 image
# is selected by --platform. It is fetched from Google's Docker Hub mirror (mirror.gcr.io) because
# Docker Hub throttles anonymous pulls from GitHub's runners; the digest pins the bytes, so the
# mirror cannot change them. In-test-image.sh refuses to build while it is the all-zero
# placeholder, and prints the digest the tag resolves to so it can be reviewed and pinned.
FROM mirror.gcr.io/library/ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391

ARG IMAGE_VERSION
# The package archive as it was at this moment: apt reads Ubuntu's snapshot service, not the live
# archive, so a rebuild next month installs the same package versions. The service signs its
# snapshots with the archive's own key; apt checks the signature.
ARG APT_SNAPSHOT=20261210T000000Z
# `ubuntu`, not `ubuntu-ports`: the snapshot service answers 401 for the ports path, and its `ubuntu`
# path lists arm64 (checked 2026-12-14: Architectures in noble's InRelease, and binary-arm64 indexes).
ARG APT_SNAPSHOT_REPO=ubuntu

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    TZ=UTC

RUN rm -f /etc/apt/sources.list /etc/apt/sources.list.d/*.sources \
 && printf '%s\n' \
      "Types: deb" \
      "URIs: http://snapshot.ubuntu.com/${APT_SNAPSHOT_REPO}/${APT_SNAPSHOT}" \
      "Suites: noble noble-updates noble-security" \
      "Components: main universe restricted multiverse" \
      "Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg" \
    > /etc/apt/sources.list.d/snapshot.sources \
 && ln -snf /usr/share/zoneinfo/UTC /etc/localtime \
 && echo UTC > /etc/timezone

# apt retries a failed fetch (#1384). On 2026-12-17 the snapshot service answered 500, 502, 503 and
# timeouts for single .deb files, and three agent builds ended on one failed fetch. Five tries is
# apt's own default (3) plus two, which rides out a short outage without hiding a long one;
# `Acquire::Retries::Delay` makes apt wait longer between tries (apt's configure-index: "whether to
# backoff between retries"); the timeout ends a stalled fetch so it counts as a failure and is
# retried. The https timeout is set too: the snapshot service redirects to https. One conf file,
# written before the first apt call, so every later `apt-get` inherits it. Fail closed: when the
# tries run out the step fails, and no other mirror is ever tried (that would break the pinned
# snapshot date). scripts/ci-apt-deps.sh defaults to the same two numbers (a test checks it).
ARG APT_RETRIES=5
ARG APT_HTTP_TIMEOUT_SECONDS=30
RUN printf '%s\n' \
      "Acquire::Retries \"${APT_RETRIES}\";" \
      "Acquire::Retries::Delay \"true\";" \
      "Acquire::http::Timeout \"${APT_HTTP_TIMEOUT_SECONDS}\";" \
      "Acquire::https::Timeout \"${APT_HTTP_TIMEOUT_SECONDS}\";" \
    > /etc/apt/apt.conf.d/80-retries

COPY ci-apt-deps.sh ci-install-chrome.sh ci-install-typst.sh rust-toolchain.toml /opt/image-build/

# The snapshot service redirects to https and the bare image has no certificates yet, so the first
# update and the install of ca-certificates skip the TLS peer check. apt still checks the archive
# key's signature on every index and package, which is what pins the content; after that the
# check is on. `apt-get update` can exit 0 with only warnings when a source fails, so the step
# checks that the snapshot lists a package and shows what the update said when it does not.
RUN apt-get -o Acquire::https::Verify-Peer=false update 2>&1 | tail -n 15 \
 && apt-cache policy ca-certificates | grep -Eq 'Candidate: [0-9]' \
 && apt-get -o Acquire::https::Verify-Peer=false install -y --no-install-recommends ca-certificates \
 && apt-get update 2>&1 | tail -n 15 \
 && apt-cache policy curl | grep -Eq 'Candidate: [0-9]'

# Tools the build and the tests use that a GitHub runner has and a bare image has not, then the
# workspace's own system packages (the same list the CI jobs install), then what Chrome needs.
RUN apt-get install -y --no-install-recommends \
      curl git sudo unzip xz-utils build-essential procps \
 && /opt/image-build/ci-apt-deps.sh \
 && apt-get install -y --no-install-recommends \
      fontconfig libnss3 libnspr4 libatk1.0-0t64 libatk-bridge2.0-0t64 libcups2t64 libdrm2 \
      libxkbcommon0 libxcomposite1 libxdamage1 libxfixes3 libxrandr2 libgbm1 libasound2t64 \
 && rm -rf /var/lib/apt/lists/*

# Chrome for Testing and typst, each checked against its pinned checksums before it is unpacked.
# Both run even when the first fails, so a build with a bad pin names every bad pin at once.
RUN rc=0; \
    CI_CHROME_DIR=/opt/chrome-for-testing /opt/image-build/ci-install-chrome.sh || rc=1; \
    /opt/image-build/ci-install-typst.sh || rc=1; \
    exit $rc

# The Rust toolchain named by rust-toolchain.toml, with its components, readable by any user.
ARG RUSTUP_VERSION=1.29.3
ARG RUSTUP_INIT_SHA256_AARCH64=9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282
ENV RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:${PATH}
# rustup-init is a numbered release fetched from the versioned archive path and checked against the
# SHA-256 written here (the arm64 build, the image's only architecture). The sum is the one the
# release page publishes beside the binary (the same URL with .sha256 added), copied here by hand.
# The toolchain it installs is pinned by version (the channel in rust-toolchain.toml, a numbered
# release); rustup checks every component against that release's manifest, but the image holds no
# checksum of its own for the toolchain.
RUN set -eux; \
    channel="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' /opt/image-build/rust-toolchain.toml)"; \
    test -n "$channel"; \
    test "$(uname -m)" = aarch64; \
    curl -fsSL --retry 3 -o /tmp/rustup-init \
      "https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/aarch64-unknown-linux-gnu/rustup-init"; \
    echo "${RUSTUP_INIT_SHA256_AARCH64}  /tmp/rustup-init" | sha256sum -c -; \
    chmod +x /tmp/rustup-init; \
    /tmp/rustup-init -y --no-modify-path --profile minimal --default-toolchain none; \
    rustup toolchain install "$channel" --profile minimal -c rustfmt -c clippy; \
    rustup default "$channel"; \
    rm -f /tmp/rustup-init; \
    chmod -R a+rX /usr/local/rustup /usr/local/cargo

COPY chrome-in-image /usr/local/bin/chrome-in-image
RUN chmod 0755 /usr/local/bin/chrome-in-image

# The fonts: the two families the UI bundles (Inter and JetBrains Mono, the report's own files,
# crates/server/templates/fonts/, SIL OFL 1.1), installed system wide with their license files, and
# fontconfig rules that make them the defaults for sans-serif, system-ui, serif and monospace and
# fix the text rendering. The page's web fonts come from the app, so this decides only a missing
# glyph and a generic family. scripts/check-image-fonts.sh checks the result inside the image.
COPY Inter-Regular.ttf Inter-Italic.ttf Inter-SemiBold.ttf Inter-SemiBoldItalic.ttf JetBrainsMono-Regular.ttf Inter-OFL.txt JetBrainsMono-OFL.txt /usr/local/share/fonts/camerata/
COPY fonts.conf /etc/fonts/local.conf
RUN chmod -R a+rX /usr/local/share/fonts/camerata /etc/fonts/local.conf && fc-cache -f

# The marker: the hash of the files this image was built from. scripts/in-test-image.sh refuses to
# run in an image whose marker is not the version it asked for. Last, so a new version does not
# rebuild the layers above.
RUN test -n "${IMAGE_VERSION}"
ENV CAMERATA_TEST_IMAGE=${IMAGE_VERSION} \
    CAMERATA_CHROME=/usr/local/bin/chrome-in-image

WORKDIR /work
