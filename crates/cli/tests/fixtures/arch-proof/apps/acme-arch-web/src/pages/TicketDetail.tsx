import { useEffect, useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { addComment, closeTicket, getTicket, reopenTicket, solveTicket } from "../api/tickets";
import type { Ticket, TicketComment } from "../types";

export function TicketDetail() {
  const { id = "" } = useParams();
  const [ticket, setTicket] = useState<Ticket | null>(null);
  const [comments, setComments] = useState<TicketComment[]>([]);
  const [reply, setReply] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getTicket(id)
      .then((data) => {
        setTicket(data.ticket);
        setComments(data.comments);
      })
      .catch((e: Error) => setError(e.message));
  }, [id]);

  async function send(event: FormEvent) {
    event.preventDefault();
    if (!reply.trim()) return;
    const comment = await addComment(id, reply.trim());
    setComments((list) => [...list, comment]);
    setReply("");
  }

  async function change(action: (ticketId: string) => Promise<Ticket>) {
    try {
      setTicket(await action(id));
    } catch (e) {
      setError((e as Error).message);
    }
  }

  if (error) return <p className="error">{error}</p>;
  if (!ticket) return <p>Loading</p>;
  return (
    <article>
      <h1>{ticket.title}</h1>
      <p>
        {ticket.status}, {ticket.priority}
      </p>
      <p>{ticket.body}</p>
      <div>
        <button type="button" onClick={() => void change(solveTicket)}>
          Mark solved
        </button>
        <button type="button" onClick={() => void change(closeTicket)}>
          Close
        </button>
        <button type="button" onClick={() => void change(reopenTicket)}>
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
        <button type="submit">Reply</button>
      </form>
    </article>
  );
}
