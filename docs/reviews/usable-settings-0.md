Cloud review (Usable settings, start)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
Counts only, no verdict. At the end: a look ahead at a later commit, before the first marker.

# Settings and schedules: the start

Measured with `ends_count` as built from `claude/comparisons-base`, on five real open source apps the authors have not named. The expected answer for every planted place was written down before the first run.

| | Number |
|---|---|
| Apps | 5 |
| Planted faults | 24 (17 settings, 7 schedules) |
| Reported for certain | 0 |
| Can't tell, or left to a person | 11 (2 of them left to a person) |
| Passed over without a word | 13 |
| Correct look-alikes | 21 |
| False reports, look-alikes | 0 |
| False reports, unchanged apps | 0 |
| Can't tell on the unchanged apps, in lines | 10, so 2 per app |
| Time for an app of about 510,000 lines | 1.4 s |

| App | What it uses | Faults | Certain | Can't tell | Passed over | Can't tell, unchanged: lines |
|---|---|---|---|---|---|---|
| 1 | Next.js, `process.env`, compose, Dockerfile, workflows, `vercel.json` | 9 | 0 | 5 | 4 | 2 |
| 2 | Django settings with `os.getenv` | 5 | 0 | 3 | 2 | 1 |
| 3 | A pydantic settings class | 2 | 0 | 1 | 1 | 2 |
| 4 | Python with `os.getenv`, compose, Dockerfile, a long example file | 4 | 0 | 2 | 2 | 4 |
| 5 | Django settings with helpers of its own, Celery beat | 4 | 0 | 0 | 4 | 1 |

## How it is counted

- **Can't tell:** a line names the place, or the file with a reason that is true for it. "Settings are read in a form that is not read yet" counts for faults in Python files, which is generous.
- **Passed over:** no line names the place or its file. A file that can only be meant by "and 24 more" at the end of a line counts as passed over, because nobody can see it there.
- **Kinds of faults, settings:** a near or an older name in the example file, the README, compose, the Dockerfile and the app manifest; a name changed in the code only; a needed setting that no file names.
- **Kinds of faults, schedules:** an address without a route, a route that takes another method, a day that never comes (in a cron line and in Celery beat), a workflow that calls a missing address, a task and a management command that don't exist.
- **Kinds of look-alikes:** an older name the code still reads, a name put together from a fixed start, names in a list, a helper that adds an ending such as `_FILE`, small letters and a second name in a settings class, settings of other programs in compose, settings only a script or the compose file uses, settings of the host, 29 February, an existing route with a query, a task and a command that do exist.

## What stands out

- Compose, the README, the Dockerfile and the app manifest are not compared. No line says so. Point 4 of "usable" needs that line.
- In Python no name of a setting is read, so Django and settings classes give nothing.
- Schedules come from `vercel.json` only. Workflows, Celery beat and cron files are passed over without a word.
- In app 1 every cron line ends at "the code doesn't show what every address starts with", because the app can be given a base path by a setting.
- A setting that nothing in the files names gives one line with a long list. It is true, but it doesn't help anybody who reads it.
- The apps are source packages from a package registry. Such a package can leave out files of the repository. Where an app came without an example or compose file, one was written for it in the style of that app.

## A look ahead, before the first marker

No review and no verdict: nothing was marked as ready. The author's branch stood still for a while at `1181a61ff7d3bc595aaccf19f99af3f5c4d2a328`, so the same five apps ran with it.

| | Start | `1181a61ff` |
|---|---|---|
| Reported for certain, of 24 | 0 | 6 |
| Can't tell, or left to a person | 11 | 8 |
| Passed over without a word | 13 | 10 |
| False reports, look-alikes and unchanged apps | 0 | 0 |
| Can't tell on the unchanged apps, as the program counts | 34 (6.8 per app) | 8 (1.6 per app) |

Every cause below was tried again on small made-up apps.

**It can report correct code (this comes first):**

1. **A file that is only loaded when it is wanted.** `from .stores.remote import RemoteStore` inside a function, or `await import("./remote.js")` in a branch, loads one of several optional parts. If that file stops without its setting, the setting is reported for certain as missing, although the program starts without it. The check looks at the place in the file, but not at who loads the file.
2. **One of two is enough.** `assert a is not None or b is not None`, with `a` named in the example: `b` is reported for certain as missing.
3. On a real app that is not one of these five, both stay quiet today only because of point 4. With the large files taken out, it gets three false reports. So repair 1 and 2 before 4.

