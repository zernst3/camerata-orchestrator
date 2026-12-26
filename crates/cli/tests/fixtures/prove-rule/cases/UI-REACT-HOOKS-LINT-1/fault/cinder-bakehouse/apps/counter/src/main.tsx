import { StrictMode, useCallback, useEffect, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

type Loaf = { id: string; name: string; priceCents: number; left: number };
type Order = { id: string; customer: string; loaf: string; pieces: number; collected: boolean };
type Day = { loaves: Loaf[]; orders: Order[] };

const REFRESH_MS = 60_000;
const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

async function send(path: string, method: string, body: unknown) {
  const response = await fetch(path, {
    method,
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(10_000),
  });
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
}

/** The loaves and orders of today, loaded again every minute and after each change. */
function useDay() {
  const [day, setDay] = useState<Day>();
  const [failed, setFailed] = useState(false);
  const [round, setRound] = useState(0);

  useEffect(() => {
    const left = new AbortController();
    fetch("/api/day", { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`the day answered ${response.status}`);
        setDay((await response.json()) as Day);
        setFailed(false);
      })
      .catch(() => {
        if (!left.signal.aborted) setFailed(true);
      });
    return () => left.abort();
  }, [round]);

  const reload = useCallback(() => setRound((n) => n + 1), []);

  useEffect(() => {
    const timer = setInterval(reload, REFRESH_MS);
    return () => clearInterval(timer);
  }, [reload]);

  return { day, failed, reload };
}

function NewOrder({ loaves, onSaved }: { loaves: Loaf[]; onSaved: () => void }) {
  const [status, setStatus] = useState<"open" | "saving" | "failed">("open");

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    setStatus("saving");
    try {
      await send("/api/orders", "POST", {
        customer: fields.get("customer"),
        loafId: fields.get("loaf"),
        pieces: Number(fields.get("pieces")),
      });
      form.reset();
      setStatus("open");
      onSaved();
    } catch {
      setStatus("failed");
    }
  }

  return (
    <form onSubmit={(event) => void save(event)}>
      <fieldset disabled={status === "saving"}>
        <legend>New order</legend>
        <label>
          Name
          <input name="customer" required maxLength={80} />
        </label>
        <label>
          Loaf
          <select name="loaf" required>
            {loaves.map((loaf) => (
              <option key={loaf.id} value={loaf.id} disabled={loaf.left === 0}>
                {loaf.name}, {euros.format(loaf.priceCents / 100)}
              </option>
            ))}
          </select>
        </label>
        <label>
          Pieces
          <input name="pieces" type="number" min={1} max={20} defaultValue={1} required />
        </label>
      </fieldset>
      <button disabled={status === "saving"}>Save the order</button>
      {status === "failed" && <p role="alert">The order was not saved. Please try again.</p>}
    </form>
  );
}

function OrderRow({ order, onSaved }: { order: Order; onSaved: () => void }) {
  const [status, setStatus] = useState<"open" | "saving" | "failed">("open");

  async function collect() {
    setStatus("saving");
    try {
      await send(`/api/orders/${order.id}`, "PATCH", { collected: true });
      setStatus("open");
      onSaved();
    } catch {
      setStatus("failed");
    }
  }

  return (
    <li>
      {order.customer}: {order.pieces} × {order.loaf}{" "}
      {order.collected ? (
        "collected"
      ) : (
        <button type="button" disabled={status === "saving"} onClick={() => void collect()}>
          Hand over
        </button>
      )}
      {status === "failed" && <span role="alert"> Not saved. Please try again.</span>}
    </li>
  );
}

function Counter() {
  const { day, failed, reload } = useDay();
  if (!day) return failed ? <p role="alert">The orders could not be loaded.</p> : <p>Loading the orders…</p>;
  return (
    <main>
      <h1>Orders of today</h1>
      {failed && <p role="alert">No connection. This list may be a few minutes old.</p>}
      <NewOrder loaves={day.loaves} onSaved={reload} />
      <ul>
        {day.orders.map((order) => (
          <OrderRow key={order.id} order={order} onSaved={reload} />
        ))}
      </ul>
    </main>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
      <Counter />
    </ErrorBoundary>
  </StrictMode>,
);
