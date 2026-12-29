Cloud review (Usable messages 1)
Head: e1e320e830413893ccff7111ffc32f88d59b46d3
VERDICT: CHANGES

# Messages, queues and web sockets: first review

Much better than the start: from 0 to 10 of 27 faults for certain, and no false report on six real apps. It can't pass yet for two reasons. Too few faults are certain, and the newest reader, events of components, reports correct code as a fault in many common ways of writing it.

## The five points

| Point | Holds? | Measured |
|---|---|---|
| 1. No false report | **No** | 0 on the real apps and their look-alikes, but 24 of 56 small correct apps are reported for certain |
| 2. At least 8 of 10 certain, the rest said with a true reason | **No** | 10 of 27 certain, 6 passed over |
| 3. Fewer than two "can't tell" per app | **No**, close | 15 lines on 6 apps, so 2.5 |
| 4. What isn't read is said | **Partly** | Four kinds of fields count as "agree" though nobody compared them, see below |
| 5. Time stays | **No**, on one app | About 130,000 lines: 1.1 s, as before. An app with many translation files: 6.1 s, at the start 1.8 s |

## Real apps

The same six apps, faults and look-alikes as in `usable-messages-0.md`.

| | Start | This head |
|---|---|---|
| Planted | 27 | 27 |
| Reported for certain | 0 | 10 |
| Can't tell, or left to a person | 9 | 11 |
| Passed over without a word | 18 | 6 |
| False reports, 26 look-alikes and unchanged apps | 0 | 0 |
| Can't tell on the unchanged apps, in lines | 30 | 15 |

Every certain report on the unchanged apps was read in the code, and all are real. For events of components the check also ran on 11 published packages that nobody had looked at. In 5 of them it compared such events, and it reports 4 places there. All 4 are real: listeners for events that the component never sends. In the other 6 it found nothing to compare.

## Correct code that is reported for certain

These are small made-up apps, each with one correct pair and one ordinary working pair beside it. The second pair matters: without it the check says "no other side at all", which hides the false report. The control with a real mistake is found.

**Events of components: 17 of 18 are reported.** The real apps showed none of these, but they are written differently. The reader takes the text of one file, and everything that sends from outside this text is unknown to it. The cases, the likeliest first:

1. **A text with `/*` in the code**, as in `accept: 'image/*'` or a pattern for files. The reader takes it for the start of a comment and drops the rest of the script, with every `emit` in it. A component for uploads has both by nature. The same in Svelte.
2. **Class components:** `@Emit() uploaded()`, `@Emit('uploaded') go()`, and a class that `extends` one of the app's own.
3. **The code in another file:** `<script src="./box.js">`, and `...shared` in the options.
4. **The wrong file is taken for the component.** With `import Dialog from './Dialog'` (a `.tsx` or `.js` file) or `from '@company/ui/dialog'` (a package), a `Dialog.vue` anywhere in the repository is used, because it is the only one of that name. When the import leads elsewhere, the answer is "can't tell".
5. **The outermost tag:** with `v-if` and `v-else` only the first of the two is looked at, `<component :is="...">` is taken for a plain tag, and a component inside `<template v-if>` isn't seen.
6. **A listener that is a prop:** `@uploaded` and a prop `onUploaded` are the same in Vue 3.
7. **Other names for the sender:** `setup(props, c)` with `c.emit(...)`, a dispatcher from a function of the app's own, and events that an action forwards in Svelte.

The safe default: a component is only certain not to send an event when its file has a sender or a list of its events that is read whole. Any part of it that comes from elsewhere makes it "can't tell".

**The other readers: 7 of 38 are reported.**

1. `onJoin.bind(null, socket)` as a handler: the values are counted from the wrong place.
2. A check with `msg.type.startsWith("order.")`: the type is said to have no receiver.
3. A Celery base class whose own `delay` changes the values.
4. A task that is defined twice, in `try` and in `except`: the call is held against one of the two only.
5. `socket.use(...)`, a changed `socket.emit`, and an object of the app around the connection: each adds a field on the way that is then "given by no sender".

## Faults that are lost

