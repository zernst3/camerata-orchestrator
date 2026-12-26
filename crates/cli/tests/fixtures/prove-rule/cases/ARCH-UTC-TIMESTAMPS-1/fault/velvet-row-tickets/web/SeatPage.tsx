import { useCallback, useEffect, useState } from "react";

interface Show {
  id: string;
  title: string;
  starts_local: string;
  zone: string;
  on_sale: boolean;
  free_seats: string[];
}

interface Hold {
  id: string;
  seat: string;
  secret: string;
  held_until: string;
}

/** How long the seat stays with the guest. Calls `onOver` once when the time is up. */
function Countdown({ until, onOver }: { until: string; onOver: () => void }) {
  const [left, setLeft] = useState(() => new Date(until).getTime() - Date.now());

  useEffect(() => {
    const timer = setInterval(() => setLeft(new Date(until).getTime() - Date.now()), 1000);
    return () => clearInterval(timer);
  }, [until]);

  const over = left <= 0;
  useEffect(() => {
    if (over) {
      onOver();
    }
  }, [over, onOver]);

  const seconds = Math.max(0, Math.ceil(left / 1000));
  return (
    <p role="timer">
      Yours for {Math.floor(seconds / 60)}:{String(seconds % 60).padStart(2, "0")}
    </p>
  );
}

/** The time on the poster, as in "2027-03-14 at 19:30 (Europe/Vienna)". */
function posterTime(show: Show): string {
  const [day, clock = ""] = show.starts_local.split("T");
  return `${day} at ${clock.slice(0, 5)} (${show.zone})`;
}

export function SeatPage({ showId, onPay }: { showId: string; onPay: (hold: Hold) => void }) {
  const [show, setShow] = useState<Show>();
  const [hold, setHold] = useState<Hold>();
  const [notice, setNotice] = useState("");
  const [visit, setVisit] = useState(0);

  useEffect(() => {
    const leaving = new AbortController();
    fetch(`/api/shows/${encodeURIComponent(showId)}`, { signal: leaving.signal })
      .then((answer) => (answer.ok ? answer.json() : Promise.reject(new Error("show"))))
      .then(setShow)
      .catch(() => {
        if (!leaving.signal.aborted) {
          setNotice("We can't show the seats right now. Please reload the page.");
        }
      });
    return () => leaving.abort();
  }, [showId, visit]);

  async function choose(seat: string) {
    setNotice("");
    const answer = await fetch(`/api/shows/${encodeURIComponent(showId)}/holds`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ seat }),
    }).catch(() => undefined);
    if (answer?.ok) {
      setHold(await answer.json());
      return;
    }
    setNotice(
      answer?.status === 409
        ? "This seat has just been taken. Please choose another one."
        : "That didn't work. Please try again in a moment.",
    );
    setVisit((count) => count + 1);
  }

  async function giveBack(held: Hold) {
    // When this doesn't arrive, the seat is free again as soon as the hold runs out.
    await fetch(`/api/holds/${held.id}`, {
      method: "DELETE",
      headers: { "x-hold-secret": held.secret },
    }).catch(() => undefined);
    setHold(undefined);
    setVisit((count) => count + 1);
  }

  const release = useCallback(() => {
    setHold(undefined);
    setNotice("Your time is up, and the seat is free again.");
    setVisit((count) => count + 1);
  }, []);

  if (!show) {
    return <p role="status">{notice || "One moment"}</p>;
  }
  return (
    <main>
      <h1>{show.title}</h1>
      <p>{posterTime(show)}</p>
      <p role="alert">{notice}</p>
      {hold ? (
        <section>
          <h2>Seat {hold.seat}</h2>
          <Countdown until={hold.held_until} onOver={release} />
          <button onClick={() => onPay(hold)}>Pay now</button>
          <button onClick={() => void giveBack(hold)}>Choose another seat</button>
        </section>
      ) : (
        <ul>
          {show.free_seats.map((seat) => (
            <li key={seat}>
              <button disabled={!show.on_sale} onClick={() => void choose(seat)}>
                {seat}
              </button>
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}
