import { useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { addComment, closeTicket, getTicket, reopenTicket, solveTicket } from "../api/tickets";
import type { Ticket, TicketComment } from "../types";

// Keyed by the ticket's id: moving to another ticket starts a new page, so an answer for the
// ticket before never lands on it.
export function TicketDetail() {
  const { id = "" } = useParams();
  return <TicketView key={id} id={id} />;
}

function TicketView({ id }: { id: string }) {
  const [ticket, setTicket] = useState<Ticket | null>(null);
  const [comments, setComments] = useState<TicketComment[]>([]);
  const [reply, setReply] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    getTicket(id)
      .then((data) => {
        if (!current) return;
        setTicket(data.ticket);
        setComments(data.comments);
      })
      .catch((e: Error) => current && setLoadError(e.message));
    return () => {
      current = false;
    };
  }, [id]);

  // One change or reply at a time; a failure is shown beside the form and the draft stays.
  async function act(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setActionError(null);
    try {
      await work();
    } catch (e) {
      setActionError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  function send(event: FormEvent) {
    event.preventDefault();
    if (!reply.trim()) return;
    void act(async () => {
      const comment = await addComment(id, reply.trim());
      setComments((list) => [...list, comment]);
      setReply("");
    });
  }

  function change(action: (ticketId: string) => Promise<Ticket>) {
    void act(async () => {
      // The answer holds the fields the change touched: the rest of the ticket stays as shown.
      const changed = await action(id);
      setTicket((shown) => (shown ? { ...shown, ...changed } : shown));
    });
  }

  if (loadError) return <p className="error">{loadError}</p>;
  if (!ticket) return <p>Loading</p>;
  return (
    <article>
      <h1>{ticket.title}</h1>
      <p>
        {ticket.status}, {ticket.priority}
      </p>
      <p>{ticket.body}</p>
      <div>
        <button type="button" disabled={busy} onClick={() => change(solveTicket)}>
          Mark solved
        </button>
        <button type="button" disabled={busy} onClick={() => change(closeTicket)}>
          Close
        </button>
        <button type="button" disabled={busy} onClick={() => change(reopenTicket)}>
          Reopen
        </button>
      </div>
      <ol>
        {comments.map((comment) => (
          <li key={comment.id}>
            <strong>{comment.author_name}</strong>: {comment.body}
          </li>
        ))}
      </ol>
      <form onSubmit={send}>
        <textarea value={reply} onChange={(e) => setReply(e.target.value)} />
        <button type="submit" disabled={busy}>
          Reply
        </button>
      </form>
      {actionError && <p className="error">{actionError}</p>}
    </article>
  );
}
