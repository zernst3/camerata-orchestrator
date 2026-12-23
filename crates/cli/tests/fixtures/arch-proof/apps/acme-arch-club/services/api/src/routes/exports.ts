import { readFileSync } from "node:fs";
import path from "node:path";
import { Router } from "express";
import { z } from "zod";
import { config } from "../config.js";
import { Refusal } from "../lib/refusal.js";
import { requireRole } from "../middleware/session.js";

interface Visit {
  day: string;
  course: string;
  people: number;
}

export const exportRoutes = Router();

/** How full the courses were in one year, from the list that is written every night. */
exportRoutes.get("/visits/:year", requireRole("office"), async (req, res) => {
  const year = z.coerce.number().int().min(2000).max(2100).parse(req.params.year);
  const visits: Visit[] = JSON.parse(readFileSync(path.join(config.FILES_DIR, "visits.json"), "utf8"));
  const ofYear = visits.filter((visit) => visit.day.startsWith(`${year}-`));
  if (ofYear.length === 0) throw new Refusal(404, "There were no visits in this year.");
  const perCourse = new Map<string, number>();
  for (const visit of ofYear) perCourse.set(visit.course, (perCourse.get(visit.course) ?? 0) + visit.people);
  res.json({ courses: [...perCourse].map(([course, people]) => ({ course, people })) });
});
