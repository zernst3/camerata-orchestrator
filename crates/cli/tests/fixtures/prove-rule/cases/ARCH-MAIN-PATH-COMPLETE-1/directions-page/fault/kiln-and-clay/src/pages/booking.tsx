import { useMutation, useQuery } from "@tanstack/react-query";
import type { FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router";

import {
  ApiError,
  bookingById,
  classById,
  euros,
  holdPlaces,
  startPayment,
  when,
  type NewBooking,
} from "../api";

const MOST_PLACES = 4;

export function BookPage() {
  const { classId = "" } = useParams();
  const navigate = useNavigate();
  const found = useQuery(classById(classId));
  const hold = useMutation({
    mutationFn: holdPlaces,
    onSuccess: ({ id }) => navigate(`/bookings/${id}/pay`),
  });

  if (found.isPending) {
    return <p role="status">Fetching the class…</p>;
  }
  if (found.isError) {
    return <p role="alert">We couldn't find this class. It may be over already.</p>;
  }
  const pottery = found.data;

  function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const booking: NewBooking = {
      classId,
      name: String(form.get("name")).trim(),
      email: String(form.get("email")).trim(),
      places: Number(form.get("places")),
      firstTime: form.get("firstTime") === "on",
    };
    hold.mutate(booking);
  }

  const full = hold.error instanceof ApiError && hold.error.status === 409;
  return (
    <main>
      <h1>{pottery.title}</h1>
      <p>
        {when(pottery.startsAt)} with {pottery.teacher}, {euros(pottery.priceCents)} a place
      </p>
      <form onSubmit={send}>
        <label>
          Your name
          <input name="name" required maxLength={120} autoComplete="name" />
        </label>
        <label>
          Email
          <input name="email" type="email" required maxLength={254} autoComplete="email" />
        </label>
        <label>
          Places
          <input
            name="places"
            type="number"
            required
            min={1}
            max={Math.min(MOST_PLACES, pottery.placesLeft)}
            defaultValue={1}
          />
        </label>
        <label>
          <input name="firstTime" type="checkbox" />
          It's my first time at the wheel
        </label>
        <p>We hold your places for 30 minutes. They are yours once you have paid.</p>
        {full && <p role="alert">Somebody was faster: there aren't that many places left.</p>}
        {hold.isError && !full && <p role="alert">We couldn't book. Please try again.</p>}
        <button type="submit" disabled={hold.isPending}>
          Continue to payment
        </button>
      </form>
    </main>
  );
}

export function PayPage() {
  const { bookingId = "" } = useParams();
  const booking = useQuery(bookingById(bookingId));
  const pay = useMutation({
    mutationFn: () => startPayment(bookingId),
    onSuccess: ({ payAt }) => window.location.assign(payAt),
  });

  if (booking.isPending) {
    return <p role="status">Fetching your booking…</p>;
  }
  if (booking.isError) {
    return <p role="alert">We couldn't fetch your booking. Please load this page again.</p>;
  }
  if (booking.data.status === "released") {
    return (
      <main>
        <h1>This booking has run out</h1>
        <p>We hold places for 30 minutes and then give them to others.</p>
        <Link to="/">Choose a class</Link>
      </main>
    );
  }
  const { classTitle, startsAt, places, totalCents, heldUntil, status } = booking.data;
  if (status === "paid") {
    return (
      <main>
        <h1>This booking is paid</h1>
        <Link to={`/bookings/${bookingId}/booked`}>See the booking</Link>
      </main>
    );
  }
  return (
    <main>
      <h1>Pay for {classTitle}</h1>
      <p>
        {when(startsAt)}, {places === 1 ? "one place" : `${places} places`}, {euros(totalCents)}
      </p>
      <p>We hold this for you until {when(heldUntil)}.</p>
      {pay.isError && <p role="alert">The payment page didn't open. Please try again.</p>}
      <button type="button" disabled={pay.isPending || pay.isSuccess} onClick={() => pay.mutate()}>
        Pay {euros(totalCents)} by card
      </button>
      <button type="button" disabled>
        Pay with a voucher (coming soon)
      </button>
    </main>
  );
}

/** The payment provider sends people back to this page. */
export function BookedPage() {
  const { bookingId = "" } = useParams();
  const booking = useQuery({
    ...bookingById(bookingId),
    // The provider tells our server a moment after it has sent the customer back.
    refetchInterval: ({ state }) => (state.data?.status === "held" ? 2_000 : false),
  });

  if (booking.isPending || booking.data?.status === "held") {
    return <p role="status">Waiting for your payment to arrive…</p>;
  }
  if (booking.isError || booking.data.status !== "paid") {
    return <p role="alert">We couldn't find a paid booking here. Please write to us.</p>;
  }
  return (
    <main>
      <h1>See you at the wheel!</h1>
      <p>
        {booking.data.classTitle}, {when(booking.data.startsAt)}. The confirmation is on its way to
        your inbox.
      </p>
      <p>Bring an apron and short nails. Clay and tea are on us.</p>
      <Link to="/studio/getting-here">How to get here</Link>
    </main>
  );
}
