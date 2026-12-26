import { useCallback, useEffect, useRef, useState } from "react";
import { z } from "zod";

/** The screen above each station of the kitchen: the open tickets, oldest first. */

const STATIONS = ["grill", "fryer", "salads", "desserts"] as const;
type Station = (typeof STATIONS)[number];

const ticketList = z.array(
  z.object({
    id: z.string(),
    table: z.string(),
    waitingMinutes: z.number().int().nonnegative(),
    note: z.string().nullable(),
    dishes: z.array(z.object({ name: z.string(), count: z.number().int().positive() })),
  }),
);
type Ticket = z.infer<typeof ticketList>[number];

const LATE_AFTER_MINUTES = 15;

/** The server sends the whole list each time a ticket comes, goes or gets a minute older. */
function followStation(
  station: Station,
  onTickets: (tickets: Ticket[]) => void,
  onProblem: (problem: string) => void,
): () => void {
  const stream = new EventSource(`/api/stations/${station}/tickets`);
  stream.addEventListener("tickets", (event) => {
    const list = ticketList.safeParse(JSON.parse(event.data));
    if (list.success) {
      onTickets(list.data);
      onProblem("");
    } else {
      onProblem("The list could not be read. Please call the office.");
    }
  });
  stream.addEventListener("error", () => onProblem("No connection to the till."));
  return () => stream.close();
}

async function finishTicket(station: Station, ticketId: string): Promise<void> {
  const answer = await fetch(`/api/stations/${station}/tickets/${ticketId}/finished`, {
    method: "PUT",
  });
  if (!answer.ok) {
    throw new Error(`the ticket was not finished: ${answer.status}`);
  }
}

function TicketCard({
  ticket,
  place,
  onFinish,
}: {
  ticket: Ticket;
  place: number;
  onFinish: (ticket: Ticket) => void;
}) {
  const late = ticket.waitingMinutes >= LATE_AFTER_MINUTES;
  return (
    <article className={late ? "ticket ticket-late" : "ticket"}>
      <header>
        <span className="place">{place}</span>
        <h2>Table {ticket.table}</h2>
        <span>{ticket.waitingMinutes} min</span>
      </header>
      <ul>
        {ticket.dishes.map((dish) => (
          <li key={dish.name}>
            {dish.count} × {dish.name}
          </li>
        ))}
      </ul>
      {ticket.note && <p className="note">{ticket.note}</p>}
      <button type="button" onClick={() => onFinish(ticket)}>
        Finished
      </button>
    </article>
  );
}

function StationBoard({ station }: { station: Station }) {
  const [tickets, setTickets] = useState<Ticket[]>();
  const [problem, setProblem] = useState("");
  const underway = useRef(new Set<string>());

  useEffect(() => followStation(station, setTickets, setProblem), [station]);

  const finish = useCallback(
    async (ticket: Ticket) => {
      if (underway.current.has(ticket.id)) {
        return;
      }
      underway.current.add(ticket.id);
      try {
        await finishTicket(station, ticket.id);
        setTickets((list) => list?.filter((other) => other.id !== ticket.id));
      } catch {
        setProblem(`Table ${ticket.table} is still open. Please press again.`);
      } finally {
        underway.current.delete(ticket.id);
      }
    },
    [station],
  );

  // The steel keypad under the screen types a digit: 1 finishes the first ticket, 2 the second.
  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      const ticket = event.repeat ? undefined : tickets?.[Number(event.key) - 1];
      if (ticket) {
        void finish(ticket);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [tickets, finish]);

  return (
    <main>
      <h1>{station}</h1>
      {problem && <p role="alert">{problem}</p>}
      {!tickets ? (
        <p role="status">Waiting for the tickets</p>
      ) : tickets.length === 0 ? (
        <p>Nothing to cook.</p>
      ) : (
        <div className="tickets">
          {tickets.map((ticket, index) => (
            <TicketCard key={ticket.id} ticket={ticket} place={index + 1} onFinish={finish} />
          ))}
        </div>
      )}
    </main>
  );
}

/** The tablet dims after a minute without a touch, and a touch or a key wakes it. */
function useDimmed(afterMs: number): boolean {
  const [dimmed, setDimmed] = useState(false);

  useEffect(() => {
    const leaving = new AbortController();
    let timer = setTimeout(() => setDimmed(true), afterMs);
    const wake = () => {
      clearTimeout(timer);
      setDimmed(false);
      timer = setTimeout(() => setDimmed(true), afterMs);
    };
    window.addEventListener("pointerdown", wake, { signal: leaving.signal });
    window.addEventListener("keyup", wake, { signal: leaving.signal });
    return () => {
      leaving.abort();
      clearTimeout(timer);
    };
  }, [afterMs]);

  return dimmed;
}

export function KitchenBoard({ firstStation }: { firstStation: Station }) {
  const [station, setStation] = useState<Station>(firstStation);
  const dimmed = useDimmed(60_000);

  return (
    <div className={dimmed ? "board board-dimmed" : "board"}>
      <nav aria-label="Stations">
        {STATIONS.map((name) => (
          <button
            key={name}
            type="button"
            aria-pressed={name === station}
            onClick={() => setStation(name)}
          >
            {name}
          </button>
        ))}
      </nav>
      <StationBoard key={station} station={station} />
    </div>
  );
}
