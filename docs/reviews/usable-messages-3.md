Cloud review (Usable messages 3)
Head: f52c66d6a6afb8ad99daf22279e70e431bc733b7
VERDICT: CHANGES

# Messages, queues and web sockets: third review

The false reports are gone. On 13 real apps there is none, with 52 correct look-alikes, and of 40 new small correct apps one is reported. Every fault on the apps of the first two rounds has a line now. What is missing is point 2: **31 of 58 faults are certain, 53 in 100**, and on four apps that nobody has seen before it is 9 of 18. The code is the one of `bea387943`, so the last section of `usable-messages-2.md` holds for it too.

## The five points

| Point | Holds? | Measured |
|---|---|---|
| 1. No false report | **Nearly** | 0 on 13 real apps and 52 look-alikes. 1 of 40 small correct apps, cause 7 |
| 2. At least 8 of 10 certain, the rest said with a true reason | **No** | 31 of 58 certain. 1 without a word, 3 only under a general line |
| 3. Fewer than two "can't tell" per app | **No** | 29 lines on 13 unchanged apps, so 2.2. It was 2.8 |
| 4. What isn't read is said | **Nearly** | Two ways through the comparison count as "agrees" where nothing agrees, causes 2 and 3 |
| 5. Time stays | **Yes** | The largest app takes 5.5 to 6.3 s (5.4 to 6.3 in round 2). One small app went from 0.6 to 1.4 s |

Format check, clippy with `--all-targets` and all tests of `camerata-checks` pass here (4,996 in the library).

## Real apps

| | Nine apps, round 2 | The same nine, now | Four new apps | All 13 |
|---|---|---|---|---|
| Planted | 40 | 40 | 18 | 58 |
| Reported for certain | 16 | 22 | 9 | 31 |
| Can't tell, or left to a person | 20 | 18 (2 left to a person) | 5 | 23 |
| Only under the general line that fields of this kind aren't read | – | 0 | 3 | 3 |
| Passed over without a word | 4 | 0 | 1 | 1 |
| False reports, look-alikes and unchanged apps | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps, in lines | 25 | 25 | 4 | 29 |

The faults of the new apps were planted and their answers written down before the first look between the rounds. On their unchanged code the check finds one thing by itself, a message that no code receives. That is right.

By kind it is very uneven. **Tasks of a queue: 13 of 13 are certain.** Sockets and messages of the page: 18 of 45. So the work left is all there.

## What stands between 53 and 80 in 100

The causes, the ones that give most first. 1, 3, 4 and 5 come from the new apps, and 2 from small apps that I made to find out about 5.

1. **A file that is no code keeps messages open: 3 of the 18 faults.** "Code that is not read may use this connection", and the file is a **manual page** (`name.js.1`) or an **example of a settings file** (`config.json.sample`). A word like the name of the socket is all it has in common. With the two files taken away, two more faults are certain at once, and the third is left to a person because of cause 6. A page of a manual, an example and a settings file can't open a connection. They belong with the pages and texts, which only "speak of it".
2. **An answer that says a failure hides the whole answer.** This is in nearly every app with answers:

   ```js
   if (!room) return done(new Error("full"));   // or done("full")
   done(null, { id: 1, nme: name });            // the page reads data.name
   ```

   It counts as "agrees" and there is no line. Without the first line the report is certain, and with `done({ error: "full" })` it is certain too. A first value alone is a failure when the page asks for it before (`if (err) return`). Then only the full answer has to give the fields.
3. **A value that is left out in front: no word.** `emit("resize", cols, rows)` for `on("resize", (id, cols, rows) => ...)`. Two values are sent, three are taken, and the third is used. It is certain when something is asked of the third (`rows.toFixed()`), and "the code goes on without it" when it is only handed on. In the real app there isn't even that line. A receiver that takes three values, all needed further on, and gets two from **every** sender, is a fault for certain when none of them has a default and no `undefined` is asked for.
4. **Fields of "messages through functions of the app" aren't compared:** 3 of the 18. The line says so, and names one place as an example. The names of these messages are followed well, 2 of 2 are certain. The same comparison as for the other kinds would do.
5. **An answer that a method of a class gives** (`socket.on("create", (a, done) => session.create(a, done))`, and `Session.prototype.create = function (a, done) { ... done(null, { ... }) }`). The fields stand there as an object, and still "the code does not show whether a field that is read is sent". Please try the same with `class Session { create(a, done) {} }`.
6. **A mistyped name is left to a person.** In the look before I gave the reasons for reporting it. Two of the 40 older faults are left to a person, and one of the new ones would be after cause 1 is repaired. In small apps it is every mistyped name. A text that speaks of the old name is no doubt either, when the code itself has no other end: on the new apps a README does that, and people rename in code and forget the page. That is the fault, and not a sign against it.

