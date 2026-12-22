import { Router } from "express";
import { db } from "../connection";
import { requireUser } from "../auth";

export const exportRoutes = Router();

exportRoutes.get("/export", requireUser, async (req, res) => {
  res.json(await db.query("select * from bookings where owner_id = $1", [req.user.id]));
});
