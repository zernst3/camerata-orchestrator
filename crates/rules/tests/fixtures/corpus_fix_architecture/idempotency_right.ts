// src/replies.ts
import { db } from "./db";

type Reply = { status: number; body: unknown };
const KEEP_HOURS = 24;

export async function once(key: string, work: () => Promise<Reply>): Promise<Reply> {
  await db.query("delete from replies where expires_at < now()");
  const claim = await db.query(
    `insert into replies (key, expires_at) values ($1, now() + make_interval(hours => $2))
     on conflict (key) do nothing`,
    [key, KEEP_HOURS],
  );
  if (claim.rowCount === 0) {
    const stored = await db.query("select status, body from replies where key = $1", [key]);
    const reply = stored.rows[0];
    if (reply?.status) return { status: reply.status, body: reply.body };
    return { status: 409, body: { error: { code: "IN_PROGRESS", message: "Try again soon." } } };
  }
  const reply = await work();
  await db.query("update replies set status = $2, body = $3 where key = $1", [
    key,
    reply.status,
    JSON.stringify(reply.body),
  ]);
  return reply;
}

// src/orders.ts
import express from "express";
import { charges } from "./charges";
import { db } from "./db";
import { once } from "./replies";

export const orders = express.Router();

orders.post("/orders/:id/charge", async (req, res) => {
  const key = req.get("Idempotency-Key");
  if (!key) return res.status(400).json({ error: { code: "KEY_MISSING", message: "Send a key." } });
  const reply = await once(`${req.params.id}:${key}`, async () => ({
    status: 201,
    body: await charges.create(req.params.id),
  }));
  return res.status(reply.status).json(reply.body);
});

orders.put("/orders/:id/address", async (req, res) => {
  await db.query("update orders set address = $2 where id = $1", [req.params.id, req.body.address]);
  return res.status(204).end();
});
