import { createHash } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({ DATABASE_URL: z.string().min(1), PORT: z.coerce.number().int().default(9000) })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const app = express();
app.use(express.json({ limit: "20kb" }));

const newBooking = z.object({ boatId: z.string().uuid(), startsOn: z.string().date() });

async function memberOf(req: Request): Promise<string | undefined> {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    return undefined;
  }
  const hash = createHash("sha256").update(token).digest("hex");
  const found = await pool.query<{ member_id: string }>(
    "SELECT member_id FROM sessions WHERE token_hash = $1 AND expires_at > now()",
    [hash],
  );
  return found.rows[0]?.member_id;
}

type MemberHandler = (member: string, req: Request, res: Response) => Promise<void>;

function forMembers(handler: MemberHandler) {
  return async (req: Request, res: Response, next: NextFunction) => {
    try {
      const member = await memberOf(req);
      if (!member) {
        res.status(401).json({ problem: "Please sign in first." });
        return;
      }
      await handler(member, req, res);
    } catch (error) {
      next(error);
    }
  };
}

app.get("/v1/boats", async (_req, res, next) => {
  try {
    const found = await pool.query("SELECT id, name, seats FROM boats ORDER BY name LIMIT 200");
    res.json(found.rows);
  } catch (error) {
    next(error);
  }
});

app.get(
  "/v1/bookings",
  forMembers(async (member, _req, res) => {
    const found = await pool.query(
      `SELECT b.id, o.name AS "boatName", b.starts_on::text AS "startsOn"
         FROM bookings b JOIN boats o ON o.id = b.boat_id
        WHERE b.member_id = $1 AND b.starts_on >= current_date
        ORDER BY b.starts_on LIMIT 100`,
      [member],
    );
    res.json(found.rows);
  }),
);

app.post(
  "/v1/bookings",
  forMembers(async (member, req, res) => {
    const body = newBooking.safeParse(req.body);
    if (!body.success) {
      res.status(400).json({ problem: "Choose a boat and a day." });
      return;
    }
    const added = await pool.query<{ id: string }>(
      `INSERT INTO bookings (boat_id, member_id, starts_on) VALUES ($1, $2, $3)
       ON CONFLICT (boat_id, starts_on) DO NOTHING RETURNING id`,
      [body.data.boatId, member, body.data.startsOn],
    );
    if (added.rowCount === 0) {
      res.status(409).json({ problem: "This boat is taken on that day." });
      return;
    }
    res.status(201).json({ id: added.rows[0].id });
  }),
);

app.use((error: unknown, _req: Request, res: Response, _next: NextFunction) => {
  console.error("club request failed", error);
  res.status(500).json({ problem: "Something went wrong." });
});

app.listen(settings.PORT);
