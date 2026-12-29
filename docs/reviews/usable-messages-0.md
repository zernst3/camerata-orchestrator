Cloud review (Usable messages, start)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
Counts only, no verdict. At the end: a look ahead at a later commit, before the first marker.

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

## A look ahead, before the first marker

No review and no verdict: nothing was marked as ready, and the author still works on window events. The same six apps ran with `059cb8bc0`.

| | Start | `059cb8bc0` |
|---|---|---|
| Reported for certain, of 27 | 0 | 8 |
| Can't tell, or left to a person | 9 | 10 |
| Passed over without a word | 18 | 9 |
| False reports, look-alikes and unchanged apps | 0 | 0 |
| Can't tell on the unchanged apps, in lines | 30 (5 per app) | 13 (2.2 per app) |
| Can't tell on the unchanged apps, single messages as the program counts | 205 | 64 |
| Time for the app of about 130,000 lines | 1.1 s | 1.1 s |

Every certain report on the unchanged apps was checked in the code. All are real: a message with one end only, and an object where a list is needed.

Every cause from 1 to 3 was tried again on small made-up apps.

1. **`msg = JSON.parse(msg)`.** When the receiver puts the parsed message back into its own parameter, its branches are not read. The line then says "the inspected code has no other side at all", which is not true. With `const msg = JSON.parse(raw)` everything is found.
2. **A connection that is kept in a table.** `clients[id] = { ws }` and later `clients[id].ws.send(..)` in a helper is not read as a sender, so no field of those messages is compared. Causes 1 and 2 together keep one whole app open, with every message it has.
3. **`delay_on_commit` of Celery** (its own call for Django) is not read as a start of a task, and no line says so. The same call with `.delay` is found.
4. **Vue component events and window events** are passed over without a word. If they stay out, the coverage line has to name them.
5. **A message that is passed on under the same name** (from Python to the page, and there as a `CustomEvent`) loses its fields at the first stop. No line says so.
6. **Fields made by a method of the object** (`toJSON`, a model): in a small app it is "can't tell", in a real one nothing is said.
7. **A type inside a message whose fields are renamed:** in a small app it is found, in a real one with other uses of the message (it is handed on whole, or built in several steps) nothing is said. One line "the message is handed on whole" is enough where it can't be read.
8. **A missing callback inside `try`:** the sender leaves one value out, so the callback stands one place too early. The line says "the code goes on without it", but it calls the missing callback. In a small app it is found.
9. **The lines are long.** One line can name twenty files. A reader can't see which one matters.

### A second look, `5e37a4796`

Still no verdict. Of the 27 faults, 10 are now certain (8 before), 11 are "can't tell" or left to a person (10), and 6 are passed over (9). There is still no false report. Causes 3 and 4 are done: `delay_on_commit` and component events are found, and window events are left to a person. One more app got five new certain reports about component events in its unchanged code. All five were read by hand and are real: a parent listens to an event that the component never sends.

**New cause, the time.** One app with many translation files takes 6.1 s. The start took 1.8 s, and `059cb8bc0` took 3.1 s. Without its `.po` files the same app takes 1.7 s. So those files are searched for the names of messages, and every new kind of message makes that search longer. In another app one such file is too large to read, and 21 messages get that as their reason, which is not true for them. Files that only hold translated text (`.po`, `.pot`) can be neither a sender nor a receiver. The branch for settings already leaves them out.
