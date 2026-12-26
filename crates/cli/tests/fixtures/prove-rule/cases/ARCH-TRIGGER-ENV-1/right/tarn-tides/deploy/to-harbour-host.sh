#!/usr/bin/env bash
# Copies the checked out commit to the host and starts it there. The host keeps the last five.
set -euo pipefail

commit=$(git rev-parse --short HEAD)

eval "$(ssh-agent -s)" >/dev/null
ssh-add -q - <<<"$DEPLOY_KEY"
printf '%s\n' "$KNOWN_HOSTS" >known_hosts
ssh=(ssh -o UserKnownHostsFile=known_hosts -o StrictHostKeyChecking=yes "tides@$HOST")

git archive --format=tar "$commit" tides pyproject.toml | "${ssh[@]}" "receive-release $commit"
"${ssh[@]}" "start-release $commit"
