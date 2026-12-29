#!/bin/bash
# Shell test for scripts/cargo-disk-guard.sh. Builds a throwaway repo with worktrees in a temp
# folder, asserts with --dry-run which worktrees would be removed, then runs one REAL pass inside
# that temp repo only (REPOS_ROOT/ORCH_REPO point at the temp folder) and asserts what survives.
# The temp folder is left in place; its path is printed. Usage: test-cargo-disk-guard.sh [guard-script]
#
# Why the process scans are limited: every guard run calls collect_procs, which runs lsof over
# every process of the user, and still_idle calls it again before each removal. This test runs the
# guard about a dozen times, so with the real lsof its run time grew with whatever else was
# running on the machine and it hit the Script tests job's 15 minute limit. The test points the
# guard's CARGO_GUARD_LSOF hook at a small wrapper in its temp folder. The wrapper runs the real
# lsof with the guard's flags and with -p <the stand-in build PIDs> in place of -u <user>; it
# prints no lines of its own, so the running cargo, rustc args and test binary cases still
# exercise real lsof and ps detection. CARGO_GUARD_LSOF is for tests only: the launchd plist and
# the installer never set it (nor CARGO_GUARD_PS), and this test asserts that.
#
# Load proof: CARGO_GUARD_TEST_LOADS=300 starts that many unrelated sleep processes, so a run of
# this test with it shows the run time no longer grows with the machine's process table. The EXIT
# trap kills those too.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
GUARD="${1:-$HERE/cargo-disk-guard.sh}"
REAL_LSOF="$(command -v lsof || true)"
[ -n "$REAL_LSOF" ] || { [ -x /usr/sbin/lsof ] && REAL_LSOF=/usr/sbin/lsof; }
[ -n "$REAL_LSOF" ] || { echo "test-cargo-disk-guard: real lsof not found" >&2; exit 1; }
T="$(mktemp -d)"; T="$(cd -P "$T" && pwd)"
echo "temp folder: $T"
ORCH="$T/orch"; WT="$ORCH/.claude/worktrees"
g() { git -C "$ORCH" -c user.email=t@t -c user.name=t "$@"; }
gw() { local d="$1"; shift; git -C "$d" -c user.email=t@t -c user.name=t "$@"; }
[ -n "$T" ] || exit 1
mkdir -p "$ORCH" "$T/bin" && cd "$ORCH" || exit 1
git init -q -b main . && echo a > f.txt && echo 'target/' > .gitignore && g add f.txt .gitignore && g commit -q -m init
mkdir -p "$WT"
# fresh worktrees with no commits: one at the current tip, one at a base that main then outgrows
g worktree add -q -b fr "$WT/fr" main
g worktree add -q -b fo "$WT/fo" main
# merged worktrees: commit on the branch, then a real merge (no fast-forward) into main.
mkbranch() { # name dir
    g worktree add -q -b "$1" "$2" main
    gw "$2" commit -q --allow-empty -m "work $1"
    g merge -q --no-ff -m "merge $1" "$1"
}
for n in mc md mu run ra tb gf wl; do mkbranch "$n" "$WT/$n"; done
mkbranch "sp" "$WT/sp ace"
mkbranch "backup/x" "$WT/bk"
mkbranch "scan-build/y" "$WT/sb"
mkbranch "ext" "$T/ext"; ln -s "$T/ext" "$WT/link"
g worktree add -q -b um "$WT/um" main
gw "$WT/um" commit -q --allow-empty -m "unmerged work"
g worktree add -q -b uo "$WT/uo" main   # unmerged, last commit 2 days old
GIT_AUTHOR_DATE="2020-01-01T00:00:00" GIT_COMMITTER_DATE="2020-01-01T00:00:00" gw "$WT/uo" commit -q --allow-empty -m "old unmerged work"
mkdir -p "$WT/uo/target"
g checkout -q --detach; g worktree add -q "$WT/wm" main   # a worktree sitting on main itself
g worktree lock "$WT/wl"
echo changed >> "$WT/md/f.txt"       # merged, tracked file modified
echo new > "$WT/mu/untracked.txt"    # merged, untracked file only
# corrupt index: git status fails in this worktree
GD="$(git -C "$WT/gf" rev-parse --absolute-git-dir)"; echo garbage > "$GD/index"
git init -q -b main "$T/other" && echo s > "$T/other/src.txt" && git -C "$T/other" add src.txt && git -C "$T/other" -c user.email=t@t -c user.name=t commit -q -m init
mkdir -p "$WT/mc/target" "$WT/um/target" "$WT/run/target" "$T/other/target" "$WT/mc/target/x"
for d in "$WT/mc/target" "$WT/um/target" "$WT/run/target" "$WT/uo/target" "$T/other/target"; do echo "Signature: 8a477f597d28d172789f06886806bc55" > "$d/CACHEDIR.TAG"; done
# a kept scan build: idle, release build plus incremental cache, never swept at any tier
SC="$T/camerata-scan-t1"
mkdir -p "$SC/target/release" "$SC/target/debug/incremental"
echo bin > "$SC/target/release/camerata-server"; echo inc > "$SC/target/debug/incremental/x"
echo "Signature: 8a477f597d28d172789f06886806bc55" > "$SC/target/CACHEDIR.TAG"
# the owner's triage build and a folder kept by a .cargo-guard-keep file: idle, never swept at any tier
for k in camerata-triage-build marked; do
    mkdir -p "$T/$k/target/release" "$T/$k/target/debug/incremental"
    echo bin > "$T/$k/target/release/camerata-server"; echo inc > "$T/$k/target/debug/incremental/x"
    echo "Signature: 8a477f597d28d172789f06886806bc55" > "$T/$k/target/CACHEDIR.TAG"
