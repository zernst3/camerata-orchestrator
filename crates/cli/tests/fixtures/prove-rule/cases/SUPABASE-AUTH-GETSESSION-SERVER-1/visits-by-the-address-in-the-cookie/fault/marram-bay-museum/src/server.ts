/** Marram Bay Museum: teachers look after the visits of their classes that they booked by telephone. */
import { serve } from "@hono/node-server";
import {
  createServerClient,
  parseCookieHeader,
  serializeCookieHeader,
} from "@supabase/ssr";
import { isAuthRetryableFetchError } from "@supabase/supabase-js";
import { Hono, type Context } from "hono";
import { bodyLimit } from "hono/body-limit";
import { csrf } from "hono/csrf";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    SITE_ORIGIN: z.url(),
    SUPABASE_URL: z.url(),
    SUPABASE_PUBLISHABLE_KEY: z.string().min(1),
    OFFICE_DATABASE_URL: z.string().min(1),
    TICKET_SERVICE_URL: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

/** Supabase keeps the logins. The visits are in the database of the museum's office. */
const pool = new pg.Pool({
  connectionString: settings.OFFICE_DATABASE_URL,
  max: 8,
  statement_timeout: 10_000,
});
// The pool opens a new connection by itself when the database has closed an idle one.
pool.on("error", (error) => console.error("idle connection lost", error.name));

/** One client for each request. The pages never read the cookies, only this server does. */
function loginOf(c: Context) {
  const client = createServerClient(settings.SUPABASE_URL, settings.SUPABASE_PUBLISHABLE_KEY, {
    cookieOptions: { httpOnly: true, secure: true, sameSite: "lax", path: "/" },
    cookies: {
      getAll: () =>
        parseCookieHeader(c.req.header("cookie") ?? "").map(({ name, value }) => ({
          name,
          value: value ?? "",
        })),
      setAll: (all, headers) => {
        for (const [name, value] of Object.entries(headers)) c.header(name, value);
        for (const { name, value, options } of all) {
          c.header("set-cookie", serializeCookieHeader(name, value, options), { append: true });
        }
      },
    },
  });
  return client.auth;
}

type Login = ReturnType<typeof loginOf>;
type Teacher = { id: string; email: string };

/**
 * The teacher who sent the request. The office writes down an email address with each visit, so
 * that address is what leads from a login to its visits.
 */
async function teacherOf(login: Login): Promise<Teacher | null> {
  const { data, error } = await login.getClaims();
  if (isAuthRetryableFetchError(error)) throw error;
  if (!data) return null;
  const { data: kept } = await login.getSession();
  const email = kept.session?.user.email;
  return email ? { id: data.claims.sub, email: email.toLowerCase() } : null;
}

const uuid = z.uuid();
const signInForm = z.object({ email: z.email().max(200) });
const classForm = z.object({
  pupils: z.number().int().min(1).max(60),
  needs: z.string().trim().max(1000),
});

const app = new Hono();
app.use(csrf({ origin: new URL(settings.SITE_ORIGIN).origin }));
app.use(
  bodyLimit({ maxSize: 20 * 1024, onError: (c) => c.json({ problem: "too-long" }, 413) }),
);
app.use("/api/*", async (c, next) => {
  await next();
  c.header("cache-control", "private, no-store");
});

app.get("/healthz", (c) => c.json({ status: "ok" }));

/** Teachers have no password. Supabase mails a link that works once. */
app.post("/api/sign-in", async (c) => {
  const form = signInForm.safeParse(await c.req.json().catch(() => null));
  if (!form.success) return c.json({ problem: "form" }, 400);
  const { error } = await loginOf(c).signInWithOtp({
    email: form.data.email,
    options: { emailRedirectTo: new URL("/signed-in", settings.SITE_ORIGIN).href },
  });
  if (error) {
    console.error("sign-in link not sent", error.code ?? error.name);
    return c.json({ problem: "not-sent" }, error.status === 429 ? 429 : 502);
  }
  return c.json({ status: "sent" }, 202);
});

/** The link in the mail leads here. */
app.get("/signed-in", async (c) => {
  const code = c.req.query("code");
  if (!code) return c.redirect("/sign-in?link=incomplete", 303);
  const { error } = await loginOf(c).exchangeCodeForSession(code);
  return c.redirect(error ? "/sign-in?link=expired" : "/visits", 303);
});

app.post("/api/sign-out", async (c) => {
  const { error } = await loginOf(c).signOut({ scope: "local" });
  if (error) console.error("sign-out not complete", error.code ?? error.name);
  return c.json({ status: "signed-out" });
});

app.get("/api/visits", async (c) => {
  const teacher = await teacherOf(loginOf(c));
  if (!teacher) return c.json({ problem: "signed-out" }, 401);
  const found = await pool.query(
    `SELECT id, school, class_name, visits_on::text, programme, pupils, needs, contact_phone
       FROM visits
      WHERE lower(teacher_email) = $1 AND visits_on >= current_date
      ORDER BY visits_on, id LIMIT 50`,
    [teacher.email],
  );
  return c.json({ visits: found.rows });
});

/** How many children come and what the guides should know, such as a wheelchair or an allergy. */
app.put("/api/visits/:id/class", async (c) => {
  const teacher = await teacherOf(loginOf(c));
  if (!teacher) return c.json({ problem: "signed-out" }, 401);
  const id = uuid.safeParse(c.req.param("id"));
  const form = classForm.safeParse(await c.req.json().catch(() => null));
  if (!id.success) return c.json({ problem: "visit" }, 404);
  if (!form.success) return c.json({ problem: "form" }, 400);
  const saved = await pool.query(
    `UPDATE visits SET pupils = $3, needs = $4, changed_by = $5, changed_at = now()
      WHERE id = $1 AND lower(teacher_email) = $2 AND visits_on > current_date`,
    [id.data, teacher.email, form.data.pupils, form.data.needs, teacher.id],
  );
  if (saved.rowCount === 0) return c.json({ problem: "visit" }, 404);
  return c.json({ status: "saved" });
});

/** The ticket service checks the login once more by itself and draws a sheet for the class. */
app.get("/api/visits/:id/tickets.pdf", async (c) => {
  const login = loginOf(c);
  const teacher = await teacherOf(login);
  if (!teacher) return c.json({ problem: "signed-out" }, 401);
  const id = uuid.safeParse(c.req.param("id"));
  if (!id.success) return c.json({ problem: "visit" }, 404);
  const { data } = await login.getSession();
  const answer = await fetch(new URL(`/sheets/${id.data}`, settings.TICKET_SERVICE_URL), {
    headers: { authorization: `Bearer ${data.session?.access_token ?? ""}` },
    signal: AbortSignal.timeout(15_000),
  });
  if (answer.status === 404) return c.json({ problem: "visit" }, 404);
  if (!answer.ok) throw new Error(`ticket service answered ${answer.status}`);
  return c.body(await answer.arrayBuffer(), 200, {
    "content-type": "application/pdf",
    "content-disposition": 'attachment; filename="tickets.pdf"',
  });
});

app.onError((error, c) => {
  console.error("request failed", c.req.method, c.req.path, error.name);
  return c.json({ problem: "server" }, 500);
});

const server = serve({ fetch: app.fetch, port: settings.PORT });

process.on("SIGTERM", () => {
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
