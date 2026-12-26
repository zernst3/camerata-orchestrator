import { createHash } from "node:crypto";

import express from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const LOAN_DAYS = 21;
const MOST_TOYS = 4;

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});
pool.on("error", (error) => {
  console.error("database connection lost", error);
});

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
app.use(rateLimit({ windowMs: 60_000, limit: 120 }));
app.use(express.json({ limit: "32kb" }));

/** Finds the family or the volunteer behind the token of a request. */
async function signedIn(req, res, next) {
  const [scheme, token] = (req.get("authorization") ?? "").split(" ");
  const found =
    scheme === "Bearer" && token
      ? await pool.query(
          `SELECT f.id, f.name, f.volunteer FROM family_tokens t
             JOIN families f ON f.id = t.family_id
            WHERE t.token_hash = $1 AND t.expires_at > now()`,
          [createHash("sha256").update(token).digest("hex")],
        )
      : undefined;
  const family = found?.rows[0];
  if (!family) {
    return res.status(401).json({ problem: "signed-out" });
  }
  res.locals.family = family;
  next();
}

function volunteer(_req, res, next) {
  if (!res.locals.family.volunteer) {
    return res.status(403).json({ problem: "volunteers-only" });
  }
  next();
}

const idOf = (req) => z.uuid().parse(req.params.id);

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

const toySearch = z.object({
  age: z.coerce.number().int().min(0).max(14).optional(),
  page: z.coerce.number().int().min(1).max(100).default(1),
});

app.get("/toys", async (req, res) => {
  const { age, page } = toySearch.parse(req.query);
  const toys = await pool.query(
    `SELECT id, name, from_age, pieces FROM toys
      WHERE retired_on IS NULL AND ($1::int IS NULL OR from_age <= $1)
      ORDER BY name, id LIMIT 24 OFFSET $2`,
    [age ?? null, (page - 1) * 24],
  );
  res.json({ toys: toys.rows });
});

app.get("/toys/:id", async (req, res) => {
  const found = await pool.query(
    `SELECT t.id, t.name, t.from_age, t.pieces, t.description,
            NOT EXISTS (SELECT 1 FROM loans l WHERE l.toy_id = t.id AND l.back_on IS NULL) AS here
       FROM toys t WHERE t.id = $1 AND t.retired_on IS NULL`,
    [idOf(req)],
  );
  if (found.rowCount === 0) {
    return res.status(404).json({ problem: "toy" });
  }
  res.json(found.rows[0]);
});

const toyForm = z.object({
  name: z.string().trim().min(1).max(120),
  description: z.string().trim().max(2000).default(""),
  fromAge: z.number().int().min(0).max(14),
  pieces: z.number().int().min(1).max(5000),
});

app.post("/toys", signedIn, volunteer, async (req, res) => {
  const form = toyForm.parse(req.body);
  const added = await pool.query(
    `INSERT INTO toys (name, description, from_age, pieces) VALUES ($1, $2, $3, $4) RETURNING id`,
    [form.name, form.description, form.fromAge, form.pieces],
  );
  res.status(201).json({ id: added.rows[0].id });
});

app.put("/toys/:id", signedIn, volunteer, async (req, res) => {
  const form = toyForm.parse(req.body);
  const changed = await pool.query(
    `UPDATE toys SET name = $2, description = $3, from_age = $4, pieces = $5
      WHERE id = $1 AND retired_on IS NULL`,
    [idOf(req), form.name, form.description, form.fromAge, form.pieces],
  );
  res.status(changed.rowCount === 1 ? 204 : 404).end();
});

app.delete("/toys/:id", signedIn, volunteer, async (req, res) => {
  const retired = await pool.query(
    `UPDATE toys SET retired_on = current_date
      WHERE id = $1 AND retired_on IS NULL
        AND NOT EXISTS (SELECT 1 FROM loans WHERE toy_id = $1 AND back_on IS NULL)`,
    [idOf(req)],
  );
  res.status(retired.rowCount === 1 ? 204 : 409).end();
});

app.post("/toys/:id/wish", signedIn, async (req, res) => {
  const wished = await pool.query(
    `INSERT INTO wishes (toy_id, family_id, wished_on)
     SELECT id, $2::uuid, current_date FROM toys WHERE id = $1 AND retired_on IS NULL
     ON CONFLICT (toy_id, family_id) DO UPDATE SET wished_on = excluded.wished_on`,
    [idOf(req), res.locals.family.id],
  );
  res.status(wished.rowCount === 1 ? 204 : 404).end();
});

