# AI tools and stored data are compared (#1808)

The proposal, and in section 7 what changed after the first review. Where the two differ, section 7 counts. **In short:** build the comparison of AI tools. For stored data, only count at first whether it would find anything. Code reads all sides, no agent writes a list. How often a fault occurs is my judgement, not measured. Paths are under `crates/checks/src/`. Three questions are at the end.

## 1. Two common forms

**AI tools**

- **Described:** name, fields (required or optional), the list it stands in, place.
- **Run:** name, or "any name" when the code passes it on; the fields it reads and whether it copes without each; fields the code adds itself; place.
- **Run elsewhere:** by the provider, an MCP server or nobody (a tool that only shapes the answer).
- **Not read:** place, reason, and what it may hide: one tool's fields, one tool's code, or all of one side.

A name or field list that both sides take from **one declaration** is "in step" and never compared.

**Stored data**

- **Written** and **read:** store (cookie, browser storage, Redis, JSON column), key with `{}` for a part known only at run time (`cart:{}`), fields, place. A read says whether it copes without each field.
- **Other owner:** a library or login service that uses the key. **Not read:** as above.

One small **reader** for each library fills the form. The comparison sees only the form.

**On paper, not built first.** None of these changes the comparison:

| Reader | How it fills the form | What it taught |
|---|---|---|
| MCP, low-level server | "List tools" gives *described*, the branches in "call tool" give *run* | One schema often serves both, so "in step" belongs to a field list, not to a library |
| Vercel AI SDK, tool without `execute` | The tool gives *described*, the browser's branch on its name gives *run* | With no branch it may be meant to end the loop: "nobody", not missing |
| Redis | `set` and `get`, `hset` and `hget` | A delete or an expiry is no write |
| JSON column | The insert gives *written*, `row.settings.theme` gives *read*; the key is table and column | It needs the queries of #1641, so it comes last or never |

## 2. Who reads which side

| Side | Read by code? |
|---|---|
| Descriptions as an object, a zod schema or a Pydantic model | Yes |
| Code that runs a tool: `if`, `switch`, `match`, a table of functions | Yes |
| Keys of cookies and browser storage | Yes, when they are a text or a constant |
| Fields of a stored object | Often not: the value comes from somewhere else |
| Tools kept in a database, or only as prose in a prompt | No, not compared. Only here could an agent's list help, later |

- **What exists:** `ai_app/extractors/tools_and_stores` lists the tools of each model call by name, place and kind. It reads no fields and no code that runs a tool, and stops at an import. So I read the names again and use its list only as a check for the operator. Its stores are vector stores; for stored data there is nothing.
- **JavaScript and TypeScript** are followed across files by `client_server/syntax`, usable as it is. **For Python** nothing I can reach does that (question 3).
- **Cost:** reading is free. The second look takes 20 differences to a call.

## 3. Fault, correct, not compared

**Faults, AI tools**

1. **A described tool that nothing runs.** Only when the same code runs another tool of that list and nothing on that side is unread. The row names a similar name that is run and not described.
2. **A field the code needs and the description doesn't have** (`orderId` described, `args.id` read).

**Faults, stored data** (if built)

1. **Two loose ends:** in one store a key is read and never written, another is written and never read, and they differ only in spelling.
2. **A field that no writer of the key writes** and the reader needs.

**Correct and silent**

| Case | Why |
|---|---|
| Description and code are one object (`execute`, `@tool`, `registerTool`) | In step. Exception: a separate `args_schema` in LangChain for Python, where fields can differ |
| A tool with a provider's own type, or of an MCP server | Run elsewhere |
| A tool that only shapes the answer | Nobody runs it |
| `args.get("x")`, `a ?? b`, a default | The code copes without the field |
| `parseInt(args.limit, 10) \|\| 10`, `args.limit > 0 ? args.limit : 10` | A default behind a conversion or a comparison is one too |
| `{...args, userId}`, `args.userId = user.id` before the field is read | The code adds the field |
| A tool that is run and not described, a described field nobody reads | At most a leftover: a note for the operator |
| A key of a library or login service | Other owner, from a list with sources |
| An old format read on purpose | The new key is written *and* read. `v1` and `v2` never count as spelling |
| A key only written, for a server or an extension | One loose end is never a fault |

**Not compared, with the reason:** a name, list or key built at run time; a spread that can't be read; two tools with one name and different fields; no code found that runs any tool of the list; a schema that allows more fields; a file that wasn't read; a cookie another service may set. Names that differ only in spelling (`order_id`, `orderId`) go to the second look with every line that may convert them.

