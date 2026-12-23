import { Router } from "express";
import { z } from "zod";
import { many, one, run } from "../db.js";
import { found } from "../lib/refusal.js";
import { changeRow } from "../lib/rows.js";
import { memberOf } from "../middleware/session.js";

const Person = z.object({
  name: z.string().trim().min(1).max(120),
  phone: z.string().trim().max(30).nullable(),
  birthday: z.string().date().nullable(),
  role: z.enum(["member", "coach", "office"]).optional(),
});

export const meRoutes = Router();

meRoutes.get("/", async (_req, res) => {
  const me = found(
    await one(
      `select id, email, name, phone, birthday, role, credit_cents, newsletter, unread_total(id) as unread
         from members where id = $1`,
      [memberOf(res).id],
    ),
  );
  res.json(me);
});

meRoutes.patch("/", async (req, res) => {
  const person = Person.parse(req.body);
  await run("update members set name = $2, phone = $3, birthday = $4, role = coalesce($5, role) where id = $1", [
    memberOf(res).id,
    person.name,
    person.phone,
    person.birthday,
    person.role ?? null,
  ]);
  res.status(204).end();
});

/** The passes of this person, the newest first. */
meRoutes.get("/passes", async (_req, res) => {
  const passes = await many(
    `select id, kind, amount_cents, state, valid_until
       from passes where member_id = $1 order by created_at desc limit 50`,
    [memberOf(res).id],
  );
  res.json({ passes });
});

const Settings = z.object({ newsletter: z.boolean() }).passthrough();

meRoutes.patch("/settings", async (req, res) => {
  await changeRow("members", memberOf(res).id, Settings.parse(req.body));
  res.status(204).end();
});
