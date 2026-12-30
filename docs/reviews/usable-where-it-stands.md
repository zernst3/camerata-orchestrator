# Where the two checks stand, December 30, 12:00 UTC

Written by the independent reviewer at the end of the night. Neither check is approved. Both switches stay off.

| | App against database | AI tools and stored data |
|---|---|---|
| Last step measured | `e3864fafc` | `ba6021edd` |
| Last review | number 2, **CHANGES** | no marker came, short looks only |
| 1. No false report | Holds on all apps. One kind of made-up correct code is reported | Holds for certain reports on all apps. 3 untrue "likely a fault" on one app, and four forms of made-up correct code are reported |
| 2. 8 of 10 for certain, none passed over | **Holds:** 119 of 139 (8.6), 0 passed over | **Doesn't hold:** tools 37 of 74 (5.0), 0 passed over in the apps |
| 3. Fewer than two "can't tell" per app | Holds on 20 of 29 apps, by groups: 1.4 and 0.25. Eight have 3.0, one very large one 100 | **Doesn't hold** for tools: 6.7. Stored data: 0 |
| 4. What isn't read is said | Holds | Holds, with one gap: a tool whose fields come from a getter |
| 5. Time | Holds | Holds |

## What comes next, in this order

**App against database** (`usable-app-database-2.md`)

1. A helper for the settings counts only when it uses its parameter alone and unchanged as the key of the environment.
2. A folder of numbered files that the app's code runs is a series, whatever its name is.

Then I see nothing against APPROVE but point 3, and that one needs the owner's decision on how it is counted.

**AI tools** (`usable-ai-tools-0.md`, the last three looks)

1. What an inner function reads, when it sees the arguments from outside, counts for the branch that calls it. This removes the three untrue hints.
2. The false reports on made-up code: a tool's own form of the call that is changed before it runs (two forms), a schema that only watches, a renamed import
   of a validator.
3. A tool that hands out its own description, and fields that are set in the constructor or by a getter. This is 12 of the 13 open points on the newest apps.
4. The registry in another file, the helper that several tools share, the list that is worked through later. These three were 67 of the 103 open points
   on the older apps, and about half of the open planted faults are behind one such call in each app.

The next review of this check should be a full one: its difference to the start has not been read as a whole yet.

## For the owner

- How "fewer than two can't tell per app" is counted for the database check: per app, per 100 queries, or only for apps whose files make the tables
  they use. The reasons and numbers are in `usable-app-database-2.md`.
- An app with a habit that nobody has met before can still be mostly "can't tell" at first. On four apps that nobody had looked at, the first run
  of the database check gave 14 of 33 for certain, and 26 after one repair. It says so in the report, and says nothing false.
