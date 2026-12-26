import { createHash } from "node:crypto";

import { serve } from "@hono/node-server";
import { zValidator } from "@hono/zod-validator";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import { type Generated, Kysely, PostgresDialect } from "kysely";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

interface Tables {
  members: { id: string; call_sign: string; locator: string };
  sessions: { token_hash: string; member_id: string; expires_at: Date };
  bands: { name: string; from_khz: number; to_khz: number };
  contacts: {
    id: Generated<string>;
    member_id: string;
    worked_at: Date;
    call_sign: string;
    band: string;
    mode: string;
    report_sent: string;
    report_received: string;
  };
}

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => console.error("database connection lost:", error.name));
const db = new Kysely<Tables>({ dialect: new PostgresDialect({ pool }) });

/** The club log shows this many contacts at a time. */
const PAGE_SIZE = 50;

type Env = { Variables: { memberId: string } };

const signedIn = createMiddleware<Env>(async (c, next) => {
  const [scheme, token] = (c.req.header("authorization") ?? "").split(" ");
  if (scheme !== "Bearer" || !token) {
    throw new HTTPException(401, { message: "Sign in first" });
  }
  const session = await db
    .selectFrom("sessions")
    .select("member_id")
    .where("token_hash", "=", createHash("sha256").update(token).digest("hex"))
    .where("expires_at", ">", new Date())
    .executeTakeFirst();
  if (!session) {
    throw new HTTPException(401, { message: "Sign in first" });
  }
  c.set("memberId", session.member_id);
  await next();
});

const app = new Hono<Env>();

app.use(secureHeaders());
app.use(bodyLimit({ maxSize: 32 * 1024 }));

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** The amateur bands of the band plan, for the drop-down of the entry form. */
app.get("/bands", async (c) => {
  const bands = await db
    .selectFrom("bands")
    .select(["name", "from_khz", "to_khz"])
    .orderBy("from_khz")
    .execute();
  return c.json({ bands });
});

/** How many contacts the member has on each band, for the chart on the start page. */
app.get("/contacts/by-band", signedIn, async (c) => {
  const bands = await db
    .selectFrom("contacts")
    .select((eb) => ["band", eb.fn.countAll<string>().as("contacts")])
    .where("member_id", "=", c.get("memberId"))
    .groupBy("band")
    .execute();
  return c.json({ bands: bands.map((b) => ({ band: b.band, contacts: Number(b.contacts) })) });
});

const place = z.object({ before: z.string().regex(/^\d{1,18}$/).optional() });

/** What the whole club has worked, newest entry first. */
app.get("/club/contacts", signedIn, zValidator("query", place), async (c) => {
  const { before } = c.req.valid("query");
  let entries = db
    .selectFrom("contacts")
    .innerJoin("members", "members.id", "contacts.member_id")
    .select(["contacts.id", "members.call_sign as member", "contacts.call_sign", "contacts.band"])
    .select(["contacts.mode", "contacts.worked_at"])
    .orderBy("contacts.id", "desc")
    .limit(PAGE_SIZE);
  if (before) {
    entries = entries.where("contacts.id", "<", before);
  }
  const contacts = await entries.execute();
  return c.json({ contacts, next: contacts.length < PAGE_SIZE ? null : contacts.at(-1)?.id });
});

const entry = z
  .object({
    workedAt: z.iso.datetime(),
    callSign: z
      .string()
      .trim()
      .toUpperCase()
      .regex(/^[A-Z0-9/]{3,14}$/),
    band: z.string().min(2).max(8),
    mode: z.enum(["CW", "SSB", "FM", "FT8", "RTTY"]),
    reportSent: z.string().regex(/^[-+]?\d{2,3}$/),
    reportReceived: z.string().regex(/^[-+]?\d{2,3}$/),
  })
  .refine((e) => Date.parse(e.workedAt) <= Date.now(), "The contact lies in the future");

app.post("/contacts", signedIn, zValidator("json", entry), async (c) => {
  const form = c.req.valid("json");
  const band = await db
    .selectFrom("bands")
    .select("name")
    .where("name", "=", form.band)
    .executeTakeFirst();
  if (!band) {
    throw new HTTPException(422, { message: "This band is not in the band plan" });
  }
  const added = await db
    .insertInto("contacts")
    .values({
      member_id: c.get("memberId"),
      worked_at: new Date(form.workedAt),
      call_sign: form.callSign,
      band: band.name,
      mode: form.mode,
      report_sent: form.reportSent,
      report_received: form.reportReceived,
    })
    .returning("id")
    .executeTakeFirstOrThrow();
  return c.json({ id: added.id }, 201);
});

/** The member's own logbook, every contact since the first one, newest entry first. */
app.get("/contacts", signedIn, zValidator("query", place), async (c) => {
  const { before } = c.req.valid("query");
  let entries = db
    .selectFrom("contacts")
    .select(["id", "worked_at", "call_sign", "band", "mode", "report_sent", "report_received"])
    .where("member_id", "=", c.get("memberId"))
    .orderBy("id", "desc")
    .limit(PAGE_SIZE);
  if (before) {
    entries = entries.where("id", "<", before);
  }
  const contacts = await entries.execute();
  return c.json({ contacts, next: contacts.length < PAGE_SIZE ? null : contacts.at(-1)?.id });
});

app.delete("/contacts/:id{[0-9]{1,18}}", signedIn, async (c) => {
  const gone = await db
    .deleteFrom("contacts")
    .where("id", "=", c.req.param("id"))
    .where("member_id", "=", c.get("memberId"))
    .executeTakeFirst();
  if (gone.numDeletedRows === 0n) {
    throw new HTTPException(404, { message: "No such contact" });
  }
  return c.body(null, 204);
});

app.onError((error, c) => {
  if (error instanceof HTTPException) {
    return c.json({ problem: error.message }, error.status);
  }
  console.error("request failed:", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.once("SIGTERM", () => {
  setTimeout(() => process.exit(1), 20_000).unref();
  server.close(() => void db.destroy());
});
