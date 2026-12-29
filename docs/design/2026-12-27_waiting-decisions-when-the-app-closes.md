# Decisions that wait when the app is closed and the server is gone (#1713)

Status: open, not built. It needs a choice about the product, set out below.

## What happens today

A decision the server did not answer waits in the app. It stays on its row, is sent again every few seconds and holds the export. It is also written into the saved draft, and the draft is a file of the server: while the server is gone, nobody writes it.

So one case is left. The server is gone, a decision waits, and the app is closed. The decision is lost. After the next start the row shows what was stored before, and nothing says that a decision is missing.

What makes it rare: the app starts its server again when it ends (`crates/ui/src/server_watch.rs`), up to five times in a row. The line at the top says to keep the window open, and why. The case needs a server that does not come back, or a close within the seconds in which it starts. A crash of the app or of the computer in that time has the same effect.

## A second way to the same loss

After a restart the saved draft has the only copy of a decision that waits. **Start over** in the project dialog clears that draft before anything has read it, so the decision is lost. This was found by reading the code, not by running it. While the app stays open it cannot happen: the app keeps what waits by project.

The dialog says so now. Decisions stay, with one exception: one that could not be saved before Camerata was last closed is only in the draft, and to keep it the person continues first. The loss itself is still possible.

A file of the app's own (B below) closes this too, and then the exception can go from the dialog. Without it, **Start over** would have to read what waits in the draft and send it before it clears the draft.

## The choice

| | A. Ask before the app closes | B. The app keeps a file of its own | C. Both |
|---|---|---|---|
| What the reviewer sees | "3 decisions are not stored and would be lost. Keep the app open, or close and lose them." | Nothing. After the next start the decisions wait again and are sent. | The question only when the file cannot be written |
| Covers closing the window | yes | yes | yes |
| Covers a crash or a power cut | no | yes | yes |
| What it costs | Closing is held up when the server is away for good | Decisions and their reasons are in a second file that the server does not know | both |

What speaks against B without a yes to it:

- **Deleting a project.** "Delete this project and all its data" is done by the server and lists every file it removes. A file the app writes has to be on that list, also when it was written after the deletion, or a client's reasons stay on the disk.
- **Two copies.** The draft and the file can both hold the same decision, and one of them can be older. Each has the moment it was made, so the app can tell them apart. The rule for a decision that was taken back meanwhile has to be written down.
- **Two windows.** Each open copy of the app needs a file of its own, and the next start has to read all of them.
- **Who may read it.** The file needs the same folder and rights as the draft.

## Recommendation

B, with the file in the project's own data folder and on the server's list for deletion. It is the only one that also covers a crash, and the reviewer has nothing to decide. A is smaller and could come first: it adds one question and no file.

## What to answer

1. May the app write client decisions to a file of its own, next to the server's?
2. If not: may closing the app be held up by a question?
