# The app and its server are compared, also across repositories (#1776)

Status: accepted by Engineering on 2026-12-23; the answers are below and worked into the text. Slices 1 to 7 are built, with the fixes after two independent reviews of 1 to 4. The review of 1 to 7 as a whole is worked in. Slice 8 is not begun. The issue's six steps stay as they are. The address rules of `2026-12-22_client-server-contract.md` (3.1 to 3.3) and the Product Owner's answers there (7.3) apply. Token figures are calculated, not measured.

## Engineering's answers

1. **A base address from a setting** (`VITE_API_URL` in the web app of PR 1759) is compared when at least 3 other calls on the same base fit one server and they outnumber those that don't. Two servers that fit equally well: not compared. A missing address found this way is at most medium. The report said that the server was worked out from the calls until 2026-12-27; now only the saved comparison does, for the operator (section 8).
2. **The second place is shown and not counted**: `compared_with` (point 4). The fix names both places and doesn't claim which side is wrong when the code doesn't show it.
3. **PR 1725** is waited for and nothing of it is copied. Engineering merges it into `integrate/v1-rules`, and PR 1799 (parked languages) the same way.
4. **The key of PR 1759** gets the new rule ids and low for the due date. Where a case moves to another rule, that rule's own text decides, and the commit quotes the sentence. The proof tool reads the "not compared" list; clients get no extra row. **After slice 1 the key is closed:** a case that isn't found is a fault to report, never a reason to change the key.
5. **Nothing vanishes.** When more than half of at least 4 calls find no address, those calls count as "not compared", with that reason. So do calls with too few others to work out the server.
6. **"Covered by problem n" never removes a problem.** If the reviewer's answer is unusable, both rows stay.

## 1. The two lists

One entry for each address or call, saved in `report.json` under `app_server`, by repository:

`{"kind":"call","method":"PATCH","address":"/api/tickets/{}","base":{"setting":"VITE_API_URL"},"path":"src/api/tickets.ts","line":49,"end_line":52,"sends":{"names":["status"],"all":false},"reads":{"names":["ticket"],"all":true}}`

- `kind` is `route`, `call`, `mount` (a router put under a prefix in another file; code joins them) or `rewrite` (a rewrite or proxy rule: `address`, and `to` behind `base`). A route has `needs` and `gives` in place of `sends` and `reads`. A part of the address is no name in `needs`; code drops one that is written there, and when the lines may read a body as well, the list counts as not whole.
- A route and a mount also say what they stand `on`: `server` when the address is whole, `router` when another line puts it under a prefix. Only that tells an address that is whole from one whose `mount` is missing.
- `base` is `"same_origin"`, `{"setting":"<name>"}`, `{"host":"https://..."}` or not shown.
- An address has one spelling, whatever the framework writes: `{}` for a part only known while the app runs, `{?}` for a segment that may be left out, `{*}` for everything below. Optional parts and parts of any depth are read in the spellings of the common frameworks. Every other pattern makes the entry unusable and is never read as plain text.
- **The lines must show the entry.** A call's lines hold a word of its address or a name that leads to it; a route without a word shows its method, a wildcard or the name of a route file. A line that only imports something shows nothing.
- **The names must stand in the code.** Each name of a field, and a shown method, is looked up in the entry's own file and in the files that file leads to (the ones that define a type, a schema or a function it names, three steps far), in the spelling of the code: a server that sends `dueDate` to an app that reads `due_date` is a fault, so a name found only in another spelling is not shown. A name on the server's side is never held against a file of the app (a page, a hook, a file that calls addresses, a package that shows pages): there the app would prove what the server sends. A name that is not there makes that one list "not shown" with the reason; the entry stays. The rest of the repository is not asked: where the app and its server share one, a name only the app reads would prove itself.
- **Not shown** is written out, with a reason, for a method, base, address or field list. `all: false` means there may be more names. A missing key makes the entry unusable and never means "none".
- Each repository's block holds `format: 1`, the commit, the entries, the number thrown out by reason and the parts that gave no list. A report without `app_server` loads as today. A newer format than the build knows is not compared, and the report says so.

