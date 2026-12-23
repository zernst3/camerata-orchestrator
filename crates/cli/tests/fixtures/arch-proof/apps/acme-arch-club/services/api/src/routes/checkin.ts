import { Router } from "express";
import { z } from "zod";
import { many, one, run } from "../db.js";
import { Refusal } from "../lib/refusal.js";
import { requireRole } from "../middleware/session.js";

const Id = z.string().uuid();

interface Visitor {
  id: string;
  name: string;
}

let visitor: Visitor | null = null;

export const checkinRoutes = Router();

checkinRoutes.use(requireRole("coach", "office"));

/** Step one at the desk: somebody holds up their card. */
checkinRoutes.post("/card", async (req, res) => {
  const { card } = z.object({ card: Id }).parse(req.body);
  const member = await one("select id, name from members where id = $1", [card]);
  if (!member) throw new Refusal(404, "We don't know this card.");
  visitor = member;
  const courses = await many(
    `select c.id, c.title, c.starts_at
       from bookings b join courses c on c.id = b.course_id
      where b.member_id = $1 and b.status = 'paid' and c.starts_at::date = current_date
      order by c.starts_at
      limit 20`,
    [member.id],
  );
  res.json({ name: member.name, courses });
});

/** Step two: the desk picks the course, and the person is in. */
checkinRoutes.post("/arrived", async (req, res) => {
  const { courseId } = z.object({ courseId: Id }).parse(req.body);
  if (!visitor) throw new Refusal(409, "Please scan the card first.");
  const added = await run(
    `insert into attendance (course_id, member_id, seen_on)
     select b.course_id, b.member_id, current_date from bookings b
      where b.course_id = $1 and b.member_id = $2 and b.status = 'paid'
     on conflict do nothing`,
    [courseId, visitor.id],
  );
  res.json({ name: visitor.name, first: added === 1 });
});

/** Who has arrived today. */
checkinRoutes.get("/today", async (_req, res) => {
  const people = await many(
    `select m.name, c.title from attendance a
       join members m on m.id = a.member_id
       join courses c on c.id = a.course_id
      where a.seen_on = current_date order by c.starts_at, m.name limit 500`,
  );
  res.json({ people });
});
