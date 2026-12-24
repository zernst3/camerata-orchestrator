import { useState, type FormEvent } from "react";
import { Link, useParams } from "react-router-dom";
import { api } from "../api/client";
import { LinkCard } from "../components/LinkCard";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { atTime } from "../lib/words";

interface Message {
  id: string;
  mine: boolean;
  body: string;
  created_at: string;
}

const LINK = /https?:\/\/\S+/;

export function Messages() {
  const { id } = useParams();
  const threads = useApi<{ threads: { id: string; with_name: string; unread: number }[] }>("/messages/threads");
  return (
    <>
      <h1>Messages</h1>
      <Problem text={threads.problem} />
      <ul>
        {threads.data?.threads.map((thread) => (
          <li key={thread.id}>
            <Link to={`/messages/${thread.id}`}>{thread.with_name}</Link>
            {thread.unread > 0 && ` (${thread.unread} new)`}
          </li>
        ))}
      </ul>
      {id ? <Conversation key={id} id={id} /> : <NewMessage onSent={threads.reload} />}
    </>
  );
}

function Conversation({ id }: { id: string }) {
  const { data, problem } = useApi<{ messages: Message[] }>(`/messages/threads/${encodeURIComponent(id)}`);
  return (
    <section>
      <Problem text={problem} />
      {data?.messages.map((message) => (
        <div key={message.id} className="card">
          <p>{message.body}</p>
          {LINK.test(message.body) && <LinkCard address={message.body.match(LINK)?.[0] ?? ""} />}
          <p className="soft">
            {message.mine ? "you" : "they"}, {atTime(message.created_at)}
          </p>
        </div>
      ))}
    </section>
  );
}

function NewMessage({ onSent }: { onSent: () => void }) {
  const [to, setTo] = useState("");
  const [body, setBody] = useState("");
  const send = useAction(async () => {
    await api.post("/messages", { to: to.trim(), body });
    setBody("");
    onSent();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void send.run();
  }

  return (
    <form onSubmit={submit}>
      <h2>Write to somebody</h2>
      <label>
        Member number, as it stands on the card
        <input required value={to} onChange={(event) => setTo(event.target.value)} />
      </label>
      <label>
        Message
        <textarea required maxLength={4_000} value={body} onChange={(event) => setBody(event.target.value)} />
      </label>
      <Problem text={send.problem} />
      <button type="submit" disabled={send.running}>
        Send
      </button>
    </form>
  );
}
