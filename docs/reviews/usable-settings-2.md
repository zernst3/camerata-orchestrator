Cloud review (Usable settings 2)
Head: 226812d4ece47f40a099e254aaed4b10aad01019
VERDICT: CHANGES

# Settings and schedules: second review

Schedules are where they should be. Settings are honest, and too often undecided. On the real apps there is no false report, and nearly every fault has a line. But **36 of 74 faults are certain, 49 in 100**, and on five apps that are new since the first review it is 11 of 27. Small correct apps are still reported because of the rule about `_FILE` and two others.

A new commit about three of the causes below (`31127a427`) came while I was measuring. It isn't in these numbers. I look at it next.

## The five points

| Point | Holds? | Measured |
|---|---|---|
| 1. No false report | **No** | 0 on 16 real apps and 57 look-alikes. But 11 of 38 small correct apps are reported, causes 30 to 32 |
| 2. At least 8 of 10 certain, the rest said with a true reason | **No** | 36 of 74 certain, 4 without a word |
| 3. Fewer than two "can't tell" per app | **Yes** | 25 on 16 unchanged apps, so 1.6 |
| 4. What isn't read is said | **Yes** | Files that couldn't be read are named, each with its reason |
| 5. Time stays | **Yes** | An app of 4,000 files takes 3.1 s for settings and 1.0 s for schedules |

Format check, clippy with `--all-targets` and all tests of `camerata-checks` pass here (4,986 in the library).

## Real apps

| | Eleven apps, round 1 | The same eleven, now | Three apps, told between the rounds | Two new apps | All 16 |
|---|---|---|---|---|---|
| Planted | 47 | 47 | 12 | 15 | 74 |
| Reported for certain | 24 | 25 | 6 | 5 | 36 |
| Can't tell, only a line, or left to a person | 18 | 20 (3 left to a person) | 6 | 8 | 34 |
| Passed over without a word | 5 | 2 | 0 | 2 | 4 |
| False reports, look-alikes and unchanged apps | 0 | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps | 16 | 16 | 1 | 8 | 25 |

On the two new apps **all 3 faults in schedules are certain, and 2 of 12 in settings**. 99 further packages have no certain report.

## Correct code that is reported for certain

As told in the looks between, and unchanged at this marker. 11 of 38 small correct apps:

- **30.** `_FILE` in a start script or a library (`$1_FILE`, lower case, `"FILE"` in a list of its own): 4 apps.
- **31.** A program of somebody else in an image of a language: 4 apps.
- **32.** Names that a system knows itself, such as `SSL_CERT_FILE`, `HTTP_PROXY` and `PYTHONPATH`: 3 apps.

## Why settings stay undecided

33. **One file that is no text keeps every pair of the app open: 2 of the 12, again.** This time it is a program library under an ending of its own. With these files taken away, two more faults are certain at once. This is the second app out of five new ones with it, so it isn't rare. A file with bytes that aren't text is no source code. Say that it wasn't read, and hold nothing open. **It is the cheapest repair on this page.**
34. **Another word at the end:** `X_ACCOUNT_PATH` for `X_ACCOUNT_FILE`, `X_ROOT_FOLDER` for `X_ROOT_DIRECTORY`: 2 of the 12. Both names have their line, and nothing says that they belong together. The way out from the first look still holds: the names of a family that are left over, exactly one on each side.
16. **Renamed in the code, with the old name in the example:** 4 of the 12. In one the old name stands on as the name of the variable that the value is put in (`RELAY_KEY = os.environ.get("RELAY_SHARED_KEY")`). In one a test still reads it. Two have no word:
    - In both, the old name stands in the example with a sign for a comment in front (cause 37).
    - In both, the code's new name has its line, but behind "and 49 more". On a large app that is the same as no line. **The first places of a list should be the names that have something like them on the other side.** The other 60 are nothing to look at.

    `NAME = os.environ.get("OTHER_NAME")` is worth a rule: a variable that takes its value from a setting under another name doesn't read the setting of its own name. In a small app this is certain already.
39. **A plural with another ending (new):** `TRUSTED_PROXY` for `TRUSTED_PROXIES`. `TRUSTED_HOST` for `TRUSTED_HOSTS` is certain. Only `y` and `ies` are missing, in both directions.
40. **Words in another order, in a line that is commented out:** `X_MAX_CONCURRENT_QUEUE` for `X_QUEUE_MAX_CONCURRENT`. Only the code's side has a line. The same as 37.

## A decision to think about again

The author chose to leave renamed settings open while the old name stands anywhere in the code, and says that these then won't reach 8 of 10. I agreed in the first review, and I still think that nothing false may be reported. But they are the largest group (12 of the 38 that aren't certain), so **point 2 can't be reached with this choice as it is**. There is a way between: the old name keeps the pair open only where it stands in a place that can **read** a setting, in the program that the example belongs to. The name of a variable that gets another setting, a text for a log, a key of a list of names that are no longer used, a test, or a tool of the repository are none of these. Each of them can be shown to be one.

