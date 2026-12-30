Cloud review (Usable messages 4)
Head: 8cc7b08beea9bc7a7a73474affd94a79cb4432b7
VERDICT: CHANGES

# Messages, queues and web sockets: fourth review

The rules that were added are good ones, and nothing false is reported on 15 real apps. But **38 of 66 faults are certain, 58 in 100**, and the two apps that nobody has seen before give 4 of 8, with no line for the other four. In small correct apps the newest rule makes things up in three ways, and an older one in one.

The code is the one of `820300df5`. So the last section of `usable-messages-3.md` holds here too, and this page says again what counts.

## The five points

| Point | Holds? | Measured |
|---|---|---|
| 1. No false report | **No** | 0 on 15 real apps, 59 look-alikes and 99 further packages, 55 of them with messages. But 4 of 19 new small correct apps, causes 1 and 2 |
| 2. At least 8 of 10 certain, the rest said with a true reason | **No** | 38 of 66 certain. 5 without a word, 2 only under a general line |
| 3. Fewer than two "can't tell" per app | **Yes**, just | 28 lines on 15 unchanged apps, so 1.9. On the 13 of round 3 it is 2.2. One true dead end is left to a person |
| 4. What isn't read is said | **No** | Tasks that are no plain name at the call have no line, cause 3 |
| 5. Time stays | **Yes** | The largest app takes 6.0 s (5.5 to 6.3 in round 3) |

Format check, clippy with `--all-targets` and all tests of `camerata-checks` pass here (5,025 in the library).

## Real apps

| | Nine apps of rounds 1 and 2 | Four apps of round 3 | Two new apps | All 15 |
|---|---|---|---|---|
| Planted | 40 | 18 | 8 | 66 |
| Reported for certain at marker 3 | 22 | 9 | – | – |
| Reported for certain now | 21 | 13 | 4 | 38 |
| Can't tell, or left to a person | 19 (3 left to a person) | 2 (1 left to a person) | 0 | 21 |
| Only under a general line | 0 | 2 | 0 | 2 |
| Passed over without a word | 0 | 1 | 4 | 5 |
| False reports, look-alikes and unchanged apps | 0 | 0 | 0 | 0 |
| Can't tell on the unchanged apps, in lines | 25 | 3 | 0 | 28 |

The faults and the look-alikes of the new apps were planted, and the answers written down, before the first run.

By kind: tasks of a queue 14 of 17, sockets and messages of the page 24 of 49.

## To repair

**What is false**

1. **A message that is made anew on the receiving side.** The fields of messages through own functions are compared as they were sent, unless something puts a field in. Only a spread and an assignment count as that. `Object.assign(data, { nick })`, `{ id, day, nick: names[id] }` and a `Map` made of the entries each give a certain and wrong "no sender gives it". What the own function hands to its listeners has to be the very value that it got. Anything else opens the fields.
2. **A method on a prototype that another file wraps:** the function that makes the object is handed to a function of another file, which sets the method anew. The way in the same file is right now.

**What is silent**

3. **A task that is no plain name where it is called.** It is the result of a function, or a part of a chain. Then the number of its values isn't compared, and a task that doesn't exist isn't noticed. Three of the four silent faults of the new apps are this. The least is a line that names the call.
4. **A message that changes from a text to an object,** and the other side reads another field than the one that is given: agrees, without a line.
5. **One name of an older app has no line, whatever is done to it.** With one value left out in front nothing is said, and with a name changed on one side only nothing is said either. The other names of the same connection are certain. The name is also that of a method and of an event that the page gives itself. I didn't find the cause, and a small app with the same two places does have a line.

**What is only open**

6. **The nine older apps, 19 faults, are the largest part,** and nothing moved there since round 3. One place with a name that can't be read keeps a whole connection open, and one sender that hands on a whole object keeps a field open. See "The nine older apps" in `usable-messages-3.md`.

## For the owner: names that differ in a letter or two

The author leaves these to a person and writes that it isn't measured what a certain report would cost. I measured it. "Is nearly the same name" stands in **no** line of the 15 unchanged apps, of the 59 look-alikes and of the 99 packages. It stands in 2 lines, and both are planted faults. So on everything that I have, a certain report costs nothing and gives 2 faults more. All packages together are few, so this shows that it is rare and not that it never happens. I would report them for certain. It hides nothing either way, and it alone doesn't decide the verdict: 40 of 66 would be 61 in 100.

One small thing beside it: "A text speaks of it" is given as the reason for a dead end, and the text is a comment for a linter with an everyday word in it.

## The difference

Read from `16892e8b9` to here: the fields of own functions (`own_fields.rs`, `switched.rs`), what is prepared in front of the branches (`prepared.rs`, in both languages), prototypes, the value left out in front, and a receiver without names. The guards of the new rule are sensible: enough fields have to fit, a field that several names lack is no fault, and one that some code puts in is open. Its gap is the way in cause 1, where the message isn't changed but made anew. What is prepared in front of the branches is asked for strictly enough in all that I tried. The manual pages and the examples of settings files keep nothing open now, and hide nothing that I could find.

The author's page says that the bar on unseen apps "is not known to be reached". That is honest, and it isn't reached.

**In this order:** 1 and 2, then 3 to 5, then 6. Without 6, 80 in 100 can't be reached: the older apps hold 19 of the 28 faults that aren't certain.
