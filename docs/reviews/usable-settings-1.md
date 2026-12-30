Cloud review (Usable settings 1)
Head: 6f4ca6cf99a6b50f7a8fbebde8a3273ce8b6cc14
VERDICT: CHANGES

# Settings and schedules, first marker

Much is right now, and the unchanged apps are quiet. Two of the five points don't hold yet: a new rule reports correct apps for certain (point 1), and about half of the planted faults are certain (point 2). The earlier looks with their numbered causes are in `usable-settings-0.md`. The numbers go on from there.

Eleven real apps, each run unchanged, with all faults, and with all look-alikes. The last three were never named or used before this review.

| | First 5 apps, at the start | First 5 apps, now | 3 further apps | 3 new apps | All 11 |
|---|---|---|---|---|---|
| Planted | 24 | 24 | 11 | 12 | 47 |
| Reported for certain | 0 | 8 | 8 | 8 | 24 (51 of 100) |
| Can't tell, or left to a person | 11 | 13 | 2 | 3 | 18 (2 of them left to a person) |
| Passed over without a word | 13 | 3 | 1 | 1 | 5 |
| False reports, 39 look-alikes and the unchanged apps | 0 | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps, as the program counts | 34 | 10 | 6 | 0 | 16 (1.5 for each app) |

Outside this table: **4 more correct copies of real apps, 1 reported for certain, and 19 correct small apps, 9 reported for certain** (cause 27).

## The five points

| Point | Holds? | |
|---|---|---|
| 1. No false report | **No** | None on 99 unchanged packages of real code, and none on the 39 look-alikes. But cause 27 reports a correct and common way of writing |
| 2. 8 of 10 for certain, none passed over | **No** | 24 of 47, and 5 without a word |
| 3. Fewer than two "can't tell" for each app | Yes | 1.5 on the eleven apps, 27 in all on the 99 packages |
| 4. What can't be read is said | Mostly | A language that isn't read has its line. A name on a page may be passed over in silence, cause 28 |
| 5. Time | Yes | 0.05 to 3.1 seconds for settings and up to 0.6 for schedules, as at the looks before |

The tests of the crate pass (4,958 and the smaller sets, 5 ignored, none of them by this work), and clippy is clean. No test was switched off.

## First: correct code that is reported for certain

**27. Another word in a file that starts the app is taken as proof (`is_proof` in `compare.rs`).** Details and examples are in the seventh look of `usable-settings-0.md`. In short, the pair must stay open, or go to a person, when

- code or a start script goes through all settings and takes `_FILE` off the end of each name. **This is the usual way to hand over secrets with Docker.** One of the four real app copies has it in its start script, and is reported;
- the same block is given to another service with a foreign image;
- the service is built from a folder whose Dockerfile doesn't hold the code that reads the name;
- the Dockerfile stands on an image of the own company;
- a settings class splits names at a sign (`env_nested_delimiter`).

The design page says why this was thought to be safe: "such code may set the name that is read, and still nothing uses the one that stands in the example". For `_FILE` the last half isn't true. The loop uses the name, it just doesn't spell it.

**The 1,502 unchanged apps can't show this.** They are published packages, and those rarely contain the files the rule is about. Of the 99 packages here, 6 have a compose file, 10 a Dockerfile and 3 an example file. So "no false row" is good news for the code readers and says little about compose files and Dockerfiles. Until full checkouts can be used, correct look-alikes have to be written for each rule about these files.

## Then: why faults aren't certain

23 of 47, by what they have in common:

| Kind of fault | Not certain | Of these without a word |
|---|---|---|
| Renamed in the code, and the example keeps the old name (cause 16) | 6 | 3 |
| Another or a shorter name in a compose file or a Dockerfile | 7 | 1 |
| Another word in an example file | 4 | 0 |
| An address in a schedule, behind a rule that sends addresses elsewhere (cause 15) | 3 | 0 |
| Another word in a README | 2 | 1 |
| A needed setting that only one part of the program loads | 1 | 0 |

- **16 is the largest and hides the most.** The design page gives 27 changes without a word for this kind, and calls many of them no faults. Three of the six here get no line. The old name often still stands somewhere as a constant, a key or a text. The author's choice A ("can't tell" while the old name may still be used) is the right one for *certain*. But it says "these places still have a line", and that isn't so yet. **An example name that no code reads needs its line whenever it isn't surely used, also when the word stands elsewhere.** That alone would take 3 of the 5 silent ones away.
- **28. A name on a page is silent once the example has the right one (new).** With `SHOP_AUTH_SECRET` in the code and in the example, a README that says `export SHOP_AUTH_TOKEN=...` gets no line at all, in a block or in a list. A name that has nothing in common with any other gets none either. In an example file or a compose file the same name gets "names it, and no file we read uses it". The page should say so too, when it is a page of the app. Without an example file it is certain, and rightly.
- **29. A setting of another program counts as one that sets the app's (new, the reason isn't true).** The example has a wrong name for the password of the database. The right one stands in the compose file, but in the service of the database, with a foreign image. The line says that this place "may set it". It sets nothing for the app. A value for a service with a foreign image, or for a service that isn't the reader's, should not hold a pair open. This is the other side of cause 27: both need to know which service a line belongs to.
- **24, the open half.** A name with the word of a tool still disappears without a line when it isn't one wrong letter: `URI` for `URL`, a word more or less, another order. The code reads a setting with the same first word, so the name is one of the app's.
- **An address behind a rule** has a true reason and names the schedule now. A rule with a fixed target, or one whose pattern can't fit the address, need not hold it open.