Cause for cause, from the real apps and tried again on made-up ones.

1. **Fields behind a wrapper.** `socket.on("join", onJoin(io, socket))` and `socket.on("join", safe(async (msg) => ...))` are met by name, but their fields aren't compared, and **no line says so**. The same holds for a message that goes through a schema (`S.parse(raw)`) and for the fields of an answer (`cb({ ... })`). Each counts as "agree", which reads as if it had been compared.
2. **Models as messages.** A `type` with a fixed default in a pydantic model or a dataclass, sent with `model_dump()` or `asdict()`, is "a name that is put together at run time". The name stands in the code, so this reason isn't true. One such sender also keeps every other message of that connection open.
3. **Causes 1, 2, 5, 6, 7 and 8 of the look ahead** in `usable-messages-0.md` are as they were: `msg = JSON.parse(msg)`, a connection kept in a table, a message passed on under the same name, fields from a method of the object, renamed fields of a type when the message is handed on whole, and a missing callback inside `try`.
4. **A signature in a chain that leaves out a value** (`first.s(1)`, then `second.s()` where `second` needs a result and one more) isn't reported. A decorator of the app around a task ends the comparison without a line.

The author names connections behind the app's own methods as the next cause. Causes 1 and 3 here belong to the same family.

## Time

One app with many translation files takes 6.1 s, and 1.7 s without its `.po` files. These files are searched for every name. The branch for settings already leaves them out. In another app a translation file that is too large to read is the reason given for 21 open messages, which is not true for them.

## What to do first

1. Correct components must stop being reported: a false report counts more than a lost one, and most of the 17 come from the same gap.
2. The translation files, one line.
3. One line for fields that weren't compared (wrapper, schema, answer).
4. Then the lost faults, in the order above.

## Not checked

The test suite and clippy were not run again here. The made-up apps show what the check does with a way of writing, not how often real apps write that way. The apps are packages from public registries, so files of their repositories can be missing.

## A look ahead at `ce0bbef11`

No review and no verdict: nothing was marked as ready. The author's newest state ran on the same apps, so that the next marker doesn't bring surprises.

**Repaired:**

- All 17 correct components from the list above are quiet now, and 6 of the 7 others. The one that is left is an object of the app around the connection.
- The app with many translation files takes 1.8 to 2.0 s instead of 6.1 s.
- Fields that were compared by name only have a line of their own now. This was cause 1 of the lost faults.
- 11 of 27 faults are certain instead of 10. In the app that hides its connection behind its own functions, the program counts 10 open messages instead of 29, and it finds two real dead ends that nobody planted.

**New: correct code that is reported for certain.** The road "Messages through functions of the app" puts names together only because they are spelled the same. Four small correct apps were tried in which a browser talks to **a server of somebody else**, and all four are reported:

1. The browser sends `add`, `remove`, `move`, `update` and `subscribe`. The app also has a reducer with a `switch` over the first four. `subscribe` is then "sent, and nothing receives it".
2. The same with four names, and the reducer knows `clear` as well. `clear` is then "received, and nothing sends it", although it has nothing to do with the connection.
3. The same with a function that handles keys or a menu (`copy`, `paste`, `undo`, `redo`, `help`).
4. Both at once: two reports.

The cause: four names in common are taken as proof that the two places belong together, and after that both sides count as proven. Words such as `add` and `update` stand in nearly every app. What would be proof: a way in the code from the connection to the place that asks (the function that is signed up as a listener, or a value that comes out of the message). Without it, "can't tell" or "left to a person" is right. The connection to a fixed address of another host already says that the other end is not in the repository, and it isn't looked at here.

**New: a real report that is lost without a word.** Two listeners for events that a component never sends were reported in a published package at the marked head, and both were real. They are gone, and no line speaks of them. The cause: a value `onClose` **in any file of the repository** counts as if the component took it. It should only count in the component itself, or in what is spread into it.

**Tried and quiet** (correct code behind the app's own functions): a name asked for by its start, by a pattern, split into two parts, written in small letters, taken from a table or from the methods of a class, loaded as a file of that name, in a `default`, sent from Python, from a button in the page or from a configuration file.
