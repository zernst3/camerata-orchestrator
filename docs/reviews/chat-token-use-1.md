Cloud review (chat token use 1)
Head: 71673af388935c792505857743fbdc4818bc7ab6
VERDICT: CHANGES

Reviewed against its base on `feat/audit-report-export`, 55d29a174. The later commits of the branch (`row_chats`) are not part of this review.

The build is right in the main: the stable block is the same byte for byte on both ways to the model, the row asked about is always the row on screen, and the figures of the commit can be worked out again. Three things need a change. All three are small and none sends an answer about the wrong row.

## Must-fix

### 1. A further question sends the whole row twice, the second time at full price

**Input.** Two questions about one row, and the router names `finding:focused` for the second. The router is shown that id (`question_directory` lists it as "The focused finding ..."), so it is a natural pick.

**What happens.** `continued_prompt` takes the row's id out of `sent` and then keeps every picked id that is not in `sent`. So the row's id stays in `new`, and the row goes out again in this question's own part, which no cache holds. The first form (`routed_prompt`) is safe, because `fetch` leaves out an id it has already seen.

**It is in the figures of the commit.** In question 8 ("What happens to the export when I dismiss this finding?") the row stands two times in the request. That is about 0.8 of its 1.98 cents.

**With a router that names the row each time**, the same ten questions, input at the registry's prices:

| | Commit's figure | Router names the row |
|---|---|---|
| API | 8.5 | 14.1 |
| Subscription | 9.7 | 16.7 |

The row of the test is about 4,000 tokens. A larger row costs more in proportion.

**Place.** `crates/ui/src/chat/prompt.rs`, `continued_prompt`: `new.retain(|id| !sent.contains(id))`. Leave out `FOCUSED_FINDING_PIECE` there too.

**Test.** Assert that each piece stands once in an answer's request. `ten_questions_get_the_pieces_they_got_and_cost_under_a_third` only asks if the row is contained, so it passes with two copies.

### 2. After a change of the row, the old row's pieces can go out with the new one

**What the text promises.** The design page says "When the row, the inspection or the project has changed, the text is another one and nothing old is used". The user guide says another row is a new text.

**Input.** Row A was answered with a small piece, for example `ruleset:1`. The next question is about row B and the router picks larger pieces.

**What happens.** The app offers `continued` whenever the last answer has a `sent` list, whatever row it was about. `plan` then compares the price of this one call. On the API the pieces in the shared part count as a cache write (1.25) and the pieces after it as plain input (1.0). So the form with the old row's small piece wins, although the cache holds nothing of it. In the test, row B's request was `finding:focused, ruleset:1, ...` for all four questions tried. For that test I set the `sent` list of row A's answer by hand; the rest ran through the real route.

| Tokens of old pieces | Old pieces go with the new row, on the API, when the new ones have |
|---|---|
| 300 | 2,000 or more |
| 1,000 | 8,000 or more |
| 2,000 | 12,000 |

On the command line it happens from 12,000 tokens of new pieces with up to 1,000 tokens of old ones.

**Why it matters.** The finding itself is always row B's, whole, and nothing of row A's text or code goes out. But a piece picked for row A, such as its rule or its part of the inspection, now stands beside row B as if it belonged there.

**It also costs more.** With no old piece at all (row A was "Why was this one escalated to a person?") the same choice is made. Row B's own pieces then go out unmarked, and the next question on row B pays for them again: 1.13 cents where 0.17 was possible.

**The same after a pause.** When the entry is gone, `continued` still wins at the same sizes. The test comment "Once the entry is gone the shorter form is the cheaper one again" holds only for the sizes in that test.

**Place.** `crates/server/src/chat_cache.rs`, `plan`, the last `match`. Take `continued` only when the cache holds its shared part (`shared_entry` is there). That cures the new row and the pause together. If the app also keeps which row a `sent` list belongs to, it need not offer the form at all.

**Test.** A small old piece with a large new pick, for a new row and after a pause.

### 3. Pieces are left out although almost half of the budget is free

**What the text promises.** "Every piece an answer got before, it still gets", and in the code "The pieces get the room they had when the whole directory stood beside them".

**What happens.** `answer_budget` gives the pieces half of the budget, as if the old directory had always filled the other half. When the directory was listed by group it was much smaller, and the pieces had the rest.

| Case | Pieces kept before | Now | Tokens used now |
|---|---|---|---|
| Default budget 60,000, inspection of 3,000 rows, 8 large pieces picked | 8 | 6 | 31,384 |
| The same, 10 large pieces | 9 | 6 | 31,408 |
| Budget 40,000, 4 large pieces | 4 | 3 | 19,306 |
| Budget 24,000, 2 large pieces | 2 | 1 | 11,237 |
| Budget 100,000, 20 large pieces | 16 | 11 | 51,656 |

