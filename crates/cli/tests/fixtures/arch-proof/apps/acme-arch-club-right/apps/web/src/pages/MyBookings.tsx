import { useState } from "react";
import { Link, useNavigate } from "react-router-dom";
import { api } from "../api/client";
import { BringFriend } from "../components/BringFriend";
import { NoteForm } from "../components/NoteForm";
import { Problem } from "../components/Problem";
import { useAction } from "../lib/useAction";
import { useApi } from "../lib/useApi";
import { BOOKING_WORDS, atTime, euros } from "../lib/words";

interface Booking {
  id: string;
  course_id: string;
  status: string;
  amount_cents: number;
  note: string;
  title: string;
  starts_at: string;
}

export function MyBookings() {
  const { data, problem, reload } = useApi<{ bookings: Booking[] }>("/bookings/mine");
  return (
    <>
      <h1>My bookings</h1>
      <Problem text={problem} />
      {data?.bookings.length === 0 && (
        <p>
          Nothing yet. <Link to="/courses">Find a course</Link>
        </p>
      )}
      <ul className="cards">
        {data?.bookings.map((booking) => (
          <BookingCard key={booking.id} booking={booking} onChange={reload} />
        ))}
      </ul>
    </>
  );
}

function BookingCard({ booking, onChange }: { booking: Booking; onChange: () => void }) {
  const navigate = useNavigate();
  const [writing, setWriting] = useState(false);
  const isAhead = new Date(booking.starts_at) > new Date();

  const pay = useAction(async () => {
    const { url } = await api.post<{ url: string }>(`/bookings/${booking.id}/payment`);
    window.location.assign(url);
  });
  const payFromFamily = useAction(async () => {
    await api.post(`/family/bookings/${booking.id}/pay`);
    onChange();
  });
  const giveBack = useAction(async () => {
    await api.post(`/bookings/${booking.id}/cancel`);
    onChange();
  });
  const bookAgain = useAction(async () => {
    await api.post("/bookings", { courseId: booking.course_id, note: booking.note });
    onChange();
  });

  return (
    <li className="card">
      <h2>{booking.title}</h2>
      <p className="soft">{atTime(booking.starts_at)}</p>
      <p>
        {BOOKING_WORDS[booking.status] ?? booking.status}, {euros(booking.amount_cents)}
      </p>
      {writing ? (
        <NoteForm bookingId={booking.id} note={booking.note} onClose={() => setWriting(false)} />
      ) : (
        booking.note && <p>{booking.note}</p>
      )}
      <Problem text={pay.problem ?? payFromFamily.problem ?? giveBack.problem ?? bookAgain.problem} />
      {booking.status === "reserved" && (
        <>
          <button type="button" onClick={pay.run} disabled={pay.running || payFromFamily.running}>
            Pay now
          </button>
          <button
            type="button"
            className="plain"
            onClick={payFromFamily.run}
            disabled={pay.running || payFromFamily.running}
          >
            Pay from the family credit
          </button>
        </>
      )}
      {isAhead && (booking.status === "reserved" || booking.status === "waiting") && (
        <button type="button" className="plain" onClick={giveBack.run} disabled={giveBack.running}>
          Give it back
        </button>
      )}
      {isAhead && booking.status === "cancelled" && (
        <button type="button" onClick={bookAgain.run} disabled={bookAgain.running}>
          I can come after all
        </button>
      )}
      {isAhead && booking.status !== "cancelled" && !writing && (
        <button type="button" className="plain" onClick={() => setWriting(true)}>
          Change the note
        </button>
      )}
      {isAhead && (booking.status === "reserved" || booking.status === "paid") && <BringFriend booking={booking} />}
      <button type="button" className="plain" onClick={() => navigate(`/courses/${booking.course_id}`)}>
        See the course
      </button>
    </li>
  );
}
