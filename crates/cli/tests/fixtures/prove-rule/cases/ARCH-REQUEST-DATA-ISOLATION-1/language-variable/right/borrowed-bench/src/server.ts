import { createHash } from "node:crypto";

import cookieParser from "cookie-parser";
import express, { type NextFunction, type Request, type Response } from "express";
import helmet from "helmet";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    SITE_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const siteOrigin = new URL(settings.SITE_ORIGIN).origin;
const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
pool.on("error", (error) => {
  console.error("database connection lost", error.name);
});

const LOAN_DAYS = 14;
const HOURS_REFRESH_MS = 10 * 60 * 1000;

type Language = "en" | "cy";

/** What the tool library says to its members, in English and in Welsh. */
const texts = {
  en: {
    "other-site": "Please use our own website.",
    "signed-out": "Please sign in first.",
    tool: "We don't have this tool.",
    taken: "Someone else has this tool at the moment.",
    renewal: "This loan can't be renewed.",
    server: "Something went wrong. Please try again.",
  },
  cy: {
    "other-site": "Defnyddiwch ein gwefan ni.",
    "signed-out": "Mewngofnodwch yn gyntaf.",
    tool: "Nid yw'r offeryn hwn gennym.",
    taken: "Mae'r offeryn hwn gan rywun arall ar hyn o bryd.",
    renewal: "Ni ellir adnewyddu'r benthyciad hwn.",
    server: "Aeth rhywbeth o'i le. Rhowch gynnig arall arni.",
  },
} as const;

type Problem = keyof (typeof texts)["en"];

interface Member {
  id: string;
}

interface OpeningDay {
  weekday: number;
  opens: string;
  closes: string;
}

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
app.use((req, res, next) => {
  res.locals.language = req.acceptsLanguages("en", "cy") === "cy" ? "cy" : "en";
  next();
});
app.use(express.json({ limit: "20kb" }));
app.use(cookieParser());

function refuse(res: Response, status: number, problem: Problem) {
  res.status(status).json({ problem, text: texts[res.locals.language as Language][problem] });
}

/** Browsers name the site a request was sent from; only our own pages may post here. */
function ownPagesOnly(req: Request, res: Response, next: NextFunction) {
  if (req.get("origin") !== siteOrigin) {
    refuse(res, 403, "other-site");
    return;
  }
  next();
}

async function signedIn(req: Request, res: Response, next: NextFunction) {
  const token: unknown = req.cookies["bench_session"];
  const found = await pool.query<Member>(
    `SELECT m.id
       FROM sessions s JOIN members m ON m.id = s.member_id
      WHERE s.token_hash = $1 AND s.expires_at > now()`,
    [createHash("sha256").update(typeof token === "string" ? token : "").digest("hex")],
  );
  const member = found.rows[0];
  if (!member) {
    refuse(res, 401, "signed-out");
    return;
  }
  res.locals.member = member;
  next();
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/me", signedIn, async (_req, res) => {
  const loans = await pool.query<{ id: string; tool: string; due_on: Date }>(
    `SELECT l.id, t.name AS tool, l.due_on
       FROM loans l JOIN tools t ON t.id = l.tool_id
      WHERE l.member_id = $1 AND l.returned_on IS NULL ORDER BY l.due_on LIMIT 50`,
    [res.locals.member.id],
  );
  const letters = await pool.query<{ sent_at: Date; body: string }>(
    "SELECT sent_at, body FROM desk_letters WHERE member_id = $1 ORDER BY sent_at DESC LIMIT 20",
    [res.locals.member.id],
  );
  res.json({ loans: loans.rows, letters: letters.rows });
});

const idParam = z.uuid();
const loanForm = z.object({ toolId: z.uuid() });

app.post("/loans", ownPagesOnly, signedIn, async (req, res) => {
  const form = loanForm.safeParse(req.body);
  const tool = form.success
    ? await pool.query("SELECT 1 FROM tools WHERE id = $1 AND lendable", [form.data.toolId])
    : undefined;
  if (!form.success || !tool?.rowCount) {
    refuse(res, 404, "tool");
    return;
  }
  // One open loan for each tool: a partial unique index on loans(tool_id).
  const added = await pool.query<{ id: string }>(
    `INSERT INTO loans (tool_id, member_id, due_on)
     VALUES ($1, $2, current_date + $3::int)
     ON CONFLICT (tool_id) WHERE returned_on IS NULL DO NOTHING RETURNING id`,
    [form.data.toolId, res.locals.member.id, LOAN_DAYS],
  );
  if (!added.rows[0]) {
    refuse(res, 409, "taken");
    return;
  }
  res.status(201).json({ id: added.rows[0].id });
});

app.post("/loans/:id/renewal", ownPagesOnly, signedIn, async (req, res) => {
  const id = idParam.safeParse(req.params.id);
  const renewed = id.success
    ? await pool.query<{ due_on: Date }>(
        `UPDATE loans SET due_on = due_on + $3::int, renewed = true
          WHERE id = $1 AND member_id = $2 AND NOT renewed
            AND returned_on IS NULL AND due_on >= current_date
          RETURNING due_on`,
        [id.data, res.locals.member.id, LOAN_DAYS],
      )
    : undefined;
  const loan = renewed?.rows[0];
  if (!loan) {
    refuse(res, 409, "renewal");
    return;
  }
  res.json({ dueOn: loan.due_on });
});

let openingHours: OpeningDay[] = [];

async function loadOpeningHours() {
  const found = await pool.query<OpeningDay>(
    "SELECT weekday, opens, closes FROM opening_hours ORDER BY weekday, opens",
  );
  openingHours = found.rows;
}

app.get("/opening-hours", (_req, res) => {
  res.json({ days: openingHours });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("request failed", req.method, req.path, kind);
  refuse(res, 500, "server");
});

await loadOpeningHours();
const refresh = setInterval(() => {
  loadOpeningHours().catch(() => console.error("opening hours not refreshed"));
}, HOURS_REFRESH_MS);
const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  clearInterval(refresh);
  server.close(() => {
    pool.end().catch(() => console.error("closing the pool failed"));
  });
});
