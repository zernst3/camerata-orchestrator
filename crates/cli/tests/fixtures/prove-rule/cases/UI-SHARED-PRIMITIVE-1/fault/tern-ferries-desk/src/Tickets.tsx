import { useEffect, useRef, useState } from "react";

import { Button, Question } from "./ui";

export type Ticket = {
  id: string;
  code: string;
  passenger: string;
  leavesAt: string;
  state: "valid" | "used" | "refunded";
};

type Change = "send again" | "refund";

function StateBadge({ state }: { state: Ticket["state"] }) {
  return <span className={`badge ${state}`}>{state}</span>;
}

async function change(ticket: Ticket, what: Change): Promise<Ticket> {
  const response = await fetch(`/api/tickets/${ticket.id}/${what.replace(" ", "-")}`, {
    method: "POST",
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new Error(`the ticket answered ${response.status}`);
  return (await response.json()) as Ticket;
}

function TicketMenu({ ticket, onChanged }: { ticket: Ticket; onChanged: (ticket: Ticket) => void }) {
  const [shown, setShown] = useState(false);
  const [status, setStatus] = useState<"idle" | "busy" | "failed">("idle");
  const menu = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!shown) return;
    const outside = (event: PointerEvent) => !menu.current?.contains(event.target as Node) && setShown(false);
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [shown]);

  async function run(what: Change) {
    if (status === "busy") return;
    setStatus("busy");
    try {
      onChanged(await change(ticket, what));
      setStatus("idle");
      setShown(false);
    } catch {
      setStatus("failed");
    }
  }

  return (
    <div className="popover" ref={menu} onKeyDown={(event) => event.key === "Escape" && setShown(false)}>
      <button type="button" className="button quiet" aria-expanded={shown} onClick={() => setShown(!shown)}>
        More for {ticket.code}
      </button>
      {shown && (
        <div className="menu">
          <Button busy={status === "busy"} onClick={() => void run("send again")}>
            Send by email again
          </Button>
          <Question title="Refund" yes="Refund the ticket" onYes={() => void run("refund")}>
            <p>
              {ticket.passenger} gets the whole price back, and the ticket {ticket.code} is no longer valid.
            </p>
          </Question>
        </div>
      )}
      {status === "failed" && <p role="alert">The ticket was not changed. Please try again.</p>}
    </div>
  );
}

type Props = { tickets: Ticket[]; onChanged: (ticket: Ticket) => void };

export function Tickets({ tickets, onChanged }: Props) {
  const [words, setWords] = useState("");
  const search = useRef<HTMLInputElement>(null);

  // The scanner at the desk types the code of a ticket into the field that has the focus.
  useEffect(() => search.current?.focus(), []);

  const wanted = words.trim().toLowerCase();
  const shown = tickets.filter((t) => `${t.code} ${t.passenger}`.toLowerCase().includes(wanted));
  return (
    <section aria-label="Tickets of today">
      <label>
        Ticket code or name
        <input ref={search} type="search" value={words} onChange={(event) => setWords(event.target.value)} />
      </label>
      {shown.length === 0 && <p>No ticket fits.</p>}
      <ul>
        {shown.map((ticket) => (
          <li key={ticket.id}>
            {ticket.code} {ticket.passenger} <StateBadge state={ticket.state} />
            {ticket.state === "valid" && <TicketMenu ticket={ticket} onChanged={onChanged} />}
          </li>
        ))}
      </ul>
    </section>
  );
}
