// Every route of this small app calls the database through the one client in lib/db.
import type { Request, Response } from "express";
import { db } from "../lib/db";

export async function listRooms(req: Request, res: Response) {
  const rooms = await db.query("select id, name from rooms where org_id = $1", [req.user.orgId]);
  return res.json(rooms.rows);
}
