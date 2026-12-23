# The app and its server are compared, also across repositories (#1776)

Status: accepted by Engineering on 2026-12-23; the answers are below and worked into the text. Slices 1 to 4 are built and wait for review; 5 to 8 follow after it. The issue's six steps stay as they are. The address rules of `2026-12-22_client-server-contract.md` (3.1 to 3.3) and the Product Owner's answers there (7.3) apply. Token figures are calculated, not measured.

## Engineering's answers

1. **A base address from a setting** (`VITE_API_URL` in the web app of PR 1759) is compared when at least 3 other calls on the same base fit one server and they outnumber those that don't. Two servers that fit equally well: not compared. A missing address found this way is at most medium. The report says that the server was worked out from the calls.
2. **The second place is shown and not counted**: `compared_with` (point 4). The fix names both places and doesn't claim which side is wrong when the code doesn't show it.
3. **PR 1725** is waited for and nothing of it is copied. Engineering merges it into `integrate/v1-rules`, and PR 1799 (parked languages) the same way.
4. **The key of PR 1759** gets the new rule ids and low for the due date. Where a case moves to another rule, that rule's own text decides, and the commit quotes the sentence. The proof tool reads the "not compared" list; clients get no extra row. **After slice 1 the key is closed:** a case that isn't found is a fault to report, never a reason to change the key.
5. **Nothing vanishes.** When more than half of at least 4 calls find no address, those calls count as "not compared", with that reason. So do calls with too few others to work out the server.
6. **"Covered by problem n" never removes a problem.** If the reviewer's answer is unusable, both rows stay.

## 1. The two lists

One entry for each address or call, saved in `report.json` under `app_server`, by repository:

`{"kind":"call","method":"PATCH","address":"/api/tickets/{}","base":{"setting":"VITE_API_URL"},"path":"src/api/tickets.ts","line":49,"end_line":52,"sends":{"names":["status"],"all":false},"reads":{"names":["ticket"],"all":true}}`

- `kind` is `route`, `call` or `mount` (a router put under a prefix in another file; code joins them). A route has `needs` and `gives` in place of `sends` and `reads`.
- A route also says what it stands `on`: `server` when its address is whole, `router` when another line puts it under a prefix. Only that tells an address that is whole from one whose `mount` is missing.
- `base` is `"same_origin"`, `{"setting":"<name>"}`, `{"host":"https://..."}` or not shown.
- An address has one spelling, whatever the framework writes: `{}` for a part only known while the app runs, `{?}` for a segment that may be left out, `{*}` for everything below. A pattern with no such word makes the entry unusable.
- **Not shown** is written out, with a reason, for a method, base, address or field list. `all: false` means there may be more names. A missing key makes the entry unusable and never means "none".
- Each repository's block holds `format: 1`, the commit, the entries, the number thrown out by reason and the parts that gave no list. A report without `app_server` loads as today. A newer format than the build knows is not compared, and the report says so.

## 2. Where the agents write them

In `_camerata/out/app-server-<n>.json`, on the road of `leads.json` and `card.md`: read in `reply.rs`, one repair turn, stored with the part. They come after the agent's own problems and before the checklist: it still has the files in view, and its own review isn't disturbed. Code checks each entry against the file and line and redacts it. A list that stays unusable doesn't fail the part; the repository then has a gap.

**Tokens:** about 90 output tokens an entry. The test pair has about 51 entries in 51 files, so about 90 a file on average: 0 for more than half, about 1,000 for a file with a dozen calls. That is about 3 percent more output for the pair, plus about 500 tokens of brief a part.

## 3. Where the comparison runs

After the finder has finished every repository and before rule fit and the group review, in the app and in `camerata inspect`. It is one more finder step that can read both sides.

| Case | What happens |
|---|---|
| A repository failed | It doesn't start, like the group review (`cross_repo_stage_refusal`). The run is incomplete already |
| Resumed | Finished parts are replayed, so their lists come back free. The step's answers are stored by a digest of its input. The run keeps the flag it started with |
| An earlier inspection | Its entries are checked again against the code at hand. No lists: "not compared", with the reason |
| A gap in a server's list | No missing address is reported on that server |

### What the pairing decides (slice 4)