done
touch "$T/marked/.cargo-guard-keep"
# a name that only CONTAINS the triage name is not protected
mkdir -p "$T/old-camerata-triage-build/target"; echo "Signature: 8a477f597d28d172789f06886806bc55" > "$T/old-camerata-triage-build/target/CACHEDIR.TAG"
# a merged, clean worktree whose folder is named camerata-scan-*: must be skipped by the worktree loop
mkbranch "scw" "$WT/camerata-scan-w"
# a folder that only CONTAINS the name is not a kept build: matching is on a path component
mkdir -p "$T/my-camerata-scan-x/target"; echo "Signature: 8a477f597d28d172789f06886806bc55" > "$T/my-camerata-scan-x/target/CACHEDIR.TAG"
# kept builds reached through a relative root and through a symlink with a trailing slash
for n in t2 t3; do
    mkdir -p "$T/camerata-scan-$n/target/release"; echo bin > "$T/camerata-scan-$n/target/release/camerata-server"
    echo "Signature: 8a477f597d28d172789f06886806bc55" > "$T/camerata-scan-$n/target/CACHEDIR.TAG"
done
ln -s "$T/camerata-scan-t3" "$T/lnk"
# stand-ins for running builds. A symlink named cargo gives sleep that process name.
ln -s /bin/sleep "$T/bin/cargo"
printf '#!/bin/bash\nsleep 120\n' > "$T/bin/rustc"; chmod +x "$T/bin/rustc"
mkdir -p "$WT/tb/target/debug/deps"; ln -s /bin/sleep "$WT/tb/target/debug/deps/testbin"
PIDS=""
(cd "$WT/run" && exec "$T/bin/cargo" 120) >/dev/null 2>&1 & PIDS="$PIDS $!"
(cd "$T" && exec "$T/bin/rustc" --manifest-path "$WT/ra/Cargo.toml" --out-dir "$WT/ra/target") >/dev/null 2>&1 & PIDS="$PIDS $!"
(cd "$T" && exec "$WT/tb/target/debug/deps/testbin" 120) >/dev/null 2>&1 & PIDS="$PIDS $!"
LOAD_PIDS=""
trap 'pkill -P ${PIDS// /,} 2>/dev/null; kill $PIDS $LOAD_PIDS 2>/dev/null' EXIT
LOADS="${CARGO_GUARD_TEST_LOADS:-0}"
case "$LOADS" in ''|*[!0-9]*) echo "CARGO_GUARD_TEST_LOADS must be a whole number, not '$LOADS'" >&2; exit 1 ;; esac
i=0
while [ "$i" -lt "$LOADS" ]; do
    sleep 120 >/dev/null 2>&1 &
    LOAD_PIDS="$LOAD_PIDS $!"
    i=$((i + 1))
