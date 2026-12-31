# Messages: what is sent and what is received are compared (#1808)

Approved by Engineering. Slices 1 to 3, 5 and 6 are built and connected behind a switch that is off (`three-comparisons.md`). It reports under `ARCH-MESSAGE-BOTH-ENDS-1` ("the rule"). `client_server/`, `extract/` and `model_calls/` stand in `crates/checks/src/`. **In short:** code reads both sides, one small reader for each library. No agent writes a list. Supabase broadcast, Inngest, Socket.IO (also a server in Python) and BullMQ (also in NestJS) are read. The answers to the four questions are at the end.

## 1. One form that knows no library

**An end** is one place that sends or receives:

- **Side:** sends or receives. **Road:** which ends can meet at all, for example "BullMQ" or "Socket.IO, server to app". Each direction is a road of its own.
- **Channel and name**, each a list of pieces: text, one unknown word, or anything. `order.*` and `` `order.${kind}` `` are the same kind of value. A message without a name has the name "anything".
- **Other end:** in the code, the library itself, or outside, with the reason. **Handler:** where the message goes. **Place.** **Proven:** whether the code shows that the end belongs to the library. A socket out of a React context doesn't. Such an end can be the other end of something, and is never a fault itself.

**Not read:** place, reason, and what it may hide: a side, a road and a pattern for channel and name. `emit(kind)` hides every name on its road, `` emit(`order.${kind}`) `` only those that begin with `order.`.

The comparison sees only this form. Two ends meet when road, channel and name fit. Each end gets one result: met, silent (right without another end), difference, or not compared with a reason.

**Other texts:** a name without another end is searched in every text that wasn't read as an end: files in any other language, settings, scripts, SQL, and read code that does something else with it, also through a constant (`useEvent(EVENTS.paid, show)`). Where it stands, nobody can tell. No list of languages or libraries decides that. Capitals and signs don't matter in the names of functions (`on_order_paid`), and a name that is put together from the same beginning (`f"order:{kind}"`) counts. A plain word like `paid` counts in sentences only between quotes. For BullMQ and Supabase the queue or channel is enough. Installed packages, tests, types and what only goes to `console` don't count. A channel that is made for each record (`` `topic:${id}` ``) is searched by its fixed part, so a trigger with `'topic:' || new.id` means "can't tell". The fixed part counts only where the text may send or receive: not as a key of a store or of a page's queries, not in an access rule (`message_ends/mentions/sending.rs`). Such a text hides nothing. Because it may send after all, the difference is for a person to decide and names the place. Only an access rule and an attribute of a page's own element, which can't send, leave it firm. Two loose ends on one channel with nearly the same name stay a difference for a person, whatever text names the channel.

**What only looks like the name:** in `package.json` only the commands under `scripts` count, because a queue is often named like the project. A table of the database (`db.from("orders").select()`, `from "orders"` in SQL) and the label or a line of a log are no other end. A log is known by its use: everything that is done with it is writing lines.

**Prose:** a comment, a document or a changelog runs nothing, so it hides nothing. A name that stands only there is a difference, held for a person, with the repository and the line of the text. In a file that isn't read, a comment counts as one when it begins its line.

**On paper, RabbitMQ from Python (`pika`):** the channel is the exchange, the name is the routing key. `queue_bind` and `basic_consume` together are one receiving end, `*` and `#` are "one word" and "anything". A queue that is consumed and bound nowhere in the code hides receivers on every exchange. `x-dead-letter-exchange` is a sending end whose other end is the library.

**On paper, server-sent events:** the channel is the address (`/api/orders/{}/events`), the name is the `event:` line, or `message` when there is none. The app's side is `new EventSource(...)` with `addEventListener` or `onmessage`. This finds a well-known fault: the server writes `event: progress`, the app has only `onmessage`, and nothing arrives.

**What this changed:** two kinds of wildcard, "the library" as an end and patterns for the channel are in the form from the start. So neither library changes the comparison.

## 2. Who reads

| Part | There | Missing |
|---|---|---|
| JavaScript, TypeScript | `client_server/syntax`: names across imports, which package a value comes from, who uses it. `client_server/text.rs`: text with unknown parts, constants. Both are open to the whole crate | Every use of a queue or socket accounted for (`message_ends/code/`); the names a function tells apart, as in `switch (job.name)`, `if`, a table (`message_ends/branches.rs`) |
| Python | The syntax tree; the file a module name leads to (`extract/resolver.rs`) | Where a Socket.IO server or client goes and which names it gets, across files (`message_ends/readers/python.rs`). It reads no more than that. When general names across files exist in `extract/`, it can use them |
| Everything else, also `.vue`, `.svelte`, `.astro` | Nothing | Searched for the names and for what the read code gives away (section 1, "Other texts") |

**Code reads both sides**, exactly and free. **An agent's list would be needed** for a home-made protocol, an outbox table with a kind in each row, senders in SQL and other languages. These stay with the agents, who look for the rule today. The proof shop's one planted case of this rule is such an outbox, so this comparison won't find it.

## 3. What is a fault

A difference needs two things: no "not read" may hide the other end, and the same road has at least one end on the other side in the inspected code.

| Case | Result |
|---|---|
| Sent, and nothing receives the name | Difference |
| Received, and nothing sends it, or only a test does | Difference |
| The name stands only in a comment or a document | Difference, held for a person, with that line |
| Both, and the names differ in a letter or two | Two differences, linked. They may be one mistake or two (`cell.lock`, `cell.unlock`), so a person decides |
| Sent, and the only Inngest function for it is in no list that `serve` gets, while all these lists are whole | Difference, linked to that function |
| Sent and received on the same side of a socket | Two differences, linked: the row names the listener that stands on the wrong side |
| A field is read without a fallback, every sender's list is whole and none sends it | Difference. When only some senders leave it out, or a list isn't whole: "can't tell" (section 7) |
| A field is sent and never read | Silent |

**Correct, and silent:**

