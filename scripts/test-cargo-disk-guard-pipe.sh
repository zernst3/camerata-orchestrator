#!/bin/bash
# Shell test for scripts/cargo-disk-guard.sh when its output pipe is closed (#1096). A reader such as
# `guard --dry-run | head -1` or `| grep -q` closes the pipe while the guard is still writing. The
# guard must then stop at its next write instead of running on through its remaining steps.
# Two parents are tried: one that leaves SIGPIPE at its default (the write kills the guard), and one
# that ignores SIGPIPE (the write fails with EPIPE, which the guard has to check). A third run keeps
# the reader alive and checks that the whole run still happens. Every run is --dry-run, in a temp
# folder this test builds. The temp folder is left in place; its path is printed.
# Usage: test-cargo-disk-guard-pipe.sh [guard-script]
set -u
GUARD="${1:-$(cd "$(dirname "$0")" && pwd)/cargo-disk-guard.sh}"
T="$(mktemp -d)"; T="$(cd -P "$T" && pwd)"
echo "temp folder: $T"
ORCH="$T/orch"; mkdir -p "$ORCH" "$T/home/.cargo/bin" || exit 1
git -C "$ORCH" init -q -b main && echo a > "$ORCH/f" && echo 'target/' > "$ORCH/.gitignore" \
    && git -C "$ORCH" add . && git -C "$ORCH" -c user.email=t@t -c user.name=t commit -q -m init || exit 1

# Twenty idle cargo target folders under the temp root: each one is planned for removal at tier 3.
N=20
for i in $(seq 1 "$N"); do
    mkdir -p "$T/repo$i/target"
    echo "Signature: 8a477f597d28d172789f06886806bc55" > "$T/repo$i/target/CACHEDIR.TAG"
done

# Stand-ins that the guard finds first on its PATH (it puts $HOME/.cargo/bin in front). df -g is BSD
# only, so the stub reports 10 GiB free, which makes all three tiers run on any system. du takes half a
# second and counts its calls, so a guard that keeps going shows up as a slow run with many calls.
cat > "$T/home/.cargo/bin/df" <<'EOF'
#!/bin/bash
echo "Filesystem 1G-blocks Used Available Capacity Mounted on"
echo "stub 100 90 10 90% /"
EOF
cat > "$T/home/.cargo/bin/du" <<EOF
#!/bin/bash
echo call >> "$T/du.calls"
sleep 0.5
exec /usr/bin/du "\$@"
EOF
chmod +x "$T/home/.cargo/bin/df" "$T/home/.cargo/bin/du"

guard() {
    env HOME="$T/home" CARGO_GUARD_REPOS_ROOT="$T" CARGO_GUARD_ORCH_REPO="$ORCH" CARGO_GUARD_MERGE_TARGETS=main \
        CARGO_GUARD_ACTIVE_MINUTES=0 CARGO_GUARD_STAMP="$T/stamp" CARGO_GUARD_VOLUME="$T" \
        CARGO_GUARD_TIER1_GIB=100 CARGO_GUARD_TIER2_GIB=100 CARGO_GUARD_TIER3_GIB=100 \
        bash "$GUARD" --dry-run
}

# Runs the guard into `head -1`, which closes the pipe after the first line. Records (in whole seconds)
# when the reader closed and when the guard had finished. $1 is "ignore" when the parent ignores SIGPIPE.
closed_case() {
    rm -f "$T/du.calls" "$T/closed" "$T/guard_end"
    if [ "$1" = ignore ]; then
        ( trap '' PIPE; guard 2>&1; echo "$SECONDS" > "$T/guard_end" ) | { head -1 >/dev/null; echo "$SECONDS" > "$T/closed"; }
    else
        ( guard 2>&1; echo "$SECONDS" > "$T/guard_end" ) | { head -1 >/dev/null; echo "$SECONDS" > "$T/closed"; }
    fi
}
gap() { echo $(( $(cat "$T/guard_end") - $(cat "$T/closed") )); }
calls() { if [ -f "$T/du.calls" ]; then wc -l < "$T/du.calls" | tr -d ' '; else echo 0; fi; }

fail=0
ok() { if [ "$2" = "$3" ]; then echo "PASS $1 ($3)"; else echo "FAIL $1 expected=$2 got=$3"; fail=1; fi; }

# Red on the guard as it was: with SIGPIPE ignored, every write fails silently and the guard runs all
# twenty target steps (about ten seconds) after the reader is gone.
closed_case ignore
g="$(gap)"; c="$(calls)"
[ "$g" -le 4 ] && r=prompt || r=late
ok "SIGPIPE ignored by parent: guard exits within 4 s of the reader closing" prompt "$r"
[ "$c" -le 2 ] && r=stopped || r=ran_on
ok "SIGPIPE ignored by parent: guard stops early (at most 2 of $N target steps ran)" stopped "$r"

# Twin: the default disposition already stops at the next write (the write kills the guard).
closed_case default
g="$(gap)"; c="$(calls)"
[ "$g" -le 4 ] && r=prompt || r=late
ok "SIGPIPE default: guard exits within 4 s of the reader closing" prompt "$r"
[ "$c" -le 2 ] && r=stopped || r=ran_on
ok "SIGPIPE default: guard stops early (at most 2 of $N target steps ran)" stopped "$r"

# Twin: with the reader alive, the whole run still happens and every line is written.
rm -f "$T/du.calls"
guard > "$T/full.out" 2>&1
ok "reader alive: every target is planned" "$N" "$(calls)"
ok "reader alive: every target gets a would-remove line" "$N" "$(grep -c 'would remove' "$T/full.out")"
ok "reader alive: the run reports done" 1 "$(grep -c 'cargo-disk-guard: done;' "$T/full.out")"

echo "temp folder: $T"
[ "$fail" = 0 ] && echo "ALL PASS" || echo "FAILED"
exit "$fail"