## 2. Where the agents write them

In `_camerata/out/app-server-<n>.json`, on the road of `leads.json` and `card.md`: read in `reply.rs`, one repair turn, stored with the part. They come after the agent's own problems and before the checklist: it still has the files in view, and its own review isn't disturbed. Code checks each entry against the file and line and redacts it. A list that stays unusable doesn't fail the part; the repository then has a gap.

**Tokens:** about 90 output tokens an entry. The test pair has about 51 entries in 51 files, so about 90 a file on average: 0 for more than half, about 1,000 for a file with a dozen calls. That is about 3 percent more output for the pair, plus about 500 tokens of brief a part. The estimate before a run holds the longer answers and the second look when the code shows both ends (`AgentFinderEstimate::with_comparison`), calculated and set on the high side: 4,000 output tokens for each 1,000 lines, and one call of the second look for each 10,000 lines, at least one a repository.

## 3. Where the comparison runs

After the finder has finished every repository and before rule fit and the group review, in the app and in `camerata inspect`. It is one more finder step that can read both sides.

| Case | What happens |
|---|---|
| A repository failed | It doesn't start, like the group review (`cross_repo_stage_refusal`). The run is incomplete already |
| Resumed | Finished parts are replayed, so their lists come back free. The step's answers are stored by a digest of its input. The run keeps the flag it started with |
| An earlier inspection | Its entries are checked again against the code at hand. No lists: "not compared", with the reason |
| A gap in any repository's list | No missing address and no wrong method is reported |

### What the pairing decides (slice 4)

Two principles decide every doubtful case: a client is told "missing" only on positive evidence, and the rule never reads as clean while something was lost or not compared.

- **A local address in the code** (`http://localhost:4000`, a name without a dot) is worked out from the other calls like a setting. It is never taken as the only server there is.
- **What counts as fitting for that proof:** a word of the call's own address must be a word of the server's address. A parameter takes any word, so it proves nothing. Without this, `/orders` and `/customers` behind the prefix `/api/orders` would both read as an order.
  Words every server may have (`api`, `rest`, `v1`) prove nothing either.