- Several receivers, a receiver for all names (`onAny`, a worker that never asks for the name), a pattern that fits, a shared constant.
- What the library sends itself: `connect`, `connection`, `disconnect`, a worker's `completed` and `failed`, Inngest's own `inngest/...` events. Each reader has its own list, taken from the library's code. Socket.IO's app side sends `reconnect`, `ping` and `error` itself only up to version 2, so the version in `package.json` decides, and without one nobody can tell.
- Receivers that don't look like one: Inngest's `waitForEvent` and `cancelOn`. Senders that don't look like one: `addBulk`, flows, schedulers.
- A dead letter queue, also one that nobody reads: every job in it comes from an error path (`failed`, `error`, `catch`), also through a helper. It stays in the results with that note. Once a worker reads it, it is compared like any other.
- An old name beside a new one with the same handler, while the new one is sent. The rule's own fix asks for this during a rename.

**Not compared, with the reason:** a name that also stands in another text; everything a library could serve when a use of one of its packages isn't followed (`class Mail extends bullmq.Worker`, `WorkerPro`, a class with `@Processor` that has no `process` of its own); a name built at run time that could fit; a name that a helper gets from its callers, when an unread file, a skipped folder or another repository mentions the helper; the same for the connection itself; a message on one of several channels that are handed to one function or class, because only its callers know which goes where; the other side has no end in the code at all; the client goes somewhere the reader can't follow; the processor is a file path that can't be found; database changes in Supabase Realtime (the database sends them, and its list of tables can be changed in the console); an Inngest function that also runs on a schedule or is started directly by another one; an Inngest event whose first word (`stripe/`) no sender in the code uses, because a webhook set up at Inngest may send it; a file that wasn't given; a limit. With several servers on one road, a name must be missing on all of them.

**Only a note:** Pusher, Bull, server-sent events, messages between windows, emitters inside one process and Angular outputs have no reader. Where the code uses them, the results say that their messages are not read. This list decides no result.

**What a person reads:** the rows, and one line for each cause of "can't tell", never one for each message: the cause, its file, the number of messages behind it and the places. Two differences that look like each other's other half are one row. `notes()` gives the causes and `Comparison::rows()` the number of rows. A note is never a row.

**NestJS:** `@InjectQueue("mail")` is a queue when a module in the files registers it (`BullModule.registerQueue`), and every use of the field is accounted for. A class with `@Processor("mail")` that says `extends WorkerHost` is a worker, and its `process` is read like any worker's function. Without the registration its ends can be the other end of something and are no fault themselves.

**A server in Python** (`python-socketio`, Flask-SocketIO): every use of the server object is followed through names, imports, parameters and fields. `on`, `event`, `emit`, `send` and a namespace class give ends, `*` takes every name. A use that isn't one of the known forms may take and send any name, so nothing is compared with that side. When all are known, a name the server doesn't have is a difference. The name in a helper (`async def tell(event, data)`) is what its callers give it. When not every caller is known, it is also one put together at run time. A name that a function, a loop or a class around it sets or takes is not the constant of the file with that name, and nobody can tell what it is. The same goes for the name of the server: what such a function sends or receives is no end, only a possible one, so it agrees with nothing.

## 4. Slices

Switch: `CAMERATA_FEATURE_COMPARE_MESSAGES`, off by default. All code is new, in `crates/checks/src/message_ends/`.

| # | What | Planted fault | Correct twin |
|---|---|---|---|
| 1 | The form and the comparison, with lists written by hand | Each difference in section 3 | Each silent and each "not compared" case; the results add up |
| 2 | Supabase broadcast and Inngest, one reader each | A renamed event each; an event that nobody receives; a function that nothing starts | `waitForEvent`, `cancelOn`, both ways to write a trigger, event `*`, a helper that sends |
| 3 | Socket.IO, both directions | The server emits `order:paid`, the app listens to `order:payed`; the app emits a name that only the app listens to | `onAny`, namespaces, own events, a listener in a hook, a class around the socket |
| 4 | Fields: waits until the owner approves the sentence in the rule. The comparison has none until a reader fills it | The function reads `userId`, every sender sends `user_id` | A fallback, a spread, two senders |
| 5 | An example program that prints both lists and all results for a folder, for the operator only | A small app with four faults | The same app, correct: no difference |
| 6 | BullMQ | A job `send-reciept`, the worker knows `send-receipt`; a queue without a worker beside one that has one | The same through a constant, a worker for all names, `addBulk` |
| 7 | Joining `Ends`: second look and rows | Stored answers | Switch off: every prompt and the saved report stay the same bytes |

**The smallest part that finds real faults is slices 1 to 3.** Since then fields, Celery, plain web sockets with a `type` in the message, events of components and events of the page are read too (section 7). Not read so far: server-sent events, Supabase queues, RabbitMQ. Of Python, Socket.IO, web sockets and Celery are read.

**Outside my folder** I need one line in `crates/checks/src/lib.rs` for the module. Slice 7 waits until the shared `Ends` (`crates/server/src/two_ends/`) is merged. It also needs the switch and one call in the inspection. The switch is registered there, because nothing runs before. Nothing changes in `client_server/`.

**Cost:** reading costs no tokens. From slice 7 on, one second look for each 20 differences begun.

## 5. Correct code that could still end as a problem

1. **The other end lives elsewhere.** A second worker in a repository that isn't inspected, a mobile app or an admin page uses the same queue or socket. One receiver in the inspected code makes the road look complete, and code can't see the rest. The second look asks for signs of it, and the row names the repositories that were read.
2. **A helper hides the end.** `useSocketEvent("order:paid", show)`, a loop over a table of handlers, a gateway in NestJS. The reader must account for every use of a client. One it can't explain makes the road "not read", so the risk is a use it explains wrongly. Slice 3 tests each of these three: the first is read, the other two make the road "not read".
3. **The branch on the name is read wrongly.** A worker checks two names and hands the rest to another function, or a `default` does real work. So the worker's function is walked as if it got a name that nothing in it mentions. Does it visibly do nothing then, it takes the names it mentions. Does it work all the same, it takes every name. A function that never looks at the name takes every job, also when it waits for a result first. Does it look at the name after `const made = await report(job.data)`, nobody can tell: that may be the work itself. Anything else the walk can't follow means "can't tell" too.

4. **Another language takes every name.** A program in PHP or Ruby that takes every message names none, so nothing shows that it receives this one. In Python `@sio.on("*")` is read. For queues the name of the queue is enough.

## 6. Open

**What I don't know:** how many real apps end as "not compared". One `emit(name)` in a helper silences its road. `cargo run -p camerata-checks --example message_ends_count -- <folder>` counts this, with the share of ends where nobody can tell and the lines a person has to read, before anything reaches a client.

