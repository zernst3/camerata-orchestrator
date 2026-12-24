import { Router } from "express";
import { z } from "zod";
import { many } from "../../db.js";
import { requireRole } from "../../middleware/session.js";

/** The first version of the list, for the tablet in the hall. It is still in use there. */
export const peopleRoutes = Router();

peopleRoutes.get("/", requireRole("office"), async (req, res) => {
  const after = z.string().max(120).catch("").parse(req.query.after);
  const people = await many(
    `select id, name, email, phone, birthday from members
      where name > $1 order by name limit 100`,
    [after],
  );
  res.json({ people, next: people.at(-1)?.name ?? null });
});