done
# Test-only lsof wrapper: forwards the guard's flags to the real lsof, replacing -u <user> with
# -p <the stand-in build PIDs>. It never prints made-up lines; the real lsof does the detection.
STANDIN_PIDS="$(printf '%s' "$PIDS" | tr -s ' ' | sed 's/^ //; s/ /,/g')"
cat > "$T/bin/guard-lsof" <<EOF
#!/bin/bash
new=()
skip=0
for a in "\$@"; do
  if [ "\$skip" = 1 ]; then skip=0; continue; fi
  case "\$a" in
    -u) new+=(-p "$STANDIN_PIDS"); skip=1 ;;
    *) new+=("\$a") ;;
  esac
done
exec "$REAL_LSOF" "\${new[@]}"
EOF
chmod +x "$T/bin/guard-lsof"
[ -x "$T/bin/guard-lsof" ] || { echo "test-cargo-disk-guard: could not create lsof wrapper" >&2; exit 1; }
cd "$T"   # the test shell must not sit inside the repo under test
sleep 1

runguard() { # extra env first via env, args after
    CARGO_GUARD_LSOF="${CARGO_GUARD_LSOF:-$T/bin/guard-lsof}" \
    CARGO_GUARD_REPOS_ROOT="$T" CARGO_GUARD_ORCH_REPO="$ORCH" CARGO_GUARD_MERGE_TARGETS=main \
    CARGO_GUARD_ACTIVE_MINUTES=0 CARGO_GUARD_STAMP="$T/stamp" CARGO_GUARD_VOLUME="$T" \
    CARGO_GUARD_TIER1_GIB="${T1:-${TIER:-0}}" CARGO_GUARD_TIER2_GIB="${T2:-${TIER:-0}}" CARGO_GUARD_TIER3_GIB="${T3:-${TIER:-0}}" \
    bash "$GUARD" "$@" 2>&1
}
out="$(runguard --dry-run)"
echo "$out" | sed 's/^/  guard: /'

fail=0
ok() { if [ "$2" = "$3" ]; then echo "PASS $1 ($3)"; else echo "FAIL $1 expected=$2 got=$3"; fail=1; fi; }
listed() { echo "$out" | grep -qF "would remove merged worktree $WT/$1 " && echo remove || echo keep; }
ok "dry mc merged clean idle" remove "$(listed mc)"
ok "dry sp path with spaces" remove "$(listed 'sp ace')"
ok "dry bk backup/x merged (worktree only)" remove "$(listed bk)"
for b in mc sp backup/x scan-build/y um; do
    git -C "$ORCH" rev-parse --verify -q "refs/heads/$b" >/dev/null && r=exists || r=deleted
    ok "dry run deletes no branch ($b)" exists "$r"
done
echo "$out" | grep -qF "[dry-run] would delete merged branch mc" && r=logged || r=silent; ok "dry run logs would-delete for mc" logged "$r"
echo "$out" | grep -qF "would delete merged branch backup/x" && r=logged || r=silent; ok "dry run does not offer backup/x" silent "$r"
ok "dry fr fresh no commits" keep "$(listed fr)"
ok "dry fo fresh at old base" keep "$(listed fo)"
ok "dry wm worktree on main" keep "$(listed wm)"
ok "dry md tracked modified" keep "$(listed md)"
ok "dry mu untracked (dirty)" keep "$(listed mu)"
ok "dry um unmerged" keep "$(listed um)"
ok "dry wl locked" keep "$(listed wl)"
ok "dry run cargo cwd" keep "$(listed run)"
ok "dry ra rustc args" keep "$(listed ra)"
ok "dry tb direct test binary" keep "$(listed tb)"
ok "dry gf git failure" keep "$(listed gf)"
ok "dry link symlink" keep "$(listed link)"
ok "dry ext via symlink target" keep "$(listed ext)"
echo "$out" | grep -q "$WT/ra: active" && r=active || r=other; ok "reason ra is process" active "$r"
echo "$out" | grep -q "$WT/tb: active" && r=active || r=other; ok "reason tb is process" active "$r"
echo "$out" | grep -q "$WT/gf: " && echo "$out" | grep "$WT/gf: " | grep -qi "git" && r=git || r=other; ok "reason gf is git failure" git "$r"

