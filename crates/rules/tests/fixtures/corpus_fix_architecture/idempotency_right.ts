import express from "express";
import { charges, replies } from "./services";

export const orders = express.Router();

orders.post("/orders/:id/charge", async (req, res) => {
  const key = req.get("Idempotency-Key");
  if (!key) return res.status(400).json({ error: { code: "KEY_MISSING", message: "Send a key." } });
  // Claims the key first: a retry gets the stored reply and charges nothing. Kept for 24 hours.
  const reply = await replies.once(key, 24, () => charges.create(req.params.id));
  return res.status(reply.status).json(reply.body);
});

// Replaces the address. The same call twice leaves the same state and sends nothing.
orders.put("/orders/:id/address", async (req, res) => {
  await charges.setAddress(req.params.id, req.body);
  return res.status(204).end();
});