**It misses, or can't tell:**

4. **One large file that can hold no setting keeps the whole repository open.** Built bundles outside of the usual folders, logs, samples of data and files of a build tool are too large or have too long a line. After that, no missing setting and no name with another word is certain. Such a file could stay out of "not every file was looked at" by what it is, or by looking for the one name in its text.
5. **A wrong name in a compose file or a Dockerfile is dropped when a second program may run the same code.** For "is it set?" it is right that every program has to get the name. For "does anybody read it?" one place is enough. A `Procfile`, a second compose file or a Dockerfile beside the compose file is enough to lose it, and no line says so.
6. **The same for a service that starts a finished image** of the app and builds nothing.
7. **A wrong name beside a right example is dropped.** When the example names the setting correctly, a wrong name in compose, a Dockerfile or a README gets no line, because only settings without an example look for a partner.
8. **A name in compose or a Dockerfile that is not like any other** (an old name) gets no line. In the example file the same name gets "no file we read uses it".
9. **A README with one or two names** and an app manifest such as `app.json` are not compared, and no line says so. The same goes for cron files.
10. **An address in a schedule** still ends at "the code doesn't show what every address starts with" when the app can be given a base path by a setting. A route that is missing under every base path, or that takes another method, doesn't depend on it.
11. **An untrue reason:** when the similar name stands in a compose file or a Dockerfile, the line still says "an example file names a similar setting".

### A second look, `d2358daf7`

Still no verdict. **Causes 1 and 2 are repaired.** The made-up apps for them stay quiet, and the real app from point 3 no longer gets its three false reports when its large files are taken out. Two planted faults there become certain instead, so repairing cause 4 is safe now and worth it.

The numbers on the five apps are as before: 6 of 24 certain, 8 can't tell, 10 passed over, 0 false reports, 7 "can't tell" on the unchanged apps (8 before). Causes 4 to 11 are still open.

45 more correct ways of writing settings and schedules were tried on small made-up apps: prefixes, nested settings classes, aliases, a second env file, defaults set in the code, conditions, schemas, working folders in a workflow, `make` with patterns. **One is reported for certain although it is right:** a schema whose value is handed over under another name, `createEnv({ server: { SMTP_HOST: ... }, runtimeEnv: { SMTP_HOST: process.env.MAIL_SERVER } })`. The key of the schema is taken for the name in the environment.

### A third look, `3520d7bd3`

Still no verdict.

| | Start | `d2358daf7` | `3520d7bd3` |
|---|---|---|---|
| Reported for certain, of 24 | 0 | 6 | 6 |
| Can't tell, or left to a person | 11 | 7 | 9 |
| Passed over without a word | 13 | 11 | 9 |
| False reports | 0 | 0 | 0 |
| Can't tell on the 5 unchanged apps, as the program counts | 34 | 7 | 9 |

The faults of the last two columns were matched to the lines of the program one by one, with the place of each. That gives 7 and 11 for `d2358daf7`, where the second look above says 8 and 10.

On three further apps, with 11 other faults: 5 certain (3 before), 5 can't tell, 1 passed over, no false report.

**Causes 5, 6, 8, 9 (README and app manifest) and 11 are repaired** on the made-up apps, and 7 for a wrong letter. Cause 4 (one large file keeps everything open) and 10 (addresses in schedules) are open. They stand behind most of what is only "can't tell" now, so they are worth the most.

**One new false report.** 18 correct ways of starting an app were tried: a second program in another language, a sidecar, an image that somebody else builds, a base image with settings of its own, passwords given as files, a README that speaks of another tool. One is reported: `MAIL__API_KEY` for a .NET service in the same compose file, where two underscores separate section and key, beside `MAIL_API_KEY` of a Python app. The two underscores are taken for a mistake in the spelling. In a service whose code nobody reads here, they are no proof. The way with `createEnv` from the second look is still reported too.

**Why faults are still passed over without a word:**

