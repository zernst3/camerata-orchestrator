import { createHash, randomBytes, randomInt } from "node:crypto";

import { SendEmailCommand, SESv2Client } from "@aws-sdk/client-sesv2";
import { handle } from "@hono/aws-lambda";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { deleteCookie, getCookie, setCookie } from "hono/cookie";
import { csrf } from "hono/csrf";
import { createMiddleware } from "hono/factory";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    MAIL_FROM: z.email(),
    SITE_ORIGIN: z.url(),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 2,
  connectionTimeoutMillis: 3000,
  statement_timeout: 5000,
});
pool.on("error", (error) => console.error("database connection lost", error.name));

const mail = new SESv2Client({
  maxAttempts: 2,
  requestHandler: { connectionTimeout: 2000, requestTimeout: 3000, throwOnRequestTimeout: true },
});

const SESSION_COOKIE = "tamarisk_session";
const SESSION_DAYS = 30;
const CODE_MINUTES = 10;
const CODE_TRIES = 5;

function digest(...parts: string[]): string {
  return createHash("sha256").update(parts.join(":")).digest("hex");
}

/** A new code takes the place of the one before, so only the latest mail works. */
async function keepCode(memberId: string, code: string): Promise<void> {
  await pool.query(
    `INSERT INTO sign_in_codes (member_id, code_hash, tries, expires_at)
     VALUES ($1, $2, 0, now() + make_interval(mins => $3))
     ON CONFLICT (member_id) DO UPDATE
       SET code_hash = excluded.code_hash, tries = 0, expires_at = excluded.expires_at`,
    [memberId, digest(memberId, code), CODE_MINUTES],
  );
}

/** Says whether the code is the member's own. A code works once and allows a few tries. */
async function useCode(memberId: string, code: string): Promise<boolean> {
  const tried = await pool.query<{ code_hash: string }>(
    `UPDATE sign_in_codes SET tries = tries + 1
      WHERE member_id = $1 AND tries < $2 AND expires_at > now() RETURNING code_hash`,
    [memberId, CODE_TRIES],
  );
  if (tried.rows[0]?.code_hash !== digest(memberId, code)) {
    return false;
  }
  const used = await pool.query("DELETE FROM sign_in_codes WHERE member_id = $1", [memberId]);
  return used.rowCount === 1;
}

async function mailCode(address: string, code: string): Promise<void> {
  await mail.send(
    new SendEmailCommand({
      FromEmailAddress: settings.MAIL_FROM,
      Destination: { ToAddresses: [address] },
      Content: {
        Simple: {
          Subject: { Data: "Your code for the Tamarisk members' page" },
          Body: {
            Text: { Data: `Your code is ${code}. It works for ${CODE_MINUTES} minutes.` },
          },
        },
      },
    }),
  );
}

type Member = { id: string; name: string };
type Env = { Variables: { member: Member } };

const signedIn = createMiddleware<Env>(async (c, next) => {
  const token = getCookie(c, SESSION_COOKIE);
  const found = token
    ? await pool.query<Member>(
        `SELECT m.id, m.name FROM sessions s JOIN members m ON m.id = s.member_id
          WHERE s.token_hash = $1 AND s.expires_at > now()`,
        [digest(token)],
      )
    : undefined;
  const member = found?.rows[0];
  if (!member) {
    return c.json({ problem: "signed-out" }, 401);
  }
  c.set("member", member);
  await next();
});

const app = new Hono<Env>();
app.use(secureHeaders());
app.use(csrf({ origin: settings.SITE_ORIGIN }));
app.use(bodyLimit({ maxSize: 16 * 1024 }));

const emailField = z.string().trim().toLowerCase().pipe(z.email().max(254));
const codeRequest = z.object({ email: emailField });

