import { useState, type FormEvent } from "react";
import { api } from "../api/client";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { atTime, onDay } from "../lib/words";

interface Calendar {
  feed_url: string;
  busy: string[];
  checked_at: string;
}

/** Connects a calendar from somewhere else, so that a person sees which days are taken. */
export function CalendarPage() {
  const { data, problem, reload } = useApi<{ calendar: Calendar | null }>("/me/calendar");
  const [address, setAddress] = useState("");
  const connect = useAction(async () => {
    await api.put("/me/calendar", { address });
    setAddress("");
    reload();
  });
  const forget = useAction(async () => {
    await api.remove("/me/calendar");
    reload();
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    void connect.run();
  }

  const today = new Date().toISOString().slice(0, 10);
  const calendar = data?.calendar;
  return (
    <>
      <h1>My calendar</h1>
      <Problem text={problem} />
      {calendar && (
        <>
          <p>
            Connected with {new URL(calendar.feed_url).hostname}, read on {atTime(calendar.checked_at)}.
          </p>
          <h2>Days on which you are busy</h2>
          <ul>
            {calendar.busy
              .filter((day) => day >= today)
              .slice(0, 30)
              .map((day) => (
                <li key={day}>{onDay(day)}</li>
              ))}
          </ul>
          <Problem text={forget.problem} />
          <button type="button" className="plain" onClick={forget.run} disabled={forget.running}>
            Forget this calendar
          </button>
        </>
      )}
      <form onSubmit={submit}>
        <label>
          Address of your calendar, from its sharing page
          <input
            type="url"
            required
            placeholder="https://"
            value={address}
            onChange={(event) => setAddress(event.target.value)}
          />
        </label>
        <Problem text={connect.problem} />
        <button type="submit" disabled={connect.running}>
          {calendar ? "Read it again" : "Connect"}
        </button>
      </form>
    </>
  );
}
