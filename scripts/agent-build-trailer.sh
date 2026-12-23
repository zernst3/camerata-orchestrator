#!/usr/bin/env bash
# Builds the one attribution line of an agent run (#1399), so the builder never writes it itself.
#
#   scripts/agent-build-trailer.sh <commit|footer|author-email> <provider> <model-id>
#
# commit: the trailer every commit of the run must end with.
#   anthropic   Co-Authored-By: Claude <Model> <noreply@anthropic.com>
#   openrouter  Model: <model id> via OpenRouter   (no address: any address would name a person or
#               a company that did not write the commit)
# footer: the line under "Generated with Claude Code" in the pull request body, the same shape for
#   every provider: Model: <model id> via <Provider>
# author-email: the address for `git config user.email` (the commit author and committer). Anthropic
#   runs keep noreply@anthropic.com; any other provider gets agent-build@camerata.invalid, an address
#   no account can verify, so the commit links to nobody and carries no Anthropic address.
# author-name: the name for `git config user.name`. Anthropic runs keep camerata-agent; any other
#   provider gets the model text, <model id> via <Provider> (#1399 ruling 6).
#
# Fails closed: a model id with a character outside letters, digits, / . - _ and :, an unknown
# provider, an unknown Anthropic model or an unknown kind prints nothing on stdout and exits 1.
# Used by the workflow's run step and by agent-build-publish.sh. Tested by
# scripts/test-agent-build-trailer.sh. Kept to bash 3.2.

set -uo pipefail

# The C locale, before any pattern check (#1431): under a UTF-8 locale the character class below can
# match a non-ASCII letter. The workflow gate holds the slug to ASCII first, but this script does not
# rely on that.
export LC_ALL=C

# The one copy of the author and committer address on a run that is not Anthropic (#1399 ruling 6).
# .invalid is a reserved top-level domain (RFC 2606): no account can verify it, so GitHub links the
# commit to nobody. The workflow reads it through `author-email` and the publish check
# (agent-build-check.sh) reads it the same way; nothing else spells it out.
NON_ANTHROPIC_AUTHOR_EMAIL="agent-build@camerata.invalid"

refuse() {
  echo "agent-build-trailer: $1" >&2
  exit 1
}

[ "$#" -eq 3 ] || refuse "usage: $0 <commit|footer|author-email|author-name> <provider> <model-id>"
kind="$1"
provider="$2"
model="$3"

[ -n "$model" ] || refuse "the model id is empty"
[ "${#model}" -le 120 ] || refuse "the model id is longer than 120 characters"
# A case pattern, not a regex: a newline in the id cannot slip past an anchor.
case "$model" in
  *[!A-Za-z0-9/._:-]*) refuse "the model id has a character outside letters, digits, / . - _ and :" ;;
esac

case "$provider" in
  anthropic)
    case "$model" in
      claude-sonnet-5-6) name="Claude Sonnet 5.6" ;;
      claude-sonnet-5-5) name="Claude Sonnet 5.5" ;;
      claude-haiku-5-5) name="Claude Haiku 5.5" ;;
      *) refuse "unknown Anthropic model: ${model}" ;;
    esac
    provider_label="Anthropic"
    commit_line="Co-Authored-By: ${name} <noreply@anthropic.com>"
    author_email="noreply@anthropic.com"
    author_name="camerata-agent"
    ;;
  openrouter)
    provider_label="OpenRouter"
    commit_line="Model: ${model} via ${provider_label}"
    author_email="$NON_ANTHROPIC_AUTHOR_EMAIL"
    author_name="${model} via ${provider_label}"
    ;;
  *) refuse "unknown provider" ;;
esac

case "$kind" in
  commit) printf '%s\n' "$commit_line" ;;
  footer) printf '%s\n' "Model: ${model} via ${provider_label}" ;;
  author-email) printf '%s\n' "$author_email" ;;
  author-name) printf '%s\n' "$author_name" ;;
  *) refuse "the kind must be commit, footer, author-email or author-name" ;;
esac
