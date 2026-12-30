Cloud review (Usable messages 2)
Head: 22c6f7e7e3a1432ab5cfdfb573d22be80fcfec97
VERDICT: CHANGES

# Messages, queues and web sockets: second review

The repairs are real. Nearly every cause that the first review named is gone on small apps, fields are compared where they weren't before, and on an unchanged real app the check finds three mistakes that nobody planted. On real apps I hadn't shown the author, though, only 16 of 40 faults are certain. The author's own practice apps give 43 of 51, so the check knows the ways of those apps better than those of others. A few causes stand behind most of the difference, and the first two below are small.

## The five points

| Point | Holds? | Measured |
|---|---|---|
| 1. No false report | **No** | 0 on nine real apps and their look-alikes. But 13 small correct apps are reported, see below |
| 2. At least 8 of 10 certain, the rest said with a true reason | **No** | 16 of 40 certain, 4 passed over |
| 3. Fewer than two "can't tell" per app | **No** | 25 lines on 9 apps, so 2.8 |
| 4. What isn't read is said | **Partly** | Much better. Two ways through the comparison still end without a line, cause 1 |
| 5. Time stays | **Yes** | The app with many translation files is back from 6.1 s to 1.7 s. An app of about 510,000 lines takes 5.4 to 6.3 s, at the start 4.8 to 5.0 |

## Real apps

The first six apps are those of the first review. Three are new to the reviews.

| | Six apps, first review | Six apps, now | Three new apps | All nine |
|---|---|---|---|---|
| Planted | 27 | 27 | 13 | 40 |
| Reported for certain | 10 | 11 | 5 | 16 |
| Can't tell, or left to a person | 11 | 14 (2 of them left to a person) | 6 | 20 |
| Passed over without a word | 6 | 2 | 2 | 4 |
| False reports, look-alikes and unchanged apps | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps, in lines | 15 | 17 | 8 | 25 |

Look-alikes: 26 and 12. In one app two real reports and one planted fault that were certain at an earlier commit are only "can't tell" now, cause 4.

## Correct code that is reported for certain

In the order of how often real apps are likely to have it:

1. **An error that may be a text or an object.** The server sends `str(e)` as the value, and the page has `if (e.response) ...; else if (e.message) ...; return e`, or `d.message || d`. The report: "value 1 is a text, and the receiver takes an object". Reading a field of a text gives `undefined` and breaks nothing. When every field is asked for and the whole value is used after that, a text is meant to be possible. It is hidden in one of the real apps now, only because its library isn't recognised (cause 2). **So repair this one first.** Checked with `if` and `else if`, with a destructured value, and with `||`; with `typeof` it is quiet.
2. **A promise around `emit`:** `(name, data) => new Promise((resolve) => socket.emit(name, data, resolve))`. "Value 2 is a text, and the server takes a function". `resolve` belongs to the inner function, but it gets the first value of the call of the outer one. Three ways of writing it are reported. With `(res) => resolve(res)` it is quiet.
3. **Two places joined because they are spelled the same** (`FEWEST = 4` in `own_functions.rs`). A menu, a reducer or keys with four of the words that the page sends to somebody else's server: four small apps, all four reported. The first look ahead has the details. A road from the connection to the place that asks would be a proof, the words alone are not.
4. **Another object with the same key as a kept connection:** `people.get(id).socket` and `printers.get(id).socket`. The table has to count, not only the key.
5. **Something of the app adds a field on the way:** an object around the connection in Python, and for BullMQ a function around the handler that sets `job.data.trace` before it calls the handler. "No sender gives it" is true, but the field is there.
6. **Pydantic settings that stand elsewhere** (`model_config = CAMEL`), and `computed_field` imported under another name. The text of the line is searched for words. What isn't written out there isn't known.

The rest is quiet: 37 of 41 new cases for answers, kept connections, models and chains, and 20 of 21 for BullMQ. Five published packages with BullMQ have no report.

## Why faults aren't certain

Each cause was tried alone on a small app or on a changed copy.