**Answers from Engineering:**

1. **Fields:** the rule's text gets a sentence about them once the owner approves the change. The order of 2026-12-29 to work on this check until it is usable starts with the fields, so they are compared since round 2. The sentence is under "For the owner".
2. **No end at all on the other side:** "not compared".
3. **An old name with the same handler** as one that is sent: silent.
4. **The order:** the inspected apps are mostly built on Supabase. So Supabase broadcast and Inngest come before Socket.IO, and BullMQ is slice 6.

## 7. Until it is usable

From 2026-12-29 on this check is measured on real open source apps and repaired until it reaches the five points of `docs/plans/2026-12-29_comparisons-until-usable.md`. The apps are called "app 1", "app 2" here.

**How it is measured.** This environment can't clone other repositories, so the apps are the source packages that their makers put on a package registry. Such a package can lack files of the repository. The faults are planted by a script that checks that each edit fits exactly once, and the expected answer is written down before the run.

| Round | Apps | Faults | Certain | Can't tell | Without a word | False, look-alikes | False, unchanged | Lines "can't tell", unchanged |
|---|---|---|---|---|---|---|---|---|
| 0, before any repair | 10 | 22 | 0 | 11 | 11 | 0 of 14 | 0 | 62 on 10 apps |
| 1, connections and names | 10 | 22 | 7 | 2 | 13 | 0 of 14 | 0 | 15 on 5 apps, the other 5 use what isn't read yet |
| 2, fields inside a message (Socket.IO) | the 5 with Socket.IO | 14 | 14 | 0 | 0 | 0 of 6 | 0 | 20 on 5 apps |
| 3, Celery tasks | the 4 with Celery | 5 | 5 | 0 | 0 | 0 of 2 | 0 | 4 on 4 apps |
| 4, plain web sockets | 10 | 28 | 26 | 1 | 1 | 0 of 15 | 0 | 16 on 10 apps |
| 5, a type inside a Socket.IO message | 10 | 32 | 28 | 3 | 1 | 0 of 17 | 0 | 21 on 10 apps |
| 6, events of components and of the page | 10 | 38 | 34 | 4 | 0 | 0 of 19 | 0 | 22 on 10 apps |
| 7, four more apps, first run | 4 | 13 | 6 | 2 | 5 | 0 of 4 | 0 | 5 on 4 apps |
| 7, all apps after the repair | 14 | 51 | 41 | 6 | 4, see below | 0 of 23 | 0 | 27 on 14 apps |
| Review 1, faults of the reviewer | 6 | 27 | 10 | 11 | 6 | 0 of 26, and 24 of 56 small made-up apps | 0 | 15 on 6 apps |
| 8, own functions, and the repairs of review 1 | 14 | 51 | 43 | 7 | 1, see below | 0 of 23 | 0 | 27 on 14 apps |

From round 1 on the check also reports 7 places in the unchanged apps. Each was checked by hand and is a real fault of the app: a message that only one end has left, a field that no sender gives, an object where a list is needed.

**Why connections came before fields.** In round 0 nearly every open end hung on a connection that wasn't followed. A field can only be compared for two ends that met, so fields would have found nothing. The 13 faults still without a word are in fields, in Celery, in plain web sockets and in window events.

**What round 1 repaired:**

1. The code of `.vue`, `.svelte`, `.astro` and of scripts in a page is read, also a call in the markup.
2. A socket out of a store, a context, a class or a key (`app.set("live", io)`) is known by what it is called and by the side its file stands on. Socket.IO names say enough when the namespace isn't shown.
3. Names out of a table or a loop, and in Python names from the callers of a helper, defaults, conditions and lists.
4. A script that a build wrote hides an end only when the code lacks most of the names. A copy of a library, a file of translations and data that isn't text hide nothing.
5. `.on(` and `.emit(` of something else (a page, a player) are no messages. The coverage line names them with 0 messages.

**What round 1 gives up on purpose.** A wrong namespace isn't found when the code doesn't show which one the app connects to. A name that only a build still has is no other end when the written code has most names.

**Fields (round 2).** Each sender says which values it gives and which fields they have. Each receiver says what it reads, whether it asks first, and whether every message gets to that place. A difference is:

1. A field that is read without asking, and that no known sender gives.
2. A field that one sender leaves out where the receiver fails without it.
3. A field the receiver asks for, when the sender gives one with nearly that name that isn't read there (`note_id`, `noteId`).
4. A value of another kind: an object where `.forEach` is called, a text where a field is read.
5. In Python, another number of values than the handler takes. In JavaScript, an answer that the sender waits for and the receiver has no function for.

Everything else gets one of two lines: a sender leaves the field out and the code goes on without it, or the code doesn't show whether it is sent. A field whose use depends on another field of the same message (`if (msg.kind === "a")`) is no fault when some sender gives it.

**Celery (round 3).** Each function with `@app.task` or `@shared_task` is a receiver. `.delay`, `.apply_async`, `.s`, `.si`, `signature`, `send_task` and the entries of a schedule are senders. A difference is a name that no task has, a value that is missing, one too many, or one given by a name the function doesn't take. A task that nobody starts is right: a schedule in a database or a person may start it. A start of which the code doesn't show the task gets one line. Two more apps that nobody had looked at (267 pairs) have no false report. RQ, Dramatiq, Huey, arq, Kafka and RabbitMQ in Python are named as not read.

**Plain web sockets (round 4).** Without a library the name of a message is one of its fields: `type`, `event`, `action`, `op`, `kind`, `cmd` and a few more. A sender is `socket.send(JSON.stringify({ type: "paid", ... }))`, or `send_json` in FastAPI, Starlette, aiohttp, Channels, Tornado and `websockets`. A receiver is a branch on that field: `switch`, `if`, `match`, a list, a table of handlers. Both are followed through helpers, and in Python through a queue (`put_nowait` here, `get` there). Fields are compared for each name on its own. What it says and what it doesn't:

1. A name without its other end, and a field that is missing or has another name, are differences as with Socket.IO.
2. Messages without such a field aren't compared. One line names their files. (Since round 14 they are where the repository has one connection at each end.)
3. An app can have connections to several programs. When the other side of a file has none of its names, the code doesn't show the program at the other end, and one line says so.
4. A connection that code out of sight may use stays open, but only that one and not every connection of the app.