# fail closed: no lsof means abort and nothing happens
CARGO_GUARD_LSOF=/nonexistent/lsof runguard >/dev/null; rc=$?
[ "$rc" != 0 ] && r=aborted || r=ran; ok "lsof missing aborts" aborted "$r"
[ -d "$WT/mc" ] && r=present || r=gone; ok "lsof missing leaves mc" present "$r"

# The scan hooks are for tests only: a real install that set one could hide a running build and
# let the guard delete its target folder.
for f in "$HERE/launchd/dev.camerata.cargo-disk-guard.plist" "$HERE/install-cargo-disk-guard.sh"; do
    if [ ! -f "$f" ]; then echo "FAIL missing $f"; fail=1; continue; fi
    grep -qE 'CARGO_GUARD_(LSOF|PS)' "$f" && r=set || r=unset
    ok "no scan hook in $(basename "$f")" unset "$r"
done

# fail closed on freshness: with 5 minutes of activity window everything just created is kept
out5="$(CARGO_GUARD_ACTIVE_MINUTES=5 bash -c 'true'; CARGO_GUARD_LSOF="$T/bin/guard-lsof" CARGO_GUARD_REPOS_ROOT="$T" CARGO_GUARD_ORCH_REPO="$ORCH" CARGO_GUARD_MERGE_TARGETS=main CARGO_GUARD_ACTIVE_MINUTES=5 CARGO_GUARD_STAMP="$T/stamp" CARGO_GUARD_VOLUME="$T" CARGO_GUARD_TIER1_GIB=0 CARGO_GUARD_TIER2_GIB=0 CARGO_GUARD_TIER3_GIB=0 bash "$GUARD" --dry-run 2>&1)"
echo "$out5" | grep -qF "would remove merged worktree" && r=removed || r=none; ok "recent activity keeps all" none "$r"

# um/target (fresh unmerged) and uo/target (unmerged, 2 days old) under the tier rules, dry-run
tgt() { runguard --dry-run > "$T/tgt.out"; grep -qF "would remove $WT/$1/target" "$T/tgt.out" && echo drop || echo keep; }
ok "above thresholds: um/target kept" keep "$(T1=0 T2=0 T3=0 tgt um)"
ok "below tier1 only: fresh um/target kept" keep "$(T1=100000 T2=0 T3=0 tgt um)"
ok "below tier1 only: 2-day-old uo/target dropped" drop "$(T1=100000 T2=0 T3=0 tgt uo)"
ok "above thresholds: uo/target kept" keep "$(T1=0 T2=0 T3=0 tgt uo)"
ok "below tier2: fresh um/target dropped" drop "$(T1=100000 T2=100000 T3=0 tgt um)"

# REAL pass inside the temp repo only, with real (huge) thresholds so every tier fires
TIER=100000 runguard | sed 's/^/  real: /'
for b in main backup/x scan-build/y uo fr fo md mu run ra tb gf wl um ext; do
    git -C "$ORCH" rev-parse --verify -q "refs/heads/$b" >/dev/null && r=exists || r=deleted
    ok "branch $b survives" exists "$r"
done
for b in mc sp; do
    git -C "$ORCH" rev-parse --verify -q "refs/heads/$b" >/dev/null && r=exists || r=deleted
    ok "real merged branch $b deleted with its worktree" deleted "$r"
done
[ -d "$WT/sb" ] && r=present || r=gone; ok "real scan-build/y worktree removed" gone "$r"
[ -d "$WT/mc" ] && r=present || r=gone;      ok "real mc worktree removed" gone "$r"
[ -d "$WT/sp ace" ] && r=present || r=gone;  ok "real 'sp ace' worktree removed" gone "$r"
[ -d "$WT/bk" ] && r=present || r=gone;      ok "real bk worktree removed" gone "$r"
for k in fr fo wm md mu um wl run ra tb gf; do
    [ -d "$WT/$k" ] && r=present || r=gone;  ok "real $k worktree kept" present "$r"
