# The architecture rule proof apps (#1663)

Made-up apps that hold the faults the architecture rules look for, each with a twin
(`<app>-right`) that has the same features and none of the faults. A new architecture rule lands
only when its planted cases are found in three real runs out of three and its twin stays silent.

- `apps/`: the apps and their twins. Each becomes a git repository of its own when built.
  `acme-arch-shop` is a shop (Next.js, Supabase), `acme-arch-club` a sports club (React, Express, a
  worker, PostgreSQL) that an inspection reads in two parts, and `acme-arch-jobs` a repair workshop
  (FastAPI, a night program, PostgreSQL).
- `keys/`: one key per app, outside every folder an inspection reads. Never copy key text into an
  app. A key whose app has its server in a repository of its own (`acme-arch-web` with
  `acme-arch-api`) names the server and its twin in a `[with]` table.
- `answers/`: the saved finder answers the playback test plays, one per planted case. They are test
  data for the reader of answers and no evidence that a model finds a case, see below.
- `lists/`: the calls and addresses of the pair `acme-arch-web` with `acme-arch-api`, and of their
  twins, as an agent would list them (#1776). Written by hand on December 23, 2026: test data for the
  comparison in code and no evidence that a model writes such a list.
- `second-look/`: what a reviewer that reads the code of the pair right would answer to the six
  questions of the comparison (#1776). Written by hand on December 23, 2026, for the same purpose.
- `unproven.txt`: the architecture rules of the library with no planted case yet. It may only
  shrink.
- `twin-notes.md`: what the walk of each twin with every architecture rule, and since December 27,
  2026 with every rule of the library, found outside the key's rules, with the reason it stays.
- `shapes-to-plant.txt`: the shapes each rule still lacks (six shapes of each fault) and the
  planted cases payments, sign in and the app against its server still lack (twelve each). It
  must match the keys exactly and may only shrink.

Every name here is made up. docs/TECHNICAL.md, section 6z2a, describes the key, the compare and
the tests.

## Which answers were written by hand

The answers for `acme-arch-club` and `acme-arch-jobs` were all written by hand on December 23, 2026,
together with their planted cases. They cover the 21 rules below and `ARCH-APP-DATABASE-AGREE-1`,
`ARCH-APP-SERVER-AGREE-1` and `ARCH-SERVER-AUTHZ-1`. No model was run for them either.

The answers of these 21 rules for `acme-arch-shop` were written by hand on December 22, 2026, together with their
planted cases. No model was run for them, and none of them has had a real run yet:
`ARCH-BOUNDED-WORK-1`, `ARCH-CANCEL-ABANDONED-WORK-1`, `ARCH-DESTRUCTIVE-MIGRATION-1`, `ARCH-FAILED-CALL-HANDLED-1`, `ARCH-GENERATED-CODE-1`, `ARCH-GRACEFUL-SHUTDOWN-1`, `ARCH-MAIN-PATH-COMPLETE-1`, `ARCH-MISSING-VALUE-1`, `ARCH-NO-BLOCKING-IN-ASYNC-1`, `ARCH-NO-SURPRISE-MUTATION-1`, `ARCH-NO-TEST-BRANCH-1`, `ARCH-OBSERVABILITY-LOG-LEVELS-1`, `ARCH-OUTBOUND-ADDRESS-CHECKED-1`, `ARCH-PATH-STAYS-IN-FOLDER-1`, `ARCH-PAYMENT-MATCHES-ORDER-1`, `ARCH-PRIVILEGED-FIELD-WRITE-1`, `ARCH-READ-NEEDED-COLUMNS-1`, `ARCH-REQUEST-DATA-ISOLATION-1`, `ARCH-REQUEST-LIMITS-1`, `ARCH-TYPES-SAY-WHAT-1`, `ARCH-WORKFLOW-ONE-PATH-1`.

The answers for `ARCH-DEPENDENCY-VERSIONS-FIXED-1` and `ARCH-MESSAGE-RECIPIENT-FIXED-1` in all four files were
written by hand on December 27, 2026, together with their planted cases. No model was run for them, and none of
them has had a real run yet.

No commit or file says that the older answers come from a model either, so count none of the
answers here as a run.

The playback shows only that an answer like this one is read, rated and placed as it should be.
`unproven.txt` counts planted cases in the same way: a rule that is off the list has a case and a
twin, not a real run.

## Starting a real run

Each inspection is a client engagement on the Anthropic API and is paid. The compare calls no
model.

```bash
camerata arch-proof build --into /path/to/built
```

It prints, for each app, three `camerata inspect` lines and one compare line. Make each run's
folder first, then run each inspect line once, in a new empty folder each time: each line sets
its own `CAMERATA_DATA_DIR` and `CAMERATA_STATE_DIR` inside that folder.

What a run writes: its data and state under its folder (`data/` and `state/`, with the saved
run and its `report.json` under `state/camerata/runs/<run id>/`). It writes `inspection.zip`
only when the release gate lets the package out. A planted case rated high has no reviewer
decision on the command line, so the gate usually holds the run for decisions and writes no
package; the saved run is what the compare reads either way. To compare the package too, bring
the run into the app (`camerata run import --run <run id>` with the same two folders), decide
the held rows, export and save the package as `inspection.zip` in the run's folder, beside
`state/`: the export writes no run id, so the compare takes the package's id and whether its run
finished from the saved run beside it. A package given without its saved run is told apart from
other runs by the minute it started and the commits it read, and is named as not proven.

A pair is inspected as two projects per run, the app with its server in `RUN/app` and the twins
in `RUN/twin`, so the build prints two inspect lines per run for it, and its compare line joins the
two state folders of a run with `+` (`RUN-1/app/state+RUN-1/twin/state`), read as one run. A
joined run counts once: two runs that share a state folder are refused as one run.

Then run the printed compare line, which reads the three state folders:

```bash
camerata arch-proof compare RUN-1/state RUN-2/state RUN-3/state --json NOTES.json
```

It prints each rule: passes the bar, below the bar (naming each case missed and each row wrongly
reported, and each place the check cannot follow where the run said nothing) or not enough
runs, and the severities against each rule's range. It judges the keys its runs inspected only. The bar is the table
of #1663: every open high and critical case in every run, sealed high and critical cases in 90 of
100 tries, medium and low cases in 80 of 100, and nothing wrongly reported. `--bar`,
`--sealed-share` and `--minor-share` change it. `--json` writes the
same result for the private notes. Exit 0 every rule of the inspected apps passes, 1 one does not,
2 the compare could not run.

A run counts for a case only when it inspected the app of the case. The runs of several apps can go
into one compare, and each app needs its own three runs. An app that no run inspected is named as
"not inspected in these runs". Its cases are not listed, and it never counts as passed, so exit 0
for the runs of one app says nothing of the others. With `--every-app` it does: then an app without
a run, and an app that a run inspected without its twin, give exit 1.

The share for medium and low cases (80 of 100) and the one for sealed cases hold for each app on its
own, so the cases of one app never cover for a case that nobody found in another. Every case is
listed with the number of runs that found it, also when its rule passes.

The compare counts only different, finished runs of the apps as this checkout builds them, with
the rule library it reads. It refuses a run given twice, a run that did not finish, a run of
another rule library version and a run of another version of an app, and says which. A rule that
a run did not assess in the app or its twin gets no pass from that run. A bare findings file
cannot prove which run it is: it is judged and named as not proven. Real-run figures go in private notes only, never in this repository.
