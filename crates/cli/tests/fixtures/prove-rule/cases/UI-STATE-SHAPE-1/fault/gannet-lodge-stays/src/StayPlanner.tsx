import { useEffect, useState, type FormEvent } from "react";

type Room = { id: string; name: string; sleeps: number; centsPerNight: number };
type Extra = { id: string; name: string; cents: number; per: "stay" | "night" };
type Guest = { name: string; email: string; phone: string };
export type Lodge = { rooms: Room[]; extras: Extra[]; guest: Guest | null };

const MAX_NIGHTS = 21;
const VOUCHER_PAUSE_MS = 400;
const NO_GUEST: Guest = { name: "", email: "", phone: "" };

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** Asks for the worth of a voucher once the guest has stopped typing its code. */
function useVoucher(code: string) {
  const [settledCode, setSettledCode] = useState(code);
  const [answer, setAnswer] = useState<{ code: string; state: "valid" | "unknown" | "failed"; cents: number }>();

  useEffect(() => {
    const pause = setTimeout(() => setSettledCode(code), VOUCHER_PAUSE_MS);
    return () => clearTimeout(pause);
  }, [code]);

  useEffect(() => {
    if (settledCode === "") return;
    const left = new AbortController();
    fetch(`/api/vouchers/${encodeURIComponent(settledCode)}`, {
      signal: AbortSignal.any([left.signal, AbortSignal.timeout(10_000)]),
    })
      .then(async (response) => {
        if (response.status === 404) return setAnswer({ code: settledCode, state: "unknown", cents: 0 });
        if (!response.ok) throw new Error(`the voucher answered ${response.status}`);
        const { cents } = (await response.json()) as { cents: number };
        setAnswer({ code: settledCode, state: "valid", cents });
      })
      .catch(() => {
        if (!left.signal.aborted) setAnswer({ code: settledCode, state: "failed", cents: 0 });
      });
    return () => left.abort();
  }, [settledCode]);

  if (code === "") return { state: "none", cents: 0 } as const;
  if (answer?.code !== code) return { state: "asking", cents: 0 } as const;
  return answer;
}

type GuestFormProps = { guest: Guest; busy: boolean; onBook: (guest: Guest) => void };

/** The fields start with what the lodge knows from an earlier stay, and the guest may change them. */
function GuestForm({ guest, busy, onBook }: GuestFormProps) {
  const [draft, setDraft] = useState(guest);

  function submit(event: FormEvent) {
    event.preventDefault();
    onBook({ name: draft.name.trim(), email: draft.email.trim(), phone: draft.phone.trim() });
  }

  return (
    <form onSubmit={submit}>
      <label>
        Name
        <input
          value={draft.name}
          autoComplete="name"
          required
          onChange={(event) => setDraft({ ...draft, name: event.target.value })}
        />
      </label>
      <label>
        Email address
        <input
          type="email"
          value={draft.email}
          autoComplete="email"
          required
          onChange={(event) => setDraft({ ...draft, email: event.target.value })}
        />
      </label>
      <label>
        Telephone
        <input
          type="tel"
          value={draft.phone}
          autoComplete="tel"
          onChange={(event) => setDraft({ ...draft, phone: event.target.value })}
        />
      </label>
      <button disabled={busy}>Book this stay</button>
    </form>
  );
}

export function StayPlanner({ lodge }: { lodge: Lodge }) {
  const [roomId, setRoomId] = useState(lodge.rooms[0]?.id ?? "");
  const [arrival, setArrival] = useState("");
  const [nights, setNights] = useState(2);
  const [extraIds, setExtraIds] = useState<string[]>([]);
  const [voucherCode, setVoucherCode] = useState("");
  const [totalCents, setTotalCents] = useState(0);
  const [booking, setBooking] = useState<"open" | "sending" | "booked" | "failed">("open");
  const code = voucherCode.trim().toUpperCase();
  const voucher = useVoucher(code);

  const room = lodge.rooms.find((r) => r.id === roomId);
  const extras = lodge.extras.filter((extra) => extraIds.includes(extra.id));
  const extrasCents = extras.reduce((sum, e) => sum + e.cents * (e.per === "night" ? nights : 1), 0);

  useEffect(() => {
    setTotalCents(Math.max(0, (room?.centsPerNight ?? 0) * nights + extrasCents - voucher.cents));
  }, [room, nights, extrasCents, voucher.cents]);

  function toggleExtra(id: string) {
    setExtraIds((ids) => (ids.includes(id) ? ids.filter((other) => other !== id) : [...ids, id]));
  }

  async function book(guest: Guest) {
    setBooking("sending");
    try {
      const response = await fetch("/api/stays", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ roomId, arrival, nights, extraIds, voucherCode: code, guest }),
        signal: AbortSignal.timeout(15_000),
      });
      setBooking(response.ok ? "booked" : "failed");
    } catch {
      setBooking("failed");
    }
  }

  if (!room) return <p>All rooms are closed for the winter. We open again in March.</p>;
  if (booking === "booked") return <p role="status">Thank you. The confirmation is on its way to you.</p>;
  return (
    <main>
      <h1>Plan your stay</h1>
      <label>
        Room
        <select value={roomId} onChange={(event) => setRoomId(event.target.value)}>
          {lodge.rooms.map(({ id, name, sleeps, centsPerNight }) => (
            <option key={id} value={id}>
              {name} for {sleeps}, {euros.format(centsPerNight / 100)} a night
            </option>
          ))}
        </select>
      </label>
      <label>
        Arrival
        <input type="date" value={arrival} onChange={(event) => setArrival(event.target.value)} />
      </label>
      <label>
        Nights
        <input
          type="number"
          min={1}
          max={MAX_NIGHTS}
          value={nights}
          onChange={(event) => setNights(Math.min(MAX_NIGHTS, Math.max(1, Math.trunc(Number(event.target.value)))))}
        />
      </label>
      <fieldset>
        <legend>Extras</legend>
        {lodge.extras.map(({ id, name, cents, per }) => (
          <label key={id}>
            <input type="checkbox" checked={extraIds.includes(id)} onChange={() => toggleExtra(id)} />
            {name}, {euros.format(cents / 100)} for each {per}
          </label>
        ))}
      </fieldset>
      <label>
        Voucher
        <input value={voucherCode} maxLength={20} onChange={(event) => setVoucherCode(event.target.value)} />
      </label>
      {voucher.state === "unknown" && <p role="alert">We do not know this voucher.</p>}
      {voucher.state === "failed" && <p role="alert">The voucher could not be checked. Please call the lodge.</p>}
      <p>
        {nights} {nights === 1 ? "night" : "nights"} in {room.name}: <strong>{euros.format(totalCents / 100)}</strong>
      </p>
      {arrival === "" ? (
        <p>Please choose the day of your arrival.</p>
      ) : (
        <GuestForm guest={lodge.guest ?? NO_GUEST} busy={booking === "sending"} onBook={(guest) => void book(guest)} />
      )}
      {booking === "failed" && <p role="alert">The stay was not booked. Please try again or call the lodge.</p>}
    </main>
  );
}
