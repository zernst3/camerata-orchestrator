import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { Link, useNavigate, useParams } from "react-router";

type Berth = {
  id: string;
  name: string;
  pier: string;
  lengthM: number;
  depthM: number;
  pricePerNightCents: number;
};
type Stay = { id: string; berthName: string; boat: string; arrives: string; nights: number };

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** What a page shows for data of the API: nothing yet, a failure or the data. */
type Loaded<T> = { state: "loading" } | { state: "failed" } | { state: "ready"; data: T };

function useApi<T>(path: string): Loaded<T> {
  const [answer, setAnswer] = useState<{ path: string; loaded: Loaded<T> }>();
  useEffect(() => {
    const left = new AbortController();
    fetch(path, { signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]) })
      .then(async (response) => {
        if (!response.ok) throw new Error(`${path} answered ${response.status}`);
        const data = (await response.json()) as T;
        setAnswer({ path, loaded: { state: "ready", data } });
      })
      .catch(() => {
        if (!left.signal.aborted) setAnswer({ path, loaded: { state: "failed" } });
      });
    return () => left.abort();
  }, [path]);
  return answer?.path === path ? answer.loaded : { state: "loading" };
}

export function Notice({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <section className="notice">
      <h1>{title}</h1>
      {children}
      <p>
        <a href="/">Go to the berths</a>
      </p>
    </section>
  );
}

function Waiting({ state }: { state: "loading" | "failed" }) {
  if (state === "loading") return <p>Loading…</p>;
  return <p role="alert">The harbour office could not be reached. Please try again later.</p>;
}

export function BerthsPage() {
  const berths = useApi<Berth[]>("/api/berths?free=tonight");
  const [boatLength, setBoatLength] = useState("");

  if (berths.state !== "ready") return <Waiting state={berths.state} />;
  const needed = Number(boatLength) || 0;
  const fitting = berths.data.filter((berth) => berth.lengthM >= needed);
  return (
    <>
      <h1>Free tonight</h1>
      <label>
        Length of your boat in metres
        <input type="number" min={0} max={40} value={boatLength} onChange={(e) => setBoatLength(e.target.value)} />
      </label>
      {fitting.length === 0 && <p>No free berth is long enough tonight.</p>}
      <ul>
        {fitting.map((berth) => (
          <li key={berth.id}>
            <Link to={`/berths/${berth.id}`}>
              {berth.name}, pier {berth.pier}
            </Link>{" "}
            {berth.lengthM} m, {euros.format(berth.pricePerNightCents / 100)} a night
          </li>
        ))}
      </ul>
    </>
  );
}

export function BerthPage() {
  const { berthId = "" } = useParams();
  const berth = useApi<Berth>(`/api/berths/${encodeURIComponent(berthId)}`);
  const navigate = useNavigate();
  const [status, setStatus] = useState<"open" | "sending" | "refused">("open");

  async function book(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    setStatus("sending");
    try {
      const response = await fetch("/api/stays", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ berthId, boat: form.get("boat"), nights: Number(form.get("nights")) }),
      });
      if (!response.ok) throw new Error(`the stay was refused with ${response.status}`);
      await navigate("/stays");
    } catch {
      setStatus("refused");
    }
  }

  if (berth.state !== "ready") return <Waiting state={berth.state} />;
  return (
    <>
      <h1>{berth.data.name}</h1>
      <p>
        Pier {berth.data.pier}, {berth.data.lengthM} m long and {berth.data.depthM} m deep at low water.
      </p>
      <form onSubmit={(event) => void book(event)}>
        <label>
          Name of the boat
          <input name="boat" required maxLength={60} />
        </label>
        <label>
          Nights
          <input name="nights" type="number" min={1} max={14} defaultValue={1} required />
        </label>
        <button disabled={status === "sending"}>Book this berth</button>
      </form>
      {status === "refused" && <p role="alert">The berth could not be booked. Please call the harbour office.</p>}
    </>
  );
}

export function StaysPage() {
  const stays = useApi<Stay[]>("/api/stays/mine");
  if (stays.state !== "ready") return <Waiting state={stays.state} />;
  return (
    <>
      <h1>My stays</h1>
      {stays.data.length === 0 && <p>You have no stays yet.</p>}
      <ul>
        {stays.data.map((stay) => (
          <li key={stay.id}>
            {stay.boat}: {stay.berthName} from {stay.arrives}, {stay.nights} {stay.nights === 1 ? "night" : "nights"}
          </li>
        ))}
      </ul>
    </>
  );
}