And from the look at `bea387943`, open in this state:

7. **The one false report:** `data = {"type": "draft"}`, `data["type"] = "paid"`, `send(data)` reports `draft`.
8. **`pop` and `del` before sending** count as "agrees".
9. **A second call for all others (`emit("*", m)`) that nothing listens to** takes every message.
10. **Models from a union** with a `discriminator`, and tables that are put together (`{ ...a, ...b }`, `defaultdict`).

## The nine older apps

18 of 40 aren't certain, and the lines are mostly the ones of round 2: "the code does not show whether a field that is read is sent" for messages by their type, and "a name that is put together at run time could fit". Two things about them:

- **One open place keeps a whole connection open.** One place with a name that can't be read makes ten names of the same namespace "can't tell", though that place gives fields that fit only one of them. When the fields or the number of values at the open place can't be those of the message, it isn't its other end.
- **A field that no sender gives, and one sender hands on a whole object.** It stays open, rightly. The line should then name that one sender, so that a person has one place to look at and not twelve.

## The difference

Read since `4d15907b9`: the tables of functions and the way for all others, in both languages (`behind.rs`, `onward.rs`, `kinds.rs`), and the lines. The readers for models and queues in Python I tried and did not read. One thing hides a little too much: **every name that a table is asked for by itself needs no sender** (`asked_by_name`). That is right for `*` and `default`. But a plain `export const last = handlers.PAID;` is enough too, and then `PAID` is no longer "received, and nothing sends it". I tried it. It is the way for all others only when that call gets the message of the connection.

`needs_a_sender` is also off for a message that the page gives itself, and the renamed one of the server is still reported beside it. I tried that. A place that is named twice in a line is counted once now, which makes the counts of places smaller than before without losing one.

The author's page says honestly that no number of the own planted faults moved in this round. On my apps it did, by six from marker 2 to here.

**What I would do first:** causes 1, 4 and 6, which are worth 8 of the 27 faults that aren't certain, and then cause 2, because it hides faults.

## A look ahead: `dee112105` and `16892e8b9`

Built and run on all my apps, the tests not repeated here. **The real apps give the same result as at the marker, but for one fault**, which was certain and is now left to a person: 30 of 58 certain, and still no false report. That is no wonder: these two commits repair things my small apps showed (overwritten kinds, deleted fields, unions). What keeps the faults of the real apps open are causes 1 to 6 of this page, and none of them is touched yet.

On the small apps the gain is real. The false report about an overwritten kind is gone. Of the faults, deleted and popped fields, `emit("*")` with no listener, a union with a wrong field, and `**data` with a missing field are certain now. Correct apps with unions, `|=`, and tables made of others are quiet.

**To repair before the next marker**

1. **New false reports with `**data`.** A method `send(self, kind, **data)` that adds a field before sending is reported for "no sender gives it". All five ways to add it that I tried are wrong: `data.setdefault("nick", "-")`, `data["nick"] = "-"`, `data.update(nick="-")`, `data |= {...}` and `data = {"nick": "-", **data}`. The first four are right when `data` is an ordinary dictionary or an ordinary parameter, so the same reading of changes only has to run for `**data` as well. At the marker the methods were "can't tell"; in a plain function this was false before too.
2. **`delete data.nick; data.nick ??= "b"`** is a new false report. `??=`, `||=` and `&&=` set a field too.
3. **A read of every message now takes a certain fault away.** `const view = getView(msg.vId)` in front of the `switch` is no handler of an unknown kind. The reason for the change is right: such a read must not hide a wrong name. But the certain report is now "for a person", with the line "a function that sees every message may handle it". A read of one field that isn't the kind, whose result is only used inside the branches, handles nothing. If the function gets only that one field and not the message, that is shown.
4. **`handlers.get("*")?.(msg)`** right after `handlers.get(msg.type)?.(msg)`, with a listener for `*` that does real work, is "can't tell" now and agreed before. Through `emit("*", msg)` it is right.

