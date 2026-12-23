import { Router } from "express";
import { z } from "zod";
import { many, run } from "../db.js";
import { officeOnly } from "../middleware/office.js";

const Day = z.object({ day: z.string().date(), reason: z.string().trim().min(1).max(120) });

export const closingDayRoutes = Router();

closingDayRoutes.get("/", async (_req, res) => {
  const days = await many(
    "select day::text as day, reason from closing_days where day >= current_date order by day limit 100",
  );
  res.json({ days });
});

/** Closes the club for a day. The calendar of every member shows it at once. */
closingDayRoutes.post(
  "/",
  officeOnly(async (req, res) => {
    const { day, reason } = Day.parse(req.body);
    await run(
      `insert into closing_days (day, reason) values ($1, $2)
       on conflict (day) do update set reason = excluded.reason`,
      [day, reason],
    );
    res.status(204).end();
  }),
);
