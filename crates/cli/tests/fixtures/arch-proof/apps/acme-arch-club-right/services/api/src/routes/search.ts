import { Router } from "express";
import { z } from "zod";
import { many } from "../db.js";
import { remember } from "../lib/remember.js";

export const searchRoutes = Router();

/** Open to everybody: the search box on the start page. */
searchRoutes.get("/", async (req, res) => {
  const words = z.string().trim().min(2).max(80).parse(req.query.q);
  const courses = await remember(words.toLowerCase(), () =>
    many(
      `select id, title, starts_at, price_cents
         from courses
        where status = 'open' and starts_at > now() and (title || ' ' || summary) ilike '%' || $1 || '%'
        order by starts_at
        limit 20`,
      [words.replace(/[%_\\]/g, "\\$&")],
    ),
  );
  res.json({ courses });
});