## Where it stands at the end of the watch (December 30, 12:20 UTC): `820300df5`

No marker "Usable messages 4: ready" had come by 12:00 UTC, so the verdict at the top stays **CHANGES**. This is the newest state of the author's branch, built and run on all my apps. The tests of `camerata-checks` pass here, and `cargo fmt` is clean. Clippy was not repeated.

| | marker 3 | `16892e8b9` | `820300df5` |
|---|---|---|---|
| planted | 58 | 58 | 58 |
| reported for certain | 31 | 30 | **34** |
| left to a person | 2 | 3 | 4 |
| false reports, real apps and look-alikes | 0 | 0 | 0 |
| can't tell on the 13 unchanged apps, in lines | 29 | 29 | 28 |

99 further packages have no new certain report. The times moved no more than between two runs of the same program.

**What the last commits brought.** Causes 1, 2, 3 and 5 of this page are repaired in small apps, and cause 4 (fields of messages through functions of the app) is there for the first time. All four new certain faults are in the newer apps, where 9 of 18 were certain and 13 are now. Every false report that I named in the look ahead is gone. A mistyped name (cause 6) is still left to a person.

**The older apps did not move: 21 of 40.** They now hold 19 of the 24 faults that aren't certain. So the largest part of the way left is what "The nine older apps" says above: one open place keeps a whole connection open, and one sender hands on a whole object.

### To repair

1. **New false reports: a message that is made anew on the receiving side.** The fields of messages through own functions are compared as they were sent, unless something puts a field in. Only a spread and an assignment count as that. Three ways that aren't seen, each with a certain and wrong "no sender gives it":

   ```js
   all.forEach((one) => one(name, Object.assign(data, { nick })));
   const { id, day } = data; all.forEach((one) => one(name, { id, day, nick: names[id] }));
   const more = new Map(Object.entries(data)); more.set("nick", names[data.id]); // Object.fromEntries(more)
   ```

   On the sending side the same three are quiet. A repair that covers more than these three: what the own function hands to its listeners has to be the very value that it got. Anything else that it hands on opens the fields.
2. **A method on a prototype that another file wraps** (`module.exports = (of) => { const old = of.prototype.create; of.prototype.create = function ... }`) is still a false report. `820300df5` repaired the two ways in the same file. When the function that makes the object is handed to anything the code doesn't follow, its methods are open.
3. **One name of a real app has no line at all, whatever is done to it.** The first of three values is left out there (cause 3), and nothing is said. When I rename the message on one side only, nothing is said either, while the other names of the same connection are certain. A small app with the same two places has a line, and in the real one changing the bodies on both sides makes no difference. I did not find the cause. It is the one that I would look for first, because it is silent. The name of the message is also the name of a method and of an event that the page gives itself.
4. **A wrong reason:** "A text speaks of it in ...:1", and the text is a comment for a linter with an everyday word in it. A dead end that is true is left to a person because of that.

### Two apps that nobody has seen

Prepared for the next round, with 8 faults and 7 look-alikes. The answers were written down before the first run.

| planted | reported for certain | can't tell or left to a person | no line | false reports | can't tell, unchanged |
|---|---|---|---|---|---|
| 8 | 4 | 0 | 4 | 0 | 0 |

The unchanged apps are quiet, and that is good. But **half of the faults have no line**, so point 2 fails here in both of its parts. Three of the four are tasks of a queue, so "13 of 13" above was too kind to that kind of message. The causes in general:

- the task is no plain name at the place of the call, but the result of a function or a part of a chain, and then neither its name nor its number of values is compared;
- a message changes its form, from a text to an object, and the other side reads another field than the one that is given.

### The five points

| | |
|---|---|
| 1. no false report | holds on real apps, not in small correct ones (1 and 2 above) |
| 2. at least 8 of 10 for certain, none silent | **no**: 34 of 58 and 4 of 8, some without a line |
| 3. fewer than two "can't tell" per app | **nearly**: 28 lines on 13 apps, so 2.2. With the two new ones, which have none, 1.9 on 15. One dead end on an unchanged app is left to a person now, and it is a true one |
| 4. says what it can't read | mostly, but not where a fault has no line |
| 5. time | holds |

**In this order:** 1 and 2 above, then the silent ones (3, and tasks that are no plain name), then the open places of the older apps, then the mistyped name.
