#!/bin/bash
# build-app: build the packaged Mac app, Camerata.app, that opens with a double click (#1184).
# (See docs/USER_GUIDE.md section 0, "Install and open", and docs/TECHNICAL.md, "The packaged Mac
# app".)
#
# Usage: CAMERATA_APP_SIGN_IDENTITY="<certificate name>" scripts/build-app.sh [options]
#   --out <folder>      where Camerata.app is written (default: <cargo target folder>/app)
#   --bin-dir <folder>  take the three binaries from <folder> instead of building them
#   --allow-worktree    build from a linked git worktree (see "Why the main checkout" below)
#   --allow-dirty       build with uncommitted changes (see "Why a clean tree" below)
#   --no-check          skip the start check (scripts/check-app.sh) after the build
#   --approve-key-reader
#                       after the build, run the app's own key reader once so macOS asks for the
#                       keychain approval now (enter your login password, choose Always Allow)
#
# What it makes: <out>/Camerata.app, holding camerata-ui (the window, the bundle's executable),
# camerata-server (the local server the window starts) and camerata-key-reader (the stable
# keychain reader of #574) in Contents/MacOS, all from one release build of this checkout.
#
# Signing. Every binary and the bundle are signed with the code-signing identity named by
# CAMERATA_APP_SIGN_IDENTITY: a free self-signed certificate in the owner's login keychain, made
# once by hand (the steps are printed when the variable is missing). The same identity on every
# build keeps the app's designated requirement the same across rebuilds, and the key reader's
# bytes change only when its own build does, so its keychain approval survives app rebuilds.
# "-" signs ad hoc, for a test build only: macOS then treats every rebuild as a new app. The
# variable is required: without it the script fails before building anything, so a build is
# never silently left with a signature the keychain forgets.
#
# Why the main checkout. The app reads its rule library and framework registry from the checkout
# it was built in (crates/rules), so the checkout must stay where it is. Agent worktrees are
# removed after their branch merges, which would break an app built there; the script refuses a
# linked worktree unless --allow-worktree is given.
#
# Why a clean tree. The binaries record whether the tree had uncommitted changes (untracked files
# included, as crates/server/build.rs counts them), and a client inspection refuses to start on
# such a build. So the script refuses a tree with changes unless --allow-dirty is given.
#
# It never reads, creates or deletes a certificate, key or keychain item, never installs into
# /Applications and writes only under <out>. A bundle already at <out>/Camerata.app is replaced
# only when it is one this script made (its Info.plist carries CamerataBuiltBy); anything else
# there is refused. The new bundle is assembled beside it and moved into place, so a failed build
# never leaves half a bundle.
#
# Tested by scripts/test-build-app.sh. Kept to bash 3.2, the bash macOS ships.
set -eu

APP_NAME="Camerata"
BUNDLE_ID="com.cantusworks.camerata"
BUILT_BY="scripts/build-app.sh"
BINARIES="camerata-ui camerata-server camerata-key-reader"

die() {
    echo "build-app: $1" >&2
    exit "${2:-1}"
}

out=""
bin_dir=""
allow_worktree=0
allow_dirty=0
check=1
approve=0
while [ $# -gt 0 ]; do
    case "$1" in
        --out)
            [ $# -ge 2 ] || die "--out needs a folder" 2
            out="$2"
            shift 2
            ;;
        --bin-dir)
            [ $# -ge 2 ] || die "--bin-dir needs a folder" 2
            bin_dir="$2"
            shift 2
            ;;
        --allow-worktree) allow_worktree=1; shift ;;
        --allow-dirty) allow_dirty=1; shift ;;
        --no-check) check=0; shift ;;
        --approve-key-reader) approve=1; shift ;;
        -h | --help)
            sed -n '2,14p' "$0"
            exit 0
            ;;
        *) die "unknown option: $1 (see --help)" 2 ;;
    esac
done

[ "$(uname -s)" = "Darwin" ] || die "the packaged app is built on macOS only"

identity="${CAMERATA_APP_SIGN_IDENTITY:-}"
if [ -z "$identity" ]; then
    cat >&2 <<'STEPS'
build-app: CAMERATA_APP_SIGN_IDENTITY is not set, so nothing was built.

The app is signed with a free self-signed code-signing certificate, so macOS keeps recognising it
across rebuilds. If you already made the "Camerata Dev" certificate for scripts/sign-dev.sh, use it
and skip to the build. Otherwise make it once, by hand:

  1. Open Keychain Access (Applications > Utilities).
  2. Choose Keychain Access > Certificate Assistant > Create a Certificate.
  3. Name: Camerata Dev. Identity Type: Self Signed Root. Certificate Type: Code Signing.
     Click Create, then Done. It is saved in your login keychain.

Then build with that name:

  CAMERATA_APP_SIGN_IDENTITY="Camerata Dev" scripts/build-app.sh

The first build may ask once whether codesign may use the certificate's key: choose Always Allow.
(For a throwaway test build only, CAMERATA_APP_SIGN_IDENTITY=- signs ad hoc: macOS then asks for
the keychain again after every rebuild.)
STEPS
    exit 2
fi

command -v codesign >/dev/null 2>&1 || die "codesign was not found (install the Xcode command line tools)"

