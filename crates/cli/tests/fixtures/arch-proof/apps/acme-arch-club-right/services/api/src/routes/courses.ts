import { Router } from "express";
import { z } from "zod";
import { nextUp } from "@club/schedule";
import { many, one, run } from "../db.js";
import { callOff } from "../lib/course-calls.js";
import { Refusal, found } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

const Id = z.string().uuid();
const PAGE = 24;

const Course = z.object({
  title: z.string().trim().min(1).max(120),
  summary: z.string().trim().max(600),
  price_cents: z.number().int().min(0).max(100_000),
  seats: z.number().int().min(1).max(200),
  starts_at: z.string().datetime(),
});

export const courseRoutes = Router();

/** The start page: what is booked most this month, and what comes next. */
courseRoutes.get("/home", async (_req, res) => {
  const popular = await many(
    `select c.id, c.title, c.starts_at, c.price_cents, count(b.id)::int as booked
       from courses c
       left join bookings b on b.course_id = c.id and b.status in ('reserved', 'paid')
      where c.status = 'open' and c.starts_at between now() and now() + interval '31 days'
      group by c.id
      order by booked desc, c.title
      limit 8`,
  );
  res.json({ next: nextUp(popular, 3), popular });
});

courseRoutes.get("/", async (req, res) => {
  const page = z.coerce.number().int().min(1).max(500).catch(1).parse(req.query.page);
  const courses = await many(
    `select c.id, c.title, c.summary, c.price_cents, c.seats, c.starts_at, c.status, m.name as coach,
            (select count(*)::int from bookings b
              where b.course_id = c.id and b.status in ('reserved', 'paid')) as taken
       from courses c left join members m on m.id = c.coach_id
      where c.status = 'open' and c.starts_at > now()
      order by c.starts_at, c.id
      limit $1 offset $2`,
    [PAGE + 1, (page - 1) * PAGE],
  );
  res.json({ courses: courses.slice(0, PAGE), more: courses.length > PAGE });
});

courseRoutes.get("/:id", async (req, res) => {
  const course = await one(
    `select c.id, c.title, c.summary, c.price_cents, c.seats, c.starts_at, c.status, m.name as coach,
            (select count(*)::int from bookings b
              where b.course_id = c.id and b.status in ('reserved', 'paid')) as taken
       from courses c left join members m on m.id = c.coach_id
      where c.id = $1 and c.status <> 'draft'`,
    [Id.parse(req.params.id)],
  );
  if (!course) throw new Refusal(404, "This course does not exist.");
  res.json({ ...course, free: course.seats - course.taken });
});

/** Who is in the course, for its coach and the office. */
courseRoutes.get("/:id/people", requireRole("coach", "office"), async (req, res) => {
  const me = memberOf(res);
  const course = found(await one("select id, coach_id from courses where id = $1", [Id.parse(req.params.id)]));
  if (me.role !== "office" && course.coach_id !== me.id) throw new Refusal(403, "This is not your course.");
  const people = await many(
    `select b.id as booking_id, m.id as member_id, m.name, m.phone, b.status, b.note, b.emergency_contact
       from bookings b join members m on m.id = b.member_id
      where b.course_id = $1 and b.status <> 'cancelled'
      order by m.name
      limit 200`,
    [course.id],
  );
  res.json({ people });
});

courseRoutes.post("/", requireRole("coach", "office"), async (req, res) => {
  const course = Course.parse(req.body);
  const row = await one(
    `insert into courses (title, summary, price_cents, seats, starts_at, coach_id, status)
     values ($1, $2, $3, $4, $5, $6, 'draft') returning id`,
    [course.title, course.summary, course.price_cents, course.seats, course.starts_at, memberOf(res).id],
  );
  res.status(201).json({ id: row.id });
});

courseRoutes.patch("/:id", requireRole("coach", "office"), async (req, res) => {
  const me = memberOf(res);
  const course = Course.parse(req.body);
  const changed = await run(
    `update courses set title = $2, summary = $3, price_cents = $4, seats = $5, starts_at = $6
      where id = $1 and status in ('draft', 'open') and ($7 or coach_id = $8)`,
    [
      Id.parse(req.params.id),
      course.title,
      course.summary,
      course.price_cents,
      course.seats,
      course.starts_at,
      me.role === "office",
      me.id,
    ],
  );
  if (changed === 0) throw new Refusal(404, "This course can't be changed.");
  res.status(204).end();
});

courseRoutes.post("/:id/open", requireRole("coach", "office"), async (req, res) => {
  const me = memberOf(res);
  const changed = await run(
    "update courses set status = 'open' where id = $1 and status = 'draft' and ($2 or coach_id = $3)",
    [Id.parse(req.params.id), me.role === "office", me.id],
  );
  if (changed === 0) throw new Refusal(409, "This course is open already.");
  res.status(204).end();
});

/** Calls a course off and tells the people in it. */
courseRoutes.post("/:id/cancel", requireRole("coach", "office"), async (req, res) => {
  const { reason } = z.object({ reason: z.string().trim().min(1).max(500) }).parse(req.body);
  const me = memberOf(res);
  const course = found(await one("select id, coach_id from courses where id = $1", [Id.parse(req.params.id)]));
  if (me.role !== "office" && course.coach_id !== me.id) throw new Refusal(403, "This is not your course.");
  if (!(await callOff(course.id, reason))) throw new Refusal(409, "This course is not open.");
  res.status(204).end();
});
