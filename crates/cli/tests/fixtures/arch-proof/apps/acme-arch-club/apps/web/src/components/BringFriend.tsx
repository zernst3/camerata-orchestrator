import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { useAction } from "../lib/useAction";
import { atTime } from "../lib/words";
import { Problem } from "./Problem";

interface Props {
  booking: { id: string; title: string; starts_at: string };
}

/** Asks a friend to come along to a course. The text is always the same, only the course changes. */
export function BringFriend({ booking }: Props) {
  const [friend, setFriend] = useState("");
  const [asked, setAsked] = useState<string | null>(null);
  const ask = useAction(async () => {
    setAsked(null);
    await api.post(`/bookings/${booking.id}/friend`, {
      to: friend,
      subject: `Will you come along to ${booking.title}?`,
      body: `I have a seat on ${atTime(booking.starts_at)}. There is still room, have a look at the page of the club.`,
    });
    setAsked(friend);
    setFriend("");
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void ask.run();
  }

  return (
    <form onSubmit={submit}>
      <label>
        Bring a friend
        <input type="email" required value={friend} onChange={(event) => setFriend(event.target.value)} />
      </label>
      {asked && <p role="status">We have written to {asked}.</p>}
      <Problem text={ask.problem} />
      <button type="submit" disabled={ask.running}>
        Ask
      </button>
    </form>
  );
}
