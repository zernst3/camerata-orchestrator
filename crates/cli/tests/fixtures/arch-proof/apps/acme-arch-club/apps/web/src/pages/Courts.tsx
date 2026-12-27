import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { onDay } from "../lib/words";

interface Slot {
  id: string;
  court: string;
  play_on: string;
  start_at: string;
  hours: number;
}

const HOURS = Array.from({ length: 17 }, (_, n) => `${String(n + 6).padStart(2, "0")}:00`);

export function Courts() {
  const today = new Date().toISOString().slice(0, 10);
  const [day, setDay] = useState(today);
  const [from, setFrom] = useState("18:00");
  const [hours, setHours] = useState(1);
  const [asked, setAsked] = useState<string | null>(null);
  const free = useApi<{ courts: { id: string; name: string }[] }>(asked);
  const mine = useApi<{ slots: Slot[] }>("/courts/slots/mine");

  const take = useAction(async (courtId: string) => {
    await api.post(`/courts/${courtId}/slots`, { day, from, hours });
    setAsked(null);
    mine.reload();
  });

  function look(event: FormEvent) {
    event.preventDefault();
    setAsked(`/courts/free?${new URLSearchParams({ day, from, hours: String(hours) })}`);
  }

  return (
    <>
      <h1>Courts</h1>
      <form onSubmit={look} onChange={() => setAsked(null)}>
        <label>
          Day
          <input type="date" min={today} required value={day} onChange={(event) => setDay(event.target.value)} />
        </label>
        <label>
          From
          <select value={from} onChange={(event) => setFrom(event.target.value)}>
            {HOURS.map((hour) => (
              <option key={hour}>{hour}</option>
            ))}
          </select>
        </label>
        <label>
          Hours
          <input
            type="number"
            min={1}
            max={3}
            value={hours}
            onChange={(event) => setHours(Number(event.target.value))}
          />
        </label>
        <button type="submit">What is free?</button>
      </form>

      <Problem text={free.problem ?? take.problem} />
      {asked && free.data && (
        <ul>
          {free.data.courts.map((court) => (
            <li key={court.id}>
              {court.name}{" "}
              <button type="button" onClick={() => void take.run(court.id)} disabled={take.running}>
                Take it
              </button>
            </li>
          ))}
          {free.data.courts.length === 0 && <li className="soft">No court is free at this time.</li>}
        </ul>
      )}

      <h2>My hours</h2>
      <Problem text={mine.problem} />
      <ul className="cards">
        {mine.data?.slots.map((slot) => (
          <SlotCard key={slot.id} slot={slot} isToday={slot.play_on === today} onChange={mine.reload} />
        ))}
      </ul>
    </>
  );
}

function SlotCard({ slot, isToday, onChange }: { slot: Slot; isToday: boolean; onChange: () => void }) {
  const [message, setMessage] = useState<string | null>(null);
  const open = useAction(async () => {
    setMessage(null);
    const answer = await api.post<{ message: string }>(`/courts/slots/${slot.id}/door`);
    setMessage(answer.message);
  });
  const giveBack = useAction(async () => {
    await api.remove(`/courts/slots/${slot.id}`);
    onChange();
  });
  return (
    <li className="card">
      <h3>{slot.court}</h3>
      <p>
        {onDay(slot.play_on)}, {slot.start_at.slice(0, 5)}, {slot.hours} h
      </p>
      {message && <p role="status">{message}</p>}
      <Problem text={open.problem ?? giveBack.problem} />
      {isToday && (
        <button type="button" onClick={open.run} disabled={open.running}>
          Open the door
        </button>
      )}
      <button type="button" className="plain" onClick={giveBack.run} disabled={giveBack.running}>
        Give it back
      </button>
    </li>
  );
}
