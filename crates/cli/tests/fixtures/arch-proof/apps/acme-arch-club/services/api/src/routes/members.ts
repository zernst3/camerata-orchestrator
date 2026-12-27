import { Router } from "express";
import { z } from "zod";
import { record } from "@club/audit";
import { many, one, together } from "../db.js";
import { found } from "../lib/refusal.js";
import { requireRole } from "../middleware/session.js";

const Id = z.string().uuid();
const PAGE = 50;

export const memberRoutes = Router();

memberRoutes.use(requireRole("office"));

memberRoutes.get("/", async (req, res) => {
  const page = z.coerce.number().int().min(1).max(1_000).catch(1).parse(req.query.page);
  const members = await many(
    "select id, name, email, phone, role from members order by name, id limit $1 offset $2",
    [PAGE + 1, (page - 1) * PAGE],
  );
  res.json({ members: members.slice(0, PAGE), more: members.length > PAGE });
});

/** The front desk types the last digits of a phone number. */
memberRoutes.get("/by-phone", async (req, res) => {
  const digits = z.string().regex(/^\d{4,15}$/).parse(req.query.digits);
  const members = await many("select id, name, mobile from members where reverse(mobile) like reverse($1) || '%' limit 20", [
    digits,
  ]);
  res.json({ members });
});

memberRoutes.get("/:id", async (req, res) => {
  const member = await one(
    `select id, name, email, phone, birthday, role, credit_cents, office_note, created_at
       from members where id = $1`,
    [Id.parse(req.params.id)],
  );
  res.json(found(member, "This member does not exist."));
});

memberRoutes.patch("/:id", async (req, res) => {
  const change = z
    .object({
      name: z.string().trim().min(1).max(120),
      role: z.enum(["member", "coach", "office"]),
      office_note: z.string().max(4_000),
    })
    .parse(req.body);
  const id = Id.parse(req.params.id);
  await together(async (tx) => {
    const { rows } = await tx.query("select role from members where id = $1 for update", [id]);
    const before = found(rows[0], "This member does not exist.");
    await tx.query("update members set name = $2, role = $3, office_note = $4 where id = $1", [
      id,
      change.name,
      change.role,
      change.office_note,
    ]);
    await record(tx, "member changed", id);
    if (before.role !== change.role) await record(tx, `role changed from ${before.role} to ${change.role}`, id);
  });
  res.status(204).end();
});