done
[ -f "$WT/md/f.txt" ] && grep -q changed "$WT/md/f.txt" && r=present || r=gone; ok "real md edit survives" present "$r"
[ -f "$WT/mu/untracked.txt" ] && r=present || r=gone; ok "real mu untracked file survives" present "$r"
[ -d "$T/ext" ] && r=present || r=gone;      ok "real ext (behind symlink) survives" present "$r"
[ -L "$WT/link" ] && r=present || r=gone;    ok "real symlink survives" present "$r"
[ -e "$GD/../wl/locked" ] || [ -e "$(git -C "$WT/wl" rev-parse --absolute-git-dir)/locked" ] && r=locked || r=unlocked; ok "real wl still locked" locked "$r"
[ -d "$WT/um/target" ] && r=present || r=gone;   ok "real unmerged idle target dropped (tier 1)" gone "$r"
[ -d "$WT/run/target" ] && r=present || r=gone;  ok "real running worktree target kept" present "$r"
[ -d "$T/other/target" ] && r=present || r=gone;    ok "real idle repo target dropped (tier 3)" gone "$r"
[ -f "$T/other/src.txt" ] && r=present || r=gone;     ok "real repo source survives" present "$r"
[ -f "$SC/target/CACHEDIR.TAG" ] && r=present || r=gone;                 ok "real kept scan build target survives (all tiers)" present "$r"
[ -f "$SC/target/release/camerata-server" ] && r=present || r=gone;      ok "real kept scan build release survives" present "$r"
[ -f "$SC/target/debug/incremental/x" ] && r=present || r=gone;          ok "real kept scan build incremental survives" present "$r"
# The guard's whole output is read before the grep. A `| grep -q` closes the pipe at its first
# match while the guard is still writing; on the GitHub macOS runner the guard then never
# finished and the test hung (#1022).
runguard --dry-run > "$T/dry.out"; grep -qF "camerata-scan-t1/target (kept scan build, never swept)" "$T/dry.out" && r=logged || r=silent; ok "kept scan build is logged" logged "$r"
ok "worktree loop skips a camerata-scan-* worktree" present "$([ -d "$WT/camerata-scan-w" ] && echo present || echo gone)"
runguard --dry-run > "$T/dry.out"; grep -qF "would remove merged worktree $WT/camerata-scan-w" "$T/dry.out" && r=listed || r=skipped; ok "dry run never lists a scan worktree" skipped "$r"
[ -d "$T/my-camerata-scan-x/target" ] && r=present || r=gone; ok "my-camerata-scan-x is NOT protected (component match only)" gone "$r"
for k in camerata-triage-build marked; do
    [ -f "$T/$k/target/release/camerata-server" ] && r=present || r=gone; ok "real $k release survives (all tiers)" present "$r"
    [ -f "$T/$k/target/debug/incremental/x" ] && r=present || r=gone;   ok "real $k incremental survives" present "$r"
