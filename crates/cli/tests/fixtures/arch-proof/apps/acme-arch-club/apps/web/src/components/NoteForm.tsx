import { useState, type FormEvent } from "react";
import { useAction } from "../lib/useAction";
import { Problem } from "./Problem";

/** Changes the note that the coach sees beside a booking. */
export function NoteForm({ bookingId, note, onClose }: { bookingId: string; note: string; onClose: () => void }) {
  const [text, setText] = useState(note);
  const [saved, setSaved] = useState(false);
  const save = useAction(async () => {
    setSaved(false);
    await fetch(`/api/bookings/${bookingId}/note`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ note: text }),
    });
    setSaved(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        For the coach
        <textarea value={text} onChange={(event) => setText(event.target.value)} />
      </label>
      {saved && <p role="status">The coach will see your note.</p>}
      <Problem text={save.problem} />
      <button type="submit" disabled={save.running}>
        Save
      </button>
      <button type="button" className="plain" onClick={onClose}>
        Close
      </button>
    </form>
  );
}
