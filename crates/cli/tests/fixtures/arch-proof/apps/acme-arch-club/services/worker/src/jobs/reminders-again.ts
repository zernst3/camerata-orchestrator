import { many, together } from "../db.js";

const MOST_TRIES = 3;

/** The reminders that did not arrive the first time go out by mail. */
export async function remindAgain(): Promise<void> {
  const missed = await many(
    `select r.booking_id, m.email, c.title, to_char(c.starts_at, 'HH24:MI') as time
       from reminders r
       join bookings b on b.id = r.booking_id
       join members m on m.id = b.member_id
       join courses c on c.id = b.course_id
      where not r.arrived and r.tries < $1 and c.starts_at > now()
      order by c.starts_at limit 200`,
    [MOST_TRIES],
  );
  for (const reminder of missed) {
    await together(async (tx) => {
      await tx.query("insert into outbox (kind, receiver, subject, body) values ('mail', $1, $2, $3)", [
        reminder.email,
        `Your course: ${reminder.title}`,
        `It begins at ${reminder.time}.`,
      ]);
      await tx.query("update reminders set arrived = true, tries = tries + 1 where booking_id = $1", [
        reminder.booking_id,
      ]);
    });
  }
}
