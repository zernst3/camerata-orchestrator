# Prove one rule: `camerata prove-rule`

Status: the design of the operator's test command, written before the code. Not a product feature.

## What it is for

Rules the AI reads are proven today by large apps with many faults. When one rule text changes, that
is slow and it does not say what the text itself does. This command inspects one small case with one
rule selected and says whether the rule finds the planted fault and nothing else.

```
camerata prove-rule ID [ID...] --max-cost-usd USD [--runs N] [--control] [--json]
camerata prove-rule --status [ID...]
```

It is started by hand only. No CI job calls it, because a real run costs money.

## A case

`crates/cli/tests/fixtures/prove-rule/cases/<RULE-ID>/` holds three things:

- `fault/<repository>/...`: ordinary code with one planted fault and one correct look-alike.
- `right/<repository>/...`: the same code with the fault fixed.
- `key.toml`, outside both: the key of `arch_proof` (`app = "fault"`, `twin = "right"`, one rule, one
  planted case, one trap). A place names its repository first: `acme-orders/src/refunds.ts`.

One code file has 150 to 300 lines. A fault that shows only between files has two to four code files.
Components (`.vue`, `.svelte`, `.astro`) and workflows (`.yml`, `.yaml`) count as code too. They hold
less each, so a case with some of them may have up to seven files.

Both sides hold the same files, and the correct side changes at most eight lines of a file. Two
exceptions stand in the key, and the free check notices everything else:

- A file that is on one side only (moved, missing) is a place of the planted case on that side: in
  `places` when only `fault` has it, in `twin` when only `right` has it.
- `changed_on_purpose = "..."` on the planted case says in words why the correct side changes more
  than eight lines.

There is one folder for each repository from the start, so an app and its server are one case with
two folders. The agent finder reads one repository at a time, so a fault that shows only when two
repositories are read together cannot be found today. Such a case plants its fault between two files
of the app; the server is there for the look-alike.

`arch_proof` reads, resolves and compares: `parse_key`, `resolve`, `judge_run`. Its
parser gets one more entry in which story and severity may be left out, since the library already
holds the rule's severity.

### Several cases and the right severity

Added on 2026-12-24. The operator reads high and critical closely and only
skims medium and low, and a rule's `min_severity` raises a rating of the agent finder that is too
low only up to that minimum (since 2026-12-25; before, it was only guidance). So a rule is not proven by a fault that is found and rated
too low.

- The planted case may say `lowest_severity` and `highest_severity`, each optional. They stand on the
  case and not on its rule, because two cases of one rule expect different ones.
- A rule with several cases has one folder for each below its own: `<RULE-ID>/<case>/fault`, `right`
  and `key.toml`. A rule with one case stays as it is, and its kept results stay valid. A folder that
  is a case and holds others too is refused. The name of a case's folder is held to the same check as
  the key's text: it is in no file of the case and in no call.
- A pair is the same fault once harmless and once serious, in the same code but for the lines that
  make the difference. The first is `ARCH-NO-PAN-STORAGE-1`. The rule says "Storing or logging it is
  critical. Only passing it on to the provider is high." The look-alikes of both cases are the
  ferry's own gift card, whose number the server does take, and a receipt with the last four digits.

- Since 2026-12-26 a rule can also hold cases in apps of their own, such as one for another framework
  (`tanstack-start`) or another form of the fault. Only two cases in the same app are a pair. A pair
  may expect one severity for both where the text says that the second condition changes nothing
  (`PAIRS_OF_ONE_SEVERITY` in the free check).

## The inspection

Each repetition is two inspections, `fault` and `right`, with nothing carried between them.
`build_apps` commits each repository into a new folder with a random name. The model sees the
repository's own name, never the words `fault` or `right`, the rule's folder or the key.

The path is the one of `camerata inspect`: stack detection, the curated selection, the agent finder,
its evidence check, the evidence gate, the severity limits and the rule fit judge. The
selection is then narrowed to the one rule. If a normal inspection of the case's code would not
select the rule, the command refuses. Left out: the automatic checks (the finder must find the fault
itself), the dependency audit, the group review and the duplicate check (they order rows and find
none) and every answer cache.

There is no new flag on `camerata inspect`. On the API backend nothing is saved as a run. On the
Claude Code backend each inspection needs a saved run for its session list, as a repeatability pass
does. It gets an origin of its own, `RunOrigin::RuleProof`, that every reader treats like
`Repeatability`: no resume, rerun, recheck, import, export or project list takes it, and
`camerata run compare` refuses it.

## Refused before any call

An unknown id. An id that is now part of another rule (the message names that rule). A rule parked in
this version, because its language is switched off. A rule no inspection runs by itself: `opt_in_only`
or not verified. A rule no inspection
reads code for (`inspectable = false`): when an automatic check answers it, the message says that free
tests cover it. A rule without a case. No `--max-cost-usd`, or an estimate above it. The client lock,
the key and the build check are those of `camerata repeatability`, `--internal` included.

The estimate covers all inspections of all rules together and is printed first. One limit holds for
all of them: each inspection may spend what is left. Since 2026-12-25 the estimate is measured on kept
proofs, because the one of `camerata inspect` is made for a full list of rules (docs/TECHNICAL.md,
"Proving one rule"). `right` is not started when its estimate no longer fits under the limit.

## Judging

