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

### Stored data at `6a190bbb5909a0717c35eeba784ead1de8ef0e25`

A look without a marker, so no verdict. Tools have not changed: 5 of 24 for certain, 75 "can't tell".

| Stored data, first set | Start | This look |
|---|---|---|
| Planted, reported for certain | 0 of 6 | 2 of 6 |
| Only in a note | 4 | 4 |
| Passed over | 2 | 0 |
| Correct look-alikes reported | 0 of 6 | 0 of 6 |
| False reports on the unchanged apps | 0 | 0 |

What stands inside a value is compared now, and the two faults of that kind are certain. A second set of four apps says
that this is not yet enough: 0 of 8 for certain, 4 of them without a word. The causes, each with the smallest code that shows it:

**Correct code that is reported for certain.** Small made-up apps, six of twelve:

1. **Two keys that only share a file.** One is only read, the other only written, and nothing else holds them together:

   ```ts
   if (localStorage.getItem('debug') === '1') ...            // a developer sets it by hand
   localStorage.setItem('last_visit', String(Date.now()));   // another program reads it
   ```

   The same with a sign-in token that another page of the same address writes. The place alone is no proof. It belongs to
   what a person decides, or stays a note.
2. **An old field beside a field that nothing reads.** The value is `{ version: 2, items }` or `{ theme, savedAt }`, and the
   reader still takes over `coupon` or `colour` from values that an older version saved (`p.coupon ?? null`, or
   `if (old) return old`). Without `version` the check rightly says "worth knowing". The one unread field makes it a certain
   fault with a wrong partner. A date and a version number that nobody reads are the usual case. "The code does without it"
   should count here too, unless the two names are alike. The same for texts: `getItem('mode') === 'night'`, where only an
   older version wrote `night`.

**Faults that are passed over, or where the run says too much.**

3. **`.svelte` and `.vue` files are not read, and nothing says so.** An app with nothing but such files gives "0 keys" and no
   line about it. This breaks point 4 of the page. The script part can be read like any other file, and until then the
   coverage line has to name them.
4. **The key comes from a function with a parameter, and the app calls it.** Then the fields are no longer
   compared, and the run doesn't mention it. If only the reader is called with a plain text, that key counts as "with both ends" too:

   ```ts
   const key = (s: string) => `ui.${s}`;                      // load(s) and save(s, a) both use key(s)
   // in this file or another: load("a"), save(user.id, 1)
   ```

   Without the call the same fault is certain. Two of the eight.
5. **A key with a gap takes in every key with the same beginning.** The app keeps `'quiz_' + subject`. A key
   `quiz_side_collapsed` that is written and a key `quiz_collapsed` that is read then both count as "with both ends". The
   exact key should win, and what only fits a gap should be "can't tell", with that reason.
6. **One unreadable file anywhere takes away every certain report on a key.** Three of the apps have such a file: a
   source file with a single zero character inside a text (valid code), or a large file that is no code. The zero character
   needs no stop, and a file without any code can't hide a key. After taking out that one character the planted
   fault in that app was certain.
7. **Two keys alike in all but one word, where the shared words stand in many keys** (`app.lang` and `app.language`, or
   one word more at the end). They stay two notes. When each of the two lacks exactly the other end and no third key fits, the common
   beginning should not count against them.

**Smaller:** a lone `&` in the text of a page (`<h2>Notes & tasks</h2>`) and `import('./x').T['id']` in a type make the reader
call the file partly unreadable. Both are valid. 14 of 84 apps with pages have the first one, one of them in 50 files. The
certain reports survive it, but the coverage line fills up with files that were read well.

### A third set of apps at `6a190bbb5909a0717c35eeba784ead1de8ef0e25`

Four more apps with tools and three with stored data, not used before. The expected answers were written down before the first run. This is still no verdict, there is no marker yet.

| | Planted | Reported for certain | Can't tell | Passed over | False reports on look-alikes | Can't tell on the unchanged apps |
|---|---|---|---|---|---|---|
| AI tools | 16 | 3 | 13 | 0 | 0 of 9 | 0, 18, 0, 0 |
| Stored data | 7 | 5 | 2 | 0 | 2 of 6 | 0, 0, 0 |

No false report on the seven unchanged apps. Of the 13 tool faults under "can't tell", 10 are in the two apps where none of the planted tools is compared. There only one line says that the tools given through the package are not read. The slowest app took 3.2 seconds in a debug build.

What works: tools registered with a schema and a function are compared well, also when the schema is in another file. All three faults there are certain, and all 13 tools of that app agree unchanged.

Causes, checked again on small made-up code:

1. **The low level server of the official MCP package isn't read.** The app gives its list of tools to `setRequestHandler(ListToolsRequestSchema, ...)` and runs them in `setRequestHandler(CallToolRequestSchema, ...)`, with a `switch` or a chain of `if` on the name. The chain is often in a function of its own that the handler calls. Neither end is found, even when both are in one file. This is the largest cause in this set, 10 of 16.
2. **A second description of the same tool makes the whole tool "can't tell".** An app registers a tool with a schema, and describes it once more in the form of the model's own package, then passes the call on. With the registration alone, the fault is reported for certain. With the second description beside it, the same fault is "can't tell", and so is a tool where all three agree. The reason given is not true either: "code runs for every name that is not asked for". The function belongs to one registered name. Each description can be held against the schema of the registered tool, and that schema against the function.
3. **A typed template call is taken for damage.** ``sql<Row[]>`select ...` `` is ordinary TypeScript, and common with database packages. The file is then listed under "a part of the file could not be read". In one app this is the cause for 11 of its 12 files in that list; without the type in front of the text they are read. The cause of the twelfth is still open. As one unreadable file can turn a certain report into "can't tell", this costs reports elsewhere. It joins the lone `&` in the text of a page and `import('./x').T['id']`.
4. **Both false reports on stored data have causes already named above.** Two keys with no likeness are taken for a pair because they are in one file, one only read and the other only written. And an older field that is still accepted is paired with a new field that nobody reads.
5. **The two stored faults that aren't certain** are a key with a changing part, noted on one end only, and a key in an app with one large file that isn't read.

Later: with the model's own package, the coverage line says its tools are not read, although their descriptions were read.

### A short look at `b43e57e00ab414226b7e029d88c57d6ef68561c2` (descriptions that go on out of sight)

No verdict, there is no marker yet. In my three sets nothing changed: 14 of the 60 planted tool faults are reported for certain, no look-alike is reported wrongly, and the unchanged apps have as many "can't tell" as before (17, 20, 4, 2, 0, 32 in the first set). The step helps apps of another kind, as its description says.

**New false reports, reported for certain.** The new reading rests on the sentence that code which puts a field into a description, or takes one out, has to write the name of that field. That is not so when the code goes through all fields. All of these are correct, small made-up apps. The version before said "can't tell" for each, this one reports a certain fault:

1. A loop puts the same beginning in front of every field (`props["p_" + k] = props.pop(k)`), and the function takes the field with that beginning. The same in TypeScript with `Object.fromEntries(Object.entries(...).map(...))`.
2. The old and the new names stand in a list in another code file, which doesn't speak of tools itself. With the list in the same file the answer is still "can't tell", which is right.
3. The old and the new names come from a data file (`renames.json`).

Another spelling of all names (`box_color` for `boxColor`) goes to a person, as the page of the code says. That is no certain report, but it is still a question about a correct app.

What decides is the step that is on the way, not only the names in the files. If a step on the way writes to a field whose name is computed (a key that is not a fixed text, or an object built from the entries of another one), the names of that tool are open and stay "can't tell". A step that only copies, sorts, checks or sends on can go on being compared as written.
