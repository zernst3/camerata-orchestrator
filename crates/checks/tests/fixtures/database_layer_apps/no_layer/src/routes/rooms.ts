import { Router } from "express";
import { db } from "../connection";

export const rooms = Router();

rooms.get("/rooms", async (_req, res) => {
  res.json(await db.query("select id, name, seats from rooms order by name"));
});
