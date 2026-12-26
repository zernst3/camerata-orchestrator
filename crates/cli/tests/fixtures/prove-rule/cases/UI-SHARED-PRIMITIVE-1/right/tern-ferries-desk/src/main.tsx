import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

import { Departures, type Departure } from "./Departures";
import { Tickets, type Ticket } from "./Tickets";

type Desk = { departures: Departure[]; tickets: Ticket[] };

function TicketDesk() {
  const [desk, setDesk] = useState<Desk>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const left = new AbortController();
    fetch("/api/desk/today", { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the desk answered ${response.status}`);
        setDesk((await response.json()) as Desk);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, []);

  function replace(ticket: Ticket) {
    setDesk((now) => now && { ...now, tickets: now.tickets.map((t) => (t.id === ticket.id ? ticket : t)) });
  }

  if (failed) return <p role="alert">The desk could not be loaded. Please load the page again.</p>;
  if (!desk) return <p>Loading the desk…</p>;
  return (
    <main>
      <h1>Ticket desk</h1>
      <Departures
        departures={desk.departures}
        onSell={(departure) => window.location.assign(`/sell/${encodeURIComponent(departure.id)}`)}
      />
      <Tickets tickets={desk.tickets} onChanged={replace} />
    </main>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <TicketDesk />
    </ErrorBoundary>
  </StrictMode>,
);