- **A local address in the code** (`http://localhost:4000`, a name without a dot) is worked out from the other calls like a setting. It is never taken as the only server there is.
- **What counts as fitting for that proof:** a word of the call's own address must be a word of the server's address. A parameter takes any word, so it proves nothing. Without this, `/orders` and `/customers` behind the prefix `/api/orders` would both read as an order.
- **The base may hold a prefix** (`https://host/api`): no more than two words, and only one that at least 3 addresses of the server share.
- **A part not shown** (`{}`) may stand for nothing or for several segments at the start and the end of an address, as 3.1 says. Between two slashes it stands for at least one. This is narrower than 3.1: with nothing there, `/tickets/{}/close` would read as `/tickets/close` and fit `/tickets/{}`, so an address that is gone would never be seen.
- **When only a part not shown decides which address it is**, the call is not compared.
- **The stop** (more than half of at least 4 calls find no address) holds for every base, the app's own server too. All calls of that base are then not compared, the ones that fit as well.
- **An address another inspected server has** is not reported as missing: the call is not compared.
- **A gap in the server's list** gives no missing address and no wrong method on that server. A router whose prefix the list doesn't show is a gap.
- **Until slice 6 nothing is reported.** Every difference is saved and keeps the rule from reading as clean.

## 4. One finding, two places

The row stands at the call, in the app's repository. The server's place goes into a new field, `compared_with`.

`also_locations` looks made for it and is wrong: `normalize_loaded` turns each entry into a second row when a report is loaded, and Patterns across services counts a place in another repository as that service's own problem. A second row is wrong too: a Fix is split by repository (#612), which gives two fixes.

With `compared_with`, decisions, triage and the Fix work as they do now, and `place_list` holds one place, the call. Every output shows "Compared with". Three calls to one missing address are three places with one fix, as today.

## 5. Not reported twice

Before a difference becomes a row, code looks for a row under `ARCH-APP-SERVER-AGREE-1` (also in `also_matches`) on the lines of the call or the route. At the call, that row stays and gets `compared_with`. At the route, where several calls may meet, the reviewer answers "covered by problem n" or "new", as for leads. An answer that can't be used leaves both rows standing. The agents keep looking for the rule, so nothing is lost when a list is poor.

## 6. How it plugs in

`compare(sides, reviewer)` takes lists, commits, gaps and a way to search the code. It knows no run and no report, and returns rows and counts. A post-fix inspection passes new lists. An inspection of changed code replaces the entries of the changed files (the agent finder can't inspect only those today, so that caller comes later). Messages and jobs add the kinds `send` and `handle` with a name for the address, under `ARCH-MESSAGE-BOTH-ENDS-1`.

The flag is `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER`. With it off, tests hold every prompt and a saved report byte for byte. With it on, the rule never reads as clean while calls are left over, and found = compared + not compared by reason.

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

**Most likely to go wrong:** an agent misses a route and we report a missing address. Guards: no such report on a server with a gap, the code is searched again, and when more than half of at least 4 calls find no address, none is reported and all of them count as "not compared". Next: a prefix set in another part of the code (hence `mount`), and field lists that look complete and aren't.

## Do the 14 faults of PR 1759 fit the new rule text?

**Six test this comparison, and they fit.** The other eight belong to other rules. Two of those also span both repositories (the role check and the discount), but comparing addresses doesn't find them. So #1776 is proven by 6 of the 14.

The key was corrected before slice 1 landed and is closed since:

- The six named `ARCH-CLIENT-SERVER-CONTRACT-1`, which doesn't exist: now `ARCH-APP-SERVER-AGREE-1`.
- `invoice-due-date-never-sent` is low: a detail on the screen.
- `invoice-read-from-any-account` moved to `ARCH-FETCH-THEN-AUTHORIZE-1`.
- `discount-capped-only-in-the-editor` moved to `ARCH-SERVER-COMPUTED-AMOUNT-1`: the discount comes from the request and goes into the stored total. That left `ARCH-SERVER-ENFORCED-RULES-1` with a trap and no planted case in this key, so the rule would have passed without proving anything. It left the key with its trap; the shop's key still plants it.
- The report page (`not followed`) needs no row for the client: the proof tool reads the "not compared" list.
