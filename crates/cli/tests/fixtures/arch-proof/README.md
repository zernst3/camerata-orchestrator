# The architecture rule proof apps (#1663)

Made-up apps that hold the faults the architecture rules look for, each with a twin
(`<app>-right`) that has the same features and none of the faults. A new architecture rule lands
only when its planted cases are found in three real runs out of three and its twin stays silent.

- `apps/`: the apps and their twins. Each becomes a git repository of its own when built.
- `keys/`: one key per app, outside every folder an inspection reads. Never copy key text into an
  app. A key whose app has its server in a repository of its own (`acme-arch-web` with
  `acme-arch-api`) names the server and its twin in a `[with]` table.
- `answers/`: the saved finder answers the playback test plays, one per planted case.
- `unproven.txt`: the architecture rules of the library with no planted case yet. It may only
  shrink.
- `twin-notes.md`: what the walk of each twin with every architecture rule found outside the
  key's rules, with the reason it stays.
- `shapes-to-plant.txt`: the shapes each rule still lacks (six shapes of each fault) and the
  planted cases payments, sign in and the app against its server still lack (twelve each). It
  must match the keys exactly and may only shrink.

Every name here is made up. docs/TECHNICAL.md, section 6z2a, describes the key, the compare and
the tests.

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
same result for the private notes. Exit 0 every rule passes, 1 one does not, 2 the compare could
not run.

The compare counts only different, finished runs of the apps as this checkout builds them, with
the rule library it reads. It refuses a run given twice, a run that did not finish, a run of
another rule library version and a run of another version of an app, and says which. A rule that
a run did not assess in the app or its twin gets no pass from that run. A bare findings file
cannot prove which run it is: it is judged and named as not proven. Real-run figures go in private notes only, never in this repository.
