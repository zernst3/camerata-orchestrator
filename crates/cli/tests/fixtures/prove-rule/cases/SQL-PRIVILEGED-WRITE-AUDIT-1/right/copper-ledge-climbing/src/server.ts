import { createHash } from "node:crypto";

import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("an idle database connection failed", error.name);
});

const app = express();
app.set("trust proxy", 1);
app.use(express.json({ limit: "20kb" }));

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.use(rateLimit({ windowMs: 60_000, limit: 120 }));

/** An answer that is sent to the caller as it is. */
class Refusal extends Error {
  constructor(
    readonly status: number,
    readonly problem: string,
  ) {
    super(problem);
  }
}

type Role = "climber" | "desk" | "manager";
type Caller = { id: string; role: Role };

async function signedIn(req: Request): Promise<Caller> {
  const token = req.get("authorization")?.replace(/^Bearer /, "") ?? "";
  const found = await pool.query<Caller>(
    `SELECT m.id, m.role
       FROM logins l JOIN members m ON m.id = l.member_id
      WHERE l.token_hash = $1 AND l.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  if (!found.rows[0]) {
    throw new Refusal(401, "signed-out");
  }
  return found.rows[0];
}

async function callerWith(req: Request, ...roles: Role[]): Promise<Caller> {
  const caller = await signedIn(req);
  if (!roles.includes(caller.role)) {
    throw new Refusal(403, "not-allowed");
  }
  return caller;
}

function read<T>(form: z.ZodType<T>, value: unknown): T {
  const parsed = form.safeParse(value);
  if (!parsed.success) {
    throw new Refusal(400, "form");
  }
  return parsed.data;
}

async function inTransaction<T>(work: (client: pg.PoolClient) => Promise<T>): Promise<T> {
  const client = await pool.connect();
  let broken = false;
  try {
    await client.query("BEGIN");
    const result = await work(client);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK").catch(() => {
      broken = true;
    });
    throw error;
  } finally {
    client.release(broken);
  }
}

async function noteAction(
  client: pg.PoolClient,
  doneBy: string,
  memberId: string,
  action: string,
  before: string | number,
  after: string | number,
) {
  await client.query(
    `INSERT INTO desk_actions (done_by, member_id, action, before_value, after_value)
     VALUES ($1, $2, $3, $4, $5)`,
    [doneBy, memberId, action, String(before), String(after)],
  );
}

app.get("/me", async (req, res) => {
  const caller = await signedIn(req);
  const found = await pool.query(
    "SELECT name, email, phone, credit_cents FROM members WHERE id = $1",
    [caller.id],
  );
  res.json({ member: found.rows[0] });
});

const profileForm = z.object({
  name: z.string().trim().min(1).max(120),
  phone: z.string().regex(/^\+\d{8,15}$/).nullable(),
});

app.put("/me", async (req, res) => {
  const caller = await signedIn(req);
  const form = read(profileForm, req.body);
  await pool.query("UPDATE members SET name = $2, phone = $3 WHERE id = $1", [
    caller.id,
    form.name,
    form.phone,
  ]);
  res.status(204).end();
});

const uuid = z.uuid();

/** A course is paid from the member's own credit. */
app.post("/courses/:id/places", async (req, res) => {
  const caller = await signedIn(req);
  const courseId = read(uuid, req.params.id);
  await inTransaction(async (client) => {
    const paid = await client.query<{ price_cents: number }>(
      `UPDATE members m SET credit_cents = m.credit_cents - c.price_cents
         FROM courses c
        WHERE m.id = $1 AND c.id = $2 AND c.starts_at > now()
          AND m.credit_cents >= c.price_cents
      RETURNING c.price_cents`,
      [caller.id, courseId],
    );
    if (!paid.rows[0]) {
      throw new Refusal(409, "not-enough-credit-or-started");
    }
    const placed = await client.query(
      `INSERT INTO course_places (course_id, member_id, paid_cents) VALUES ($1, $2, $3)
       ON CONFLICT DO NOTHING`,
      [courseId, caller.id, paid.rows[0].price_cents],
    );
    if (placed.rowCount === 0) {
      throw new Refusal(409, "already-booked");
    }
  });
  res.status(201).end();
});

const roleForm = z.object({ role: z.enum(["climber", "desk", "manager"]) });

app.put("/members/:id/role", async (req, res) => {
  const manager = await callerWith(req, "manager");
  const memberId = read(uuid, req.params.id);
  const { role } = read(roleForm, req.body);
  if (memberId === manager.id) {
    throw new Refusal(409, "own-role");
  }
  await inTransaction(async (client) => {
    const found = await client.query<{ role: Role }>(
      "SELECT role FROM members WHERE id = $1 FOR UPDATE",
      [memberId],
    );
    const before = found.rows[0]?.role;
    if (!before) {
      throw new Refusal(404, "not-found");
    }
    await client.query("UPDATE members SET role = $2 WHERE id = $1", [memberId, role]);
    await noteAction(client, manager.id, memberId, "role", before, role);
  });
  res.status(204).end();
});

app.get("/members", async (req, res) => {
  await callerWith(req, "desk", "manager");
  const name = read(z.string().trim().min(2).max(120), req.query.name);
  const found = await pool.query(
    `SELECT id, name, email, credit_cents FROM members
      WHERE strpos(lower(name), lower($1)) > 0 ORDER BY name LIMIT 30`,
    [name],
  );
  res.json({ members: found.rows });
});

const creditForm = z.object({
  changeCents: z.number().int().min(-50_000).max(50_000).refine((cents) => cents !== 0),
});

/** Goodwill after a closed wall, or a correction when the till was wrong. */
app.post("/members/:id/credit", async (req, res) => {
  const clerk = await callerWith(req, "desk", "manager");
  const memberId = read(uuid, req.params.id);
  const { changeCents } = read(creditForm, req.body);
  const credit = await inTransaction(async (client) => {
    const changed = await client.query<{ credit_cents: number }>(
      `UPDATE members SET credit_cents = credit_cents + $2
        WHERE id = $1 AND id <> $3 AND credit_cents + $2 >= 0
      RETURNING credit_cents`,
      [memberId, changeCents, clerk.id],
    );
    const after = changed.rows[0]?.credit_cents;
    if (after === undefined) {
      throw new Refusal(409, "credit-unchanged");
    }
    await noteAction(client, clerk.id, memberId, "credit", after - changeCents, after);
    return after;
  });
  res.json({ creditCents: credit });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof Refusal) {
    res.status(error.status).json({ problem: error.problem });
    return;
  }
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
