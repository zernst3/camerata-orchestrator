#!/usr/bin/env bash
# Shared helpers of the spend cap scripts (agent-spend-check.sh, agent-spend-append.sh, spend-ledger-report.sh).
# SOURCED, not run. Sets no shell option. Kept to bash 3.2.
#
# The ledger is the private repository zernst3/camerata-spend-ledger, branch main (docs/AGENT_BUILDS.md, Spend cap).
# SPEND_LEDGER_REMOTE overrides the address for the tests (a local bare repository); no workflow sets it.
# The deploy key is read from SPEND_LEDGER_DEPLOY_KEY, written to a mode 600 file, used through GIT_SSH_COMMAND with
# IdentitiesOnly=yes and a pinned GitHub host key, and removed by spend_key_cleanup. It is never printed.

SPEND_LEDGER_REMOTE="${SPEND_LEDGER_REMOTE:-git@github.com:zernst3/camerata-spend-ledger.git}"

# GitHub's published SSH host key (ed25519), pinned so the first connection cannot be redirected. Source:
# docs.github.com, "GitHub's SSH key fingerprints" (SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU).
# It changes only when GitHub rotates it, and then the check refuses until this line is updated.
SPEND_GITHUB_HOST_KEY='github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl'

spend_now() { echo "${SPEND_NOW_EPOCH:-$(date +%s)}"; }

# Writes the key file and the known_hosts file; sets SPEND_KEY_DIR SPEND_KEY_FILE SPEND_KNOWN_HOSTS GIT_SSH_COMMAND.
# Fails when the key is missing or empty.
spend_key_setup() {
  [ -n "${SPEND_LEDGER_DEPLOY_KEY:-}" ] || return 1
  SPEND_KEY_DIR="$(umask 077; mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/spend-key.XXXXXX")" || return 1
  SPEND_KEY_FILE="${SPEND_KEY_DIR}/key"
  SPEND_KNOWN_HOSTS="${SPEND_KEY_DIR}/known_hosts"
  ( umask 077; printf '%s\n' "$SPEND_LEDGER_DEPLOY_KEY" > "$SPEND_KEY_FILE"; printf '%s\n' "$SPEND_GITHUB_HOST_KEY" > "$SPEND_KNOWN_HOSTS" ) || return 1
  chmod 600 "$SPEND_KEY_FILE" || return 1
  # Both paths are single-quoted for the shell git runs the command in: a RUNNER_TEMP with a space must not split them.
  export GIT_SSH_COMMAND="ssh -i '${SPEND_KEY_FILE}' -o IdentitiesOnly=yes -o UserKnownHostsFile='${SPEND_KNOWN_HOSTS}' -o StrictHostKeyChecking=yes -o BatchMode=yes"
  export GIT_TERMINAL_PROMPT=0
}

spend_key_cleanup() {
  [ -z "${SPEND_KEY_DIR:-}" ] || rm -rf "$SPEND_KEY_DIR"
  SPEND_KEY_DIR=""
}

# A shallow clone of the ledger's main branch into <dest>, with a committer identity for the one commit.
spend_ledger_clone() { # <dest>
  git clone --quiet --depth 1 --branch main -- "$SPEND_LEDGER_REMOTE" "$1" > /dev/null 2>&1 || return 1
  git -C "$1" config user.name "spend-ledger" && git -C "$1" config user.email "spend-ledger@users.noreply.github.com"
}

# Pushes the clone's commits to main. A rejected push (another run wrote first) fetches, rebases our one commit
# onto the new tip and pushes again, at most SPEND_PUSH_ATTEMPTS times (default 8), then fails. Entries are one file
# per session with a name no other run uses, so the rebase never conflicts and never rewrites another run's entry.
spend_ledger_push_retry() { # <clone dir>
  local dir="$1" n=0 max="${SPEND_PUSH_ATTEMPTS:-8}"
  while [ "$n" -lt "$max" ]; do
    n=$((n + 1))
    if git -C "$dir" push --quiet origin HEAD:main > /dev/null 2>&1; then return 0; fi
    [ "$n" -lt "$max" ] || break
    echo "spend ledger: push rejected, retrying (attempt $((n + 1)) of ${max})" >&2
    sleep "${SPEND_PUSH_PAUSE:-1}"
    git -C "$dir" pull --quiet --rebase origin main > /dev/null 2>&1 || { git -C "$dir" rebase --abort > /dev/null 2>&1; return 1; }
  done
  return 1
}

# A cap in dollars (a positive number with at most two decimals) as whole cents on stdout. Fails on anything else.
spend_cap_cents() { # <value>
  local v="$1" whole frac
  [[ "$v" =~ ^[0-9]{1,9}(\.[0-9]{1,2})?$ ]] || return 1
  whole="${v%%.*}"; frac=""
  case "$v" in *.*) frac="${v#*.}" ;; esac
  frac="${frac}00"; frac="${frac:0:2}"
  local cents=$((10#$whole * 100 + 10#$frac))
  [ "$cents" -gt 0 ] || return 1
  echo "$cents"
}

# Every entry of a clone as one JSON array on stdout. A clone with no `entries/` folder at all is an EMPTY ledger (a brand new
# ledger repository holds only a README; the append creates the folder). Fails when `entries` is not a folder, when an entry
# cannot be read or when a file is not JSON: a malformed or unreadable entry is never skipped (that would undercount).
spend_entries_json() { # <clone dir>
  local d="$1/entries" all
  if [ ! -e "$d" ]; then echo '[]'; return 0; fi
  [ -d "$d" ] || return 1
  all="$(find "$d" -name '*.json' -type f -exec cat {} + 2> /dev/null)" || return 1
  printf '%s' "$all" | jq -s '.' 2> /dev/null
}

# The window totals of a provider from the entries array on stdin (scripts/agent-spend-windows.jq).
spend_windows() { # <now> <provider> <day cap cents> <week cap cents> <count cap>
  jq -c --argjson now "$1" --arg provider "$2" --argjson daycap "$3" --argjson weekcap "$4" --argjson subcap "$5" \
    -f "$(dirname "${BASH_SOURCE[0]}")/agent-spend-windows.jq"
}

# Adds a title to the alert list of this step's output (the alert job reads it).
spend_emit_alerts() { # <title;title...>
  [ -z "${GITHUB_OUTPUT:-}" ] || [ -z "$1" ] || echo "spend_alerts=$1" >> "$GITHUB_OUTPUT"
}
