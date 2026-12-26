import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import pg from "pg";
import { z } from "zod";

import { lateLetters } from "./letters.js";
import { daysLate, lend, openLoansOf, takeBack, today } from "./loans/index.js";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 6,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});

pool.on("error", (error) => {
  console.error("database connection lost", error.message);
});

type Person = { id: string; volunteer: boolean };
type Env = { Variables: { person: Person } };

const signedIn = createMiddleware<Env>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  const { rows } = await pool.query<Person>(
    `SELECT m.id, m.volunteer FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(token ?? "").digest("hex")],
  );
  if (scheme !== "Bearer" || !rows[0]) {
    throw new HTTPException(401, { message: "signed-out" });
  }
  c.set("person", rows[0]);
  await next();
});

const volunteersOnly = createMiddleware<Env>(async (c, next) => {
  if (!c.get("person").volunteer) {
    throw new HTTPException(403, { message: "volunteers-only" });
  }
  await next();
});

const loanForm = z.object({ toolId: z.uuid(), memberId: z.uuid() });

const app = new Hono<Env>();
app.use(secureHeaders());
app.use(bodyLimit({ maxSize: 8 * 1024 }));

app.get("/healthz", (c) => c.json({ status: "ok" }));

app.get("/my-loans", signedIn, async (c) => {
  const loans = await openLoansOf(pool, c.get("person").id);
  const now = today();
  return c.json({ loans: loans.map((l) => ({ ...l, daysLate: daysLate(l.dueOn, now) })) });
});

app.post("/loans", signedIn, volunteersOnly, async (c) => {
  const form = loanForm.safeParse(await c.req.json().catch(() => null));
  if (!form.success) {
    return c.json({ problem: "form-incomplete" }, 400);
  }
  const dueOn = await lend(pool, form.data.toolId, form.data.memberId);
  return dueOn ? c.json({ dueOn }, 201) : c.json({ problem: "tool-not-in" }, 409);
});

app.post("/loans/:id/return", signedIn, volunteersOnly, async (c) => {
  const id = z.uuid().safeParse(c.req.param("id"));
  const feeCents = id.success ? await takeBack(pool, id.data) : null;
  return feeCents === null ? c.json({ problem: "loan-not-open" }, 409) : c.json({ feeCents });
});

app.get("/letters", signedIn, volunteersOnly, async (c) => {
  return c.json({ letters: await lateLetters(pool) });
});

app.onError((error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ problem: error.message }, error.status);
  }
  console.error("request failed", error);
  return c.json({ problem: "try-again-later" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => {
    void pool.end();
  });
});
