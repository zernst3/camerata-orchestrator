import { queryOptions } from "@tanstack/react-query";

export type PotteryClass = {
  id: string;
  title: string;
  teacher: string;
  startsAt: string;
  priceCents: number;
  placesLeft: number;
};

export type NewBooking = {
  classId: string;
  name: string;
  email: string;
  places: number;
  firstTime: boolean;
};

export type Booking = {
  id: string;
  status: "held" | "paid" | "released";
  classTitle: string;
  startsAt: string;
  places: number;
  totalCents: number;
  heldUntil: string;
};

export class ApiError extends Error {
  constructor(readonly status: number) {
    super(`The server answered ${status}`);
  }
}

async function call<T>(path: string, init: RequestInit = {}): Promise<T> {
  const limit = AbortSignal.timeout(10_000);
  const answer = await fetch(`/api${path}`, {
    ...init,
    headers: { accept: "application/json", "content-type": "application/json" },
    signal: init.signal ? AbortSignal.any([init.signal, limit]) : limit,
  });
  if (!answer.ok) {
    throw new ApiError(answer.status);
  }
  return (await answer.json()) as T;
}

export const upcomingClasses = queryOptions({
  queryKey: ["classes"],
  queryFn: ({ signal }) => call<PotteryClass[]>("/classes", { signal }),
});

export const classById = (id: string) =>
  queryOptions({
    queryKey: ["class", id],
    queryFn: ({ signal }) => call<PotteryClass>(`/classes/${encodeURIComponent(id)}`, { signal }),
  });

export const bookingById = (id: string) =>
  queryOptions({
    queryKey: ["booking", id],
    queryFn: ({ signal }) => call<Booking>(`/bookings/${encodeURIComponent(id)}`, { signal }),
  });

export function holdPlaces(booking: NewBooking): Promise<{ id: string }> {
  return call("/bookings", { method: "POST", body: JSON.stringify(booking) });
}

/** Answers with the address of the payment provider's page for this booking. */
export function startPayment(bookingId: string): Promise<{ payAt: string }> {
  return call(`/bookings/${encodeURIComponent(bookingId)}/payment`, { method: "POST" });
}

export const euros = (cents: number) =>
  new Intl.NumberFormat("en-IE", { style: "currency", currency: "EUR" }).format(cents / 100);

export const when = (iso: string) =>
  new Intl.DateTimeFormat("en-IE", {
    dateStyle: "full",
    timeStyle: "short",
    timeZone: "Europe/Dublin",
  }).format(new Date(iso));
