Cloud review (Group severity)
Head: f94fe685aa3588c7b28c7ddda6b7b69edb2f093b
VERDICT: CHANGES

# One severity for a whole group: review 1

Branch `claude/eager-thompson-gbkcu7`, the two commits after aff4d6b4cd2fdde37e3fdb661c720715f7f1b655.

The piece does what it should in one window and one inspection. Three things have to change:

- A decision can cover rows that are critical by now and were shown as low.
- After a rescan a severity can count for another group that got the same number.
- The app names a way to undo both steps that doesn't exist.

## Must-fix

### 1. A group decision covers critical rows that its sender saw as low

`decisions/routes.rs` compares the severity that the sender saw only for rows whose severity is set on
this group **now** (`keep.severity_set_here`). When that severity was taken back meanwhile, the row is no
longer in that list and nothing is compared. The check of the holds doesn't catch it when the rows were
decided before, because then they aren't held in either state.

Run through the server's routes, two rows that the engine rated critical:

1. The group is confirmed. Then it's set to low.
2. Window 2 opens the group. It shows two rows, confirmed and low.
3. Window 1 takes the severity back. The server allows it, since the group was confirmed as critical.
4. Window 2 marks the group as false positive and sends what it saw (`"severity": "low"`).

The answer is 200 and two rows are written. Both are critical and false positive, the gate holds nothing
and the client never reads of them as problems. The same happens to one row when only its own edit is
discarded. Before this piece the screen left such rows out, so this is new. The commit says "no row is
covered at a severity its sender has not seen".

**Repair:** compare the severity of every row that the decision would write, whenever the sender names one,
and refuse at least when the row is critical or high now and was shown lower. `raised_since_shown` does
that already for "Apply to them too". Test: the four steps above.

### 2. After a rescan the severity counts for another group with the same number

`Edit::group_node` holds a node id. A rule group's id is a running number inside its rule
(`sub:<rule>/1`, `/2`, given anew by every inspection). `severity_set_on` compares only that id.

Run through the routes: rows a and b are group 1, c, d and e are group 2. Group 1 is set to medium. The next
inspection finds the same rows and forms the groups a, d, e (now 1) and b, c (now 2). A decision on the new
group 1 covers a, although its severity was given to a group that no longer exists. The plan says "1 row, its
severity was set with the group: medium.", which isn't true. Row b, with the same severity from the same
step, stays out. The rule of this piece is that a severity from another group stays out.

**Repair:** let the severity count for the group only in the inspection it was set in. The edit knows that
already (`Edit::run_id`). After a rescan the rows then stay out, as in the version before. Comparing the
members of the group would work too. Test: the example above.

### 3. "Undo the decision on the group first, then the severity" can't be done in the app

The refusal and the user guide ("To take both back, undo the decision first, then the severity.") name a
second step that has no button. Clicked through in the whole app:

- **One window:** `E` `S` medium, then `C`. The bar of the decision replaces the bar of the severity. After Undo
  the decision is gone, all severities are still there and no button takes them back.
- **Two windows:** the other one confirms, this one presses Undo on the severity. The refusal comes up as a
  message with the rows, which is good. The bar is spent by then ("Undo no longer available"). After the
  decision was undone it stays spent.

The pane of a row has no way to discard a severity that applies either, only a stale one. So "discarded row
by row" in the first commit holds for the route and not for a person.

**Repair, either one:** give the severity a way back that lasts (the bar armed again after the refusal and after
the decision's Undo, or a line in the group's pane). Or say in both texts what a person can do: Undo works
for five seconds, after that set the severity again.

## What I checked and found right

- **Random reviews against a small model of my own**, written from the task and not from the code: 650 reviews of
  five rows and up to nine steps each (severity on a rule group, a Fix or a rule, with and without "Change them
  too", severity on one row, decision on a group or a row, both kinds of Undo). After every step the
  severity, the edit in force, the decision and the holds of each row were compared. No difference. In
  551 of them the package was built: the same severity and the same reason as in the table on each row. They
  run in one window, so they can't show must-fix 1.
- **A row rated singly stays out**, also when it was rated after the group. So does a row with a decision of its own.
- **Each Undo takes back exactly its own step.** An earlier severity of a person comes back, a later one stays.
- **Two requests at once**, 60 times: decision and Undo, decision and a new severity. Always one of them was
  refused and nothing was half written.
- **An older record** without the two new fields, or without the second one: the row stays out of the
  group's decision and ships its severity and reason, as before.
- **Workbook, CSV and JSON** say the severity and the reason on each row. The internal ids are in none of the
  files.
- **The refusal for critical and high** comes up as a message in the table and names up to five rows with
  file, line and severity. The rest is counted.
- **Author's tests here:** the 14 click-throughs on group severity and lost decisions, 11 tests of the new
  routes, 1,507 of ui-core and 303 of the shared types pass. Of the server's tests on edits, decisions, gate, view
  and export 1,978 pass and one fails, `the_gate_refuses_the_operators_home_directory_on_every_surface`. It
  fails on this machine at older heads too, because of its home directory.
- **GitHub at this head:** format, clippy and the gates are green. The tests of the changed crates were still running when this
  was written.

## Later

- **"Nobody decided that" isn't always true.** A person rates one row critical, takes it along with "Change them
  too" to medium, then the group is confirmed. The Undo is refused with those words, although the
  critical came from a person and would be their decision again. Safe, but the words are off.
- **Same second:** times are whole seconds. By reading: a severity set in the same second as a
  confirmation counts as set before it, so its Undo is refused. It fails to the safe side.
- **A severity from another window on another group** (the Fix instead of the rule group) leaves the row out of the
  decision without a word. The number of written rows is right.

## For the owner

- `E` on a group waits for a second letter now. The summary, which was `E`, is `E` `E`.
- "Change them too" makes a severity that a person gave to one row a severity of the group, so a later decision
  on the group covers that row. It takes a press of its own and the plan counts the row.