## What is better than at the start

No fault was certain at the start, and now 24 are. The counts on the unchanged apps fell from 34 to 10 on the first five. The two kinds of false reports of the fifth look, two settings one letter apart, names of tools in a Dockerfile, parts that somebody chooses, and batch files are repaired, and every control with a real mistake is still found. Doubts name both places. The author's own numbers (77 to 81 of 100) come from random changes of names that are already compared. The faults here also hit names that aren't, and that is most of the difference.

## What to do first

1. Cause 27, with a correct twin for each of the five ways. Don't take the rule away: its controls are right.
2. The missing lines: 16, 28, and the rest of 24. After that nothing here is passed over.
3. Cause 29, and with it which service a line belongs to. It decides most of the 7 in compose files and Dockerfiles.
4. Then the certain side of 16: one letter is done, the rest needs a proof that nobody uses the old name.

## For the owner

The two choices on the design page are put fairly. For the second one, A seems right to me too: 29 new certain rows on unchanged apps, most of them false, would break point 1. But then renamed settings will not reach 8 of 10, and point 2 has to be reached with the other kinds.

## Not checked

No app was started. Whether a report is true was read in the code. The 1,502 apps of the author were not run again here, only the 99 packages. The compiled folder of one app was moved so that it is read. The small apps show what the check does with a way of writing, and not how often it occurs.

## A look between, `c80712b0f`

No verdict, because nothing is marked as ready. The same eleven apps, the 99 packages, and all small apps.

| | Marker 1 | `c80712b0f` |
|---|---|---|
| Reported for certain, of 47 | 24 | 24 |
| Can't tell, or left to a person | 18 | 19 (3 left to a person) |
| Passed over without a word | 5 | 4 |
| False reports on real apps, look-alikes and the 99 packages | 0 | 0 |
| The 4 further correct copies and the 19 correct small apps | 10 reported | **0 reported** |

**Cause 27 is repaired in all five ways, and no fault got lost for it.** The six controls are still certain. A service is now compared only with the code that its image has, and that also settles a good part of cause 29. Names with the word of a tool have their line or a report (cause 24, open half). The time is the same. The tests were not run here for this look.

**38 new correct small apps for the new rules: 11 are reported.** Three causes, the first is the one to repair:

30. **`_FILE` is looked for as the text `_FILE` alone, and in every file (`stands_alone` in `whole_ends.rs`).** That goes wrong in both directions.
    - *Correct, and reported:* `local f="$1_FILE"` in a start script, because the `1` counts as a letter of the name; `if k.lower().endswith("_file")`; `k.endswith("FILE")`; and a package that does it by itself. `environ.FileAwareEnv()` of `django-environ` reads `NAME_FILE` for every `NAME` (checked in the code of 0.14.0, `fileaware_mapping.py`).
    - *Wrong, and now silent:* the word in a **comment** of any file is enough, and `MAIL_API_KEY_FILE` that nothing reads gets no line. At marker 1 it was certain. It is the same when the start script of the **database image** in the repository has the loop, and when the app's own script does it for named settings only (`file_env MYSQL_PASSWORD`) and this one isn't among them. The last two are likely mistakes in real apps: the secret is handed over as a file, and nobody opens it.
    - What would hold: code and not comments; code of the same program (that is known now, `Images`); for a function that gets a name, the name has to be among its calls. When it isn't sure, a line, and never nothing.
31. **An image of a language with a program of somebody else.** `FROM python`, `RUN pip install some-relay`, `CMD ["some-relay"]`, no `COPY`. "Nothing is copied, so the code comes in some other way" makes it the app. That needs a sign, such as a mounted folder or a `git clone`. The same with `npm install -g`. Less often: a program of somebody else that is put in front of the app (`COPY --from=company/agent`), and which has settings too.
32. **Fixed names of the system**, when the app has a similar one of its own: `SSL_CERT_FILE` beside `SSL_CERT`, `HTTP_PROXY` beside `HTTP_PROXY_URL`, `PYTHONPATH` beside `PYTHON_PATH`. No package has to be installed for these. Names of installed packages are held back already, and rightly.

