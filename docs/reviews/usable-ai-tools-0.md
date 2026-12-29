Cloud review (AI tools and stored data, usable 0: measured)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
VERDICT: none, this is the starting point

# AI tools and stored data: the start

Measured on ten real open source apps that no page of this repository names: six for the tools (four in
TypeScript or JavaScript, two of those with the package `ai`, one more in plain JavaScript, one in Python) and four
for stored data. Each case changes one thing in a copy of one app. The expected answers were written down before the
first run (SHA-256 of the list: `b370259e5b0eb35464be98c1117eabfbec7b99a3d3816ab857f6700b89b61829`).

| | Tools | Stored data | Both |
|---|---|---|---|
| Faults planted | 24 | 6 | 30 |
| Reported for certain | 0 | 0 | **0** |
| Can't tell, or only named in a note | 24 | 4 | 28 |
| Passed over without a word | 0 | 2 | **2** |
| Correct look-alikes | 17 | 6 | 23 |
| False reports on them | 0 | 0 | **0** |
| False reports on the unchanged apps | 0 | 0 | **0** |
| "Can't tell" on the unchanged apps | 41 in 6 apps (6.8 each) | 28 in 4 apps (7.0 each) | |

## The five points

1. No false report: holds, but nothing is reported for certain yet, so this says little.
2. 8 of 10 for certain: 0 of 30.
3. Fewer than two "can't tell" per app: 6.8 and 7.0. Three of the six tool apps have no "can't tell" only because no
   tool of theirs is read at all.
4. Coverage: the notes name the packages that are not read. Two gaps: see causes 2 and 6.
5. Time, two apps of 127,000 and 141,000 lines: tools about 2.0 s and 1.7 s, stored data about 2.6 s and 1.7 s. This is
   the number to compare with.

## Causes, most frequent first

1. **The package `ai` is not read.** Seven faults. Tools made in one file and used in another, tools that a function
   gives back, a tool without its own code whose code stands in a second table, the list of names that are active.
2. **Tools that one registering function takes in, one call for each (Python).** Four faults. No tool is described; one
   note says that a name is made while the app runs, at the place where all of them are called. The names, the
   descriptions and the code stand as plain values at each registering call.
3. **The arguments pass through code in between before a tool reads them**: a loop that also logs, counts or saves the
   call, then a function that picks by name. Every tool of such an app ends as "can't tell". Six faults. A place that
   only looks at the arguments does not change which ones a tool reads.
4. **Tools as a list of objects, each with its description and its code, looked up by name in a map made from the
   list.** Four faults.
5. **A list of descriptions that is joined from several lists and handed on through another module.** Three
   faults. Causes 3 and 5 meet in the same app.
6. **Stored data: what stands inside a value is not compared.** Two faults, passed over. The line for the whole run says
   that values are not looked at; nothing says it for the key.
7. **Stored data: a key that is only read, or only written, is a note and never a difference.** Four faults. A key that
   nobody writes any more is sometimes right (a reader that still looks under the old name): one of the look-alikes is
   of this kind and has to stay without a certain report.

## For the owner

Nothing.

## Where this is

This session may push only to `claude/laughing-gates-9m24gu`. Its reviews are there, not on `claude/usable-review-a`.

## An early look at the unfinished version, before the first marker

Not a review and no verdict: a measurement at `de569bdd0e050c5fc11259e3ee698559e7a67cba`, first set of apps.

| | Start | Early look |
|---|---|---|
| Tools: planted, reported for certain | 0 of 24 | 5 of 24 |
| Tools: planted, can't tell | 24 | 19 |
| Stored data: certain, only in a note, passed over (6 planted) | 0, 4, 2 | 0, 4, 2 |
| Correct look-alikes reported | 0 of 23 | 0 of 23 |
| False reports on the unchanged apps | 0 | 0 |
| Tools: can't tell on the unchanged apps | 41 in 6 apps | 75 in 6 apps (17, 20, 4, 2, 0, 32) |
| Stored data: can't tell on the unchanged apps | 28 in 4 apps | 28 in 4 apps |

The five certain ones are right, and each names the field or the tool that differs. They come from the package `ai`.
The "can't tell" went up because tools are read now that no line spoke of before. That is progress, not a step back.

**In four apps one single place stops nearly all tools.** 72 of the 75 come from four places:

1. **32, one app (Python):** the tools and their functions are found, but no call shows which parameter of the function
   gets the arguments. The class or function that holds the registered tool passes them on, once for all.
2. **20, one app:** the arguments go on in a loop that is not followed.
3. **16, one app:** the list of descriptions goes on through another module.
4. **4, one app:** the name of the called tool goes into a map that is made from the list of tools.
5. **3, two apps:** a tool without code whose code stands in another table; a description that takes a finished schema
   from a package; the arguments go to a list that only keeps a record of them.

**Stored data** has not moved yet: its two causes of the start (what stands inside a value; a key with one end) stay.

### The same look at `0855c83004424742f73b4ef3dc057dbe404c99f7`

Nothing changed on the first set: 5 of 24 for certain, 75 "can't tell" (17, 20, 4, 2, 0, 32), no false report. The
causes were taken up, but the real apps have a further turn in each of them, and one turn is enough to stop. In general
words, what a small test of the same cause may lack:

1. **32, tools taken in one by one (Python).** The registering call gets one object with name, description, schema and
   code by keyword. One function for all tools looks the object up by its name in a module-wide table, turns
   the arguments from a text into an object **only if they are a text**, checks that they are an object, and then calls the
   code that the object holds, with a context **first** and the arguments **second**.
2. **20, own form of a call.** A function per provider turns the answer of the model into the app's own list of
   calls, each with a name and the parsed arguments under **new field names**, and gives it back as one field of an
   object. A second function tries several providers and gives back what the first one answers. Only then a
   loop runs the calls.
3. **17, functions handed to a class.** The list of tools and the function that runs a tool both reach the class
   as **arguments of its constructor**, the list as a function that builds it. The loop calls them later through a
   field of a context object. The calls are first sorted into two lists (reading and writing).
4. **4, a list of objects with a map.** The name and the schema stand **one level down** in the object, beside
   the code, and the model gets only that inner part. Before the code runs, the name and the arguments also go to a
   `yield` and to a function that asks a person for consent.
