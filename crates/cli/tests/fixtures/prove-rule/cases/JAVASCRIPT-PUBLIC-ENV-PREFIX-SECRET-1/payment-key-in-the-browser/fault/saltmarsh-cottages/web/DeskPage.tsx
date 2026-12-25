import { useCallback, useEffect, useState } from "react";

type Booking = {
  id: string;
  guest: string;
  cottage: string;
  arrives_on: string;
  nights: number;
  paid_cents: number;
  payment_intent: string;
  status: "open" | "paid" | "refunded";
};

const euros = new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" });

/** What the front desk has open all day: the coming guests, their payments and their questions. */
export function DeskPage() {
  const [bookings, setBookings] = useState<Booking[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState("");

  const load = useCallback(async () => {
    const answer = await fetch("/api/bookings").catch(() => null);
    if (!answer?.ok) {
      setNotice("The bookings could not be loaded.");
      return;
    }
    const { bookings: loaded } = (await answer.json()) as { bookings: Booking[] };
    setBookings(loaded);
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function run(booking: Booking, call: () => Promise<Response>, done: string) {
    setBusy(booking.id);
    const answer = await call().catch(() => null);
    setNotice(answer?.ok ? done : `That did not work for ${booking.guest}. Please try again.`);
    setBusy(null);
    await load();
  }

  function sendDirections(booking: Booking) {
    const call = () => fetch(`/api/bookings/${booking.id}/directions`, { method: "POST" });
    void run(booking, call, `${booking.guest} has the directions.`);
  }

  function refund(booking: Booking) {
    const amount = euros.format(booking.paid_cents / 100);
    if (!window.confirm(`Send ${amount} back to ${booking.guest}?`)) return;
    const call = () =>
      fetch("https://api.stripe.com/v1/refunds", {
        method: "POST",
        headers: { authorization: `Bearer ${import.meta.env.VITE_STRIPE_SECRET_KEY}` },
        body: new URLSearchParams({ payment_intent: booking.payment_intent }),
      });
    void run(booking, call, `${amount} is on its way to ${booking.guest}.`);
  }

  return (
    <main>
      <h1>Coming guests</h1>
      <p role="status">{notice}</p>
      <table>
        <thead>
          <tr>
            <th>Guest</th>
            <th>Cottage</th>
            <th>Arrival</th>
            <th>Nights</th>
            <th>Payment</th>
            <th>Reference</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {bookings.map((booking) => (
            <tr key={booking.id}>
              <td>{booking.guest}</td>
              <td>{booking.cottage}</td>
              <td>{booking.arrives_on}</td>
              <td>{booking.nights}</td>
              <td>
                {euros.format(booking.paid_cents / 100)} ({booking.status})
              </td>
              <td>{booking.payment_intent}</td>
              <td>
                <button
                  disabled={booking.status !== "paid" || busy !== null}
                  onClick={() => sendDirections(booking)}
                >
                  Send directions
                </button>
                <button
                  disabled={booking.status !== "paid" || busy !== null}
                  onClick={() => refund(booking)}
                >
                  Refund
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </main>
  );
}