12. **A package with the same first word.** A name that a file gives to the app gets no line when its first word is also a word in the name of an installed package. This is meant for packages that read their own settings. But the name of the app itself is often such a word, because it has packages of its own family (`shop` and `shop-language-data`), and then it holds for every setting of the app. This alone hides 4 of the 9. The example file shows how to do it: there the same case is left to a person, with "an installed package may read it by itself". The name of the project itself should not count at all.
13. **A README with one or two names** is only looked at for a mistake in the spelling. Another word in the name (`DB_URL` for `DATABASE_URL`) gets no line there, while a list of three names gets one.
14. **A setting that is renamed in the code**, with the example still on the old name, is passed over when the old name also stands in the code as a field or a constant. This hides 3 of the 9.

Schedules are as they were: cron files are not read, and no line says so.

### A fourth look, `47a894028`

Still no verdict.

| | Start | `3520d7bd3` | `47a894028` |
|---|---|---|---|
| Reported for certain, of 24 | 0 | 6 | 7 |
| Can't tell, or left to a person | 11 | 9 | 13 |
| Passed over without a word | 13 | 9 | 4 |
| False reports | 0 | 0 | 0 |
| Can't tell on the 5 unchanged apps, as the program counts | 34 | 9 | 9 |

On the three further apps, with 11 other faults: 7 certain (5 before), 3 can't tell, 1 passed over, no false report. The time is as before.

**The best state so far: no false report anywhere.** Point 1 holds on everything that was tried. Both false reports from the earlier looks (`createEnv` with a value from another name, and two underscores of a .NET service) are gone. 29 new correct cases were written for what is new, and all stay quiet: cron files of another project on the same server, a script that a Dockerfile copies under another name, a script that is written in the Dockerfile, a compiled file, seconds in a cron line, jobs of Kubernetes, Render and Railway, a base path together with rewrites or a second program, schemas that get their value from another name, and large files that do hold a setting. The four new controls with a mistake are found.

**Repaired:** 4 (a large file of data), 10 for an app without a home page, cron files, and most of 12.

**What still holds it back is point 2.** 7 of 24 and 7 of 11 are certain, and at least 8 of 10 are needed. The causes, by how many faults they hold:

15. **An address in a schedule, on a real app (3 faults).** Both causes were tried on small apps.
    - **The home page counts as a match.** For "wrong under every base path" the check tries every cut of the address, also the one where the whole address is the base path. What is left then is `/`, and nearly every app has a page there that takes GET. So no GET address can ever be certain once the app has a home page. The small app of the test has none. A cut that leaves nothing should not count.
    - **With POST the same cut gives a certain report with a wrong explanation:** "the route doesn't take the method of the schedule", and it points to the home page. The address is wrong, but the home page isn't the reason. The right answer is "no route has the address", with the nearest route.
    - **A rewrite whose address comes from a setting** keeps the address open too. That is right for a missing route, but the line then says "the code doesn't show what every address starts with", which isn't the reason.
16. **Renamed in the code, with the example still on the old name (3 faults, and 1 in the further apps, all passed over).** Cause 14 from above. The old name still stands in the code as a constant or as text elsewhere, or is gone from a settings class. An example name that no code *reads* deserves a line, also when the word stands somewhere else.
17. **"The code or another file may set it" (2 faults).** One is a letter that is wrong in the example of a settings class, the other a similar name in Django settings. What may set it isn't named, so nobody can check it.
18. **A name in a file that starts the app, with another word (4 faults)** gets "names it, and no file we read uses it" and stays "can't tell". When the code reads exactly one similar name that nothing sets, both together are as good a proof as the example file, where the same case is certain.
19. **The first word is the name of the app itself (1 fault, passed over).** The rest of cause 12: the setting is read by a helper of the app with `required=True`, and the compose file has a shorter name. The word is the name of the project and of a package of its family. No line.
20. **A README with one or two names** (cause 13) still gets no line for another word on the small app.

### A fifth look, `4ad0bf49b`

Still no verdict. A small step, and one that hides nothing.

| | Start | `47a894028` | `4ad0bf49b` |
|---|---|---|---|
| Reported for certain, of 24 | 0 | 7 | 7 |
| Can't tell, or left to a person | 11 | 13 | 14 |
| Passed over without a word | 13 | 4 | 3 |
| False reports | 0 | 0 | 0 |
| Can't tell on the 5 unchanged apps, as the program counts | 34 | 9 | 9 |

The three further apps are as before: 7 of 11 certain, 3 can't tell, 1 passed over, no false report. The time is as before.

**Repaired:** 19 (a name whose first word is the name of the app) and 20 (a README with one or two names) now get a line. All 29 new correct cases stay without a report. A README that speaks of a setting of another tool gets a line under "worth knowing" now when the name is like one of the app. That is a fair price for cause 20.

