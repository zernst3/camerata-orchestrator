Cloud review (App against database)
Head: e3864fafc71b0c0e299cd19dbf317d77e885a180
VERDICT: CHANGES

The check is close. It passes over nothing any more, it reports 86 of 100 planted faults for certain, and 79 of 100 on four apps
that nobody had looked at. Two causes stand between it and APPROVE: a false report that is new in the last step, and folders of
numbered files that count as "may not have run". The third point of the page depends on a decision of the owner.

I wrote this review before the marker came, on the commit `a27e8830f`, whose design page says "ready for review 2". The marker changes one line of
that page and no code, so the review stands for it unchanged. The code measured is the one of `fc6179315`, the last commit with code.

The marker says that everything named as must be fixed in the eleven looks is repaired. Of the eleventh look, cause 4 (the folder of numbered files, must-fix 2 below) is
not. It was pushed after the first three, so it may have been missed.

## Measurement

All apps are mine and were not named to the author. The expected answers were written before the first run on each app and not changed.

| | Older apps, four sets | Four newest apps | Together |
|---|---|---|---|
| Planted faults | 106 | 33 | 139 |
| Reported for certain | 93 | 26 | **119 (8.6 of 10)** |
| Can't tell, with a reason | 13 | 7 | 20 |
| Passed over without a word | 0 | 0 | **0** |
| Correct look-alikes | 63 | 16 | 79 |
| False reports on them | 0 | 0 | **0** |
| False reports on the unchanged apps | 0 known | 0 | **0 known** |
| Can't tell on the unchanged apps | see below | 1 | |

"Can't tell" on the unchanged apps, as the check counts them:

| Apps | Points | Per app |
|---|---|---|
| The first 16 | 23 | 1.4 |
| Eight newer ones | 24 | 3.0 |
| One large app, 3,620 queries | 100 | 100 (2.8 per 100 queries) |
| The four newest | 1 | 0.25 |

**The honest number for an unseen app** is the first run: on the four newest apps it was 14 of 33 for certain, with 34 open
points on the unchanged apps. Two causes made nearly all of it, and after one repair it was 26 of 33 and 1. The author's page says the same
about its own sets, in clear words. So an app with a new habit can still be mostly "can't tell". It says so, and it says nothing false.

The author's own tests for this check pass: 472 of 472.

## The five points

1. **No false report: holds on every app, not on made-up correct code** (must-fix 1).
2. **8 of 10 for certain, none passed over: holds** on my apps together (8.6). On the four newest alone it is 7.9, a hair under. On the author's set 5 it is 6.6, mostly
   from one app whose files make half of its tables.
3. **Fewer than two "can't tell" per app: holds on 20 of my 29 apps taken in their groups** (1.4 and 0.25), and not on the eight in between (3.0) nor on
   the large one. See "For the owner".
4. **What is not read is said: holds.**
5. **Time: holds.** The largest app takes 20 seconds in an unoptimised build, as before.

## Must be fixed

1. **A helper for the settings is believed without a look at it.** `env("SUPABASE_URL")` gives that setting only when the helper uses its
   parameter, alone and unchanged, as the key of the environment, and reads no other setting on the way. These four are now a certain
   report against the wrong project, and were "can't tell" one step before: a list of the app's own under that key, another setting that comes first
   (`process.env.PARTNER_SUPABASE_URL ?? process.env[name]`), one name that is switched to another, and a fixed address. Two were wrong before:
   `process.env["PARTNER_" + name]` and `process.env[tenant + "_" + name]`. In all six the right answer is "can't tell".
2. **A folder of numbered files that is not called `migrations`.** `sql/001-init.sql`, `sql/010-...`, `sql/042-...`, run by the app's own code in their
   order. Every later file is one that "may not have run", so a column it drops, renames or makes needed is never certain. That is 3 of the 7 open faults and
   the only open point of the four newest apps. With the folder renamed and nothing else changed, all of it is right. A folder in which every file begins
   with its own number or date is a series, if code or a script of the app reads that folder.

## Later

- An upsert on columns without a unique rule stays open though the files show every rule of the table: 6 of the 20 open faults. It is
  the largest single gain that is left.
- `db.rows(...)` on the app's own handed over client is "may go to another database", `db.query(...)` on the same one is compared.
- `create table a as select id, name from b`: one point for each column asked, for one cause.
- `flag ? env("A_URL") : env("B_URL")`: the reason still names the parameter, "the address `name`".

## For the owner

- **How "fewer than two" is counted.** Option A, per app: it holds on small and middle apps, and not on apps whose files don't make their
  tables, nor on very large ones. Option B, per 100 queries: 1.5 on my first 16 apps and 2.8 on the large one, and small apps with few queries come out
  worse. With both, every point is still shown. The author proposes B. I would keep A and leave out apps whose files make less than, say, nine of ten of the
  tables they use, with one sentence that says so: that is the real reason there, and it is something the client can act on.
- **One cause is one point.** All names stand in it, with the number of places and the first one. I find this right for a reader, and nothing is hidden by it. It
  does make the count smaller without more being read, so the older numbers can't be compared with the new ones.
- How many tables that no file makes silence the missing names (number 7 on the design page) decides about more certain faults than any repair that is left.

## What was not done

The difference to review 1 is large (123 files). I went through it step by step in the twelve short looks at the end of
`usable-app-database-1.md`, and didn't read it once more as a whole.
