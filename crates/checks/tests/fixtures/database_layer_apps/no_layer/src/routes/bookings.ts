import { Router } from "express";
import { db } from "../connection";
import { requireUser } from "../auth";

export const bookings = Router();

bookings.get("/bookings", requireUser, async (req, res) => {
  const rows = await db.query("select id, room, day from bookings where owner_id = $1", [req.user.id]);
  res.json(rows);
});

bookings.delete("/bookings/:id", requireUser, async (req, res) => {
  await db.query("delete from bookings where id = $1 and owner_id = $2", [req.params.id, req.user.id]);
  res.status(204).end();
});