The fault that is "can't tell" is a renamed branch where the page also hands unknown names on. The one without a word is a window event, which comes next. The other practice apps carry no planted faults. In the 20 of them that have messages the check reports two differences, both real: events that this version of the library no longer gives to a socket.

**A type inside a Socket.IO message (round 5).** Many apps send everything under one event, and the message says what it is: `{ type: "paid", ... }`, or one level deeper, `{ id, data: { type: "paid" } }`. Each such type is now compared like a name of its own, with its fields. The event as a whole is still compared, and nothing is said twice. `socket.json.send(...)` is a sender too.

1. A receiver that asks for one type only may leave out the others on purpose, so a type it doesn't know is "can't tell".
2. A function that does something with every message may handle a type without a branch. That is "can't tell" too, with the place of the function.
3. A type is often a plain word (`join`, `enter`). The same word somewhere else counts only when that code or file names the event as well, or when some place with the event isn't read.

The new lines on unchanged apps come from two apps that hand each message on to a function that the code doesn't show. In one of them the check had not seen the types at all before.

**Events of components and of the page (round 6).**

1. Components of Vue and Svelte. A component may send more than anybody listens to, so only the other direction is a difference: a listener for an event that the component never sends. `$emit`, `defineEmits`, `defineModel`, `createEventDispatcher` and events that are handed on are read, also from a template in Pug. A name that is put together, a `mixin`, `$attrs` or an outermost tag from a package means "can't tell". Only names are compared, not the values.
2. Events of the page: `new CustomEvent(name, { detail })` and `addEventListener(name, ...)`, with the fields of `detail`. A library, an extension or another page may be the other end of any of them. In the practice apps about 80 names have one end in the code, and all of these are right. So one loose end is no difference. Two loose ends are one when they look meant for each other: nearly the same name, most words in common, or the same fields. The rest is named in one line that says what it is.
3. Messages between windows, frames and workers, events of an emitter inside one process, and Angular outputs aren't compared. The coverage line names them with their files.

The unchanged apps now have 4 more reports, all listeners for an event that the component no longer sends. Each was checked by hand.

**Four more apps (round 7).** The faults were chosen from the code of the apps before the check ran on them.

1. Celery: `delay_on_commit`, `apply_async_on_commit` and `partial(task.delay, ...)` weren't read. One app starts 40 tasks that way. Now all 5 faults there are certain.
2. A lone `&` in the text of a page, `import("./a").Item[]` as a type, `export type *` and `accessor` made the parser call a `.tsx` or `.ts` file damaged, and then every name in the file could be an end. Such a file is now read whole.
3. A connection that is made in one place and used out of sight was called "messages without a type". The line now says what it is.
4. **Still open.** Two of the four apps wrap their connection in methods of their own (`this.sendSocketNotification("NAME", ...)`), or hand each message to functions that signed up for it. None of their 5 faults is certain: 1 is "can't tell". For the other 4 only the line "Not read" names the file, with the reason that the code doesn't show that the call belongs to the library. This is the next cause to repair.

The 63 practice apps now give 13 reports, each checked by hand. 35 of them have something to do with messages, and these have 45 lines "can't tell", 1.3 for each app.

**Functions of the app around a connection (round 8).** `this.sendSocketNotification("NAME", data)` and handlers that sign up for a name are a road of their own, "Messages through functions of the app". Only names are compared there. The one fault that is counted as "without a word" is a renamed field in a sender whose file is named in a line, but not the field.

**What the first review found, and what became of it.**

1. *Correct components were reported.* A component is now only certain not to send an event when all of it is read. A text with `/*`, a class with `@Emit`, a script in another file, an import that leads elsewhere, a second outermost tag, a listener that is a prop and another name for the sender are either read or "can't tell".
2. *Correct code of the other readers was reported.* `onJoin.bind(null, socket)`, `startsWith`, a Celery base class that changes the values, a task that is defined twice, and code that adds to each message on its way are known now.
3. *Pairs counted as "agree" though only their names were compared.* A line "Not read: the fields of messages ..." names them, one for messages that a receiver hands on whole and one for each road whose fields aren't read.
4. *An app with many translation files took three times as long.* These files are no code and are left out. It takes 1.9 seconds now, at the start 1.5.
5. *Faults were lost.* Read now:
   1. A handler that a function of the app makes or wraps: `onJoin(io, socket)`, `safe(async (msg) => ...)`.
   2. What a schema gives back, `Order.parse(raw)`, when the schema puts nothing else in it.
   3. `msg = JSON.parse(msg)`, and a callback that is missing inside `try`. In one practice app that found three more real faults: the page sends no callback, and the server calls it.
   4. Python messages that are objects of a class: a pydantic model, a dataclass, a `TypedDict`. A class that may send more, or under other names, stays open.
   5. A signature in a Celery chain, with the one value it gets from the task before it, and a decorator that hands the values on.
   6. A connection in a table, `clients[id].ws.send(...)`, and an object with its own `toJSON`.
6. *Answers weren't compared.* `done({ ok: true, items })` and what a listener in Python returns are messages of their own, on the roads "Socket.IO, answers to the app" and "to the server". Whether an answer is due is asked where the event is compared. Here only its fields are:
   1. A field that is read of the answer and that no answer gives is a difference.
   2. When one of several answers leaves it out, that is "can't tell": it is often the answer to a failure.
   3. Code under `if (answer.ok)` is only held against the answers that lead there. An answer that says `ok: true` never leads to the `else`, so what is read there is nothing to report.

7. *BullMQ was compared by name only.* The `data` of a job is held against what the worker reads of it now, also when the worker takes every job of its queue. For Inngest, Supabase and the functions of the app one line still says that fields aren't read.

**Still open.** A sender that renames a field of a type while the receiver hands the message on whole gets a line and no difference. An object of a class without `toJSON` and without a model isn't read. A web socket message that the page passes on as an event of its own is compared up to the page and from there by the event's name.

**The practice apps after round 8.** 17 reports, each checked by hand in the code, all real. 36 of the 63 apps have something to do with messages, and these have 45 lines "can't tell", 1.25 for each. On the 14 apps with planted faults it is 1.9.

**Time.** The largest practice app has 510,000 lines and takes 5.5 seconds, before all repairs 4.8. That is 1.1 seconds for each 100,000 lines instead of 0.9. The next largest take 5.0 (4.5 before) and 4.5 (4.8 before), and one that took 5.3 takes 2.4.