1. **Two ways that end without a word.** When one more sender may exist that isn't known, and none of the known senders gives a field, then
   - a field that is only **asked for** (`if (d.message) ...`) gets no line at all, and
   - a field that is read **under a condition of the message** (`if (d.success) show(d.operation)`) gets none either.

   The pair then counts as "agree". In `look` of `fields/compare.rs` these are the returns after `!nobody` and after `When::ByMessage`. Both need at least the line "the code does not show whether a field that is read is sent". When the known senders give a field beside it that nobody reads, it is nearly a proof.

   **Why another sender "may exist":** because of uses of the Python connection that send nothing: `socketio.store` (a field of the app's own), `socketio.server` to count who is there, and `hasattr(socketio, "shutdown")`. Each one keeps every message of the app open. Without these lines, that app goes from 3 certain reports to 5, and one that was left to a person is certain too. A use of the connection matters only when it is handed on to code that isn't shown, or when the method may send.
2. **The library under a name of the app's own.** `import { io } from "socketio"`, with an alias in the settings of webpack, Vite or TypeScript. The whole browser side isn't seen, 38 messages stay open, and the reason ("the name also stands here, and this is not read as a sender or a receiver") doesn't lead anybody there. With the real name in place, the copy with the planted faults goes from 0 certain reports to 5, and one of the 5 is the false report 1 above. An alias for a library stood in the settings of a small app and wasn't used either. Where no settings show the alias, a file that calls `io("/x")` and then `.emit` and `.on` with names that the server has is good evidence.
3. **A function of the app around the handler in Python.** `@socketio.on("run")`, below it `@needs_login(store)`, which hands on `*args, **kwargs`. The fields aren't compared, with or without a value for the decorator. For Celery a decorator like this is read already. It is the usual way to protect a socket, so it stands in most Python apps with a login.
4. **A message that is kept and sent later.** `waiting = json` when the connection is closed, and `socket.send(waiting)` when it is open. It counts as "a name that is put together at run time" and keeps every message to the server open. The variable only ever holds messages that are already known. Without this one line, that app has 3 certain reports instead of 0. Its other faults hang on the next cause.
5. **A function of the app that takes the connection:** `sendObj(id, data)` calls `send(clients[id].ws, JSON.stringify(data))`. The connection in the table is read now, but not when it is handed to a function as a value. The reason given on the small app, "the code does not show the program at the other end", isn't true.
6. **A task name that nothing has, in the app's own package.** It stays "may belong to another package", because the last part of the name stands somewhere in the **text** of that file, here inside the longer name of another function (`text.contains(function)`). Only a `def` of that name should count.
7. **A type inside a message, behind the app's own way of sending.** Two faults in fields and one in a type are only met by name. The same on a small app is certain, so it is the way there that isn't followed.
8. **A listener that is a prop counts for the whole repository.** `has_handler("onClose")` is true when any file of the repository has such a prop. Two real reports in a published package are lost by this, without a line. Named in the first look ahead, still open.

## What to do first

1. The false reports 1 and 2, because repairing cause 2 below brings the first one to light in real apps.
2. Causes 1, 3 and 6: small, and each hides faults in every app that is written like this.
3. Causes 2, 4 and 5: they keep whole apps open, so they also decide point 3.
4. Then measure again on apps that no test was written from.

## Not checked

The test suite and clippy were not run again here. Of the 40 faults every line of the program was read by hand; "can't tell" is counted generously, also where the reason is wrong (causes 4, 5 and 6). The small apps show what the check does with a way of writing, not how often it occurs. The apps are packages from public registries, so files of their repositories can be missing, such as the settings of a build tool.

## A look between, `1d25794fa`

No verdict, because nothing is marked as ready. The commits after marker 2 were measured on the same nine apps and on all small apps.

| | Marker 2 | `1d25794fa` |
|---|---|---|
| Reported for certain, of 40 | 16 | 19 |
| False reports on real apps | 0 | 0 |
| Correct small apps with a report | 13 | those of kinds 3 to 6 above. Kinds 1 and 2 are quiet in every way that was tried |
| Certain reports that got lost | | none, once the next point is left aside |

**Cause 2 is repaired and is worth what it promised:** the app with the library under its own name now has 49 pairs that agree, where it had 2, and three planted faults that nobody could see are certain. Its false report did not come to light, because kind 1 was repaired first. Cause 1 is better: one more fault is certain, and the uses of the Python server that send nothing keep nothing open any more. Handlers behind a login (cause 3) are compared.

**One new mistake, please repair it before the marker.** A `package.json` with both packages on one line switches off everything about Socket.IO on the server:

`"dependencies": { "socket.io": "^4", "socket.io-client": "^4" }`

`named_in_settings` in `alias.rs` takes the last key before the library. Here this is the package beside it, so `socket.io` counts as another name for the client. Every message then ends in "this use of the library is not followed", at `new Server(...)`. It is the same with `globals: { "socket.io": "io", "socket.io-client": "io" }` in the settings of a build tool. With one package on each line it is right. Two things would help: between the colon and the library there may be only a quote, a path or a call, no comma; and a package that the repository asks for by itself is never another name for this one.

**A reason that isn't true:** a task name that nothing has is now said to be a name that "also stands here", at a place that puts together `f"package.{name}"` and only compares it with a list. Nothing is started there, and the place of the start itself isn't named any more. The `def` rule (cause 6) works; this text built for another purpose takes its place.

## A second look between, `49b239044`

No verdict, because nothing is marked as ready.

| | `1d25794fa` | `49b239044` |
|---|---|---|
| Reported for certain, of 40 | 19 | 20 |
| False reports on real apps | 0 | 1 app, 2 reports, both also on the unchanged app |
| Time of the app that takes longest for its size | 3 s | 10 s |

**Repaired:** the correct small apps of kinds 3 to 6 are quiet now: the same words in a menu or a reducer, another table with the same key, fields that are added on the way, and settings of a model that stand in another file. Cause 8 is repaired and brings two true reports back in a published package. A message that waits in a variable or a list is compared, and a function that gets a kept connection is followed. One more planted fault is certain through this.

**Three things to repair before the marker.** The first is from the look before and is still there: with `socket.io` and `socket.io-client` on one line of `package.json`, nothing of the Socket.IO server is followed. The other two:

1. **A field that is read before the kind of the message is looked at (point 1, a false report on a real unchanged app).**

   ```js
   const msg = JSON.parse(event.data);
   const view = panels[msg.view];
   switch (msg.type) {
     case "PAGE": view.show(msg.rows); break;
     case "USERS": list(msg.users); break;
   }
   ```

   Only messages that belong to a panel send `view`. For `USERS` it is `undefined`, the look-up gives nothing, and that branch never uses the result. The report "`view` is read, and no sender gives it" is made for every kind without the field. It isn't new in this commit: small apps show it at `1d25794fa` too. It comes to light because more senders are followed now. Three ways of writing it were tried (a look-up, a function that gets the field, a destructured value), and all three are reported. A field that is read ahead of the branches is needed by a kind only when the branch of that kind uses what was made of it. Otherwise it is "can't tell" at most. When **no** kind sends the field, the certain report is right and should stay: the control for this is found.

2. **Time (point 5).** Since `d72f02178` one app needs 10 seconds where it needed 3, and a component library 2.3 where it needed 1.1. Samples of the running program all stand in the same place: `asked` in `own_functions.rs` calls `has_words_of_its_own` for each `switch` and each comparison of the repository, that calls `runs_of`, and that searches all other files for a mention of the function (`reach.rs`, `mentions`). Two ways out: ask only for the places whose names are among the names that are sent on an open road, which is known after the ends are read, and keep the answer for each function.

**Smaller:**

- **Cause 4 is half repaired.** A text that is kept in a variable or in `this.waiting` is followed. Kept in a field of another object, `app.waiting = json`, it still counts as "put together at run time" and keeps every message to the server open. `Keeper::Field` takes only `this`. This way of writing holds the most messages in the real app that has it.
- **A wrapper around the connection in Python that adds a field makes the whole message open.** After `data["at"] = now()` in a class of the app, a field that neither the sender nor the wrapper gives was certain before. Now it is "can't tell". What the wrapper adds is known here, so the rest could still be compared. That is the careful side, and no correct app is reported any more.
- One more line on one real app: a message whose name also stands in another file is open now where it agreed before.

### `7917333bc`, one commit later

21 of 40 are certain now. The mistake with two packages on one line of `package.json` is repaired in all four ways that were tried. A task name that nothing has is certain, because a name that is only compared no longer stands for a start. No small app and no real app changed otherwise. **Still to repair before the marker:** the field that is read before the kind is looked at (2 false reports on one real app), and the time (10 seconds for the app that took 3).

## A third look between, `5ba655d69`

No verdict, because nothing is marked as ready.

| | `7917333bc` | `5ba655d69` |
|---|---|---|
| Reported for certain, of 40 | 21 | 21 |
| False reports on real apps | 2, on one app | **0** |
| Time of the app that takes longest for its size | 10 s | **3 s** |
| Certain reports on 99 unchanged packages | 21 | 19, the two false ones are gone |

**Both points of the last look are repaired:** the field that is read before the kind is looked at (all three ways of writing it, and the controls are still found), and the time. A receiver that hands the message on is followed now, and on small apps this works very well: a table of handlers, a reducer, a state, a hook, a function that a component gets. All seven faults of this kind are certain, where none was before. On the real apps here it changes nothing yet.

**But it brings a new and frequent false report, please repair it before the marker.** Of 32 correct small apps for receivers, 6 are reported, and none of them before this commit. Each has **a way for all other messages**, and it does real work there:

```js
(handlers[msg.type] ?? other)(msg);                         // "sent, and nothing receives it"
(handlers.get(msg.type) ?? handlers.get(ANY))?.(msg);       // the same
(handlers[msg.type] || handlers.default)(msg);              // "`default` is received, and nothing sends it"
handlers.get(msg.type)?.(msg); handlers.get("*")?.(msg);    // "`*` is received, and nothing sends it"
this.emit(m.type, m); this.emit("*", m);                    // the same
```

`or_nothing` in `behind.rs` keeps the left side of `||` and `??` and forgets the right one, and it is used for the function that is called as well as for lists. When the right side is a function, or the table under a fixed name, every message reaches it. Then nothing is "sent, and nothing receives it" any more, and a fixed name that the table is asked with is no name of a message. The same goes for a second call beside the first. An `if (f) f(msg); else rest(msg);` is read rightly already: quiet when the rest does something, certain when it only logs. The ways above should work like it. *(Corrected: my first list had the `else` in it, with a rest that only logs. That report is right.)*

**Faults without a line:** in a class whose table is also changed in a way that isn't read (`off` with `filter`), a message that nobody handles counts as "agrees". The table isn't complete, so "can't tell" with that reason belongs there. A wrong name in the same table is certain, and rightly.

**Python, 20 correct small apps, 4 reported.** Nested models, functions that `yield`, and parts set after the message is made are compared now, and most of the hard cases are quiet (an alias, a computed field, a serializer of the inner model, two returns). Reported are

- a message whose **inner part** is changed on the way: `m["order"]["nick"] = ...` in the function that sends it, in a helper, or in the loop over what is yielded. One of the three was reported before too. A change of the message itself is known already, a change one level below isn't;
- `@field_serializer("order")` in the outer model. It replaces what the inner model gives.

**Can't tell, with a reason that isn't true:** `data["type"] = type; send_json(data)` with `**data`, and `send_json(await q.get())` without a name between. Both say "a name that is put together at run time". With a name between, the queue is followed.

**Small:** in one report the same place is named twice (`x.js:389, x.js:389`), and the pair is counted twice. A message that the page itself hands to its reducer (`dispatch({ type: "RESET" })`) is "can't tell", though its sender stands there.

### `4d15907b9`, one commit later

21 of 40 certain and no false report on the real apps, as before, and the same times. Receivers in Python are followed much further now: tables, a register with a decorator, `getattr`, `match`, and the fields of a model made from the message. Six of seven new faults are certain, where two were. Again the small apps show false reports that came with it, **9 of 29 correct ones**:

1. **The way for all others, in Python:** `ON.get(kind, other)`, `getattr(self, f"on_{kind}", self.on_unknown)`, `ON.get(kind) or ON["*"]`. It is the same cause as in JavaScript. With `getattr(self, "on_" + kind)`, also every other method that begins with `on_` counts as a kind, so `on_unknown` is "received, and nothing sends it". A method that is named elsewhere, or is the second value of `getattr`, is none. A "received, nothing sends it" for a name that only a common start of methods gives is no proof anyway.
2. **What the model asks for is given beside the message:** `Pay(**msg, at=now())` reports `at`. The values that stand in the call are known.
3. **A model that fills in fields first:** `@model_validator(mode="before")`. An own `__init__` is quiet already, and this belongs to the same group, also `field_validator(..., mode="before")` and the `root_validator(pre=True)` of the older version.
4. **`Optional[str]` without a value** is needed only since version 2 of Pydantic. With `pydantic<2` in the requirements it isn't.
5. **`field(init=False)`** of a dataclass is never given.
6. **Two shapes of one kind in `match`:** `case {"type": "pay", "code": c}` and below it `case {"type": "pay"}`. The first one just doesn't fit. A field in a `case` is asked for, and it is needed only when no later `case` takes the message. In the same app a field of the `case` for another kind is reported for this one as well.

**What would help most on real apps:** a table that stands in a file of its own, with the receivers in others (`from app.table import on`, and the same with an exported `Map`). It is the usual reason to have such a table. All of its messages are "can't tell" now, right and wrong ones.

### `bea387943`, six commits later

A real step. **The false reports of the last two looks are gone**, in JavaScript and in Python, and each kind of fault beside them is still found. On the real apps **22 of 40 faults are certain** (21 before), and no report on them is false. One unchanged app has two new certain reports. Both are right: the server has two branches that nobody sends anything to. That name was "put together at run time" until now, and is read out of `CREATE_${isFile ? "FILE" : "FOLDER"}`. The slowest app needs 6.3 seconds instead of 5.8, one small app 1.4 instead of 0.6. 99 further packages: only that one app changed.

62 new small apps, 40 correct ones and 22 with a fault: **1 false report, 17 faults certain, 2 left to a person, 1 can't tell, 2 without a word**.

1. **False report: a kind that is changed before it is sent.** `data = {"type": "draft", ...}; data["type"] = "paid"; send(data)` reports `draft` as sent. When the second line always runs, only the last name is sent. With an `if` around it both are, and that is read rightly.
2. **Hidden: a field that is taken out again.** `data.pop("nick")` or `del data["nick"]` before sending counts as "agrees". The field is gone when it always runs, else it can't be told.
3. **Hidden: a second call for all others that nothing listens to.** `emit("*", msg)` takes every message only when something is registered under `*`. Without one, a message that has no receiver counts as "agrees". `handlers.default` in the same position is right already.
4. **A model from a union** (`TypeAdapter(Union[Pay, Note])` with `discriminator="type"`) is "can't tell" for all its messages. It is the usual way in newer Python code. Also open, and less frequent: `defaultdict`, `ChainMap`, a `dict` with `__missing__`, `{ ...paid, ...note }` of tables from two files, `{...} | {...}`, `**p` where `p` is written a line above, and `send(kind, **data)` as a method of a class.

**One thing to decide, and it counts for point 2.** A mistyped name is the most frequent fault of all, and it is the one kind that isn't reported for certain. `REFUND` against `PAID` is certain on both sides. `PAYD` against `PAID` is "for a person to decide". But the two sides are proven in the same way: one is sent and nothing receives it, the other is received and nothing sends it. The likeness is one more sign for a fault and no doubt about it. The doubt in the code ("one name with a mistake in it, or two names") is only whether it is one fault or two. My advice is to report it for certain, with the same sentence about the likeness. It hides nothing. It should stay with a person when one of the two sides is open for another reason. *(The names of my faults were chosen before I knew this rule, so I can't say that it costs much on the real apps. In small apps it costs every mistyped name.)*
