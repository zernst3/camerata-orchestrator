Cloud review (App against database, usable 0: measured)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
VERDICT: none, this is the starting point

# App against database: the start

Measured on five real open source apps with Supabase migrations in the repository, and on six more for coverage and
time (one with Prisma, two with Drizzle, three large). No page of this repository names them. Each case changes one thing
in a copy of one app. The expected answers were written down before the first run (SHA-256 of the list:
`036dde4412b631eb4d48ed6304600c21c0f1ca79c9b689be896dc9e49f303d4a`). My counting program was
corrected twice after that run, only in how it finds "can't tell" lines; no expected answer changed.

| | |
|---|---|
| Faults planted | 24 |
| Reported for certain | **7** |
| Can't tell | 16 |
| Passed over without a word | **1** |
| Correct look-alikes | 22 |
| False reports on them | **0** |
| False reports on the unchanged apps | **0** |
| Names or queries "can't tell" on the unchanged apps | 139 in 5 apps (**27.8** each: 5, 8, 26, 39, 61) |
| Places not read on the unchanged apps | 40 in 5 apps (25, 1, 5, 0, 9) |

## The five points

1. No false report: holds, on 279 queries that were compared in full.
2. 8 of 10 for certain: 7 of 24 (2.9 of 10), one passed over.
3. Fewer than two "can't tell" per app: 27.8.
4. Coverage: **does not hold**, see cause 6.
5. Time: 1.0 to 1.1 s on an app of 143,000 lines; 1.7 and 2.3 s on two of 141,000 and 127,000 lines.

## Causes, most frequent first

1. **Several used tables that no file makes silence the whole database.** Five faults and 41 of the 139. Known already.
   All five stand on tables and functions that the migrations make in full.
2. **The address of the client may be another project.** Four faults and about 45 of the 139. The app has one client
   and one address, taken from a setting and changed a little on the way (a default, a trim). With a single database in
   the repository and a single address in the app nothing points to a second project.
3. **A row made by a function in the same or another file.** Two faults. The function gives back one object with plain
   names.
4. **Conditions that a function in another file adds to a query, and a table that is one of two in a variable.** Two
   faults. The names are plain texts; only which of them are used depends on the run.
5. **Queries in `.svelte` files are not read.** Two faults and most of the 25 places of one app. The run says so.
6. **An app that asks its database only through Prisma, Drizzle or another package gets no word about it.** The line
   "queries through ... are not read" is made only when something in the repository points to Supabase. One app with
   Prisma and one with Drizzle gave 0 queries, 0 not compared and 0 places not read, so the lines for the operator read
   as if the run was clean. That the schema file is not read stands only in the saved data, not in those lines.
7. **An older setup file outside the migrations counts as part of the schema.** One fault, passed over: a migration
   takes a name away, the setup file still makes it, and nothing says that the two disagree.
8. **A name that the migrations take away and the generated types still have** is only a note ("only in the types").
   One fault. The migration is newer than the types and names the change itself.

## For the owner

Nothing.

## Where this is

This session may push only to `claude/laughing-gates-9m24gu`. Its reviews are there, not on `claude/usable-review-a`.

## An early look at the unfinished version, before the first marker

Not a review and no verdict: a measurement at `a6c8fe4cac53e4b1fc463cb568a7f89fbcdf3365`, so that its author need not wait
for a round to hear this.

| First set of apps | Start | Early look |
|---|---|---|
| Planted, reported for certain | 7 of 24 | 15 of 24 |
| Planted, can't tell | 16 | 9 |
| Planted, passed over | 1 | 0 |
| Correct look-alikes reported | 0 of 22 | 0 of 22 |
| Names reported on the unchanged apps | 0 | **32 reports of 9 names, all in one app** |
| Can't tell on the unchanged apps | 27.8 per app | 20.8 per app (5, 8, 26, 39, 26) |

**The 32 reports would be false (point 1).** In that app the database was evidently changed by hand: two tables it uses
are made by no file, and it reads and writes the 9 names in many places. The clearest sign stands in the SQL files
themselves: an index and the body of a function name some of these columns, and no file makes them. So the files
are known to be behind the database, and "no file makes this name" proves nothing about a table they are behind on.

What still tells a real fault from this, in general words: a name that the files show was renamed or taken away, a
needed value that is left out, and a name that only one place uses while the others use a near one. What should not be lost:
the operator should still hear, once per table and not per place, that the files are behind the database.

**The 104 "can't tell" left**, by cause: the address of the client may be another project (45), the code does not
show all names of a row or a list (24), the name is put together while the app runs (13), a condition in a function of
another file adds to the query (12), several used tables that no file makes (9), other (1).

### The same look at `2e46103c78a8a139d5d0d88f9b39b6faeb9524a6`

15 of 24 for certain, 9 "can't tell", none passed over; no look-alike reported. "Can't tell" on the unchanged apps:
18.0 per app (1, 8, 26, 39, 16). The 32 reports in one app are still there, as described above. Of the 90 left,
the address of the client is the largest cause; it also holds back four of the nine planted faults.
