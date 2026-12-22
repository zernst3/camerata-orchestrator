// src/lib/db.ts
import { Pool } from "pg";

export const db = new Pool({ connectionString: process.env.DATABASE_URL });

// src/routes/rooms.ts
import type { Request, Response } from "express";
import { db } from "../lib/db";

export async function listRooms(req: Request, res: Response) {
  const rooms = await db.query("select id, name from rooms where org_id = $1", [req.user.orgId]);
  return res.json(rooms.rows);
}
