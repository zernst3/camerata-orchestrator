import { Router } from "express";
import { z } from "zod";
import { many, one, run } from "../db.js";
import { Refusal } from "../lib/refusal.js";
import { memberOf } from "../middleware/session.js";

const Id = z.string().uuid();
const Partner = z.object({
  name: z.string().trim().min(1).max(80),
  target_url: z.string().url().startsWith("https://").max(500),
});

/** Programs of the members' own that want to hear about their bookings. */
export const partnerRoutes = Router();

partnerRoutes.get("/", async (_req, res) => {
  const partners = await many(
    `select p.id, p.name, p.target_url,
            (select count(*)::int from deliveries d where d.partner_id = p.id and d.state = 'failed') as failed
       from partners p where p.owner_id = $1 order by p.name limit 20`,
    [memberOf(res).id],
  );
  res.json({ partners });
});

partnerRoutes.post("/", async (req, res) => {
  const partner = Partner.parse(req.body);
  const added = await one(
    "insert into partners (owner_id, name, target_url) values ($1, $2, $3) returning id",
    [memberOf(res).id, partner.name, partner.target_url],
  );
  res.status(201).json({ id: added.id });
});

partnerRoutes.delete("/:id", async (req, res) => {
  const gone = await run("delete from partners where id = $1 and owner_id = $2", [
    Id.parse(req.params.id),
    memberOf(res).id,
  ]);
  if (gone === 0) throw new Refusal(404, "This program does not exist.");
  res.status(204).end();
});
