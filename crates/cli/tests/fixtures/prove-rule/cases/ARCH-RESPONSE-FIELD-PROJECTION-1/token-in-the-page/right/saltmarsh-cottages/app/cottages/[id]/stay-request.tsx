"use client";

import { useActionState, useState } from "react";

export interface RequestState {
  sent: boolean;
  problem: string | null;
}

interface Props {
  cottage: { id: string; sleeps: number; nightlyCents: number };
  weeks: string[];
  send: (before: RequestState, form: FormData) => Promise<RequestState>;
}

const saturday = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeZone: "UTC" });

export function StayRequest({ cottage, weeks, send }: Props) {
  const [state, submit, pending] = useActionState(send, { sent: false, problem: null });
  const [guests, setGuests] = useState(2);
  if (state.sent) {
    return <p role="status">Thank you. The office answers within one working day.</p>;
  }
  return (
    <form action={submit}>
      <h2>Ask for a week</h2>
      <input type="hidden" name="cottageId" value={cottage.id} />
      <label htmlFor="from">From</label>
      <select id="from" name="from" required>
        {weeks.map((week) => (
          <option key={week} value={week}>
            {saturday.format(new Date(week))}
          </option>
        ))}
      </select>
      <label htmlFor="guests">Guests</label>
      <input
        id="guests"
        name="guests"
        type="number"
        min={1}
        max={cottage.sleeps}
        value={guests}
        onChange={(event) => setGuests(event.target.valueAsNumber || 1)}
      />
      <label htmlFor="email">Email</label>
      <input id="email" name="email" type="email" required />
      <label htmlFor="message">Message</label>
      <textarea id="message" name="message" maxLength={1000} />
      <p>A week costs {((cottage.nightlyCents * 7) / 100).toFixed(2)} euros.</p>
      {state.problem && <p role="alert">{state.problem}</p>}
      <button disabled={pending || weeks.length === 0}>Send</button>
    </form>
  );
}