**Still open, and worth the most now:** the lines for causes 16 and 28 (4 silent faults), then the certain side. With 24 of 47 the share hasn't moved, so false reports are no longer what stands between this check and "usable". The missing certain reports are.

### Three more apps, at the same commit

Never named or used before, 12 faults and 9 look-alikes, answers written down before the run:

| Planted | For certain | Can't tell, or only a line | Without a word | False reports | Can't tell on the unchanged apps |
|---|---|---|---|---|---|
| 12 | 6 | 6 | **0** | 0 | 1 on three apps |

So half are certain here too, on apps that neither of us has worked with. All three wrong names of scripts and spellings that were tried in schedules and compose files are certain. The six others have three causes:

33. **One file that is no text keeps every pair of the app open (new).** A picture of a less common kind can't be read as text and has an ending that isn't in the list (`NO_CODE` in `ends_files.rs`), so "not every file of the repo was looked at". With that one picture under another ending, the fault is certain. A file with zero bytes in it, or one that isn't text at all, is no source file in any language. It can stay in the "not read" line without holding anything open.
34. **One word instead of another: `X_DB_NAME` for `X_DB_DATABASE`, `X_STATIC_DIR` for `X_STATIC_ROOT`.** Both names get a line of their own, but nothing says that they belong together. The page is right that another word alone is no proof. There is more to go by, though: the block sets **all other** settings of the family, exactly **one** name in it is read by nobody, and exactly **one** setting of the family that the code needs is set nowhere. Each side has one left over. When the code stops without that setting, this is as good as a proof, and without that it is a line that names both.
35. **An image of the own company below a `COPY . .`** holds the pair open since cause 27, rightly for the start script of that image. When the pair of cause 34 fits with both sides, or the name is one letter off, the image below need not matter.

The rest is cause 16 (two of the six) and a plural on a page.

### `bb7aaea91`, one commit later

**A correction of mine first:** one renamed setting had its line at marker 1 already, and I had counted it as passed over. The tables above are right now: 5 without a word at marker 1, and not 6.

A name on a page has its line now when it stands there alone (cause 28), and so has an example name that the code only writes. So **3 of the 47 are still without a word**, and 1.5 "can't tell" on each unchanged app as before. 24 are certain, no new false report, on the three further apps 6 of 12 as before. The three silent ones are all cause 16, each for another reason:

36. **`environ` is found in the word "environment" (`READS` in `parts.rs`).** A line of any file with the text `"State of environment"` and a `.toUpperCase()` in the same line counts as code that makes every setting name out of small letters. The example name then gets no line at all. In the real app this is a **compiled file of the web page**, where everything stands in one line. Two repairs: `environ` as a whole word, and no compiled browser files here, since they can't read settings of the server. And where code really asks for `os.environ[name.upper()]`, the line "the code puts the name together" should name the example too, as it does for a small app.
37. **A setting that is commented out in the example** (`# X_DEPLOYMENT_NAME=...`) gets no line when the code reads `X_DEPLOYMENT_ID`. Commented lines are how many examples offer what isn't needed. A person takes the sign away and nothing happens. A line is enough, and it is quiet when some code reads the name.
38. **The old name is still read by another program of the repository**, here a script that packs the app. That the pair isn't certain is right. But the program that the example belongs to doesn't read it any more, and what is left is a tool. A line that says who still reads it would be true.

### `ef495f586`, three commits later

**25 of 47 faults are certain now, 20 can't be told, and 2 are without a word** (24, 20 and 3 before). No false report on the real apps, the same 1.5 "can't tell" on an unchanged app, the same times. The three apps of the last look are as before (6 of 12 certain), and 99 further packages have no certain report. The two that are left without a word are both cause 16: the name was changed everywhere in the code, and the example still has the old one.

What a database gets no longer holds the setting of the app open. That is right, and in 11 small apps where a setting comes from a shared block, an `env_file` or another service, nothing is reported by mistake. The rule that sends an address on is right too: 13 correct ways are quiet (a group folder, `[job]`, `pages`, a second rule behind the first, `basePath`, a middleware), and an address that leads nowhere is certain.

1. **All 13 correct ways are "can't tell", though the target is known now.** When a route has the address that the rule makes of it, the schedule has its other end. Today only "nowhere" is taken out of it. This is cheap and lowers point 3.
2. **A misspelled name in the block of the app itself has no line** when the right one is known to belong to a package, for example `PGPASWORD` for `PGPASSWORD` with `pg`. For a name of the app's own the same mistake is certain. A person who starts the app sets the wrong one, so at least a line belongs there.
3. **Causes 30 to 32 are open as before:** the same 11 of 38 small correct apps are reported. Please take these first. They are the false reports that point 1 will meet on new apps: `_FILE` searched as a word in every file (4 of the 11), a program of somebody else in an image of a language (4), and the names that a system knows itself (3).
4. Cause 36 has its line now. The two faults without a word are causes 37 and 38. Causes 33 to 35 are open.
