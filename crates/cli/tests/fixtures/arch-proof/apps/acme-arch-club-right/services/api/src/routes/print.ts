import { Router } from "express";
import { z } from "zod";
import { many, one } from "../db.js";
import { requireRole } from "../middleware/session.js";

export const printRoutes = Router();

printRoutes.use(requireRole("coach", "office"));

/** Sends a list to the printer in the hall. The worker puts it into the printer's folder. */
printRoutes.post("/", async (req, res) => {
  const job = z
    .object({ name: z.string().trim().min(1).max(100), body: z.string().min(1).max(20_000) })
    .parse(req.body);
  const added = await one("insert into print_jobs (name, body) values ($1, $2) returning id", [job.name, job.body]);
  res.status(202).json({ id: added.id });
});

printRoutes.get("/", async (_req, res) => {
  const jobs = await many(
    "select id, name, printed_at, created_at from print_jobs order by created_at desc limit 30",
  );
  res.json({ jobs });
});