**Open:** 15, 16, 17 and 18 as they are described above. All 3 faults that are still passed over are cause 16, and 15, 17 and 18 stand behind 9 of those that are only "can't tell". So no step on lines alone will reach point 2 any more. These four causes decide it, 15 and 18 first.

**Two kinds of false reports, found on apps that the check had not met before.** "No false report" above holds for the eight apps of the earlier looks. A new set is ready for the review of marker 1. It showed these two at once, and they are told now, because point 1 comes first. What the new set says about faults follows with the marker.

21. **Names of tools in a Dockerfile.** `ENV PIP_NO_CACHE_DIR=1` is reported as a mistake for `NO_CACHE`, once the same Dockerfile gives the app two settings that it reads. The line stands in very many Dockerfiles. The same happens with `PIP_INDEX_URL`, `UV_CACHE_DIR`, `POETRY_CACHE_DIR`, `NPM_CONFIG_CACHE_DIR`, `GUNICORN_CMD_ARGS`, `HF_CACHE_DIR` and `PLAYWRIGHT_BROWSERS_PATH` when the code reads the end of the name: all eight were tried, each with and without a default in the code, and all are certain. `started.rs` has a list with `PIP_`, `UV_`, `NPM_` and `GUNICORN_` already, but the comparison with similar names doesn't ask it. A list will never be whole. So better ask the other way round: a word **in front** is a proof only when it is the word of the app or one that the app's other settings have. The control with `SHOP_CACHE_DIR` for `CACHE_DIR` is right and should stay.
22. **A part of the settings that is loaded only when somebody chooses it.** `conf/settings/aws.py` with `os.environ["AWS_KEY"]`, while the app starts with `conf.settings.production`: "the program stops without it as soon as this file is loaded". Nobody who leaves the choice alone loads the file, and an example for the normal way doesn't have to name it. The same with `kind === "aws" ? require("./aws") : require("./local")`, and with `import_module(f"shop.store.{kind}")`. A file that no other file loads counts as a start of the program (`loading.rs`). It should do so only when something names it as a start: `DJANGO_SETTINGS_MODULE`, a command, a Dockerfile, an entry of the package. Otherwise "can't tell: this part may be left out". The control where the start does choose `aws` is reported, and rightly.

### A sixth look, `afa71ae8f`

Still no verdict. **Both kinds of false reports from the fifth look are repaired**, with one rest: all 16 cases with names of tools (cause 21) are quiet, and so are three of the four cases of a part that somebody chooses (cause 22). 17 further apps were written to see whether the repairs hide a real fault. A needed setting without an example stays certain for every start that was tried: a script in the Dockerfile, `gunicorn`, a factory, an entry point, `npm start`, `main`, pm2, or no start named at all. An address in a schedule behind a home page is certain now on the small app.

| | Start | `4ad0bf49b` | `afa71ae8f` |
|---|---|---|---|
| Reported for certain, of 24 | 0 | 7 | 7 |
| Can't tell, or left to a person | 11 | 14 | 13 |
| Passed over without a word | 13 | 3 | 4 |
| False reports on these apps | 0 | 0 | 0 |
| Can't tell on the 5 unchanged apps, as the program counts | 34 | 9 | 10 |

The three further apps are as before: 7 of 11 certain. The time is as before.

**Please repair these before the marker. The first one reports correct code, the second loses a fault:**

23. **Two settings that differ in one letter, and both are right (new, `odd_words.rs`).** 18 correct pairs were tried, each with one of the two in the example and the other optional with a default. Three are reported for certain: `MAIL_MODE` beside `MAIL_MODEL`, `SMTP_BCC` beside `SMTP_CC`, and `TIMEOUT_S` beside `TIMEOUT_MS`. "The word stands nowhere else" doesn't show that nobody means it: in a small app a good word stands only once too. Reading the setting with a default is a sign that leaving it out of the example is on purpose. What would be a proof: the code reads only the odd name and has the right one nowhere, or the odd name is needed. When the code reads both, "for a person to decide" is the honest place. A word of one to three letters should never count as a typing mistake.
24. **A name with the word of a tool is dropped, also when the app reads it itself (new, a fault goes missing).** The longer list in `started.rs` now has `PLAYWRIGHT_`, `HF_` and `POETRY_`. A code that reads `HF_TOKEN`, and a second compose file that only adds `HF_TOKN` to the service: certain before, no line at all now. The same for the other two. A planted fault of the first set is lost in this way. When the code reads a setting that is one letter away, or has the same first word, the name is one of the app's. The repair for cause 21 (a word in front that isn't the app's) needs no longer list.
25. **`%NAME%` in a `.bat` file counts as setting it** (`in_data` in `mentions.rs`). `IF "%QUEUE_URL%" == ""` only asks for it. The line then says "the code or another file may set it", and nothing does. `$env:NAME` in PowerShell is read rightly.
26. **The rest of cause 22:** `kind === "aws" ? require("./aws") : require("./local")` is still certain. `isAws && require("./aws")` is handled now, the two arms of a `?:` are not.

