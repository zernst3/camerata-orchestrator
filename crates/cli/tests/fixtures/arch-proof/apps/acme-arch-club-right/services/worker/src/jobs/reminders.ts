import { config } from "../config.js";
import { many, run } from "../db.js";

/** A text on the day before a course, once for each booking. */
export async function remind(): Promise<void> {
  const bookings = await many(
    `select b.id, m.phone, c.title, to_char(c.starts_at, 'HH24:MI') as time
       from bookings b
       join members m on m.id = b.member_id
       join courses c on c.id = b.course_id
      where b.status = 'paid' and c.status = 'open' and m.phone is not null
        and c.starts_at between now() + interval '20 hours' and now() + interval '28 hours'
        and not exists (select 1 from reminders r where r.booking_id = b.id)
      order by c.starts_at limit 200`,
  );
  for (const booking of bookings) {
    const res = await fetch(new URL("/messages", config.TEXT_URL), {
      method: "POST",
      headers: {
        Authorization: `Bearer ${config.TEXT_KEY}`,
        "Content-Type": "application/json",
        "Idempotency-Key": `reminder-${booking.id}`,
      },
      body: JSON.stringify({ to: booking.phone, body: `Tomorrow at ${booking.time}: ${booking.title}` }),
      signal: AbortSignal.timeout(10_000),
    });
    await run("insert into reminders (booking_id, arrived) values ($1, $2) on conflict do nothing", [
      booking.id,
      res.ok,
    ]);
  }
}