These times are of my own lister. It left one app out of this list: there the lister takes 25 seconds, before and after round 9 alike, because it also reads built bundles of up to 7.6 MB. The inspection leaves files over 1 MiB out, and with that limit the comparison of messages takes 2.3 seconds on the same app.

**Corrections after marker 2.** The text of that marker left these out:

- *Made-up apps.* 12 of the 14 made-up BullMQ apps that were labelled correct in the third review are reported since the data of jobs is compared. Each sends `{}` and reads `id` (one also `to`) from it, so the reports are right and the label only held for names. "No false report" in the marker is about the practice apps.
- *Two older tests were changed.* In `nest.rs` a worker read `id` where the sender gives `to`; it reads `to` now. In `last_look.rs` app G11 has one more line "can't tell", in place of the line that the fields of BullMQ jobs aren't read.
- *A lost fault that round 8 had brought in.* What a listener of the page reads only when another field of the message is true was passed over without a word. The change for BullMQ repaired it by the way. It has a test now (`usable_page_events.rs`), which fails on the state before. One practice app names 7 more places in a line "can't tell" because of it.

**Round 10, after the second review.** The second review found 16 of 40 faults for certain on nine apps that the author hadn't seen, against 43 of 51 on the author's own. A new set of the author's says the same: 12 faults and 7 look-alikes in five practice apps in which nothing had been planted before gave 6 certain, 5 "can't tell", 1 without a word and no false report. **So the number of the first set overstates the check, and the bar of 8 in 10 isn't reached.** From here on both sets are given.

| Repaired | How |
|---|---|
| A text that is shown as it is when it has no such field, `show(e.message \|\| e)` | No report when every field is asked for and the whole value is used after that. Not for Python, where a text has no `get` |
| `new Promise((resolve) => socket.emit(name, data, resolve))` | A parameter gets its value from a call of its own function only |
| A field that nobody known gives, that is only asked for or read under a condition, while one more sender may exist | It gets the line "the code does not show whether a field that is read is sent" |
| A server that only plays one for tests, in a folder of the app | A Python file that loads `pytest` is code for tests, like the files in `tests/` |
| `data["id"]` in a `try` | It counts as "asked for" only when the `except` catches a missing key and has something else for it, or passes. Before, any `try` around a handler kept its fields from ever being certain |
| A login around a Python handler, `@needs_login(store)` | The fields are compared when the function around it hands `*args, **kwargs` on and leaves the message alone |
| A message that `to_json` writes before it is sent | It has no more fields after that |
| A task name whose last part only stands inside another name | Only a function, a class or a value of that name counts |
| The library under a name of the app's own, `import { io } from "live"` | The alias is read in the settings of webpack, Vite, TypeScript and others and in `package.json`. Without settings, a package that nobody asks for, that gives `io`, which is called and then used with `.on` or `.emit`, counts as the library |
| Uses of the Python server that send nothing: a field of the app's own on it, who is there, `hasattr`, `isinstance` | They no longer keep every message of the app open |
| A message that is kept and sent later: `waiting = json`, `queue.push(json)` and `queue.shift()` | What a variable, a field of a class or a list ever gets is read, when the file shows all of it. A list that is handed on, exported or filled from elsewhere stays open |
| A text that nobody can read, sent beside messages that are known | It was dropped without a word. Now it is an open message, and a field that no known sender gives is no certain fault beside it |
| A function of the app that gets a connection: `send(clients[id].ws, text)` | It counts as a connection when its callers take it out of where connections are kept |
| Another table with the same key: `people.get(id).socket` and `printers.get(id).socket` | The table counts, not only the key. What sends out of the other table is said as not read |
| Two places joined because they have four words in common, in a menu, a reducer or keys | The same words are no proof alone. The connection must not go to another host, the place that asks has to run in a program that receives on this connection, and the code must not show that it gets its words elsewhere: from calls with those words, from a package, or from a key |
| A class whose method `webSocketMessage(ws, message)` the platform calls | It is read as the server's end of a web socket |
| An object of the app around a web socket in Python: `Line(ws).send_json(message)` | Its method is followed to what is really sent, with each field that it adds. Where that isn't shown, the message isn't compared |
| A function around the handler of a job, `traced(async (job) => ...)`, that sets a field first | The fields count only when that function hands the job on as it got it |
| Settings of a Pydantic model that stand elsewhere, `model_config = CAMEL`, and `computed_field` under another name | The model is open unless its settings are written out in place, and unless a decorator is known to add nothing |
| `onSaved` as a value anywhere in the repository | It counts only in the component itself and in the scripts that it imports. So an event that nobody sends is found again |
| Both packages of Socket.IO on one line of a `package.json` | What stands between a key and the library has to be one value, so the package beside it is no other name for it |
| A task name that is put together and only compared, `f"app.{name}" in KNOWN` | It isn't named as a place that may start the task |
| The app's own `send` that arrives as an argument, as an attribute of a React component or through a context | It counts as proven when the caller, the tag or the provider really gives that function. Before, only its names were compared, and through a context nothing |
| `{ id, ...message }` in the app's own way of sending | Its type and its fields are read once for each caller |
| A method `send` around `this.socket.send(...)` | The inner call no longer counts as a caller of the method itself. Before, each such class gave one open message |
| A field that is read before the code looks which message it is | "Can't tell" for a kind without it, as long as another kind has it and no branch of this kind reads it. Certain when no kind has it |
| A receiver that hands the message on: to a function that a caller gives, to everybody who subscribed, to a table of functions that fills up later (`when("paid", f)`), through `useState`, `useReducer`, `useRef` or a hook | Followed to the code that takes the message apart. A table with a name that nobody shows stays open |
| `on("paid", f)` around a listener | Each name goes to the function that stands beside it, never to that of another call |
| A connection in one file, its messages in another | What is known of the messages holds for the connection too. Not when a caller gives the address, because then it may lead to several programs |

After the first four: first set 43 certain, 7 "can't tell", 1 without a word; second set 6, 5 and 1. No number is better yet: these four remove false reports and silent ways, they don't make a fault certain. The one without a word in the second set is another one than before. The rows from the alias on change no number of planted faults: the practice apps with faults are not written like that. In three unchanged apps five more messages are open, because a text that can't be read is sent there too, which was not said before. In one app the server is read for the first time, and 36 of its messages agree instead of 22. After all of them: first set unchanged, second set 7 certain, 5 "can't tell", none without a word, no false report. The 63 practice apps have 47 lines "can't tell" (45 before).

