import { bookSeat } from "@club/bookings";
import { many, together } from "../db.js";

/** Somebody gave a seat back: the first person on the waiting list gets it. */
export async function fillSeats(): Promise<void> {
  const waiting = await many(
    `select distinct on (w.course_id) w.id, w.course_id, w.member_id, w.note, m.email, c.title
       from bookings w
       join members m on m.id = w.member_id
       join courses c on c.id = w.course_id
      where w.status = 'waiting' and c.starts_at > now()
        and exists (
          select 1 from bookings g
           where g.course_id = w.course_id and g.status = 'cancelled' and g.cancelled_at > now() - interval '1 day'
        )
      order by w.course_id, w.created_at
      limit 50`,
  );
  for (const next of waiting) {
    await together(async (tx) => {
      const seat = await bookSeat(tx, { courseId: next.course_id, memberId: next.member_id, note: next.note });
      if (!seat.ok) return;
      await tx.query("update bookings set created_at = now() where id = $1", [seat.id]);
      await tx.query("insert into outbox (kind, receiver, subject, body) values ('mail', $1, $2, $3)", [
        next.email,
        `You have a seat: ${next.title}`,
        "Please pay it within three days, or it goes to the next person.",
      ]);
    });
  }
}
