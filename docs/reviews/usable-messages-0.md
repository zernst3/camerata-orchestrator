Cloud review (Usable messages, start)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
Counts only, no verdict.

# Messages, queues and web sockets: the start

Measured with `ends_count` as built from `claude/comparisons-base`, on six real open source apps the authors have not named. The expected answer for every planted place was written down before the first run.

| | Number |
|---|---|
| Apps | 6 |
| Planted faults | 27 |
| Reported for certain | 0 |
| Can't tell | 9 |
| Passed over without a word | 18 |
| Correct look-alikes | 26 |
| False reports, look-alikes | 0 |
| False reports, unchanged apps | 0 |
| Can't tell on the unchanged apps, in lines | 30, so 5 per app |
| The same in single messages | 205, so 34 per app |
| Time for an app of about 130,000 lines | 1.1 s |

| App | What it uses | Faults | Certain | Can't tell | Passed over | Can't tell, unchanged: lines (messages) |
|---|---|---|---|---|---|---|
| 1 | Socket.IO, Vue events | 6 | 0 | 2 | 4 | 3 (55) |
| 2 | Flask with Socket.IO, scripts in the page | 6 | 0 | 1 | 5 | 10 (41) |
| 3 | Socket.IO with a `type` inside one message | 4 | 0 | 0 | 4 | 17 (109) |
| 4 | Plain web socket, JavaScript at both ends | 4 | 0 | 4 | 0 | 0 |
| 5 | Plain web socket, Python to the browser, window events | 3 | 0 | 2 | 1 | 0 |
| 6 | Celery | 4 | 0 | 0 | 4 | 0 |

## How it is counted

- **Can't tell:** a line names the place, its file, or the code that keeps it open, with a reason that is true for it. In app 1 the two faults show only as a higher number in a line that names that code, not the fault. A plain web socket named as "not read" counts here, which is generous.
- **Passed over:** no line has anything to do with the fault.
- **Kinds of faults:** a name changed at one end only, a field under another name, a field that one of several senders leaves out, an argument left out, a component event and a window event renamed, a `type` without a branch, a task with a wrong name, with an argument too few, too many or unknown.
- **Kinds of look-alikes:** renamed at both ends, a name from a constant, a payload built step by step, with `**` or spread, a field with a default or behind a question, a table of handlers, a loop over names, a small helper in between, a task called by name or as a signature.

## What stands out

- Fields and arguments are never compared, so 13 of the 18 passed-over faults are of that kind.
- Celery is not read, and no line says so. Point 4 of "usable" needs that line.
- The same is true for window events, for component events, and for a `type` inside a Socket.IO message.
- In app 1, one call that is not read makes nearly every open end "can't tell".
- In apps 2 and 3, most "can't tell" lines are about `.on(` and `.emit(` of other objects: page elements and other processes. They are no messages at all.
- In app 2, one open end gets the reason "it could not be read as text" with a binary translation file that doesn't hold the name at all. That is not its true reason.
- The apps are source packages from a package registry. Such a package can leave out files of the repository.
