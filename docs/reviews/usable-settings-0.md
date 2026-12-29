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
