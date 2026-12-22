# Addresses that sweep 3 could not reach, Q1 2027

From the third sweep of issue #1221 on 2026-12-22: 8 addresses on 4 hosts. **None of them is called dead.** The
session's network settings refuse the host, so nothing is known about the page itself. For most rules a
released package of the same publisher was read instead and is named in the rule's record.

An address of owasp.org/Top10 is allowed itself but redirects to top10.owasp.org, which is the host to allow.

## Hosts to allow, most addresses first

| Host | Addresses | Rules |
|---|---|---|
| github.com | 4 | 1 |
| martinfowler.com | 2 | 2 |
| go.dev | 1 | 1 |
| owasp.org | 1 | 1 |

## Addresses and the rules that cite them

- <https://github.com/anthropics/anthropic-sdk-typescript>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/google-gemini/deprecated-generative-ai-js/blob/main/src/gen-ai.ts>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/googleapis/js-genai>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://github.com/openai/openai-node>: AI-APP-NO-BROWSER-PROVIDER-CALLS-1
- <https://go.dev/doc/articles/race_detector>: PROC-PR-CONCURRENCY-1
- <https://martinfowler.com/articles/consumerDrivenContracts.html>: INTEGRATION-API-CONTRACT-1
- <https://martinfowler.com/bliki/MonolithFirst.html>: ARCH-MONOLITH-FIRST-1
- <https://owasp.org/Top10/A01_2021-Broken_Access_Control/>: INTEGRATION-AUTH-SEAM-1