## The difference

Read since `bb7aaea91`, and the commits before that in the looks between. `_FILE` and the word "environ" are the two places where a text search decides about a proof. The rule about the other program (29) and the one about addresses that are sent on (15) were tried with 24 correct small apps, and no fault is made up. A rule whose target is a route of the app gives "can't tell", where it could say "agrees".

The numbers of the author's page fit mine in the direction: 82 of 100 in example files when one name is changed by a rule, and 39 of 100 for a name changed in the code. My faults are the ones people make, another word or a word more, so they lie between.

**What I would do first:** 30 to 32 for point 1, then 33 and 39, then 16 with the way between, and then 34.

## A look ahead: `31127a427`, one commit later

**This is the repair that point 1 needed.** Of the 11 small correct apps, 10 are quiet now, and a fault that a mere remark had hidden is certain. The real apps give the same faults, still no false report, and 99 further packages have no certain report. Built and run on all my apps, the tests not repeated here.

12 new small correct apps that hand over secrets in files (a loop, a list in a file, `awk`, a constant for `_FILE`, `k[-5:]`, `format`, an f-string, an image of the own company and so on): 11 are quiet or open with a true line.

What is left of it, all small:

1. **Two false reports.** `name, _, end = k.rpartition("_")` with `if end == "FILE"`, which is rare. And a program that the image gets with `RUN curl ... -o /agent` and starts in front of the app (`CMD ["/agent", "python", ...]`). When the program that is started isn't the one of the language, something else gets the settings too.
2. **`COPY` over more than one line** isn't read (`COPY \`, then the folders, each on its own line). The image then seems to have no code, and a fault that was certain before is open now. A line that ends with `\` goes on, here as in `RUN` and `ENV`.
3. **Names of the system vanish without a line (`OF_THE_SYSTEM`).** That `HTTP_PROXY` is no other spelling is right. But an example with `LANGUAGE=` for a code that reads `LANGUAGES`, or `USER=` for `APP_USER`, says nothing at all now, and `HOSTNAME` for `HOST_NAME` isn't certain any more. A name in the **example file of the app** that nobody reads needs its line, whoever else may know it. In a compose file or an image I would leave it out, as now.
4. **An image of a language with the code mounted** (`image: python`, `volumes: .:/app`, a wrong name in `environment`) gives no line for the wrong name. With `build:` instead of `image:` the same mistake is certain. The mounted folder shows whose program it is.

## A second look ahead: `0e9fc5fc6`

Built and run on all my apps, the tests not repeated here. Still no false report on the 16 unchanged apps, on the 57 look-alikes and on the 99 further packages. The time is unchanged.

| | `226812d4e` (the marker) | `0e9fc5fc6` |
|---|---|---|
| planted | 74 | 74 |
| reported for certain | 36 | 38 |
| without any line | 4 | 3 |

The two new ones come from two different repairs: one name left over on each side, and the file of data that keeps nothing open. A commented line in an example has its line now. The rule for calls whose rewrite has a known target is right in all my small apps: 7 "can't tell" are gone, and no fault with them.

**Three things to repair before the next marker**

1. **The word left over names a wrong cause (`left_over.rs`).** The code needs `SHOP_MAIL_PASSWORD`, which the example leaves out. The example also has an old line that belongs to nothing: `SHOP_MAIL_FOOTER`, `SHOP_MAIL_DOMAIN` or `SHOP_MAIL_RETRIES`. In three of three such apps the report now says that `..._FOOTER` stands there as "a similar setting". Before, it said what is true: "the program stops without it, and no file sets it". The reader now renames a line that has nothing to do with it. That one name is left on each side doesn't show that both are one. **Give the true sentence for certain, and the name left over as a hint beside it.** Where nothing was certain before (a compose file that sets one word for another), the same sentence fits too: the app gets no value for a setting that it stops without. This way the fault stays found, and the words are true in both cases.
2. **A source file with an empty byte in it vanishes without a word (`holds_data`).** `const sep = "<empty byte>"` typed into a `.js` file is allowed, and such files exist. If this file reads the setting, there is now a certain **false** report, and no line says that a file was left out. Before, it was "can't tell" with the file named. Take a file for data only when its ending is **not** one of source code or of settings. For those keep the line "could not be read as text", and keep the pair open.
3. **Data still keeps pairs open in two other shapes.** A program library over the limit on size, under an ending of its own ("too large to read"), and a `.json` full of test data with one very long line. On one of the new apps the two faults of cause 33 are therefore still open. The start of a large file is enough to see an empty byte. For the `.json`, `may_name_something` could ask whether the text has the setting's name in it at all: a search needs no short lines.

