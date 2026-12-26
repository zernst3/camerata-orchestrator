import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { Hono, type Context } from "hono";
import { bodyLimit } from "hono/body-limit";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => console.error("idle connection lost", error.name));

/** Something the driver can put right. The message is written for the screen in the van. */
class RoundProblem extends Error {
  constructor(
    readonly status: 400 | 401 | 404 | 409,
    message: string,
  ) {
    super(message);
    this.name = "RoundProblem";
  }
}

const uuid = z.uuid();
const stopForm = z.object({
  customer: z.uuid("Choose a customer from the list."),
  position: z.number().int().min(1, "The first stop is number 1.").max(300, "Up to 300 stops."),
  bottles: z.number().int().min(1, "At least one bottle.").max(48, "Up to 48 bottles a stop."),
  note: z.string().trim().max(200, "Keep the note under 200 characters.").default(""),
});
const deliveredForm = z.object({
  empties: z.number().int().min(0, "Count from zero.").max(200, "Up to 200 empties."),
});

type Driver = { id: string; name: string };

async function driver(c: Context): Promise<Driver> {
  const token = c.req.header("authorization")?.replace(/^Bearer /, "") ?? "";
  const found = await pool.query<Driver>(
    `SELECT d.id, d.name FROM van_logins l JOIN drivers d ON d.id = l.driver_id
      WHERE l.token_hash = $1 AND l.expires_at > now()`,
    [createHash("sha256").update(token).digest("hex")],
  );
  const row = found.rows[0];
  if (!row) throw new RoundProblem(401, "Please sign in again.");
  return row;
}

function idFrom(c: Context, name: string): string {
  const id = uuid.safeParse(c.req.param(name));
  if (!id.success) throw new RoundProblem(404, "This round or stop doesn't exist.");
  return id.data;
}

async function jsonBody(c: Context): Promise<unknown> {
  return c.req.json().catch(() => null);
}

const app = new Hono();
app.use(
  bodyLimit({
    maxSize: 20 * 1024,
    onError: (c) => c.json({ problem: "That is more than this address takes." }, 413),
  }),
);

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** The rounds of the driver for the next seven days. */
app.get("/rounds", async (c) => {
  const me = await driver(c);
  const found = await pool.query(
    `SELECT r.id, r.name, r.drives_on::text, count(s.id)::int AS stops
       FROM rounds r LEFT JOIN stops s ON s.round_id = r.id
      WHERE r.driver_id = $1 AND r.drives_on BETWEEN current_date AND current_date + 7
      GROUP BY r.id ORDER BY r.drives_on, r.name`,
    [me.id],
  );
  return c.json({ rounds: found.rows });
});

app.get("/rounds/:round/stops", async (c) => {
  const me = await driver(c);
  const found = await pool.query(
    `SELECT s.id, s.position, k.name, k.street, s.bottles, s.note, s.delivered_at
       FROM stops s JOIN rounds r ON r.id = s.round_id JOIN customers k ON k.id = s.customer_id
      WHERE r.id = $1 AND r.driver_id = $2
      ORDER BY s.position LIMIT 300`,
    [idFrom(c, "round"), me.id],
  );
  return c.json({ stops: found.rows });
});

/** Puts another customer on the round. The ones after it move down by one. */
app.post("/rounds/:round/stops", async (c) => {
  const me = await driver(c);
  const round = idFrom(c, "round");
  const form = stopForm.safeParse(await jsonBody(c));
  if (!form.success) return c.json({ fields: z.flattenError(form.error).fieldErrors }, 400);
  const { customer, position, bottles, note } = form.data;

  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const mine = await client.query(
      `SELECT id FROM rounds
        WHERE id = $1 AND driver_id = $2 AND drives_on >= current_date FOR UPDATE`,
      [round, me.id],
    );
    if (mine.rowCount === 0) throw new RoundProblem(404, "This round doesn't exist.");
    await client.query(
      "UPDATE stops SET position = position + 1 WHERE round_id = $1 AND position >= $2",
      [round, position],
    );
    const added = await client.query<{ id: string }>(
      `INSERT INTO stops (round_id, customer_id, position, bottles, note)
       VALUES ($1, $2, $3, $4, $5) RETURNING id`,
      [round, customer, position, bottles, note],
    );
    await client.query("COMMIT");
    return c.json({ id: added.rows[0]?.id }, 201);
  } catch (error) {
    await client.query("ROLLBACK").catch(() => undefined);
    const constraint = error instanceof pg.DatabaseError ? error.constraint : undefined;
    if (constraint === "stops_customer_once") {
      return c.json({ problem: "This customer is already on the round." }, 409);
    }
    if (constraint === "stops_customer_exists") {
      return c.json({ problem: "Choose a customer from the list." }, 400);
    }
    if (error instanceof pg.DatabaseError) {
      console.error("stop not saved", { code: error.code, constraint: error.constraint });
      return c.json({ problem: `The stop was not saved: ${error.message}` }, 500);
    }
    throw error;
  } finally {
    client.release();
  }
});

app.put("/rounds/:round/stops/:stop/delivered", async (c) => {
  const me = await driver(c);
  const round = idFrom(c, "round");
  const stop = idFrom(c, "stop");
  const form = deliveredForm.safeParse(await jsonBody(c));
  if (!form.success) return c.json({ fields: z.flattenError(form.error).fieldErrors }, 400);
  const done = await pool.query(
    `UPDATE stops s SET delivered_at = coalesce(s.delivered_at, now()), empties = $4
       FROM rounds r
      WHERE s.id = $1 AND s.round_id = r.id AND r.id = $2 AND r.driver_id = $3
        AND r.drives_on = current_date`,
    [stop, round, me.id, form.data.empties],
  );
  if (done.rowCount === 0) throw new RoundProblem(409, "Only today's stops can be ticked off.");
  return c.json({ status: "delivered" });
});

app.notFound((c) => c.json({ problem: "There is nothing at this address." }, 404));

app.onError((error, c) => {
  if (error instanceof RoundProblem) {
    return c.json({ problem: error.message }, error.status);
  }
  const database = error instanceof pg.DatabaseError ? error : undefined;
  console.error("request failed", {
    route: `${c.req.method} ${c.req.path}`,
    kind: error.name,
    code: database?.code,
    constraint: database?.constraint,
    // Without the first line, which can repeat what a customer typed.
    stack: error.stack?.split("\n").slice(1),
  });
  return c.json({ problem: "Something went wrong here. Please try again." }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