**Open for point 2:** on the real app the addresses of cause 15 have the right reason now ("a rule may send the address somewhere else"), but the line names only the file with the rule. The schedule that can't be judged isn't named, so nobody can look it up. Causes 16 (with a word that stands elsewhere), 17 and 18 still hold most of the rest.

### A seventh look, `95e51a091`

Still no verdict. More faults are certain, but **the rule that does it also reports correct apps, and the build before did not**.

| | Start | `afa71ae8f` | `95e51a091` |
|---|---|---|---|
| Reported for certain, of 24 | 0 | 7 | 8 |
| Can't tell, or left to a person | 11 | 13 | 12 |
| Passed over without a word | 13 | 4 | 4 |
| False reports on these apps | 0 | 0 | 0 |
| Can't tell on the 5 unchanged apps, as the program counts | 34 | 10 | 10 |

The three further apps: 8 of 11 certain (7 before), no false report. The time is as before.

**Repaired:** 23 (two settings one letter apart are left to a person or stay open), 25 (`%NAME%` in a `.bat` file), 26 (both arms of a `?:`), and 17: a doubt now names the place that may set the name. The schedule of cause 15 is named beside the rule. A workflow that a scheduled one calls is read. Cause 18 is certain on the small apps, in a compose file, in a Dockerfile and in the list of a README.

**27. Another word in a file that starts the app is no proof yet (new, `is_proof` in `compare.rs`; please repair before the marker).** 19 correct apps were written for it. None is reported at `afa71ae8f`, nine are at `95e51a091`:

- **The name with `_FILE` behind it, and code that reads every such name (3 of the 9, and one older small app).** `MAIL_API_KEY_FILE` in the compose file, and

  ```python
  for name in list(os.environ):
      if name.endswith("_FILE"):
          os.environ[name[:-5]] = open(os.environ[name]).read()
  ```

  The same in Node with `Object.entries(process.env)`, and in a start script with `env | grep _FILE=`. This is the usual way to hand over secrets with Docker, so it stands in many real apps. With a helper `f"{name}_FILE"` it is quiet already. The note "the code sets settings without showing their names" stands right below the certain report. That note, or code that goes through all settings, has to keep the pair open. The control with nobody to read the file is certain, and rightly.
- **One block for two services (2).** `x-env: &env` with `MYSQL_ROOT_PASSWORD` or `POSTGRES_HOST_AUTH_METHOD`, used by the app and by the database. The name is for the image of the database. When a block is used by a service with a foreign image too, it proves nothing.
- **A service that is built from another folder (2).** `build: ./broker`, whose Dockerfile is `FROM rabbitmq:3` and copies no code of the app. It counts as the app because it is built here. What counts is whether its Dockerfile copies or starts the code that reads the name.
- **A Dockerfile on top of an image of the own company (1).** What that image reads isn't known. "An installed package may read it" has the right place for this already: for a person to decide.
- **Pydantic with `env_nested_delimiter` (1).** `MAIL_HOST_BACKUP` fills the field `backup` of `mail_host`.

**24 is only half repaired, and the same fault is still passed over.** `HF_TOKN` beside `HF_TOKEN` is found. `is_for_others` asks for `Near::Slip` only, so a name with the word of a tool still disappears without a line when it ends in `URI` instead of `URL`, has a word less or more, or has its words in another order. The same three with `MAIL_` are certain. When the code reads a setting with the same first word, the name is one of the app's.

**What still holds back point 2:** three of the four faults that are passed over are cause 16: renamed in the code, and the example keeps the old name. The other one is cause 24.