**Ways of writing.** From here on each cause is tried in all ways of writing it, not only in the one that was found. A message with a type inside was sent in 23 ways (plain, through a function, a class, another file, a promise, a queue, a prop, a context, a spread and others), over Socket.IO and over plain web sockets, to a server in JavaScript and in Python. Each has a correct form and faults in the type, in an inner field and in an outer one. Before, 5 of 17 ways over Socket.IO were not certain in any fault or only in the type. Now every fault that a way can have is certain in all of them, with no false report. The other way round, 26 ways of receiving were tried with a server in JavaScript and in Python. Before, 11 of them were silent about the fields or left everything open. Now 25 are certain in each fault. The one left sends each message on through an event emitter of the app, and that is named as not compared. That says what the check can read, not how often real apps write so. In one unchanged app 17 more messages agree. The numbers of both sets stay: 43 of 51 and 7 of 12.

A server in Python was tried in the same way. Of 33 ways of sending, 25 were certain in every fault and 31 are now. Left are a method that is handed on as a value (`work(ws.send_json)`) and the `group` events of a channel layer. Of 27 ways of receiving, 13 were certain and 27 are now: tables, a register with a decorator, `getattr`, `match`, models, loops and queues.

**Round 11, the points of the review on the way to marker 3.** The last look before this round found 21 of 40 faults for certain, no false report on the real apps, and new false reports on small correct apps: 6 of 32 in JavaScript and 9 of 29 in Python. Repaired:

| Repaired | How |
|---|---|
| A way for all other messages: `handlers[type] ?? other`, `handlers.get("*")`, `handlers.default`, `emit("*", message)`, `ON.get(kind, other)`, `ON["*"]`, the third value of `getattr` | The function behind it takes every message that has none of its own. When it only logs, the message still has no receiver. The name the table is asked for with a fixed text is no name of a message, so nobody has to send it |
| `Pay(**message, at=now())`, a model that fills in fields itself, `Optional` before version 2 of Pydantic, `field(init=False)`, a serializer in the outer model | These fields are not missing |
| Two shapes of one kind in `match` | A field is needed only when no later `case` takes the message. A `case` of another kind says nothing about this one |
| `message["order"]["nick"] = name` on the way | The inner part is open from there on, also through another name and `update` |
| A table in a file of its own, filled in other files, in both languages | The files that import the table are read with it, and what they put in counts. A table that is handed to code that isn't shown stays open |
| A table that also changes in a way that isn't read | A message without a function of its own is "can't tell" and no longer "agrees". Taking one out with `filter` puts nothing in, so it closes nothing |
| `data["type"] = kind`, `**data`, `send_json(await queue.get())` | The name is found where it is put in, at each caller, and at each `put` |
| `dispatch({ type: "RESET" })` beside the messages of the connection | The page gives itself this message, so no server has to |
| One place named twice in a line, and counted twice | Each place once |
| Time: 25 s for one app and 28 s for one with 1.4 million lines | 6.5 s and 18 s. The rest is reading the files |

Own numbers after it: first set 43 certain, 7 "can't tell", 1 without a word. Second set 7, 5 and 0. No false report on the correct look-alikes of either set. The 63 practice apps have 49 lines "can't tell" on the 36 apps that have something to do with messages, 1.4 for each. After round 8 it was 45 lines and 1.25. **No number of planted faults has moved in this round,** because the faults of both sets are not written in these ways. What the round gives on apps the author hasn't seen, only the next review can say. The bar of 8 in 10 is not known to be reached.

**Round 12, the third review, on the way to marker 4.** On four apps new to the check, the reviewer found 9 of 18 faults for certain, and 31 of 58 on all of them, with no false report on 13 real apps. After a look at the commits in between it named two new false reports, both repaired here. Repaired:

| Repaired | How |
|---|---|
| A page of a manual (`app.1`) or an example of the settings (`config.json.sample`) kept messages open | They open no connection and count as texts. A file in another language still keeps them open |
| `done(error)` beside `done(null, answer)` hid the whole answer | Only the answers that give a second value have to give its fields. When the page never looks which answer it got, the report stays and there is a line as well |
| `emit("resize", cols, rows)` for `(id, cols, rows) => ...` | Certain when the names on both sides say that the first value is the missing one. When only the last one is missing, it is "can't tell" as before |
| Messages through functions of the app: only their names were compared | Their fields are compared when nearly every field that is read is also given, because then messages arrive as they were sent. A field that some code puts into an object it got, or that several names lack, is "can't tell". Without that evidence the line says that the fields aren't read |
| A method on a prototype that gives the answer | It is followed like the method of a class |
| `export const last = handlers.PAID` | Only a function that is run by its fixed name needs no sender |
| `if (...) { if (away) return; }` in front of the branches | Everything read after it was dropped without a word. It counts now |
| A receiver without names took every message it could not handle | It is no other end of a message that lacks a field it fails without |
| A kind that is written twice, `delete`, `pop`, `del`, `??=`, `|=`, `setdefault`, `update`, also on `**data` | What the message holds when it is sent counts, in the order of the code |
| `emit("*", message)` with no listener, `handlers.get("*")` asked for by itself | The first takes nothing, the second everything |
| Models made of a union with a `discriminator`, tables made of other tables | Each class is held against its own message |
| `const view = getView(message.view)` in front of the branches, used only by them | It handles no message by itself, so a wrong name is certain |

Own numbers after it: first set 43 certain, 7 "can't tell", 1 without a word. The one without a word is a field of a message whose name another planted fault changes in the same copy. Planted alone it is "can't tell", because that app has a library file too large to read. Second set 7, 5 and 0. Five more field faults in messages through functions of an app: 4 certain, 1 "can't tell". No false report on the look-alikes. The 63 practice apps have 49 lines "can't tell" on the 36 apps with messages, 1.4 for each, and the same 17 reports as in the round before, each looked at by hand. The slowest practice apps take as long as before, about 6 s.

The first set still says 43 of 51, and the reviewer's apps said 31 of 58. **The own sets are too kind,** because the check has been built with them. The bar of 8 in 10 is not known to be reached.

