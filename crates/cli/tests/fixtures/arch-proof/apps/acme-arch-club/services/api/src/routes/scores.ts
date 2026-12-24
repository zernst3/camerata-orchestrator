import { Router } from "express";
import { z } from "zod";
import { news } from "../lib/news.js";
import { requireRole } from "../middleware/session.js";

const Points = z.number().int().min(0).max(999);

export const scoreRoutes = Router();

/** The referee's tablet sends every point. */
scoreRoutes.post("/", requireRole("coach", "office"), (req, res) => {
  const score = z.object({ match: z.string().trim().min(1).max(80), home: Points, away: Points }).parse(req.body);
  news.emit("score", score);
  res.status(204).end();
});

scoreRoutes.post("/notice", requireRole("office"), (req, res) => {
  const { text } = z.object({ text: z.string().trim().min(1).max(200) }).parse(req.body);
  news.emit("notice", text);
  res.status(204).end();
});
