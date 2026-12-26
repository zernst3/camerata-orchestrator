import { useState } from "react";

type Line = { id: string; work: string; copies: number; centsEach: number };
type Delivery = { id: string; name: string; street: string; town: string; copies: number; hint: string };
export type Quote = { id: string; customer: string; lines: Line[]; deliveries: Delivery[] };

const STEPS = ["Fold and gather", "Sew the sections", "Glue the spine", "Make the cover", "Press overnight"];
const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

function together(lines: Line[]): number {
  return lines.reduce((sum, line) => sum + line.copies * line.centsEach, 0);
}

function wholeNumber(text: string): number {
  return Math.max(0, Math.trunc(Number(text)) || 0);
}

type WorkTableProps = { lines: Line[]; onLines: (lines: Line[]) => void };

/** What the bindery does for the customer, one row for each kind of work. */
function WorkTable({ lines, onLines }: WorkTableProps) {
  function change(id: string, changed: Partial<Line>) {
    onLines(lines.map((line) => (line.id === id ? { ...line, ...changed } : line)));
  }

  return (
    <section aria-label="Work">
      <table>
        <thead>
          <tr>
            <th scope="col">Work</th>
            <th scope="col">Copies</th>
            <th scope="col">Price each</th>
            <th scope="col">Together</th>
            <td />
          </tr>
        </thead>
        <tbody>
          {lines.map((line, position) => (
            <tr key={position}>
              <td>
                <input
                  aria-label="Work"
                  value={line.work}
                  maxLength={120}
                  onChange={(event) => change(line.id, { work: event.target.value })}
                />
              </td>
              <td>
                <input
                  aria-label="Copies"
                  type="number"
                  min={0}
                  value={line.copies}
                  onChange={(event) => change(line.id, { copies: wholeNumber(event.target.value) })}
                />
              </td>
              <td>{euros.format(line.centsEach / 100)}</td>
              <td>{euros.format((line.copies * line.centsEach) / 100)}</td>
              <td>
                <button type="button" onClick={() => onLines(lines.filter((other) => other.id !== line.id))}>
                  Remove {line.work}
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <button
        type="button"
        onClick={() => onLines([...lines, { id: crypto.randomUUID(), work: "", copies: 1, centsEach: 450 }])}
      >
        Add work
      </button>
    </section>
  );
}

type DeliveryRowProps = { delivery: Delivery; onHint: (hint: string) => void; onRemove: () => void };

/** One address. The hint for the driver is typed here and goes into the quote when it is saved. */
function DeliveryRow({ delivery, onHint, onRemove }: DeliveryRowProps) {
  const [open, setOpen] = useState(false);
  const [hint, setHint] = useState(delivery.hint);
  return (
    <li>
      <strong>{delivery.name}</strong>, {delivery.street}, {delivery.town}: {delivery.copies} copies
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}>
        Hint for the driver
      </button>
      <button type="button" onClick={onRemove}>
        Remove {delivery.name}
      </button>
      {open && (
        <p>
          <label>
            Hint
            <input value={hint} maxLength={200} onChange={(event) => setHint(event.target.value)} />
          </label>
          <button type="button" disabled={hint === delivery.hint} onClick={() => onHint(hint)}>
            Keep this hint
          </button>
        </p>
      )}
    </li>
  );
}

type DeliveriesProps = { deliveries: Delivery[]; onDeliveries: (deliveries: Delivery[]) => void };

function Deliveries({ deliveries, onDeliveries }: DeliveriesProps) {
  function sortByTown() {
    onDeliveries(deliveries.toSorted((a, b) => a.town.localeCompare(b.town)));
  }

  return (
    <section aria-label="Deliveries">
      <h2>Deliveries</h2>
      <button type="button" onClick={sortByTown}>
        Sort by town
      </button>
      {deliveries.length === 0 && <p>The customer collects the books at the bindery.</p>}
      <ul>
        {deliveries.map((delivery) => (
          <DeliveryRow
            key={delivery.id}
            delivery={delivery}
            onHint={(hint) => onDeliveries(deliveries.map((d) => (d.id === delivery.id ? { ...d, hint } : d)))}
            onRemove={() => onDeliveries(deliveries.filter((d) => d.id !== delivery.id))}
          />
        ))}
      </ul>
    </section>
  );
}

export function QuoteEditor({ quote }: { quote: Quote }) {
  const [lines, setLines] = useState(quote.lines);
  const [deliveries, setDeliveries] = useState(quote.deliveries);
  const [status, setStatus] = useState<"open" | "saving" | "failed">("open");
  const [saved, setSaved] = useState<{ lines: Line[]; deliveries: Delivery[] }>();

  async function save() {
    setStatus("saving");
    try {
      const response = await fetch(`/api/quotes/${quote.id}`, {
        method: "PUT",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ lines, deliveries }),
        signal: AbortSignal.timeout(10_000),
      });
      if (response.ok) setSaved({ lines, deliveries });
      setStatus(response.ok ? "open" : "failed");
    } catch {
      setStatus("failed");
    }
  }

  return (
    <main>
      <h1>Quote for {quote.customer}</h1>
      <WorkTable lines={lines} onLines={setLines} />
      <p>All work together: {euros.format(together(lines) / 100)}</p>
      <Deliveries deliveries={deliveries} onDeliveries={setDeliveries} />
      <section aria-label="On the quote">
        <h2>How your books are made</h2>
        <ol>
          {STEPS.map((step, position) => (
            <li key={position}>{step}</li>
          ))}
        </ol>
      </section>
      <button type="button" disabled={status === "saving"} onClick={() => void save()}>
        Save the quote
      </button>
      {saved?.lines === lines && saved.deliveries === deliveries && <p role="status">The quote is saved.</p>}
      {status === "failed" && <p role="alert">The quote was not saved. Please try again.</p>}
    </main>
  );
}