**Still without any line (3):** a renamed setting whose old name stands in the example, while the old name is also a constant in the code, or stands in a remark, a page or a test. A constant that has the name of a setting doesn't read it. For the commented lines `may_read` is asked, and it takes any of these for a reader.

## Where it stands at the end of the watch (December 30, 12:20 UTC): `aa2a36f22`

No marker "Usable settings 3: ready" had come by 12:00 UTC, so the verdict at the top stays **CHANGES**. This is the newest state of the author's branch, built and run on all my apps. The tests of `camerata-checks` pass here, and `cargo fmt` is clean. Clippy was not repeated, and the tests of the server neither.

| | `226812d4e` (the marker) | `0e9fc5fc6` | `aa2a36f22` |
|---|---|---|---|
| planted | 74 | 74 | 74 |
| reported for certain | 36 | 38 | **41** |
| without any line | 4 | 3 | 2 |
| false reports, real apps and look-alikes | 0 | 0 | 0 |

99 further packages still have no certain report, and the "can't tell" on them are the same 35. The times moved no more than between two runs of the same program.

**What the last commits brought.** All three points of the second look are repaired. Two words left over are each said by themselves, and the sentence is true. A source file with an empty byte is named again. Large data keeps nothing open. `PROXY` and `PROXIES`, a `COPY` over several lines, a program from the web in front of the app, mounted code, and `_FILE` found by `rpartition` or by a slice are right now, too. Of the correct small apps that I had named, none is reported any more.

### To repair

1. **New false reports: a name that stands beside a value counts as a mere label (`is_a_label`).** Often it isn't one. It is a table of settings that the code then reads, name by name. All three were "can't tell" at `0e9fc5fc6`, and now they are certain and wrong ("no file we read uses it"):

   ```python
   DEFAULTS = {"MAIL_HOSTS": users(), "MAIL_PORT": "25"}
   conf = {k: os.environ.get(k, v) for k, v in DEFAULTS.items()}
   for name, of in (("MAIL_HOSTS", conf.mail), ("MAIL_PORT", conf.mail)): setattr(of, name, os.environ.get(name))
   ```

   ```js
   const spec = { "MAIL_HOSTS": words(), "MAIL_PORT": words() };
   Object.entries(spec).map(([k, take]) => [k, take(process.env[k])]);
   ```

   The run knows of the danger: the line "the code puts the name together while it runs" stands right beside the wrong report, with the very place. **When a file asks for a setting by a name that it puts together, no key and no first value of a pair in that file is a label.** With a table that no one goes through, the rule stays as it is.
2. **Two long names left over are certain though nothing stops.** The code reads `SHOP_MAIL_SMTP_TIMEOUT` with a default, and the compose file has an old `SHOP_MAIL_SMTP_SENDER`. With four words or more this is now reported for certain, and with three it is "can't tell". The words of the report are true, but the app works, and the two have nothing to do with each other. The number of words says nothing about that. Please ask here, too, whether the code stops without it.

### Two apps that nobody has seen

Prepared for the next round, with 10 faults and 7 look-alikes, and a third app that is only measured unchanged. The answers were written down before the first run.

| planted | reported for certain | can't tell | no line | false reports | can't tell, three unchanged apps |
|---|---|---|---|---|---|
| 10 | 2 | 7 | 1 | 0 | 5 |

One certain report on the unchanged code is true: that app has the mistake itself, between two of its own files. So the check finds real mistakes in real apps.

**But 2 of 10 is far from 8 of 10.** The number was the same at `0e9fc5fc6`: what helped on the apps of the older rounds helped nothing here. The causes in general:

- **a settings class renames its field, and the compose file keeps the old name.** Only one of the two sides is named, and nothing says that they belong together. In one app it is the code's side ("a host may set it"), in the other the file's;
- **an hour or a day that never comes, in a call of a scheduler library** and not in a `cron` text. That has no line at all, and is the only silent one here. The hour 24 can be read off the call;
- **another word, or a word more at the beginning or the end, in a compose file**, for a setting that has a default. It is said to be "a similar setting", or just a name that nobody uses.

### The five points

| | |
|---|---|
| 1. no false report | holds on real apps, not in small correct ones (1 above) |
| 2. at least 8 of 10 for certain, none silent | **no**: 41 of 74 and 2 of 10, and three without a line |
| 3. fewer than two "can't tell" per app | holds: 25 on 16 apps, and 5 on the three new ones |
| 4. says what it can't read | holds |
| 5. time | holds |

**In this order:** 1 above, then the hour in a call, then the renamed field of a settings class, which is the largest group on every set of apps so far.
