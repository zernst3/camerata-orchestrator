# Framework mappings: cited DRAFT for owner confirmation

**Status: DRAFT. Nothing here is confirmed, and nothing here is rule data.** No rule file carries
these mappings, no loader reads this page and nothing here reaches a client package. Every entry
below needs the owner's confirmation against the publisher's text before it goes into a rule's
`[[frameworks]]` table.

Feature #481 (epic #386), stories #482 (EU AI Act), #483 (NIST AI RMF and its generative AI
profile) and #484 (ISO/IEC 42001). The mapping schema and the registry are described in
`docs/RULES_REFERENCE.md` section 3.24.

## Why this page and not the rule files

The registry has no draft or unconfirmed state. A `[[frameworks]]` entry carries a `confirmed`
date ("when a person last checked it against the publisher's page") and a relation (`evidence
for` or `relates to`), and once #488 lands every entry on a rule is shown beside its findings in
the client package. A drafted entry written into a rule would therefore reach a client looking
confirmed. Adding a draft state is a schema change and the owner's call, so the draft is held on
this page until the owner says how drafts should be held.

## Scope

- The `ai-app` rules on the integration branch on 2026-12-20: one rule,
  `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` (browser code calls a model provider with the app's key).
  The `ai-app` rules of #369 that have not landed get their mappings when they do.
- Out: the `agentic` domain rules (they govern how agents build code, not AI built into a
  client's app) and the OWASP lists (no story among #482 to #484 covers them; see "Notes for the
  owner").
- Map conservatively: an entry is drafted only where the framework text plainly addresses what
  the rule checks. Everything looked at and left out is listed with the reason.

## NIST AI RMF 1.0 (`nist-ai-rmf`)

Read on 2026-12-20 from the publisher: NIST AI 100-1, *Artificial Intelligence Risk Management
Framework (AI RMF 1.0)*, January 2023,
<https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf>.

### Drafted entry

| Rule | Reference | Relation | Why it applies |
|---|---|---|---|
| `AI-APP-NO-BROWSER-PROVIDER-CALLS-1` | MEASURE 2.7 (Table 3, page 30) | relates to | The subcategory asks that the AI system's security be evaluated, and section 3.3 (page 15) calls a system secure when it has "protection mechanisms that prevent unauthorized access and use"; a provider key shipped to the browser is exactly a missing protection against unauthorized use of the app's model account. |

Published text of MEASURE 2.7: "AI system security and resilience – as identified in the MAP
function – are evaluated and documented." The relation is `relates to`, not `evidence for`: the
rule checks one security property of the system, not the evaluation and its documentation.

The block, ready for a rule file once the owner confirms it and rules on how drafts are held.
`confirmed` is left empty on purpose: it is the owner's confirmation day, and an empty value
fails the registry gate, so the block cannot ship unconfirmed by accident.

```toml
[[frameworks]]
framework = "nist-ai-rmf"
reference = "MEASURE 2.7"
title = "AI system security and resilience (as identified in the MAP function) are evaluated and documented"
url = "https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.100-1.pdf"
relation = "relates to"
confirmed = ""
```

The title replaces the published text's two dashes with parentheses (client text carries no
dashes; the house replacement for a parenthetical is parentheses). The words are unchanged.

### Looked at and left out

| Reference | Why it is left out |
|---|---|
| MAP 4.2 (page 27) | Asks that internal risk controls for components, "including third-party AI technologies", be identified and documented. The rule checks a control in code, not whether controls are identified and documented. |
| MANAGE 3.1 (page 32) | Asks that risks from third-party resources be "regularly monitored" and controls "applied and documented". The monitoring and documentation are organizational; the inspection sees one control. |
| GOVERN 6.1 (page 24) | Policies and procedures for third-party AI risks. An inspection of code cannot see a policy. |

## NIST AI 600-1 (`nist-ai-600-1`)

Read on 2026-12-20 from the publisher: NIST AI 600-1, *Artificial Intelligence Risk Management
Framework: Generative Artificial Intelligence Profile*, July 2024,
<https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.600-1.pdf>.

### Drafted entries

None. No suggested action plainly addresses a model provider credential exposed in client code.

### Looked at and left out

| Reference | Why it is left out |
|---|---|
| MS-2.7-001 (page 33) | Assesses "vulnerabilities and threats" from a named list (backdoors, compromised dependencies, data breaches, model theft and others) ending in "other baseline security concerns". A leaked provider key is not on the list; mapping it through the catch-all phrase would not be conservative. The closest candidate; the owner may decide otherwise. |
| MS-2.7-004 (page 33) | Metrics for security measures, such as "the number of unauthorized access attempts". About measuring, not about the control the rule checks. |
| The Information Security risk (section 2.9, page 10) | The registry forms take action ids only, not risk names, and the section is about attacks on and through the model (prompt injection, data poisoning), not credential handling. |

## EU AI Act (`eu-ai-act`): could not confirm

The publisher's site (`eur-lex.europa.eu`) answered every request from this session with a bot
challenge (HTTP 202, `x-amzn-waf-action: challenge`), so the text in force could not be read.
No entry is drafted from memory. Candidate to check against the text, with nothing asserted
here: Article 15 (accuracy, robustness and cybersecurity), which bears only on high-risk systems,
a class an inspection cannot know.

## ISO/IEC 42001 (`iso-iec-42001`): could not confirm

The publisher's page (`www.iso.org/standard/42001`) answered with a bot challenge (HTTP 403), and
the standard's text is sold. #484 ships no entry without a licensed copy, so none is drafted.

## How the drafted entry was checked against the gates

On a temporary copy of the real rule (not committed), with today set to 2026-12-20:

- The drafted entry with `confirmed = "2026-12-20"` passes `rules_with_invalid_framework_refs`
  and `rules_with_stale_framework_refs`, and `framework_due_report` lists nothing.
- With `confirmed = "2026-08-01"` the stale gate fails, naming the rule, the reference and the
  90 day `ai-app` window, and the due soon report lists it as overdue.
- With an empty url, or a url off the NIST hosts, the registry gate fails naming the rule.

No gate was changed or exempted.

## Notes for the owner

- **A newer AI RMF is in draft.** The publisher's page
  (<https://www.nist.gov/itl/ai-risk-management-framework>, read 2026-12-20) says that on
  December 9, 2026 NIST released a draft "Super Intelligence Risk Management Framework (SI RMF)
  2.0, the first update to the 2023 AI RMF", with comments due before February 8, 2027. It is a
  draft for comment, so this page cites AI RMF 1.0 and the registry is unchanged. When the final
  text is published, #483 asks for the entry to cite it and the registry to change with it, and
  the subcategory numbers may move.
- **OWASP.** The rule's sources cite LLM02:2025 and LLM10:2025, an edition the registry retires in
  favor of `owasp-llm-2026`. An OWASP mapping is not part of #482 to #484, so none is drafted.
