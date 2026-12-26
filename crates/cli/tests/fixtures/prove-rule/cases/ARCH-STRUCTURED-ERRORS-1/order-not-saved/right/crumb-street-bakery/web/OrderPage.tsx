import { useEffect, useState, type FormEvent } from "react";

interface Shelf {
  loaves: { id: number; name: string; priceCents: number }[];
  days: string[];
}

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });
const weekday = new Intl.DateTimeFormat("en-IE", { dateStyle: "full", timeZone: "UTC" });

function send(address: string, body: unknown): Promise<Response | undefined> {
  return fetch(address, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  }).catch(() => undefined);
}

function GiftCard() {
  const [code, setCode] = useState("");
  const [line, setLine] = useState("");

  async function look() {
    const answer = await send("/api/gift-cards/balance", {
      code: code.replaceAll(/[\s-]/g, "").toUpperCase(),
    });
    if (!answer?.ok) {
      setLine("We can't look that up right now.");
      return;
    }
    const card: { known: boolean; balanceCents?: number } = await answer.json();
    setLine(
      card.known
        ? `${euros.format((card.balanceCents ?? 0) / 100)} left on this card`
        : "We don't know this card. Please check the code.",
    );
  }

  return (
    <section>
      <h2>Gift card</h2>
      <label>
        Code
        <input value={code} onChange={(e) => setCode(e.target.value)} maxLength={24} />
      </label>
      <button type="button" onClick={() => void look()}>
        Show balance
      </button>
      <p role="status">{line}</p>
    </section>
  );
}

export function OrderPage() {
  const [shelf, setShelf] = useState<Shelf>();
  const [notice, setNotice] = useState("");
  const [sending, setSending] = useState(false);
  const [reserved, setReserved] = useState(false);

  useEffect(() => {
    const leaving = new AbortController();
    fetch("/api/shelf", { signal: leaving.signal })
      .then((answer) => (answer.ok ? answer.json() : Promise.reject(new Error("shelf"))))
      .then(setShelf)
      .catch(() => {
        if (!leaving.signal.aborted) {
          setNotice("We can't show the bread right now. Please reload the page.");
        }
      });
    return () => leaving.abort();
  }, []);

  async function order(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const fields = new FormData(event.currentTarget);
    setSending(true);
    setNotice("");
    const answer = await send("/api/orders", {
      name: fields.get("name"),
      phone: fields.get("phone"),
      day: fields.get("day"),
      loafId: Number(fields.get("loaf")),
      count: Number(fields.get("count")),
    });
    setSending(false);
    if (answer?.ok) {
      setReserved(true);
    } else if (answer?.status === 409) {
      setNotice("Too little of this bread that day. Please choose another day or another loaf.");
    } else if (answer?.status === 400) {
      setNotice("Please check your name and your phone number.");
    } else {
      setNotice("Something went wrong. Please try again in a few minutes.");
    }
  }

  if (reserved) {
    return <p role="status">Thank you! Your bread is reserved. Pay when you pick it up.</p>;
  }
  return (
    <main>
      <h1>Bread for the week</h1>
      <p role="alert">{notice}</p>
      {shelf && (
        <form onSubmit={(event) => void order(event)}>
          <label>
            Loaf
            <select name="loaf" required>
              {shelf.loaves.map((loaf) => (
                <option key={loaf.id} value={loaf.id}>
                  {loaf.name}, {euros.format(loaf.priceCents / 100)}
                </option>
              ))}
            </select>
          </label>
          <label>
            Day
            <select name="day" required>
              {shelf.days.map((day) => (
                <option key={day} value={day}>
                  {weekday.format(new Date(`${day}T00:00:00Z`))}
                </option>
              ))}
            </select>
          </label>
          <label>
            How many
            <input name="count" type="number" min={1} max={12} defaultValue={1} required />
          </label>
          <label>
            Name
            <input name="name" maxLength={80} autoComplete="name" required />
          </label>
          <label>
            Phone
            <input name="phone" type="tel" pattern="\+?[0-9 ]{6,20}" autoComplete="tel" required />
          </label>
          <button disabled={sending}>Reserve</button>
        </form>
      )}
      <GiftCard />
    </main>
  );
}