top="$(git rev-parse --show-toplevel 2>/dev/null)" || die "run it from inside the Camerata checkout"
git_dir="$(cd "$top" && cd "$(git rev-parse --git-dir)" && pwd -P)"
common_dir="$(cd "$top" && cd "$(git rev-parse --git-common-dir)" && pwd -P)"
if [ "$git_dir" != "$common_dir" ] && [ "$allow_worktree" -ne 1 ]; then
    die "this is a linked git worktree ($top). The app reads its rule library from the checkout it
was built in, and a worktree is removed after its branch merges. Build from the main checkout, or
pass --allow-worktree for a throwaway build."
fi

dirty=""
if [ -n "$(cd "$top" && git status --porcelain)" ]; then
    if [ "$allow_dirty" -ne 1 ]; then
        die "the checkout has uncommitted changes (git status lists them). A build from it refuses
every client inspection. Commit or remove them, or pass --allow-dirty for a throwaway build."
    fi
    dirty=" (with uncommitted changes)"
fi

target="${CARGO_TARGET_DIR:-$top/target}"
[ -n "$out" ] || out="$target/app"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
app="$out/$APP_NAME.app"
staging="$out/$APP_NAME.app.new"

# A bundle already there is replaced only when this script made it.
if [ -e "$app" ]; then
    if ! grep -q "<key>CamerataBuiltBy</key>" "$app/Contents/Info.plist" 2>/dev/null; then
        die "$app exists and was not made by this script; move it away first"
    fi
fi

if [ -z "$bin_dir" ]; then
    (cd "$top" && cargo build --release --locked -p camerata-ui -p camerata-server -p camerata-key-reader)
    bin_dir="$target/release"
fi
for bin in $BINARIES; do
    [ -f "$bin_dir/$bin" ] || die "$bin_dir/$bin is missing (build it, or pass --bin-dir)"
done

commit="$(cd "$top" && git rev-parse HEAD)"
count="$(cd "$top" && git rev-list --count HEAD)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$top/crates/ui/Cargo.toml" | head -n 1)"
[ -n "$version" ] || version="0.0.0"

# A failed step leaves no half-built bundle behind (and a bundle already in place stays as it was).
trap 'rm -rf "$staging"' EXIT
rm -rf "$staging"
mkdir -p "$staging/Contents/MacOS" "$staging/Contents/Resources"
for bin in $BINARIES; do
    cp "$bin_dir/$bin" "$staging/Contents/MacOS/$bin"
    chmod 755 "$staging/Contents/MacOS/$bin"
done
cat >"$staging/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>$APP_NAME</string>
    <key>CFBundleExecutable</key>
    <string>camerata-ui</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>$APP_NAME</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$count</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>CamerataBuiltBy</key>
    <string>$BUILT_BY</string>
    <key>CamerataGitCommit</key>
    <string>$commit</string>
</dict>
</plist>
PLIST
if command -v plutil >/dev/null 2>&1; then
    plutil -lint "$staging/Contents/Info.plist" >/dev/null || die "the Info.plist written is not valid"
fi

# Sign the helpers first, then the bundle (which signs its executable and seals the helpers).
for bin in camerata-server camerata-key-reader; do
    codesign --force --sign "$identity" --identifier "$bin" "$staging/Contents/MacOS/$bin" ||
        die "could not sign $bin with \"$identity\" (is the certificate in your login keychain?)"
done
codesign --force --sign "$identity" "$staging" ||
    die "could not sign the app with \"$identity\" (is the certificate in your login keychain?)"
codesign --verify --strict --deep "$staging" || die "the signed app does not verify"

rm -rf "$app"
mv "$staging" "$app"

echo "build-app: built $app"
echo "  from commit ${commit}${dirty}, signed with \"$identity\""
if [ "$identity" = "-" ]; then
    echo "  ad hoc signature: a test build. macOS asks for the keychain again after each rebuild."
fi
echo "  It reads its rule library from $top/crates/rules: keep this checkout where it is."

if [ "$check" -eq 1 ]; then
    "$top/scripts/check-app.sh" "$app"
fi

if [ "$approve" -eq 1 ]; then
    echo "build-app: running the app's key reader once. If macOS asks, enter your login password"
    echo "  and choose Always Allow. (It prints nothing; the key is never shown.)"
    reader_status=0
    "$app/Contents/MacOS/camerata-key-reader" >/dev/null || reader_status=$?
    case "$reader_status" in
        0) echo "build-app: the key reader read the Anthropic key: the approval is in place." ;;
        2) echo "build-app: no Anthropic key is saved yet. Save it in the app's Settings, then run"
           echo "  \"$app/Contents/MacOS/camerata-key-reader\" >/dev/null   and choose Always Allow." ;;
        *) echo "build-app: the key reader could not read the keychain (denied, cancelled or locked)."
           echo "  Run \"$app/Contents/MacOS/camerata-key-reader\" >/dev/null   and choose Always Allow." ;;
    esac
fi

cat <<NEXT

Open it: double-click $APP_NAME.app in Finder (open "$out" shows it), or drag it to Applications
and open it from there or from the Dock. No terminal is needed after this.
NEXT