## 4. Worth, and slices

**AI tools are worth more.** With a wrong name the model gets an error. With a wrong field the code works with an empty value, and the user may get a wrong answer without any error. But the field is narrow: faults live in hand-written loops around the OpenAI and Anthropic SDKs and in low-level MCP servers, because newer libraries keep both sides in step.

**Stored data is probably not worth it.** Both ends often stand in one file, and a wrong key shows at the first try. Most keys with one end in the code are correct. The silent faults are in the fields, which code reads worst.

| # | What | Planted fault | Correct twin |
|---|---|---|---|
| 1 | Form and readers: both SDKs in JavaScript and TypeScript | One test for each way of writing and each "not read" | |
| 2 | Comparison, operator only | `get_order` described, `getOrder` run; `orderId` described, `args.id` read | A name through a constant; a provider tool; an optional field; an added `userId` |
| 3 | Both SDKs in Python | `args["id"]` for `order_id`; a tool missing from the table | `args.get`; `**args` with an added user |
| 4 | Low-level MCP; Vercel without `execute`; `args_schema` | A missing branch; a wrong name in the browser; a field the function lacks | One schema for both; a tool that ends the loop; `@tool` |
| 5 | **Count only:** cookies and browser storage | `cart-items` written, `cartItems` read | An old key read once; a login cookie |
| 6 | Stored data compared, if slice 5 says so | A field renamed at one end | Old and new field both read |
| 7 | Second look and rows, through `Ends` | 2 to 4 (and 6), end to end | Their twins |

**The smallest part that finds real faults is slices 1 and 2.** After slice 5 the operator runs the count on real apps. I'd build slice 6 only if at least 2 of 10 apps show a real fault and at least half of the differences are real.

## 5. Correct code that could still end as a problem

1. **A tool run by code we don't recognize,** such as `getattr(tools, name)` beside a few `if` branches. Guard: a lookup by a computed name counts as "any name", and no tool of that list is missing.
2. **A field renamed or added on the way:** a helper that changes the spelling, an alias in Pydantic. Guard: arguments that pass through something the reader can't follow are not compared.
3. **A stored value whose other end is outside the code:** a login service, another repository, a script in the page. Guard: only two loose ends that fit each other count.

Every difference gets the second look before a client could see it.

## 6. What I need from others

- **Shared files:** two module lines in `lib.rs` and, in `crates/server`, one call behind each switch. The sibling sessions add lines there too.
- **Library names** here are from memory. Each reader checks them against the library's documentation and cites it.

**Questions**

1. **Stored data:** count first, then decide? I recommend it. Dropping it now is also reasonable.
2. **A rule for AI tools:** I found none that fits (`ARCH-MESSAGE-BOTH-ENDS-1` is about events, queues and jobs), and I don't change rule files. Who writes it? Only slice 7 waits for it.
3. **Python across files:** may I write that as a new file in `extract/`, for all three sessions? Otherwise slice 3 stays within one file, and the rest is "not compared".

## 7. After the first review

Slices 1 to 3 and the count of slice 5 are built. Since 2026-12-26 they are connected behind two switches that are off (`three-comparisons.md`).

**AI tools**

- **A difference is certain only when every use of the tool's name and of its arguments was understood.** Otherwise the answer is "can't tell", with the line that wasn't understood.
- Only a call shows that a parameter is the arguments. No list of parameter names or of harmless methods stands in for that.
- A field that the model must give and that no code reads is said as open. It never counts as agreeing, also when only one of two descriptions asks for it.
- A part that wasn't read (a wrapper, a list made at run time, a library not known here) is named.
- Names that differ only in spelling are held for a person.
- The words for a tool call stand in one table for each library.

| Made-up apps of the review | Certain | Held | "Can't tell" or "not read" | Nothing said |
|---|---|---|---|---|
| 42 correct | 0 | 0 | 29 | 13 |
| 36 with a fault | 13 | 2 | 21 | 0 |

**On 35 public packages** (Python and npm, read on 2026-12-24; 14 of them describe tools): no difference, certain or held. Of 129 tools that were weighed, 2 agree and 127 are "can't tell". The most common reason, 50 times: the tool holds its own code, and no call shows which parameter gets the arguments. Most of these packages are agent frameworks, which hand a call through many layers. Apps may do better, and that is not measured.

**Stored data: the count**, in `stored_ends/`

