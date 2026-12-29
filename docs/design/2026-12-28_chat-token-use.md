# What a question in the chat costs, before and after

Status: built. The code is in `crates/ui-core/src/chat_router/`, `crates/ui/src/chat/`,
`crates/server/src/chat_cache.rs` and `crates/server/src/routes/chat_models.rs`.

## The problem

On a real evening with six questions on the subscription, the chat wrote 794,893 tokens to the
prompt cache and read none back. Each question sent about 57,000 tokens to the router and about
60,000 to the answering model.

The causes, each confirmed by running the old code against a stand-in for the model and reading what
it was sent:

1. The router's request held the directory and the question in one block, so no two requests started
   with the same block.
2. The answer's request held the instructions, the earlier turns, the whole directory again and the
   fetched pieces in one block that ended differently each time. The directory was about 117 KB of
   141 KB to 155 KB.
3. The server marked nothing for the cache on the API. On the subscription the `claude` program marks
   its blocks by itself, and it kept everything for an hour, at twice the price of plain input.

One guess was wrong: a new session of the `claude` program can read what an earlier session wrote,
as long as the system prompt is the same byte for byte. It never was.

## What changed

* **Stable text first.** The router's system prompt is its instructions and the directory; the
  question comes after it. The answer's context has three parts, in this order: what is the same for
  every question (the instructions and the names of the sources), what is the same for every question
  about the row (the finding, whole, and the pieces sent with it), and what belongs to this question
  alone (the earlier turns, further pieces, the question).
* **Names, not the directory.** The answering model gets the names of the sources and groups, at most
  3,000 tokens. Every name can be fetched with `[[fetch: name]]`: a group or a source brings its
  pieces that match the question best, at most three.
* **What was sent is used again.** For a further question on the same row the app offers the server
  two forms of the request: the usual one, and one that starts with the text the last answer was
  given and adds only the pieces that are new. The server sends the second form only when the cache
  still holds the text it starts with and it costs less. The app keeps with the pieces which row they
  went out with, and offers no second form for another row. So after a change of the row, the
  inspection or the project, and after a pause longer than the cache lives, nothing old is used.
* **The same room for the pieces.** The pieces get what the budget leaves after the directory as it is
  listed for that budget, as before, although the answer no longer carries it. The finding is sent
  whole even when it is larger than that, as long as the budget holds it.
* **Written only when it pays.** Before each call the server compares, at the prices in the model
  registry, no cache, five minutes and one hour, and takes the cheapest. It expects as many further
  questions as were already asked with the same text, at least one, at the pace of the last two. A
  turn's summary is never written, because nothing reads it again.

What may be sent did not change: the client lock reads both forms of the request, material that is
refused stays refused, and redaction happens where it did.

Added later: what the assistant looks up in the code (`docs/TECHNICAL.md`, "Look-ups in the
inspected code") stands in the third part, before the further pieces. How to ask for it stands with
the finding, in the second. So the first two parts are the same with and without a look-up.

## The figures

Ten questions in one chat about one finding, in the order a reviewer might ask them. Input only, at
the registry's prices, with the router on Claude Haiku 5.5 and the answer on Claude Sonnet 5.5.
Tokens are the app's own estimate of four bytes each. Real text of this kind has about twice as many
tokens (the evening above: about 118 KB were 57,000), so real amounts are about twice these, before
and after alike. The tests that measure this are
`ten_questions_get_the_pieces_they_got_and_cost_under_a_third` and
`on_the_command_line_the_system_prompt_is_the_block_that_repeats` in
`crates/ui/src/chat/tests_token_use.rs`; run them with `--nocapture` to print the tables.

**On the API** (router and answer together, in US cents):

| Question | Before | After |
|---|---|---|
| Why was this one escalated to a person? | 7.06 | 2.20 |
| Is this a false alarm? | 7.28 | 0.41 |
| What does this rule count as high? | 7.41 | 0.54 |
| What does Stage 2 mean? | 7.46 | 0.60 |
| Where do I change the severity? | 7.48 | 0.62 |
| How would someone exploit this? | 7.06 | 0.20 |
| What does the suggested fix change, and what could it break? | 7.46 | 0.60 |
| What happens to the export when I dismiss this finding? | 8.03 | 1.18 |
| Which other findings break the same rule? | 7.76 | 0.91 |
| What does the calibration column tell me? | 7.33 | 0.49 |
| **All ten** | **74.3** | **7.8** |

**On the subscription**, at the same API prices:

| Question | Before | After |
|---|---|---|
| Why was this one escalated to a person? | 14.11 | 2.20 |
| Is this a false alarm? | 14.57 | 0.47 |
| What does this rule count as high? | 14.83 | 0.64 |
| What does Stage 2 mean? | 14.92 | 0.70 |
| Where do I change the severity? | 14.96 | 0.73 |
| How would someone exploit this? | 14.11 | 0.21 |
| What does the suggested fix change, and what could it break? | 14.92 | 0.71 |
| What happens to the export when I dismiss this finding? | 16.06 | 1.43 |
| Which other findings break the same rule? | 15.51 | 1.09 |
| What does the calibration column tell me? | 14.67 | 0.56 |
| **All ten** | **148.7** | **8.7** |

The first question of a chat writes the cache, so it saves the least. A question whose pieces are
large and new (the eighth) costs more than one that finds its pieces already sent. The summary of a
turn costs 0.002 cents in both.

The figures hold while one model answers. A cache entry belongs to one model, so when the chat's
header stands on Router and the router names another model for a question, that question writes its
own entry.

A first version sent the finding a second time, at full price, when the router named it (the eighth
question). The tables are measured after that was repaired.

## Are the answers as good?

The scripted router picks the same pieces for all ten questions as before, and every piece an answer
got before, it still gets, also with a small budget or a large inspection, where the directory is
listed by group (`the_pieces_have_the_room_they_had_beside_the_directory`). The finding is always whole. Two things did change for the answering
model, and only a run with a real model can show whether they matter:

* It no longer sees the one line description of every piece it was not given, only the names of the
  groups. The router still sees them all.
* For a further question on a row it may also get the pieces of the questions before it.

A run that would settle it: the ten questions with the old and the new code on the real models. It
would cost about 2 US dollars at API prices. A run of two questions on the subscription, to see the
cache read in the real usage figures, would cost about 10 cents. Neither was done.

## What the `claude` program cannot do

* It places its own marks. A caller can choose only whether it marks at all and how long the entries
  live (`DISABLE_PROMPT_CACHING`, `FORCE_PROMPT_CACHING_5M`, `ENABLE_PROMPT_CACHING_1H`,
  `CLAUDE_CODE_PROMPT_CACHE_TTL`).
* The system prompt is one block. So the row and its pieces have to stand in it to be read back, and
  a question without a row can share only the short stable part.
* What comes after the system prompt is written too, every time, at the higher price, whether or not
  anything reads it. When that part is large the server turns the cache off for the call.

## Found on the way

The registry gives Claude Sonnet 5.5 a cache read price of 0.20 US dollars for a million tokens. The
published price is 0.10. The figures here use the registry, so the real saving is a little larger.
The registry was not changed here.