Trying small correct apps against the new rules just before the marker showed two false reports of their own, a receiver that sorts out shifted values itself and a method that the constructor sets over the one on the prototype. Both are repaired and have tests.

Not repaired in this round: `defaultdict` as a table of functions, `Envelope(message=raw).message`, and a line that names the one sender that hands on a whole object.

**Round 13, the fourth review, on the way to marker 5.** The reviewer found 38 of 66 faults for certain (58 in 100), with 1.9 lines "can't tell" for each app. It named two causes of false reports, three ways in which a fault was passed over without a word, and what keeps most of the rest open. Repaired:

| Repaired | How |
|---|---|
| A message that the receiving side makes anew (`Object.assign(data, { nick })`, `{ id, nick }`, a `Map` of the entries) gave a false "no sender gives it" | Only the very value that came in, or a plain copy of it, keeps its fields. Anything else opens them |
| A method that another file, a package or a loop sets anew on an object or its class was still taken for the old one | Such a method is not followed, and the line says so |
| A Celery task that is no plain name (`pick(late).delay(1)`, `JOBS[kind]`, `chain([...])`, a generator in `group(...)`) had no line | It is followed when the code shows which task it is, and named as a gap when it doesn't. A task that its module doesn't have is a difference |
| `const tell = (order) => io.emit("paid", order)` | The message is held against each caller by itself, over up to three helpers, in all three languages. Before, that was "can't tell". A helper that looks at the message before it sends it (`if (!order.text) return`), or that makes another one of it, leaves it "can't tell" |
| `ready ? { text } : { why }` | Two messages, and each is compared |
| A list, or an object where a text or a list is read | A difference, unless the receiver can live with both |
| The fields of Supabase broadcasts | They are compared |
| One name of an older app had no line, whatever was done to it | Two reasons. A method on a prototype with that name was taken for another receiver, and nothing was said when one side is not proven to be a socket. What doesn't fit has a line now |
| One place with a name that can't be read kept a whole connection open | It is no other end of a message when more of the fields that are read are missing or foreign than fit |
| One sender that hands on a whole object | The line names that sender, and not every place that reads |
| A comment for a linter counted as a text that speaks of the message | It says nothing now |

Own numbers after it: first set 43 certain, 7 "can't tell", 1 without a word (the one of round 12, hidden by another fault in the same copy). Second set 7, 5 and 0. No false report on the look-alikes. The 63 practice apps have 49 lines "can't tell" on the 36 apps with messages, 1.4 for each, and the same 17 reports as before. **None of these numbers moved in this round.** What moved are the small apps built after the causes of the review, so only the reviewer's apps can tell what the round is worth.

About 80 small apps, most of them correct, were tried against the new rules just before the marker. Three kinds gave a false report of their own (a helper that sorts messages out, one that has a default, one that wraps a text). They are repaired and have tests.

Not repaired in this round, and said here so that nobody takes it for done:

- Messages of plain web sockets that don't say what they are are not compared. The coverage line names them. 6 of the 63 practice apps have some, mostly with a program at the other end that isn't in the repository. (Partly repaired in round 14.)
- `d === "hi"`, `d + 1`, `d[0]` and `d.length` on something that is sent as an object are passed over without a word. They break nothing by themselves, and the receiver may take both.
- `rows.forEach((row) => show(row.text))` on a list that is sent with other rows is passed over without a word. (Repaired in round 14.)
- A field of the same name on another object in Python keeps a field "can't tell".

**Round 14, on the way to marker 6, while the review of marker 5 is awaited.** It takes the open points of round 13, the most frequent one first.

| Repaired | How |
|---|---|
| A field that is read of the rows of a list (`d.forEach((row) => row.text)`, `for (const row of d.rows)`, `d[0].text`, in Python `for row in data["rows"]`) was passed over without a word | The rows are compared too. A sender shows them with a list that is written out, `rows.map(...)`, `push`, `append` or a comprehension. The line says "`text` in each of `rows`". Rows that aren't shown are "can't tell" |
| A list that the server keeps, searches and goes through (`users.find(...)`) | It is followed under all its names, through helpers that give it or a row of it back. A field that anything may put into a row is one that may be there. Code that isn't followed opens all rows |
| An object that a helper gives back and its caller changes (`const note = make(1); note.text = 1`) gave a false "no sender gives it" | The change is seen |
| A receiver that fills up what it got (`Object.assign(d, { open: true })`, `$.extend(d, more)`) gave a false report too | What it puts in is only asked for |

Tried in 11 ways of sending rows in JavaScript, 6 in Python, 13 ways of reading them in JavaScript and 7 in Python, each with a correct form and a fault. About 60 small correct apps were tried against it. They showed four false reports, two of them older than this round, and all four are repaired and have tests.

Own numbers: both sets are as in round 13, because neither has a fault in a list. On the 63 practice apps there is one more line "can't tell" (50 on 36 apps, still 1.4 for each), no new report and none lost, and the time is the same. Few of these apps read rows at the place where they receive them, so the small apps say more here.

**Round 14, second part: a server that sends on what it got.** This is the usual chat: the page sends `say`, the server sends the same object to everybody as `said`, and the page reads it. The fields of the second message were never known, so a field that is read under a wrong name was "can't tell" or had no word at all.

| Repaired | How |
|---|---|
| Socket.IO in JavaScript, TypeScript and Python: `socket.on("say", (m) => io.emit("said", m))`, also with `{ ...m, at: 1 }`, `Object.assign`, `m.at = 1` or through helpers | The second message has the fields that the senders of the first one give, and what the server adds or takes out. When one of those senders isn't shown, or code that isn't followed gets the object on the way, it stays "can't tell" |
| A field that the server only puts in (`m.at = 1`) was "can't tell" for the first message | It asks for nothing |
| Plain web sockets: `ws.on("message", (data) => client.send(data))`, also parsed and written again, and in Python `receive_text`, `receive_json`, `iter_text` with a class that keeps the connections | The server sends each type that the page sends, with its fields. That works only when all senders of the page are shown |
| Messages without a type | They are compared when the repository has one connection at each end, all messages on it are shown, and both sides share a field that isn't a word of every program (`id`, `name`, `error`). In every other case the coverage line stays |

Tried with 53 correct Socket.IO servers that change something on the way, and with 34 plain web socket servers. They showed six false reports of these rules before the push. All six are repaired.

