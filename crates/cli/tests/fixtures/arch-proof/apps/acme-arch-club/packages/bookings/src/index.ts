/** A database connection inside a transaction. */
export interface Tx {
  // `any` as in pg: only the text of a query says which columns come back.
  query(sql: string, params?: unknown[]): Promise<{ rows: any[]; rowCount: number | null }>;
}

export type BookingProblem = "no-course" | "closed" | "full" | "already-booked";

export type BookingResult =
  | { ok: true; id: string; amountCents: number; currency: string }
  | { ok: false; problem: BookingProblem };

export interface NewBooking {
  courseId: string;
  memberId: string;
  note?: string;
  emergencyContact?: string | null;
}

/**
 * Books a seat. The course is held for the length of the transaction, so the seats are counted
 * and taken in one go. The price is the one of the course at this moment.
 */
export async function bookSeat(tx: Tx, booking: NewBooking): Promise<BookingResult> {
  const course = (
    await tx.query("select id, status, seats, price_cents, starts_at from courses where id = $1 for update", [
      booking.courseId,
    ])
  ).rows[0];
  if (!course) return { ok: false, problem: "no-course" };
  if (course.status !== "open" || new Date(course.starts_at) <= new Date()) {
    return { ok: false, problem: "closed" };
  }

  const taken = await tx.query(
    "select count(*)::int as seats from bookings where course_id = $1 and status in ('reserved', 'paid')",
    [course.id],
  );
  if (taken.rows[0].seats >= course.seats) return { ok: false, problem: "full" };

  const added = await tx.query(
    `insert into bookings (course_id, member_id, amount_cents, note, emergency_contact)
     values ($1, $2, $3, $4, $5)
     on conflict (course_id, member_id) do update
       set status = 'reserved', amount_cents = excluded.amount_cents, note = excluded.note,
           emergency_contact = coalesce(excluded.emergency_contact, bookings.emergency_contact),
           session_id = null, payment_id = null, family_id = null, cancelled_at = null, created_at = now()
       where bookings.status in ('cancelled', 'waiting')
     returning id, amount_cents, currency`,
    [course.id, booking.memberId, course.price_cents, booking.note ?? "", booking.emergencyContact ?? null],
  );
  const row = added.rows[0];
  if (!row) return { ok: false, problem: "already-booked" };
  return { ok: true, id: row.id, amountCents: row.amount_cents, currency: row.currency };
}

/** What a person reads when a booking was refused. */
export const PROBLEM_WORDS: Record<BookingProblem, string> = {
  "no-course": "This course does not exist.",
  closed: "This course can no longer be booked.",
  full: "This course is full.",
  "already-booked": "This person has a seat already.",
};
