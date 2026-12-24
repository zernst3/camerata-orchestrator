import { useState, type FormEvent } from "react";
import {
  NEWSLETTERS_PATH,
  addNewsletter,
  readNewsletter,
  saveNewsletter,
  sendNewsletter,
  type NewsletterLine,
} from "../../api/office";
import { Problem } from "../../components/Problem";
import { useAction } from "../../lib/useAction";
import { useApi } from "../../lib/useApi";
import { onDay } from "../../lib/words";

const WORDS = { draft: "Draft", queued: "On its way", sent: "Sent" };

export function Newsletters() {
  const { data, problem, reload } = useApi<{ newsletters: NewsletterLine[] }>(NEWSLETTERS_PATH);
  const [id, setId] = useState<string | null>(null);
  const [subject, setSubject] = useState("");
  const [body, setBody] = useState("");

  const open = useAction(async (letterId: string) => {
    const letter = await readNewsletter(letterId);
    setId(letter.id);
    setSubject(letter.subject);
    setBody(letter.body);
  });
  const save = useAction(async () => {
    if (id) await saveNewsletter(id, { subject, body });
    else setId((await addNewsletter({ subject, body })).id);
    reload();
  });
  const send = useAction(async (letterId: string) => {
    if (!window.confirm("Send this newsletter to everybody who wants it?")) return;
    await sendNewsletter(letterId);
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void save.run();
  }

  function startNew() {
    setId(null);
    setSubject("");
    setBody("");
  }

  return (
    <>
      <h1>Newsletters</h1>
      <Problem text={problem ?? open.problem ?? save.problem ?? send.problem} />
      <table>
        <tbody>
          {data?.newsletters.map((letter) => (
            <tr key={letter.id}>
              <td>{letter.subject}</td>
              <td>{onDay(letter.created_at)}</td>
              <td>{WORDS[letter.state]}</td>
              <td>
                {letter.state === "draft" && (
                  <>
                    <button type="button" className="plain" onClick={() => void open.run(letter.id)}>
                      Write on
                    </button>
                    <button type="button" className="plain" onClick={() => void send.run(letter.id)}>
                      Send
                    </button>
                  </>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <form onSubmit={submit}>
        <h2>{id ? "Write on" : "A new one"}</h2>
        <label>
          Subject
          <input required maxLength={160} value={subject} onChange={(event) => setSubject(event.target.value)} />
        </label>
        <label>
          Text
          <textarea required rows={12} value={body} onChange={(event) => setBody(event.target.value)} />
        </label>
        <button type="submit" disabled={save.running}>
          Save the draft
        </button>
        <button type="button" className="plain" onClick={startNew}>
          Start a new one
        </button>
      </form>
    </>
  );
}
