Cloud review (Usable settings, start)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
Counts only, no verdict.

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
