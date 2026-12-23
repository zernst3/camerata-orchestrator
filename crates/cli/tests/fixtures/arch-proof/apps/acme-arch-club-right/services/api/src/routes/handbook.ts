import { Router } from "express";
import { z } from "zod";
import { one, run } from "../db.js";
import { handbookPages } from "../lib/handbook.js";
import { Refusal, found } from "../lib/refusal.js";
import { requireRole } from "../middleware/session.js";

const Slug = z.string().regex(/^[a-z0-9-]{1,80}$/);
const Page = z.object({ title: z.string().trim().min(1).max(120), body: z.string().max(200_000) });

export const handbookRoutes = Router();

/** The contents of the handbook, for the list at the side. */
handbookRoutes.get("/", async (_req, res) => {
  const pages = await handbookPages();
  res.json({ pages: pages.map((page) => ({ slug: page.slug, title: page.title })) });
});

handbookRoutes.get("/:slug", async (req, res) => {
  const page = await one("select slug, title, body, updated_at from handbook_pages where slug = $1", [
    Slug.parse(req.params.slug),
  ]);
  res.json(found(page, "This page does not exist."));
});

handbookRoutes.put("/:slug", requireRole("office"), async (req, res) => {
  const page = Page.parse(req.body);
  await run(
    `insert into handbook_pages (slug, title, body) values ($1, $2, $3)
     on conflict (slug) do update set title = excluded.title, body = excluded.body, updated_at = now()`,
    [Slug.parse(req.params.slug), page.title, page.body],
  );
  res.status(204).end();
});

handbookRoutes.delete("/:slug", requireRole("office"), async (req, res) => {
  const gone = await run("delete from handbook_pages where slug = $1", [Slug.parse(req.params.slug)]);
  if (gone === 0) throw new Refusal(404, "This page does not exist.");
  res.status(204).end();
});