done
runguard --dry-run > "$T/dry.out"; grep -qF "camerata-triage-build/target (owner triage build, never swept)" "$T/dry.out" && r=logged || r=silent; ok "triage build is logged" logged "$r"
runguard --dry-run > "$T/dry.out"; grep -qF "marked/target (kept by $T/marked/.cargo-guard-keep, never swept)" "$T/dry.out" && r=logged || r=silent; ok "keep marker is logged" logged "$r"
[ -d "$T/old-camerata-triage-build/target" ] && r=present || r=gone; ok "old-camerata-triage-build is NOT protected (component match only)" gone "$r"
# resolved roots: relative '.' from inside the kept folder, and a symlink with a trailing slash
(cd "$T/camerata-scan-t2" && CARGO_GUARD_LSOF="$T/bin/guard-lsof" CARGO_GUARD_REPOS_ROOT=. CARGO_GUARD_ORCH_REPO="$ORCH" CARGO_GUARD_MERGE_TARGETS=main CARGO_GUARD_ACTIVE_MINUTES=0 CARGO_GUARD_STAMP="$T/stamp" CARGO_GUARD_VOLUME="$T" CARGO_GUARD_TIER1_GIB=100000 CARGO_GUARD_TIER2_GIB=100000 CARGO_GUARD_TIER3_GIB=100000 exec bash "$GUARD" 2>&1) | sed 's/^/  rel: /'
[ -f "$T/camerata-scan-t2/target/release/camerata-server" ] && r=present || r=gone; ok "REPOS_ROOT=. inside the kept folder survives" present "$r"
CARGO_GUARD_LSOF="$T/bin/guard-lsof" CARGO_GUARD_REPOS_ROOT="$T/lnk/" CARGO_GUARD_ORCH_REPO="$ORCH" CARGO_GUARD_MERGE_TARGETS=main CARGO_GUARD_ACTIVE_MINUTES=0 CARGO_GUARD_STAMP="$T/stamp" CARGO_GUARD_VOLUME="$T" CARGO_GUARD_TIER1_GIB=100000 CARGO_GUARD_TIER2_GIB=100000 CARGO_GUARD_TIER3_GIB=100000 bash "$GUARD" 2>&1 | sed 's/^/  lnk: /'
[ -f "$T/camerata-scan-t3/target/release/camerata-server" ] && r=present || r=gone; ok "REPOS_ROOT=symlink/ to the kept folder survives" present "$r"
# remove_path backstop: pull the two functions out of the guard and call remove_path directly
mkdir -p "$T/camerata-scan-t4/target/release"; echo bin > "$T/camerata-scan-t4/target/release/b"
mkdir -p "$T/plain/target/release"; echo bin > "$T/plain/target/release/b"
mkdir -p "$T/tb4/camerata-triage-build/target/release" "$T/mk4/sub/target/release"; touch "$T/mk4/.cargo-guard-keep"
echo bin > "$T/tb4/camerata-triage-build/target/release/b"; echo bin > "$T/mk4/sub/target/release/b"
bo="$(DRY_RUN=0; log() { echo "$*"; }; eval "$(awk '/^is_kept_path\(\)/,/^}/; /^remove_path\(\)/,/^}/' "$GUARD")"; remove_path "$T/camerata-scan-t4/target/release"; remove_path "$T/plain/target/release"; remove_path "$T/tb4/camerata-triage-build/target/release"; remove_path "$T/mk4/sub/target/release")"
[ -f "$T/camerata-scan-t4/target/release/b" ] && r=present || r=gone; ok "remove_path refuses a scan path" present "$r"
[ -f "$T/plain/target/release/b" ] && r=present || r=gone; ok "remove_path still removes an ordinary target path" gone "$r"
echo "$bo" | grep -q "REFUSED.*kept scan build" && r=logged || r=silent; ok "remove_path logs the refusal" logged "$r"
[ -f "$T/tb4/camerata-triage-build/target/release/b" ] && r=present || r=gone; ok "remove_path refuses a triage build path" present "$r"
[ -f "$T/mk4/sub/target/release/b" ] && r=present || r=gone; ok "remove_path refuses a path under a keep marker" present "$r"
# branch deletion backstop: plain -d refuses an unmerged branch; protected names are never tried
bd="$(DRY_RUN=0; ORCH_REPO="$ORCH"; log() { echo "$*"; }; eval "$(awk '/^protected_branch\(\)/,/^}/; /^delete_merged_branch\(\)/,/^}/' "$GUARD")"; delete_merged_branch um; delete_merged_branch main)"
git -C "$ORCH" rev-parse --verify -q refs/heads/um >/dev/null && r=exists || r=deleted; ok "branch -d refuses unmerged um" exists "$r"
echo "$bd" | grep -q "branch kept: um (git refused:" && r=logged || r=silent; ok "refusal is logged with git's reason" logged "$r"
echo "$bd" | grep -q "branch kept: main (protected)" && r=logged || r=silent; ok "main is protected" logged "$r"
[ "$fail" = 0 ] && echo "ALL PASS" || echo "FAILED"
exit "$fail"
