import { useState, type FormEvent } from "react";
import { useParams } from "react-router-dom";
import { api } from "../api/client";
import type { components } from "../api/schema";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";

type Coach = components["schemas"]["Coach"];

export function CoachPage() {
  const { id = "" } = useParams();
  const { data: coach, problem } = useApi<Coach>(`/coaches/${encodeURIComponent(id)}`);
  const [hasPicture, setHasPicture] = useState(true);

  if (problem) return <Problem text={problem} />;
  if (!coach) return <p className="soft">One moment...</p>;
  return (
    <article>
      <h1>{coach.name}</h1>
      {hasPicture && (
        <img
          src={`/api/coaches/${coach.id}/portrait`}
          alt={`Portrait of ${coach.name}`}
          width={240}
          height={240}
          onError={() => setHasPicture(false)}
        />
      )}
      <p>{coach.headline}</p>
      <p>{coach.about}</p>
      <LessonForm coach={coach} />
      <TellForm coach={coach} />
    </article>
  );
}

function LessonForm({ coach }: { coach: Coach }) {
  const [wish, setWish] = useState("");
  const [asked, setAsked] = useState(false);
  const ask = useAction(async () => {
    // The server knows a coach as a trainer.
    await api.post("/lessons", { trainer: coach.id, wish });
    setAsked(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void ask.run();
  }

  if (asked) return <p role="status">{coach.name} will write to you.</p>;
  return (
    <form onSubmit={submit}>
      <h2>A lesson of your own</h2>
      <label>
        What would you like to learn?
        <textarea maxLength={500} value={wish} onChange={(event) => setWish(event.target.value)} />
      </label>
      <Problem text={ask.problem} />
      <button type="submit" disabled={ask.running}>
        Ask for a lesson
      </button>
    </form>
  );
}

function TellForm({ coach }: { coach: Coach }) {
  const [to, setTo] = useState("");
  const [subject, setSubject] = useState(`Have a look at ${coach.name}`);
  const [words, setWords] = useState("");
  const [told, setTold] = useState(false);
  const tell = useAction(async () => {
    setTold(false);
    await api.post(`/coaches/${coach.id}/tell`, { to, subject, words });
    setTo("");
    setWords("");
    setTold(true);
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void tell.run();
  }

  return (
    <form onSubmit={submit} onChange={() => setTold(false)}>
      <h2>Tell a friend</h2>
      <label>
        Email address
        <input type="email" required value={to} onChange={(event) => setTo(event.target.value)} />
      </label>
      <label>
        Heading
        <input required maxLength={150} value={subject} onChange={(event) => setSubject(event.target.value)} />
      </label>
      <label>
        What you want to say
        <textarea required maxLength={3_000} value={words} onChange={(event) => setWords(event.target.value)} />
      </label>
      {told && <p role="status">Your friend gets a mail.</p>}
      <Problem text={tell.problem} />
      <button type="submit" disabled={tell.running}>
        Send
      </button>
    </form>
  );
}
