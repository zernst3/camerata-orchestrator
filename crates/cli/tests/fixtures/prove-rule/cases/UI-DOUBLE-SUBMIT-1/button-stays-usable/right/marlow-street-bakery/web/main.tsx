import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { type FormEvent, StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "react-error-boundary";

interface Cake {
  id: string;
  name: string;
  /** For twelve portions, in pounds. */
  price: string;
  onOffer: boolean;
}

interface SavedOrder {
  id: string;
  pickupOn: string;
  price: string;
}

async function send<T>(path: string, body?: object): Promise<T | null> {
  const answer = await fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body ?? {}),
  });
  if (!answer.ok) {
    const refused = (await answer.json().catch(() => null)) as { error?: string } | null;
    throw new Error(refused?.error ?? "The bakery can't be reached right now.");
  }
  return answer.status === 204 ? null : ((await answer.json()) as T);
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : "That didn't work. Please try again.";
}

function RemindMe({ cake }: { cake: Cake }) {
  const [note, setNote] = useState("");

  async function remind() {
    try {
      await send(`/api/cakes/${cake.id}/reminder`);
      setNote("We'll write to you when it is back.");
    } catch (error) {
      setNote(messageOf(error));
    }
  }

  return (
    <p>
      {cake.name} is not on offer right now.{" "}
      <button type="button" onClick={remind}>
        Tell me when it is back
      </button>{" "}
      <span role="status">{note}</span>
    </p>
  );
}

function OrderForm({ cake }: { cake: Cake }) {
  const [portions, setPortions] = useState(12);
  const [writing, setWriting] = useState("");
  const [pickupOn, setPickupOn] = useState("");
  const [requestKey, setRequestKey] = useState(() => crypto.randomUUID());
  const [sending, setSending] = useState(false);
  const [saved, setSaved] = useState<SavedOrder | null>(null);
  const [problem, setProblem] = useState("");

  async function submit(event: FormEvent) {
    event.preventDefault();
    setSending(true);
    setProblem("");
    try {
      const order = { cakeId: cake.id, portions, writing, pickupOn, requestKey };
      setSaved(await send<SavedOrder>("/api/cake-orders", order));
      setWriting("");
      setRequestKey(crypto.randomUUID());
    } catch (error) {
      setProblem(messageOf(error));
    } finally {
      setSending(false);
    }
  }

  return (
    <form onSubmit={submit}>
      <label>
        Portions
        <input
          type="number"
          min={6}
          max={60}
          required
          value={portions}
          onChange={(event) => setPortions(event.target.valueAsNumber || 6)}
        />
      </label>
      <label>
        Writing on the cake
        <input
          maxLength={60}
          value={writing}
          onChange={(event) => setWriting(event.target.value)}
        />
      </label>
      <label>
        Pickup day
        <input
          type="date"
          required
          value={pickupOn}
          onChange={(event) => setPickupOn(event.target.value)}
        />
      </label>
      <button type="submit" disabled={sending}>
        {sending ? "Sending your order…" : "Order for pickup"}
      </button>
      {problem && <p role="alert">{problem}</p>}
      {saved && (
        <p role="status">
          Your cake is ordered for {saved.pickupOn}. You pay £{saved.price} at the counter.
        </p>
      )}
    </form>
  );
}

function CakeList() {
  const cakes = useQuery({
    queryKey: ["cakes"],
    queryFn: async ({ signal }): Promise<Cake[]> => {
      const answer = await fetch("/api/cakes", { signal });
      if (!answer.ok) throw new Error("The cakes can't be shown right now.");
      return (await answer.json()) as Cake[];
    },
  });
  if (cakes.isPending) return <p>Looking into the window…</p>;
  if (cakes.isError) return <p role="alert">{cakes.error.message}</p>;
  return cakes.data.map((cake) => (
    <section key={cake.id} aria-labelledby={`cake-${cake.id}`}>
      <h2 id={`cake-${cake.id}`}>{cake.name}</h2>
      {cake.onOffer ? <OrderForm cake={cake} /> : <RemindMe cake={cake} />}
    </section>
  ));
}

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <QueryClientProvider client={new QueryClient()}>
      <h1>Cakes to order</h1>
      <ErrorBoundary fallback={<p role="alert">Something went wrong. Please load the page again.</p>}>
        <CakeList />
      </ErrorBoundary>
    </QueryClientProvider>
  </StrictMode>,
);
