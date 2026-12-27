# Texts that are longer than their limit

Proposals only. No text and no limit was changed, so the four tests at the end stay red until the owner
decides. The limits count the characters of a rule as the AI gets it, with its title and its frame.

| What | Now | Limit | Proposal | Then |
| --- | --- | --- | --- | --- |
| ARCH-OUTBOUND-TIMEOUT-1 | 2,945 | 2,800 | three cuts | 2,794 |
| ARCH-INSTANCE-STATE-1 | 2,868 | 2,800 | two cuts | 2,799 |
| ARCH-MULTI-WRITE-ATOMIC-1, ARCH-ATOMIC-UPDATE-1 and ARCH-STATUS-TRANSITION-1 together | 8,535 | 8,100 | seven cuts | 8,076 |
| The eleven rules together | 29,032 | 27,500 | the cuts above and a limit of 28,400 | 28,353 |

Each cut takes out a reason, an example or a repeated word. No condition, no severity and no exception goes.

## ARCH-OUTBOUND-TIMEOUT-1

| Old words | New words | Shorter by | What stays |
| --- | --- | --- | --- |
| A payment, an email or another service answers in seconds, so a default of minutes doesn't help a person who waits. | (nothing) | 116 | It gives the reason for the sentence before it. That sentence keeps the fault, and "A limit of several minutes while a person waits is low" keeps its severity. |
| when a person waits for the answer and the only limit | when a person waits and the only limit | 15 | A person who waits, waits for the answer. |
| is covered by the convention on limits for calls to a model, not by this one. | belongs to the convention on limits for calls to a model. | 20 | The same rule gets the call. |

## ARCH-INSTANCE-STATE-1

| Old words | New words | Shorter by | What stays |
| --- | --- | --- | --- |
| : an app on one server isn't broken because it could have two. Then say: | . Then say: | 61 | It gives the reason. The answer "not determined" and the sentence to say stay. |
| a temporary file that is written, used and removed within one request | a temporary file written, used and removed within one request | 8 | The same exception in fewer words. |

## The three rules on data that belongs together

ARCH-MULTI-WRITE-ATOMIC-1, shorter by 170:

| Old words | New words | Shorter by | What stays |
| --- | --- | --- | --- |
| , so that a failure at any point leaves none of them behind. | . | 59 | It says what a transaction is for. The title says it too: "saved together or not at all". |
| , even when one directly follows the other: several Supabase client calls in a row behave this way, and so do separate commits. | , such as several Supabase client calls in a row or separate commits. | 58 | Both examples stay. |
| as Sequelize 7 does, and its write stays when the others are rolled back. | as Sequelize 7 does. | 53 | It tells the consequence. The condition and its exception stay. |

ARCH-ATOMIC-UPDATE-1, shorter by 170:

| Old words | New words | Shorter by | What stays |
| --- | --- | --- | --- |
| : two requests read the same value, both pass the check and both write. | . | 70 | It tells how the fault does its harm. The fault itself stays. |
| : the second change is refused, so without a retry one user sees an error and nothing is overwritten; | ; | 100 | It tells why the case is correct. The case and its condition stay. |

ARCH-STATUS-TRANSITION-1, shorter by 119:

| Old words | New words | Shorter by | What stays |
| --- | --- | --- | --- |
| , so that a refunded order can be set back to paid. | . | 50 | An example of the harm. The fault itself stays. |
| , because two requests can otherwise both read `paid` and both refund) | ) | 69 | It gives the reason. The condition on the write stays. |

## The eleven rules together

The cuts above save 679 characters, which leaves 28,353. The other six of the eleven would have to lose
853 more. Each of the six is within its own limit, so I left their texts alone and propose the smallest round
limit that fits: **28,400** in place of 27,500.

What it costs in room: up to 900 characters more in every part of an inspection, which is about 225 tokens. The whole
list of rules that a Next.js app gets by default has 495,832 characters, so the 900 are 0.2 percent of it.

## If no text should change

Then these are the smallest round limits that fit. Each costs its difference in every part whose app gets the rule.

| What | Limit now | Limit needed | More room |
| --- | --- | --- | --- |
| ARCH-OUTBOUND-TIMEOUT-1 | 2,800 | 2,950 | 150 characters, about 40 tokens |
| ARCH-INSTANCE-STATE-1 | 2,800 | 2,870 | 70 characters, about 20 tokens |
| The three rules on data that belongs together | 8,100 | 8,550 | 450 characters, about 110 tokens |
| The eleven rules together | 27,500 | 29,050 | 1,550 characters, about 390 tokens |

The eleven hold all the others, so together this is 1,550 characters and not the sum. The first two share one limit in
the test, so 2,950 would hold for both and for the other rules that the same test measures.

## When a cut is approved

The rule's `version` goes up by one and the lock file is written again. Three tests quote words that a cut changes and
have to follow: `call_limits.rs` and `instance_state.rs` under
`crates/server/src/ai_audit/agent_finder/run/tests/` and `crates/rules/tests/data_kept_together_rules.rs`.

## The tests that are red until then

All four stand in `crates/server/src/ai_audit/agent_finder/run/tests/`:

- `outside_services::call_limits::the_text_stays_short_enough_to_send_with_every_part`
- `more_than_one_server::instance_state::the_text_stays_short_enough_to_send_with_every_part`
- `data_kept_together::the_three_rules_stay_short_enough_to_send_with_every_part`
- `outside_services::the_eleven_rules_together_stay_short_enough_to_send_with_every_part`