Own numbers: both sets are as before (43 certain, 7 "can't tell", 1 without a word, and 7, 5 and 0). The 63 practice apps have the same 17 reports and 50 lines "can't tell" on 36 apps. **None of them gained or lost anything**: the ones with a plain web socket talk to a program outside the repository, or hand the message to code that isn't followed. Only the small apps show what these rules find.

Still open: a message that is stored or cleaned before it goes out (`m = clean(m)`, `await save(m)`), a text put together around it, and two connections in one page without a type.

**Round 14, third part: the address of a web socket.** "The code does not show the program at the other end" was also said when a page and the one server of the repository had no name in common because one of them was wrong. Now the address decides too. When the repository has one connection at each end, and the page's address has the server's path or port, the two belong together, and a type that only one side knows is a difference.

It stays "can't tell" when the address has neither, as with `location.host` alone, when the server asks for no type, and when the two sides hold the type in fields of different names. Tried with 25 correct ways of reading a type and with 5 addresses that lead somewhere else: no false report. The second and the third of these limits came from an older test, where the first version of this rule gave a false "agrees" and four false reports.

Own numbers: nothing moved, neither in the two sets nor on the 63 practice apps. Hardly any of them has both ends of a plain web socket in one repository.

**Round 15, first part: what a server does with a message before it goes out.** The review of marker 6 wasn't there after four hours, so this round takes the first open point of round 14. The gap was wider than that point said. Not only a message that is sent on, but every object that a server makes itself became unknown as soon as a database, a logger or a table got it. In JavaScript a message that was sent on even had a line "can't tell" for its correct fields.

| Repaired | How |
|---|---|
| `await notes.insertOne(note)`, `logger.info(note)`, `new Note(note).save()`, `prisma.note.create({ data: note })` in front of the `emit` | 28 packages are known to leave an object as it is, some of them only with named functions. MongoDB puts in `_id`. Every other package may still put in anything. Winston, for one, counts only when the object isn't the first value, because it changes that one |
| Code that isn't followed gets the message | The fields that the first sender gives are still known. Only a field that nobody gives is "can't tell" |
| `m = clean(m)`, and helpers that are `async` and waited for | The name has the new value from there on, when it is set once and in every case |
| An object that is kept in a `Map` or under a key, `users[id] = user` | What is taken out of there is followed too. A table of another file stays open |
| A document of Mongoose, `await Note.create(...)`, `findById`, `save()`, `lean()` | Its fields are those of the schema, with `_id`, and the times when the schema asks for them. Virtual fields, plug-ins, `strict: false` and other options leave it open |
| `Note.parse(m)` and `safeParse` of Zod | Only the fields of `z.object({ ... })` are left |
| Python: own functions that only read the message, `insert_one`, `m = clean(m)`, `await clean(m)` | They are followed |

Tried with 45 correct servers in JavaScript and 28 in Python that put the field in on a way that is hard to see. They showed ten false reports. Five came from the new rules. The other five were older: a list that another file changes, and in Python a named argument, `*[m]`, `map(...)` and a table of the file. All ten are repaired and have tests.

Own numbers: in the small apps of this round 24 of 25 faults that were "can't tell" are certain now. The last one is a row that a database gives back. The two sets of planted faults are as before (43 certain, 7 "can't tell", 1 without a word, and 7, 5 and 0), and so are the 63 practice apps (17 reports, 50 lines "can't tell" on 36 apps). Nothing was gained or lost there.

Still open: a row that a database gives back without a description in the code (`rows[0]` of `pg`, what Prisma gives back), a schema of a class (`@Schema()`), and an object that a class keeps (`this.notes.set(id, note)`).

**Round 15, second part: two reasons that hid certain faults.** Until now all planted faults of an app stood in one copy of it, and one could cover another. Now each stands in a copy of its own. Measured this way none of the 63 is passed over without a word. 43 of 51 and 6 of 12 were certain before this part.

| Repaired | How |
|---|---|
| "It is too large to read", for a file that can't send or receive | A table (`.csv`, `.parquet`, `.geojson` and the like), a style sheet and a list of installed packages count as files without code. Settings (`.json`, `.yml`), `.svg` and every unknown kind still leave it open |
| `if (!order.id) return;` at the start of a receiver, and no sender gives `id` | It is certain when each sender gives another field that nobody reads, because the value comes under another name and the receiver never does anything. Nothing may happen to the message before the `if`, the `if` may only leave, log or answer with an error, and something has to follow it. Without such another field it stays "can't tell", as decided before, and so it does when a second receiver takes the same message. The same in Python with `if not data.get("id")` and `if "id" not in data` |

Now 44 of 51 and 7 of 12 are certain, and each of the other 12 has its line. The practice apps are as before.

23 correct small apps were tried against the second rule. Four of them got a false report: a second receiver, a value in the pattern (`{ id = 1 }`), `console.table`, and a function for every message (`onAny`) that puts the field in. All four are repaired and have tests.

What the server would have to give for more: a script that is too large isn't handed to this check at all, only its path. With its text, the check could at least look whether the name stands in it. Two of the 12 are "can't tell" for this reason only. That is a change in `crates/server`, which isn't part of this check.

## For the owner

1. **The sentence about fields.** Section 6 says that fields wait until the owner approves a sentence in the rule. The order of 2026-12-29 asks for the comparison of fields, so it is built and speaks to the operator only. No text of a rule has changed. Before a client sees such a finding, the rule needs that sentence.
2. **Cloning.** To measure on whole repositories and not on published packages, this environment has to reach `codeload.github.com` for public repositories.
3. **Long lines.** One line can name twenty files. Two ways: (a) as now, every place is named, and the longest line of the practice apps names 18 files, or (b) the first five files are named and the others counted, which is short but hides places. The text of the lines is not changed until the owner decides.
4. **Names that differ in a letter or two.** Section 3 says that a person decides then, and the check for calls does the same. The reviewer asks to report them for certain. Two ways: (a) as now, a person decides. This leaves 3 of the reviewer's 58 faults to a person, and in the small apps every mistyped name, 2 of 22. Or (b) the same sentence is certain, and it is only held when one of the two sides is open for another reason. The reviewer has measured (b) since: no false report on 15 apps, 59 correct look-alikes and 99 packages, and two more of its 66 faults for certain. Nothing is hidden in either, so (a) stays until the owner decides.