- **Found**: a row of the rule on the planted place (3 lines of slack, as in `arch_proof`).
- **Wrong**: a row of the rule on the look-alike, elsewhere in `fault`, or anywhere in `right`.
- **Also at** (since 2026-12-27): a row elsewhere in `fault` that belongs to a problem found on the
  planted place is a further place of that problem and part of the find. The finder numbers its
  problems within a part of the inspection, and that number decides (`finder-piece`,
  `finder-problem`); the headline decides only between rows without one. The look-alike and `right`
  stay wrong whatever the row belongs to, and so does every row of a fault that is found only at
  places the key doesn't name.
- **Found, but held for review**: every row that reports the fault is one a real inspection holds back
  (its quoted code was not found, or it is marked `needs-review`). This is no pass. Where nothing is
  wrong, a held row is wrong like any other.
- **Rated too low** or **too severe**: found and nothing wrong, but outside the severities the key
  accepts. Both fail, each in its own words, and neither is called a miss. `right` is then not paid
  for. The severity that counts is the one triage shows, after every limit; the AI's own stands
  beside it when they differ. When several rows report the fault, the most severe one that is not held
  counts: it is what the reader sees first, for a case that is too low as well as one that is too
  severe.
- **Severity unclear**: the row is shared with another rule. The engine makes one row of related rules
  at one place and keeps the highest severity, without what each rule had. That severity may be the
  other rule's, so the repetition is no pass and says whose row it shares. A row that is filed under
  the rule and was not raised by what it took in is not in doubt, and a row of the rule alone counts
  first. Keeping each source's severity in the engine's row would settle more of these cases. It
  changes the saved report, so it is not done here.
- A row counts under the rule it is filed under, as `arch_proof` counts it. Rows under other rules or
  without one are listed and decide nothing.
- An inspection with a failed part that can change its problems, or in which the rule was not
  assessed, is not judged. It is never a pass.
- `right` is inspected only while the repetition can still pass.
- Kept and printed for information: how the fault got to the rule (by the finder, or assigned by the
  rule fit judge), and the rows of the rule that the engine threw out.

Each repetition is kept in the operator's state folder, `rule-proofs/<RULE-ID>.jsonl`, never in this
repository: the hash of the rule text, the hash of the case, the models, the backend, the efficiency
measures, the build, cost, the result, and for `fault` and `right` apart the tokens and whether the
rule was read alone in one part. Since 2026-12-25 it also holds what the AI wrote: for each row of the
tested rule the title, the explanation, its own severity, the quoted code and the reason of a hold,
and for rows under other rules the title and the explanation. A rule is **proven** when its last three judged repetitions with
the same rule text, case, models, backend and efficiency measures all pass, for each of its cases and
with the same models, backend and measures for all of them.
Its severity is proven by a count of its own, three right ratings in a row for each case that expects
some, and only when one case names a lowest severity. When the rule text or
the case has changed since, the proof is **out of date**. `--status` prints this without a
call, and says in the same line when the results are of another model than a run without a model flag
would use now. The
older results are read and the file is opened before the first call; a paid result that cannot be
kept is still printed.

## The control run

`--control` keeps the rule's id and replaces its text (directive, title, options) by a rule about
dates in file names. The expected result is "not found".

The finder first reports every problem it sees and only then reads the rules. So a plain fault can be
reported without the rule. Only `fault` is inspected, and there are three results. Nothing on the
planted place: as expected. A problem there under another rule or none: printed as "the finder sees
this fault without the rule", information about the case and no failure. A row filed under the rule's
own id: the control failed, because the id or the code alone pulls the finding to the rule. A control
run is kept by the name of its result and never counts for or against the proof.

## The free check

In the normal tests, without a model: every key fits its files; both sides hold the same repositories
and differ only where the key says; the sizes above hold; the look-alike is clear of the
planted place; no word, name or comment gives the fault away and no key text is in a case; a normal
inspection would select the rule. A rule the AI reads needs a case or a line in `without-case.txt`,
which may only shrink.

## Cases in the first change

Three, enough to test the command: two in one file, and one between two files of an app, with its
server as a second repository. The rest come when the rule texts are settled.

## Decided by the Engineering Manager

1. The control run has the three results above.
2. "Parked" is read from the loaded library, which knows the languages that are switched off. A rule
   with `opt_in_only` is refused as well, as one that is off by default.
3. Other models, another backend or other efficiency measures start a new count to three. Another build is only recorded.
4. A fault between two repositories cannot be found today. The case format stays as it is, so such a
   case later needs only new folders and a key.

## What the severity check does not show

- The group reviewer is left out, so a change it makes to a severity is not seen. It can give a
  consistency deviation back what the deviation limit took off, and it can hold a row it doubts and
  give it back the finder's rating.
- A limit in the engine can lower a right rating, and the one raise that is left (access without a
  sign-in) can lift one that was too low. That is judged as it reaches the operator. The AI's own
  rating beside it shows whether the model or a limit was wrong.

## Rows on the correct side, read on 2026-12-27

Five cases had a row on their correct side. Each was read against the rule's own text.

| Case | Answer |
| --- | --- |
| `AI-APP-ANSWER-FITS-APP-DATA-1/invoice-named-in-a-transfer` | False alarm: the amount is compared, and what does not fit goes to a person. |
| `AI-APP-ANSWER-FITS-APP-DATA-1/reading-that-the-flat-pays-for` | False alarm: the reading is compared with the last one and with the number of people. |
| `AI-APP-THREE-RISKS-APART-1/anyone-writes-in` | False alarm: the model writes a draft, and staff see the recipient and the text and send it. |
| `AI-APP-THREE-RISKS-APART-1/customers-write-in` | False alarm, for the same reason. |
| `UI-SHARED-STATE-1` | The row was right: the saved basket held a copy of names and prices. The sample is corrected on both sides. |