- It lists the keys of cookies, `localStorage` and `sessionStorage` that are written and never read, read and never written, or removed and never written, and **every pair** of them. The two stores of the browser are paired with each other, cookies only with cookies.
- The likest pairs come first: one key in two stores, then a difference in spelling only, then the rest. It judges none of them.
- It doesn't look inside a value, and says so. Caches and packages that keep keys themselves are named as not counted.
- In the review's 8 apps with a fault, the 5 faults that lie in a key give exactly one pair each. Two lie inside a value and one in a cache. The 8 correct apps give no pair.
- **On the same 35 packages:** 141 keys in 7 packages, 90 with both ends, 51 loose ends, 147 pairs, none of them alike. Most are in built and minified files, so this says little about apps.

## 8. After the second review

**What changed in the comparison**

- **A description counts only when every use of it was understood**, the same rule as for the name and the arguments. A loop, a `map`, an assignment into it, a copy with other fields, or a call to code that isn't read opens its fields. A new name, or a tool as a whole that goes to unread code, also opens which code runs it. Sending it, passing it on, copying it as it is and reading it open nothing.
- `args |= {...}` in Python adds fields like `update` does.
- A field that is read only where a described one is missing (`args.code ?? args.number`) is a note, not a difference. When the field asked for first isn't described either, the difference stays.
- Only a use of the arguments can hide a field. A use of the name alone can't.
- "No model is told about it" is said only when every list and name was read.
- A likely fault stands first among the open lines and says so: a required field nobody reads, or a name that stands somewhere else while others of its list are run.

| Made-up apps | Certain | Held | "Can't tell" or "not read" | Nothing said |
|---|---|---|---|---|
| First review, 42 correct | 0 | 0 | 29 | 13 |
| First review, 36 with a fault | 13 | 2 | 21 | 0 |
| Ordinary, 17 correct | 0 | 0 | 5 | 12 |
| Ordinary, 17 with a fault | 12 | 0 | 5 | 0 |
| Hard, 32 correct | 0 | 0 | 21 | 11 |

Before, 15 of the 32 hard apps got a wrong certain difference. All these apps and counts are tests.

## 9. The trial with an AI reviewer

**How it works**, in `tool_ends/ask/`. Nothing calls it yet, and nothing here calls a model.

- `questions()` makes one question for each cause. Everything that was not read is one question together, and that one also asks which tools there are.
- An answer gives the line where a tool is picked, the line where its code is called, and one line for each field. `apply()` checks those lines and lets `compare.rs` compare again. An answer whose lines don't hold changes nothing: the tool stays open.
- "Nothing runs it" is a line for a person. It is never certain and never goes away.
- What the readers had already understood is never asked and never replaced.

**How it was tried.** On 2026-12-24 helper agents answered all 82 questions of the 144 made-up apps, in two rounds. They saw only the questions and the files of the apps, without titles. Each helper got 10 to 21 questions at once, so the answers are not fully independent of each other. The answers are kept in `tests/apps/answers_1.txt` and `answers_2.txt`, and `tests/trial.rs` replays them.

**Each round showed one mistake, and both led to a new check:**

- **Round 1 hid a fault (O34).** The answer named the field from the class that checks the arguments, while the code after it reads another one. Now a line that only names a field shows no read, and the question says so.
- **Round 2 made a wrong certain difference (GOOD 10).** The answer called a field needed that the app fills in from a file. Now a difference that rests on an answer is certain only when a described field is left over too. Otherwise it is a line for a person.

With these checks both rounds give no wrong certain difference and hide no fault. The checks were made after the answers were seen, so this is no proof for new apps.

| Made-up apps | Questions | Lines before | Lines after, round 1 | Lines after, round 2 | Of these "can't tell", round 2 |
|---|---|---|---|---|---|
| First review, 42 correct | 30 | 40 | 7 | 8 | 7 |
| First review, 36 with a fault | 19 | 48 | 44 | 44 | 1, and 6 "not read" |
| Ordinary, 17 correct | 5 | 10 | 0 | 0 | 0 |
| Ordinary, 17 with a fault | 6 | 21 | 17 | 17 | 0 |
| Hard, 32 correct | 22 | 25 | 5 | 5 | 5 |

