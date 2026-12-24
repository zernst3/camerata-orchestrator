import { record } from "@club/audit";
import { together } from "../db.js";
import { queueMail } from "./mail.js";

/**
 * Calls a course off: nobody can book it any more, the people on the waiting list are let go and
 * everybody in it gets a mail. False when the course was not open.
 */
export async function callOff(courseId: string, reason: string): Promise<boolean> {
  return together(async (tx) => {
    const called = await tx.query(
      "update courses set status = 'cancelled' where id = $1 and status = 'open' returning title",
      [courseId],
    );
    const course = called.rows[0];
    if (!course) return false;
    const people = await tx.query(
      `select m.email from bookings b join members m on m.id = b.member_id
        where b.course_id = $1 and b.status in ('reserved', 'paid', 'waiting')`,
      [courseId],
    );
    await tx.query(
      `update bookings set status = 'cancelled', cancelled_at = now()
        where course_id = $1 and status in ('reserved', 'waiting')`,
      [courseId],
    );
    for (const { email } of people.rows) {
      await queueMail({ to: email, subject: `${course.title} does not take place`, body: reason }, tx);
    }
    await record(tx, "course called off", courseId);
    return true;
  });
}
