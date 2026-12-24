import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { listTickets } from "../api/tickets";
import { TICKET_STATUSES, type Ticket, type TicketStatus } from "../types";

const FILTERS: Array<TicketStatus | "all"> = ["all", ...TICKET_STATUSES];

export function Tickets() {
  const [filter, setFilter] = useState<TicketStatus | "all">("open");
  const [tickets, setTickets] = useState<Ticket[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    setTickets([]);
    setError(null);
    listTickets(filter === "all" ? undefined : filter, controller.signal)
      .then(setTickets)
      .catch((e: Error) => {
        if (e.name !== "AbortError") setError(e.message);
      });
    return () => controller.abort();
  }, [filter]);

  return (
    <section>
      <h1>Tickets</h1>
      <div role="tablist">
        {FILTERS.map((name) => (
          <button key={name} type="button" aria-pressed={filter === name} onClick={() => setFilter(name)}>
            {name}
          </button>
        ))}
      </div>
      {error && <p className="error">{error}</p>}
      <ul>
        {tickets.map((ticket) => (
          <li key={ticket.id}>
            <Link to={`/tickets/${ticket.id}`}>{ticket.title}</Link> ({ticket.priority})
          </li>
        ))}
      </ul>
    </section>
  );
}