app.post("/sign-in/code", async (c) => {
  const form = codeRequest.parse(await c.req.json());
  // One mail a minute for each member, however often the button is pressed.
  const due = await pool.query<{ id: string }>(
    `UPDATE members SET code_mailed_at = now()
      WHERE email = $1 AND left_on IS NULL
        AND (code_mailed_at IS NULL OR code_mailed_at < now() - interval '1 minute')
      RETURNING id`,
    [form.email],
  );
  const member = due.rows[0];
  if (member) {
    const code = randomInt(0, 100_000_000).toString().padStart(8, "0");
    await keepCode(member.id, code);
    await mailCode(form.email, code);
  }
  // The same answer for an address that we don't know.
  return c.json({ mailed: true });
});

const signInForm = z.object({ email: emailField, code: z.string().regex(/^\d{8}$/) });

app.post("/sign-in", async (c) => {
  const form = signInForm.parse(await c.req.json());
  const found = await pool.query<Member>(
    "SELECT id, name FROM members WHERE email = $1 AND left_on IS NULL",
    [form.email],
  );
  const member = found.rows[0];
  if (!member || !(await useCode(member.id, form.code))) {
    return c.json({ problem: "code" }, 401);
  }
  const token = randomBytes(32).toString("base64url");
  await pool.query(
    `INSERT INTO sessions (token_hash, member_id, expires_at)
     VALUES ($1, $2, now() + make_interval(days => $3))`,
    [digest(token), member.id, SESSION_DAYS],
  );
  setCookie(c, SESSION_COOKIE, token, {
    httpOnly: true,
    secure: true,
    sameSite: "Lax",
    path: "/",
    maxAge: SESSION_DAYS * 24 * 60 * 60,
  });
  return c.json({ name: member.name });
});

app.post("/sign-out", async (c) => {
  const token = getCookie(c, SESSION_COOKIE);
  if (token) {
    await pool.query("DELETE FROM sessions WHERE token_hash = $1", [digest(token)]);
  }
  deleteCookie(c, SESSION_COOKIE, { path: "/", secure: true });
  return c.body(null, 204);
});

type ShopHours = { weekday: number; opens: string; closes: string };

const SHOP_HOURS_AGE_MS = 5 * 60_000;
let shopHours: { rows: ShopHours[]; readAt: number } | undefined;

/** The seed shop's hours change twice a year, and the start page asks for them on every visit. */
app.get("/shop/hours", async (c) => {
  if (!shopHours || Date.now() - shopHours.readAt > SHOP_HOURS_AGE_MS) {
    const read = await pool.query<ShopHours>(
      "SELECT weekday, opens, closes FROM shop_hours ORDER BY weekday, opens LIMIT 21",
    );
    shopHours = { rows: read.rows, readAt: Date.now() };
  }
  return c.json({ hours: shopHours.rows });
});

app.get("/my/plots", signedIn, async (c) => {
  const plots = await pool.query<{ id: string; number: string; size_m2: number }>(
    `SELECT id, number, size_m2 FROM plots
      WHERE member_id = $1 ORDER BY number LIMIT 20`,
    [c.get("member").id],
  );
  return c.json({ plots: plots.rows });
});

const reading = z.object({
  litres: z.number().int().min(0).max(10_000_000),
  readOn: z.iso.date(),
});

app.post("/my/plots/:plotId/water", signedIn, async (c) => {
  const plotId = z.uuid().parse(c.req.param("plotId"));
  const form = reading.parse(await c.req.json());
  const saved = await pool.query(
    `INSERT INTO water_readings (plot_id, litres, read_on)
     SELECT id, $3::int, $4::date FROM plots WHERE id = $1 AND member_id = $2
     ON CONFLICT (plot_id, read_on) DO UPDATE SET litres = excluded.litres`,
    [plotId, c.get("member").id, form.litres, form.readOn],
  );
  return saved.rowCount === 1 ? c.body(null, 204) : c.json({ problem: "plot" }, 404);
});

app.onError((error, c) => {
  if (error instanceof z.ZodError || error instanceof SyntaxError) {
    return c.json({ problem: "form" }, 400);
  }
  if (error instanceof HTTPException) {
    return error.getResponse();
  }
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

export const handler = handle(app);
