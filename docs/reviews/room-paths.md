Cloud review (room paths)
Head: 80740666fc6f5750d0c4c86e3312d48b217bafee
Part A is done, part B follows. No verdict yet.

## A. The room

**It is as tight as before.** I found no record in which a path outside passes that this very call did not make itself.

### 1. `own_files.rs` and `parse_session_in`

80,000 random session records went through the old and the new code: 40,000 with many kinds of path, 40,000 with few paths, so that Write, Edit, Read and Grep often meet in the same file. A third reading of the rule, written on its own, judged each path. Every path that was outside before and is not now is one of these, without exception:

- a Write below this room's own scratch folder that Claude Code's record calls `create`, and what comes after it in that same file (Write, Edit, Read, Grep);
- a Write or an Edit there that was refused.

No path is newly outside, and what counts as read is the same (a search in the agent's own note is no longer entered as a search of the room, which is right). Tried by hand or in the random records, all outside:

| Made up | Result |
|---|---|
| another session's id, another room's folder, another user's `claude-502` | outside |
| `..`, `./`, a doubled slash below the temp folder, a link as the file, a folder on the way or the scratch folder | outside |
| `Scratchpad`, `/private/TMP`, the room's name in small letters (a Mac would open the same file) | outside, the careful side |
| a file that was there (`update`), then read | outside |
| a tool result whose text is `{"type":"create"}`, `create` one level deeper, in a list or in capitals | outside |
| two results in one record that says `create` | outside |
| a Read before the Write, an Edit of a file this call did not make, a Write without a result | outside |
| Glob, LS or Grep on the scratch folder or its parents | outside |

A refused Write passes for any session id, but only below this room's own project folder. It wrote nothing and showed nothing, so that is right. A refused Read stays outside.

### 2. `room_scratch_denials`

It only makes deny rules, so it can't open anything. Brackets, `*`, `?` and `\` are escaped, spaces need nothing. A room below `/tmp/claude-…` gets no rule for that base. See "Later" 3 for the one form in which it could close the room.

### 3. The second attempt

- **Exactly once, only for this reason.** There is no loop, and only a failure that starts with the transport's own prefix counts.
- **Nothing of the first attempt is left.** The room, the conversation and the output folder are new; answer, trace and problems are dropped.
- **Costs.** Both attempts are on the meter, the first one also as wasted. The run's folder keeps the whole spend (`RunSpend`), so a resume with a spend limit counts the discarded attempt too, although the stored part holds only the second one's figures.
- **Stops.** The operator's stop, the outage stop, the projection and the spend limit are asked before the second attempt, with a permit of its own. If one says no, the part is a failed part and the run is incomplete.
- **Calls with an API key** never give that failure, and nothing else in their way has changed.