- **The base may hold a prefix** (`https://host/api`): no more than two words, and only one that at least 3 addresses of the server share. An address counts for a server behind any of its prefixes, because one helper may add `/api` while another call is written with it. One that fits only behind another prefix is not reported.
- **A full address in the code** (`https://api.example.com`) is worked out from the other calls in the same way. When the calls don't fit any server it is outside the app; when some fit and too few to be sure, they are not compared.
- **A rewrite or proxy rule** sends the app's calls to its own address on, and they are compared with the server they reach. When the app's own server may answer the address too, the lists don't say which comes first (Next.js asks some rules before its own addresses with a parameter and some before all of them, Vite's proxy always wins). Such a call is compared only when both ways lead to the same address of the same server. A rule that doesn't show where it leads leaves the call not compared, and an address that a server hands on is never missing there.
- **An address is missing only** when the server has another one with the same first word, it doesn't name a file and no other place in the lists may answer it (conditions 4 and 5 of the contract note, section 3). A word every server may have (`api`, `v1`) is no such word: behind it the first word that says something counts, because a proxy outside the code may send `/api/orders` somewhere else. When only `api` is shared, the address is reported only if at least 3 other addresses of the app show the same server, and then with the doubt of a server that was worked out. Otherwise it is not compared.
- **A part not shown** (`{}`) may stand for nothing or for several segments at the start and the end of an address, as 3.1 says. Between two slashes it stands for at least one, unless the list says that the part may be left out (`{?}`). This is narrower than 3.1, and some servers do merge two slashes: with nothing there, `/tickets/{}/close` would read as `/tickets/close` and fit `/tickets/{}`, so an address that is gone would never be seen.
- **When only a part not shown decides which address it is**, the call is not compared. That holds for a method too: when only a longer address takes it, it is neither right nor wrong.
- **The stop** (more than half of at least 4 calls find no address) holds for every base, the app's own server too. All calls of that base are then not compared, the ones that fit as well.
- **An address or a method another inspected server has** is not reported as missing or wrong: the call is not compared.
- **A gap in any inspected repository's list** gives no missing address and no wrong method. On a server with a gap, names are not compared either when a word of the call meets a parameter: an address of its own may be missing from the list.
- **What is a gap:** a part without a whole list, an entry that didn't fit, a router whose prefix isn't shown or that has no address, two entries that contradict each other about one file, a repository without lists, and every code file no agent was shown (too large, over the file limit, not readable, generated, excluded by agreement, unchanged since the last inspection, a language not read, a link, a submodule that wasn't fetched).
- **Files left out for their name** (`src/build/routes.js`, `api.gen.go`) are opened by code only to see whether an address may stand in them; those that may are a gap. Copied packages and the output of build tools are none. A client that a tool wrote is a gap for its calls alone. A data file (`.json`, `.yaml`) is a gap only when its name says that it describes addresses.
- **A method the server's code doesn't show** takes every method, and the call's entry says that the method was not compared.
- **Names that were not compared** are saved with their call and keep the rule from reading as clean in that repository.
- **Nothing is reported from the lists alone.** Every difference goes through the second look (below).

### The second look (slice 6)

Before a difference is a problem, a reviewer reads the code at both places again. It gets a question and the lines of both places, and it isn't told what the lists say or that something seems wrong. For each question it writes down the method, the address and the names it reads there itself, and answers `agree`, `differ` or `cannot_tell`.

- **Code holds the answer against the run's trace.** The trace must show that the reviewer read the lines of both places. For "no server has this address" it must also show, for every inspected server, one search over all its files that can hold an address, for a word that tells this address apart, with a result that wasn't cut off. What is missing is asked for once more. Then the difference is "not compared", with that reason.
- **What the reviewer read is compared, not what it concluded.** Its readings take the place of the entry for this one comparison, are held against the code like any entry, and the same pairing runs again. Only when that shows the same difference and the reviewer says `differ` is it confirmed. When its answer and its reading contradict each other, nothing is settled.
- **A full host in the code** may be somebody else's server with paths like ours. The question then asks whose it is, and without "the inspected server" the difference is not confirmed.
- **Code asks, the reviewer decides.** A false difference is no fault of the pairing as long as this step has what it needs to reject it. What code must never do is stay silent.
- **An address the list doesn't hold** counts only when the lines show how it ends. One word of an address stands on many lines, so a reviewer could otherwise read a missing address into any of them.
- **A wrong entry is counted** (`second_look.corrected`: the repository, the place and the keys that were wrong). The list itself stays as it was.
- **At most medium** for every difference when the server was worked out from the other calls, whatever the reviewer says.
- **Names that differ only in their spelling** (`dueDate` and `due_date`) are never certain, because a setting, an alias, a serializer or a helper around the requests may change them and code can't prove that none does (`review/spelling.rs`). The question lists the lines that could do it, as help. The difference becomes a row that is held for a person's decision: what was read, which places could convert the names, and the one check that settles it (one real answer in the browser's network view). It stays unconfirmed only when the framework of the server converts the names by itself. A line that the reviewer names as the converter stands in the row, because code can't check it. All such differences of one app, one server and one kind (sent or read) are one row that lists every call: one converter would explain them all (fifth look). A decision about it is kept for exactly these calls. With another call the row is open again, shows the earlier decision and names the new calls (last review).
- **A difference that nobody confirmed** keeps its kind, its reason and its place on the server, and reads "differs, not confirmed" with why. It is never counted among the calls that could not be compared.
- **A step that fails** (an error, a stop, the spending limit) leaves its differences "differs, not confirmed" and the inspection incomplete, like any failed part. A resume reads the stored answers and pays nothing. A refusal or a failure that comes back on a resume is given up: the differences stay not confirmed, the rule stays open with the reason, and nothing holds the export (2026-12-27). When only the turn that asks again fails, the answers that were settled before it count, the rest stays open, and the run is incomplete all the same.
- One call of the reviewer takes 20 questions.

## 4. One finding, two places

The row stands at the call, in the app's repository. The server's place goes into a new field, `compared_with`. One exception, found with the pair: a name the server doesn't send is often read in another file than the call (a hook, a page). When the reviewer names that line and the name stands on it, the row stands there, because that is where the reader has to look, and the text names the call.

`also_locations` looks made for it and is wrong: `normalize_loaded` turns each entry into a second row when a report is loaded, and Patterns across services counts a place in another repository as that service's own problem. A second row is wrong too: a Fix is split by repository (#612), which gives two fixes.

With `compared_with`, decisions, triage and the Fix work as they do now, and `place_list` holds one place, the call. Every output shows "Compared with". Three calls to one missing address are three places with one fix, as today.

## 5. Not reported twice

**A difference always keeps its own row** (decided after the fourth review). The reviewer is shown the rows of the inspection that may be about the same thing and may name one (`covered_by`). That only links the two: each says "see also" with the place of the other, and so does a row that stands at the same place. The person at triage sees them together and merges them. Twice is better than lost, and no list of conditions decides that two texts mean the same. Two calls on one line share a row, and the second is saved in `second_look.already_reported`. The agents keep looking for the rule, so nothing is lost when a list is poor.

## 6. How it plugs in

`compare(sides, reviewer)` takes lists, commits, gaps and a way to search the code. It knows no run and no report, and returns rows and counts. A post-fix inspection passes new lists. An inspection of changed code replaces the entries of the changed files (the agent finder can't inspect only those today, so that caller comes later). Messages and jobs add the kinds `send` and `handle` with a name for the address, under `ARCH-MESSAGE-BOTH-ENDS-1`.

The flag is `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER`. It is on by default since 2026-12-27; `false` switches it off. With it off, tests hold every prompt byte for byte. A whole saved inspection holds nothing of the comparison, loads and saves to the same bytes, and differs from one with the flag on only by the comparison's own block. `camerata repeatability` never asks for the lists: it compares rows. With it on, the rule never reads as clean while calls are left over, and found = compared + not compared by reason.

## 7. Slices

| # | What | Its tests |
|---|---|---|
| 1 | PR 1759 brought in, key corrected | The fixture tests and the playback |
| 2 | Flag, format, reading and checking of entries | Wrong lines thrown out and counted, old reports load |
| 3 | The agents write the lists | Prompts unchanged with the flag off, repair, resume |
| 4 | Pairing in code | The pair's lists, a server with a gap, two servers |
| 5 | `compared_with` in every output (needs PR 1725) | One row, one place, one fix, through save and load |
| 6 | The reviewer's step | Stored answers: a route the agent missed gives no finding, nothing twice |
| 7 | End to end on the pair. The map in `client_server` checks the lists, for the operator only | The 6 cases found, the twin silent |
| 8 | Messages and jobs | A planted case and a twin |

### What slice 7 saves for the operator

With the lists, in `report.json` and never in a client's package:

- `comparison.second_look`: how many differences were asked, confirmed, found to agree and left open, and every entry that was wrong.
- `comparison.second_look.agree` and `already_reported`: each difference that got no row, with its place and the reason. The operator's lines name them one by one, because text in the code can talk a reviewer into "agrees".
- `comparison.map_check`: the lists held against the map of `client_server`, for the calls and for the addresses: how many say the same, where the two read something else, what only the map or only the list has, and how many entries stand in files the map doesn't read. The map changes nothing in the comparison.

The first real run shows with these numbers whether pairs that agree need a second reading too.

**Most likely to go wrong:** an agent misses a route and we report a missing address. Guards: no such report on a server with a gap, the code is searched again, and when more than half of at least 4 calls find no address, none is reported and all of them count as "not compared". Next: a prefix set in another part of the code (hence `mount`), and field lists that look complete and aren't.

## Do the 14 faults of PR 1759 fit the new rule text?

**Six test this comparison, and they fit.** The other eight belong to other rules. Two of those also span both repositories (the role check and the discount), but comparing addresses doesn't find them. So #1776 is proven by 6 of the 14.

The key was corrected before slice 1 landed and is closed since:

- The six named `ARCH-CLIENT-SERVER-CONTRACT-1`, which doesn't exist: now `ARCH-APP-SERVER-AGREE-1`.
- `invoice-due-date-never-sent` is low: a detail on the screen.
- `invoice-read-from-any-account` moved to `ARCH-FETCH-THEN-AUTHORIZE-1`.
- `discount-capped-only-in-the-editor` moved to `ARCH-SERVER-COMPUTED-AMOUNT-1`: the discount comes from the request and goes into the stored total. That left `ARCH-SERVER-ENFORCED-RULES-1` with a trap and no planted case in this key, so the rule would have passed without proving anything. It left the key with its trap; the shop's key still plants it. The trap does not come back: the length of a title is the shape of input, which that rule gives to `ARCH-BOUNDARY-VALIDATION-1`, and neither rule has a planted case in this key.
- The report page (`not followed`) needs no row for the client: the proof tool reads the "not compared" list.

## 8. On for every inspection (2026-12-27)

The comparison is part of every inspection with the agent finder. What changed with that:

- **No cost without two ends.** Before the first part is reviewed, code looks for a call of an app and for a server in everything that is inspected (`app_server/signs.rs`). Without both, no agent is asked for a list and the estimate holds nothing for it. The rule then reads as not reviewed, with the reason "there was nothing to compare: no call to a server of this inspection was seen", in the report and in the client's package. The page routing of an app is no sign of a server.
- **"No server" needs proof.** Code in a language of servers counts as one unless nothing in it can answer, and so does a file that is left out and may hold one. One sign too many costs a list for each part; one too few loses the whole comparison, and nobody would see it.
- **A server that is not inspected leaves no call open.** Its calls are counted, and the rule says that there was nothing to compare. The calls stay open when a list has a gap, when code reads an address that the lists don't hold, or when a file shows a server.
- **A name at another level is not missing.** When the server sends `{ data: { items } }` and the app reads `items`, the row says where the name stands and that one of the two sides has to change its level. That is said only when the whole answer moved: the part around the names is a known wrapper (`data`, `result`, `payload`, `body`), or it holds everything the server sends and at least two names, all that the app reads, and no name stands at its own level. In every other case the row says that the name is not there at that level, gives the like-named field as a hint and asks for a look at one real answer first. The fix never names that field: the customer's `id` is not the order's.
- **An app that reads one level too deep** (`customer.id` where the server sends `id`) is certain only with a known wrapper, also when two names moved. The two names can't tell a wrapper from a customer.
- **The fix of a wrong method names one method**, the one that does the work of the call: `PATCH` for a `PUT`. When none does (`DELETE` where the server only reads), the fix says so.
- **How the server was worked out** is no longer in the client's text. It stays in the saved comparison, and such a difference is still medium at most.

**Ideas, not built:**

- A rescan reads only the changed files, so the lists have a gap for all others: no missing address and no wrong method is reported there, and the rule reads as open. The rows of the earlier inspection become questions (`app_server/earlier.rs`). The lists of the last full inspection could stand in for the unchanged files. Then a rescan could make the rows anew and carry none.
- A server that only calls other companies' servers shows both ends and pays for the lists. So does a library in a server's language beside an app: only what plainly can't answer is left out.
- One plain value weakens a missing name. When the server sends a single `ok` or `message`, a name that is simply missing reads "does not show whether it stands inside". A list of names that never hold others would settle it.
- Six planted faults lost their rule when the short list of the rule fit judge began to read the whole rule texts: `ARCH-BOUNDED-LIST-READS-1`, `ARCH-MISSING-VALUE-1`, `ARCH-SERVER-ENFORCED-RULES-1` (two), `FIREBASE-APP-CHECK-1` and `JAVASCRIPT-ASYNC-REJECTION-HANDLED-1`. Counting the length of a text brought some back (`crates/cli/tests/rule_fit_list.rs`); the others share no telling word with their rule.
- With the comparison switched off nobody looks for a server, so its rule keeps the ninth place on the short list.
