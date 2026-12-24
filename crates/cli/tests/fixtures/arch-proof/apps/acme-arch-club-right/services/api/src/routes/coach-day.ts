import { Router } from "express";
import { many } from "../db.js";
import { callOff } from "../lib/course-calls.js";
import { memberOf, requireRole } from "../middleware/session.js";

/** The page a coach opens in the morning. */
export const coachDayRoutes = Router();

coachDayRoutes.use(requireRole("coach"));

const TODAY = `select id, title, starts_at from courses
  where coach_id = $1 and status = 'open' and starts_at::date = current_date and starts_at > now()
  order by starts_at limit 20`;

coachDayRoutes.get("/", async (_req, res) => {
  res.json({ courses: await many(TODAY, [memberOf(res).id]) });
});

/** The button "I am ill today". */
coachDayRoutes.post("/ill", async (_req, res) => {
  const courses = await many(TODAY, [memberOf(res).id]);
  for (const course of courses) {
    await callOff(course.id, "Your coach is ill today. We are sorry.");
  }
  res.json({ cancelled: courses.length });
});
