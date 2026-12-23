"use client";

import { type FormEvent, useCallback, useEffect, useState } from "react";

type Boat = { id: string; name: string; seats: number };
type Booking = { id: string; boatName: string; startsOn: string };

async function readJson<T>(address: string, signal?: AbortSignal): Promise<T> {
  const answer = await fetch(address, { signal });
  if (!answer.ok) {
    throw new Error(`${address} answered ${answer.status}`);
  }
  return answer.json();
}

export default function BookingsPage() {
  const [boats, setBoats] = useState<Boat[]>([]);
  const [bookings, setBookings] = useState<Booking[]>([]);
  const [boatId, setBoatId] = useState("");
  const [startsOn, setStartsOn] = useState("");
  const [message, setMessage] = useState("");
  const [saving, setSaving] = useState(false);

  const load = useCallback(async (signal?: AbortSignal) => {
    const [allBoats, ownBookings] = await Promise.all([
      readJson<Boat[]>("/club/boats", signal),
      readJson<Booking[]>("/api/bookings", signal),
    ]);
    setBoats(allBoats);
    setBookings(ownBookings);
  }, []);

  useEffect(() => {
    const leaving = new AbortController();
    load(leaving.signal).catch((error) => {
      if (!leaving.signal.aborted) {
        console.error(error);
        setMessage("The bookings could not be loaded. Please try again.");
      }
    });
    return () => leaving.abort();
  }, [load]);

  async function book(event: FormEvent) {
    event.preventDefault();
    if (saving) {
      return;
    }
    setSaving(true);
    setMessage("");
    try {
      const answer = await fetch("/api/bookings", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ boat: boatId, startsOn }),
      });
      if (!answer.ok) {
        const { problem } = await answer.json();
        setMessage(problem ?? "The booking was not saved.");
        return;
      }
      await load();
      setMessage("Your boat is booked.");
    } catch (error) {
      console.error(error);
      setMessage("The booking was not saved. Please try again.");
    } finally {
      setSaving(false);
    }
  }

  return (
    <main>
      <h1>Your bookings</h1>
      <p role="status">{message}</p>
      <form onSubmit={book}>
        <label>
          Boat
          <select required value={boatId} onChange={(e) => setBoatId(e.target.value)}>
            <option value="">Choose a boat</option>
            {boats.map((boat) => (
              <option key={boat.id} value={boat.id}>
                {boat.name} ({boat.seats} seats)
              </option>
            ))}
          </select>
        </label>
        <label>
          Day
          <input
            type="date"
            required
            value={startsOn}
            onChange={(e) => setStartsOn(e.target.value)}
          />
        </label>
        <button type="submit" disabled={saving}>
          Book
        </button>
      </form>
      <ul>
        {bookings.map((booking) => (
          <li key={booking.id}>
            {booking.boatName}, {booking.startsOn}
          </li>
        ))}
      </ul>
    </main>
  );
}