app.get("/my/wishes", signedIn, async (_req, res) => {
  const wishes = await pool.query(
    `SELECT t.id, t.name, w.wished_on FROM wishes w JOIN toys t ON t.id = w.toy_id
      WHERE w.family_id = $1 AND t.retired_on IS NULL ORDER BY w.wished_on LIMIT 50`,
    [res.locals.family.id],
  );
  res.json({ wishes: wishes.rows });
});

app.get("/my/loans", signedIn, async (_req, res) => {
  const loans = await pool.query(
    `SELECT l.id, t.name, l.lent_on, l.due_on FROM loans l JOIN toys t ON t.id = l.toy_id
      WHERE l.family_id = $1 AND l.back_on IS NULL ORDER BY l.due_on LIMIT 20`,
    [res.locals.family.id],
  );
  res.json({ loans: loans.rows });
});

const loanForm = z.object({ toyId: z.uuid(), familyId: z.uuid() });

app.post("/loans", signedIn, volunteer, async (req, res) => {
  const form = loanForm.parse(req.body);
  // An index allows one open loan for each toy, so the second of two volunteers gets no row.
  const lent = await pool.query(
    `INSERT INTO loans (toy_id, family_id, lent_on, due_on)
     SELECT t.id, f.id, current_date, current_date + $3::int FROM toys t, families f
      WHERE t.id = $1 AND f.id = $2 AND t.retired_on IS NULL
        AND (SELECT count(*) FROM loans WHERE family_id = $2 AND back_on IS NULL) < $4
     ON CONFLICT (toy_id) WHERE back_on IS NULL DO NOTHING
     RETURNING id, due_on`,
    [form.toyId, form.familyId, LOAN_DAYS, MOST_TOYS],
  );
  if (lent.rowCount === 0) {
    return res.status(409).json({ problem: "loan", most: MOST_TOYS });
  }
  res.status(201).json(lent.rows[0]);
});

app.post("/loans/:id/renew", signedIn, async (req, res) => {
  const renewed = await pool.query(
    `UPDATE loans SET due_on = current_date + $3::int, renewed = true
      WHERE id = $1 AND family_id = $2 AND back_on IS NULL AND NOT renewed RETURNING due_on`,
    [idOf(req), res.locals.family.id, LOAN_DAYS],
  );
  if (renewed.rowCount === 0) {
    return res.status(409).json({ problem: "renewed-already" });
  }
  res.json(renewed.rows[0]);
});

const returnForm = z.object({ missingPieces: z.number().int().min(0).max(5000).default(0) });

app.post("/loans/:id/return", signedIn, volunteer, async (req, res) => {
  const form = returnForm.parse(req.body);
  const back = await pool.query(
    `UPDATE loans SET back_on = current_date, missing_pieces = $2
      WHERE id = $1 AND back_on IS NULL`,
    [idOf(req), form.missingPieces],
  );
  res.status(back.rowCount === 1 ? 204 : 409).end();
});

app.get("/loans/late", signedIn, volunteer, async (_req, res) => {
  const late = await pool.query(
    `SELECT l.id, t.name AS toy, f.name AS family, f.phone, l.due_on
       FROM loans l JOIN toys t ON t.id = l.toy_id JOIN families f ON f.id = l.family_id
      WHERE l.back_on IS NULL AND l.due_on < current_date ORDER BY l.due_on LIMIT 200`,
  );
  res.json({ loans: late.rows });
});

app.use((error, req, res, next) => {
  if (res.headersSent) {
    return next(error);
  }
  if (error instanceof z.ZodError) {
    return res
      .status(400)
      .json({ problem: "form", fields: error.issues.map((issue) => issue.path.join(".")) });
  }
  if (error.status >= 400 && error.status < 500) {
    return res.status(error.status).json({ problem: "request" });
  }
  console.error("request failed", req.method, req.path, error);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT, () => {
  console.log(`toy library listening on port ${settings.PORT}`);
});

for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => {
    console.log(`${signal} received, closing`);
    server.close(() => pool.end());
  });
}