The row is not counted. A pick this large is not rare: naming one group of the technical reference brings 15 pieces with 42,659 tokens, and `expand` takes all of them.

At the default budget a small project is safe only just: its directory has 29,481 of the 30,000 tokens allowed. A little more text in the guides makes it list by group, and then every project loses pieces as in the first line of the table.

The note does say what was left out, so nothing is cut without a word. But the answer has less to work with than before, and an operator who set 24,000 gets 11,000.

**Place.** `crates/ui-core/src/chat_router/mod.rs`, `answer_budget`. Give the pieces what the budget leaves after the directory as it is really listed. That is the old room exactly.

**Test.** Compare the kept pieces with `before` for a budget where the directory is listed by group. Also test the part that keeps the row whole (`row + ANSWER_ROW_RESERVE_TOKENS`): I took it away and every chat test still passed.

## What holds

**The stable block.** I read the requests of two questions on both ways. The router's start and the answer's start, up to the end of the row with its pieces, are equal byte for byte. The answer has names only and no directory. A follow-up fetch by name still works and brings something new.

**The command line program.** I ran the installed `claude` (2.1.358) with the app's own flags against a local stand-in; no model ran.
- The system prompt is a marked block of its own and is the same in two sessions.
- The settings do what the code says: no mark when off, five minutes and one hour as asked. With a subscription login and no setting it asks for one hour, so the "before" column is right.
- A line before the system prompt changes with each question (`x-anthropic-billing-header`, a print of the prompt). The program's documentation says this does not affect the cache on a direct connection to the Anthropic API. So the saving should be real there. Only two real questions can prove it, as the design page says.

**The figures.** Worked out again from the requests:

| | Before | After |
|---|---|---|
| API | 74.3 | 8.55 |
| Subscription | 148.7 | 9.73 |

The commit says 74.2, 8.5, 148.4 and 9.7. I also built the old code and measured its requests for the same ten questions with the same picks: 134,812 to 155,037 bytes for the answer, within 0.4 percent of what the test takes as "before". The published prices and the smallest block that can be cached (512 tokens for both models) fit.

**Client material.** `chat_lock` reads both forms, and its test fails without that. A secret put into the row's code was replaced before the request, and the marked block stayed equal between two questions. The server keeps digests, times and counts in memory and nothing on disk.

**Failures and order** (read in the code; the last sentence has a test). A failed answer leaves no `sent` list and no entry in the memory, so the next question starts from the short form. The Send button is shut while a question runs. After a restart the memory is empty and the first question is written again. A changed severity of the row is sent as it is now.

**The cost shown** comes from the token counts of the reply, with the hour's writes at the hour's price.

**Tests run:** all of `camerata-llm` (500) and `camerata-ui-core` (1,500), the chat tests of `camerata-ui` (187) and of `camerata-server` (111), and the four click-throughs whose name has "chat" in it. All pass. `clippy` for llm, ui-core and server and `cargo fmt --check` are clean. Not run: the rest of the server's and the UI's tests, and `clippy` for the UI.

**With the new code switched off** the tests fail as they should for the lock on the second form, the `once` mark and the life of an entry. They do not fail for three guards: the row's reserve (must-fix 3), the hour's mark and the check that `continued` is whole (Later 1).

## Later

1. `realtime_body` takes the life of the marks from `PromptCache::Keep`. With that taken away no test fails. The system block would then have one hour and the row's block five minutes. The same goes for the check in `continued_prompt` that no piece was dropped or cut (`whole.then_some`): no test fails without it.
2. The input limit is checked against the form that was chosen. When a lower limit is set, the longer form can be over it while the short one is not. The question is then refused, and the app calls it a Camerata bug.
3. `Instant` stands still while a computer sleeps on macOS and Linux. After a closed lid the memory takes an entry for alive that is gone. This costs one longer request and no wrong text.
4. TECHNICAL says OpenRouter models are left as they were. Their row and pieces now stand in the user message and no longer in the system prompt.
5. The note on earlier turns says that the oldest ones "are in the directory". The answering model no longer gets the lines for them.
6. The figures hold when one model answers all ten questions. When the header stands on Router, the router can name another model for each question, and each model has its own cache. A sentence on the design page would be enough.
7. The registry's cache read price for Claude Sonnet 5.5 is 0.20 and the published one is 0.10, as the page says. So the cost shown is a little too high.