- No app needs more than 2 questions. An ordinary app is left with at most 1 "can't tell" line.
- In three apps with a fault a line stays but doesn't name the fault: BAD 10, BAD 11 (a framework calls the function, so the lines of the answer don't hold) and BAD 34 (the code is in a package that isn't there).
- **Cost:** a question has about 480 tokens, the files of these small apps about 210, an answer about 45 (all estimated at 4 characters for a token). Measured with the helpers, one more question cost about 1,900 tokens. Real apps have larger files, and which files to send is still open.

**Still open before the question to the AI reviewer is connected:** a round on apps nobody has seen, real apps, and which files go with a question. The call to the model belongs in the agent layer behind `AgentDriver`.

## 10. After the unseen round

The reviewer's 30 unseen apps showed one hidden fault (U10) and three ways from a name to its code that were refused although the answers were right.

**Names that change on the way**

- The question asks for one `CONVERTED` line for each field that gets another name, or for `NOT CONVERTED`. A field that is read is named exactly as it stands in the code.
- The line of a conversion counts only when it calls something whose result goes to the tool's code. `JSON.parse` changes no name. A new name in other words has to stand beside the old one somewhere in the app.
- A read of the old name goes to a person. So does a read of the old name in one tool when names are converted for another, whatever the answer says.
- Another spelling counts only with a conversion that was named and checked.

**Three more ways from the name to the code**, each with a faulty app as its test:

- the name in a description inside the object that holds the code, when that is the only name in it,
- the file that has the tool's name, when `import(name)` loads exactly that file,
- an event bus, when `on` and `emit` stand on the same object and the whole topic is the same, the prefix included.

**The counts.** All kept answers were replayed, and all 114 questions were asked once more because their text had changed: 13 helpers, 8 or 9 questions each, about 1.04 million tokens. The older rounds were not asked about conversions, so their apps with converted names stay open.

| Made-up apps | Questions | Lines before | Lines after, new question | Lines after, older rounds |
|---|---|---|---|---|
| First review, 42 correct | 30 | 40 | 7 | 8 / 9 |
| First review, 36 with a fault | 19 | 48 | 44 | 44 / 44 |
| Ordinary, 17 correct | 5 | 10 | 0 | 0 / 0 |
| Ordinary, 17 with a fault | 6 | 21 | 17 | 17 / 17 |
| Hard, 32 correct | 22 | 25 | 4 | 5 / 5 |
| Third review, 15 correct | 17 | 31 | 0 | 4 / 7 / 7 |
| Third review, 15 with a fault | 15 | 30 | 17 | 17 / 18 / 17 |

No round has a wrong certain difference or a hidden fault. These apps have all been seen now, so the second unseen set decides.

**Known limits**

- One correct app gets a line for a person that is no fault: GOOD 35 renames a field in the line that reads it.
- When every handler reads the old name and the answer says `NOT CONVERTED`, nothing in the code contradicts it.
- The check of a conversion shows that its result goes to the code, not that it came from the model's arguments.

## 11. After the second unseen set

The reviewer's 28 unseen apps showed no hidden fault and no wrong certain difference. Answers written by hand, all wrong, showed four gaps. The question's text did not change, so nothing was asked again.

- **The key that is called.** An object under the name of a tool has to have the key the app calls. If the code is taken out of the object first, some part of the app has to take one of its keys. A function has no keys, so `mod.run(..)` does not show that a function `restart` runs. A function given to a registering call may be put under any key.
- **`NOT CONVERTED` with a call on the arguments.** The result of a call that gets all arguments goes to the tool's code, and the tool reads a described name of more than one word. The tool is then "can't tell". One line names the call and every tool behind it.
- **A conversion in the line of the call.** `handlers[name](camelKeys(args))` counts too when `camelKeys` is an arrow function or is imported.
- **The name of the function.** It needs all words of the tool's name, and no other tool may have the same words. A name the calling file makes (`f"do_{name}"`) counts when it is exactly that name. `name.startsWith("refund")` counts when the tool's name passes that test.

| Made-up apps | Questions | Lines before answers | Lines before this change | Lines now |
|---|---|---|---|---|
| First review, 42 correct | 30 | 40 | 7 | 8 |
| First review, 36 with a fault | 19 | 48 | 44 | 44 |
| Ordinary, 17 correct | 5 | 10 | 0 | 0 |
| Ordinary, 17 with a fault | 6 | 21 | 17 | 17 |
| Hard, 32 correct | 22 | 25 | 4 | 5 |
| Third review, 15 correct | 17 | 31 | 0 | 2 |
| Third review, 15 with a fault | 15 | 30 | 17 | 17 |
| Fourth review, 14 correct | 15 | 27 | 10 | 10 |
| Fourth review, 14 with a fault | 11 | 24 | 18 | 17 |
| Added by the reviewer, 3 correct | 3 | 6 | 2 | 0 |
| Added by the reviewer, 2 with a fault | 2 | 4 | 1 | 2 |

The columns show the newest round of each set. No round has a wrong certain difference or a hidden fault.

**Known limits**

- A call that only checks the arguments (`schema.safeParse`, `model_validate`) costs one line for the app when a field has a name of several words. Real apps do this often, so it has to be measured there.
- `sendInvoice` is taken for `send_invoice` when only one tool has these words, also where nothing converts the name (V16, with a wrong answer).
- The key that is called is checked for objects, not for classes.
- V17 (a class with a description inside) and V19 (a Python file loaded by its name) stay "can't tell".

## 12. After the review of the code on feat (2026-12-27)

**Who gives a field.** What counts is what has run before the place that reads it:

| The code | The field that is read then |
|---|---|
| Sets it on every way that leads there | The code's own |
| Sets it in every branch, or leaves in the others (`if (a) args.user = x; else return;`) | The code's own |
| Sets it only on some ways (`if (open) args.user = user`) | "Can't tell": the line says that the code sets it only on some ways. If the description has it, all is well |
| Sets it later, or in another branch | The model's |
| Sets it from itself (`args.id = args.id.trim()`) | Read before it is set, so the model's |
| `args.lang \|\|= "en"`, `args.setdefault("lang", "en")` | Read with a default |

A name that gets several values counts with the fields of each value that can reach the place. A second round of a loop counts as "on some ways", unless the name gets a new value in that loop.

**Whether the code copes without a field.** A conversion to a number or a text is followed to what is done with its result. `||` replaces a number made from nothing, `??` does not, and nothing replaces the text "undefined": these two are "can't tell". A value that is only compared (`>`, `<`) is no need when the code has another way for it. Without one nothing is done, and that is "can't tell". In Python, `all(k in args for k in (...))` before the read and `suppress(KeyError)` are a default. A list of missing keys is "can't tell", unless the code raises an error for it: then the field is needed.

**Another spelling.** Before a default counts, the description is searched for the same name in another spelling that nothing reads (`max_results` for `args.maxResults || 10`). With one, a person decides: the default hides that the model's value never arrives.

**Time.** What gets to a place is worked out once per file. 200 tools in one `switch` or one `elif` chain take about a second in a test build, where 100 took 8 to 14 seconds in a release build before.

**Many keys that are stored.** At most 1,000 pairs of loose ends are listed, those that look alike first. The first line counts the others.

**Adding a tool, another provider or a language.** A provider is a row in `LIBRARIES` in `tool_ends/words.rs`, **and its package name goes into `is_sdk` in the same file**. A language is a folder beside `tool_ends/ecma` and a line in `tool_ends/mod.rs`.

**Open**

- Fields inside a field are not compared: `filter.status` described and `args.filter.state` read stays silent.
- "Can't tell" although the code shows it: a tool of the provider (`web_search_preview`) beside a function in one list.

## 13. Until it is usable (from 2026-12-29)

Measured on nine real open source apps of nine builders, called app 1 to app 9 here. In copies of eight of them 24 faults were planted: names, fields, required against optional, types, allowed values and tools nobody answers. Beside each one stands a correct place that looks like it.

| | Before | After cause 1 |
|---|---|---|
| Tools described, all apps | 36 | 244 |
| Tools whose two ends agree | 3 | 186 |
| False reports on the unchanged apps | 0 | 0 |
| "Can't tell" on the unchanged apps | 21 | 33 |
| Planted faults reported for certain | 0 | 6 |
| Planted faults with "can't tell" | 2 | 4 |
| Planted faults without a word | 22 | 14 |

**Cause 1: tools a library makes from both ends.** The makers are a table in `ecma/makers.rs`: the package `ai`, the agents package of OpenAI, the agent SDK of Anthropic, and what a server for the tool protocol registers. The library hands the arguments to the code first, so only fields and names can differ.

- A tool has the name it stands under where the model gets it (`ecma/sets.rs`), through variables, files, spreads and functions that make it.
- A name asked for beside the tools (`activeTools`, `toolChoice`, `hasToolCall`, `toolName === "x"`) must be one of them. This is certain only when the code shows all of them (`ecma/asked.rs`).
- A tool without code is answered by its name in a page. Code that takes every call without asking for the name is "can't tell".
- `schema.shape`, `{ ...rest }` of a schema, a union and a function that gives back one of several schemas are read.
- A function that two tools share, each with another field, no longer gives the field of one to the other.
- A spot the grammar can't read leaves only the tool open whose code holds it. A sign such as `&` in the text of a page is no such spot.

**A field the model must give and no code reads** is understood on both ends, so it is no "can't tell". It has its own line now: "Worth knowing", or "Likely a fault" when the code reads other fields.

**For the owner**

- The two new kinds of line above go to the operator only. No sentence for clients changed.
