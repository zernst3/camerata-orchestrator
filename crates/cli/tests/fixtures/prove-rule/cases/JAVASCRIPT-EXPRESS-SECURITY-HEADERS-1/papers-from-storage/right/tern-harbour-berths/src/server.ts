import { createHash, randomUUID } from "node:crypto";
import type { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

import { GetObjectCommand, PutObjectCommand, S3Client } from "@aws-sdk/client-s3";
import { getSignedUrl } from "@aws-sdk/s3-request-presigner";
import express, { type NextFunction, type Request, type Response } from "express";
import rateLimit from "express-rate-limit";
import multer from "multer";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    FILES_BUCKET: z.string().min(1),
    SITE_URL: z.url(),
    SIGN_IN_URL: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  connectionTimeoutMillis: 5_000,
  statement_timeout: 10_000,
});
pool.on("error", (error) => console.error("database connection lost:", error.name));

const storage = new S3Client({});

const app = express();
app.disable("x-powered-by");
app.set("trust proxy", 1);

app.use((_req, res, next) => {
  res.set({
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "same-origin",
  });
  next();
});
app.use(rateLimit({ windowMs: 60_000, limit: 120 }));
app.use(express.urlencoded({ extended: false, limit: "16kb" }));

/** Forms are sent from our own pages only. */
app.use((req, res, next) => {
  const reads = req.method === "GET" || req.method === "HEAD";
  if (!reads && req.get("origin") !== new URL(settings.SITE_URL).origin) {
    res.status(403).type("text").send("This form was sent from another site.");
    return;
  }
  next();
});

class Html {
  constructor(readonly text: string) {}
}

const entities: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

/** Builds a piece of a page. Every value is escaped unless it is a piece itself. */
function html(parts: TemplateStringsArray, ...values: (string | number | Html | Html[])[]): Html {
  const shown = values.map((value) => {
    const pieces = Array.isArray(value) ? value : [value];
    return pieces
      .map((v) => (v instanceof Html ? v.text : String(v).replace(/[&<>"']/g, (c) => entities[c]!)))
      .join("");
  });
  return new Html(String.raw({ raw: parts }, ...shown));
}

function sendPage(res: Response, title: string, body: Html, status = 200) {
  const page = html`<!doctype html>
    <html lang="en">
      <head><meta charset="utf-8" /><title>${title} - Tern Harbour</title></head>
      <body><h1>${title}</h1>${body}</body>
    </html>`;
  res.status(status).type("html").send(page.text);
}

/** The sign-in service of the harbour sets the cookie for all of its sites (Secure, HttpOnly, Lax). */
async function holderOnly(req: Request, res: Response, next: NextFunction) {
  const token = /(?:^|;\s*)tern_session=([\w-]{43})(?:;|$)/.exec(req.get("cookie") ?? "")?.[1];
  const found = token
    ? await pool.query<{ berth_id: string }>(
        `SELECT holders.berth_id FROM sessions JOIN holders ON holders.id = sessions.holder_id
          WHERE sessions.token_hash = $1 AND sessions.expires_at > now()`,
        [createHash("sha256").update(token).digest("hex")],
      )
    : undefined;
  if (!found?.rows[0]) {
    res.redirect(303, settings.SIGN_IN_URL);
    return;
  }
  res.locals.berthId = found.rows[0].berth_id;
  res.set("Cache-Control", "private, no-store");
  next();
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.get("/berth", holderOnly, async (_req, res) => {
  const [berths, papers] = await Promise.all([
    pool.query<{ code: string; boat: string; phone: string }>(
      "SELECT code, boat, phone FROM berths WHERE id = $1",
      [res.locals.berthId],
    ),
    pool.query<{ id: string; label: string }>(
      "SELECT id, label FROM papers WHERE berth_id = $1 ORDER BY added_at DESC LIMIT 50",
      [res.locals.berthId],
    ),
  ]);
  const berth = berths.rows[0]!;
  sendPage(
    res,
    `Berth ${berth.code}`,
    html`<p>${berth.boat}</p>
      <form method="post" action="/berth/phone">
        <label>Phone on board <input name="phone" value="${berth.phone}" required /></label>
        <button>Save</button>
      </form>
      <ul>${papers.rows.map((p) => html`<li><a href="/papers/${p.id}">${p.label}</a></li>`)}</ul>
      <form method="post" action="/papers" enctype="multipart/form-data">
        <label>Name <input name="label" maxlength="80" required /></label>
        <input type="file" name="paper" accept="application/pdf,image/jpeg,image/png" required />
        <button>Add a paper</button>
      </form>
      <p><a href="/berth/contract">Your contract</a></p>`,
  );
});

const phoneForm = z.object({ phone: z.string().trim().regex(/^\+?[\d ]{6,20}$/) });

app.post("/berth/phone", holderOnly, async (req, res) => {
  const { phone } = phoneForm.parse(req.body);
  await pool.query("UPDATE berths SET phone = $2 WHERE id = $1", [res.locals.berthId, phone]);
  res.redirect(303, "/berth");
});

/** The signed contract, scanned at the office. The link to the storage service holds for a minute. */
app.get("/berth/contract", holderOnly, async (_req, res) => {
  const found = await pool.query<{ contract_key: string | null }>(
    "SELECT contract_key FROM berths WHERE id = $1",
    [res.locals.berthId],
  );
  const key = found.rows[0]?.contract_key;
  if (!key) {
    sendPage(res, "No contract yet", html`<p>The office has not added it.</p>`, 404);
    return;
  }
  const scan = new GetObjectCommand({ Bucket: settings.FILES_BUCKET, Key: key });
  res.redirect(303, await getSignedUrl(storage, scan, { expiresIn: 60 }));
});

/** The type of a paper by its first bytes, whatever the browser says about it. */
function paperType(file: Buffer): string | undefined {
  const starts = (bytes: string) => file.subarray(0, bytes.length / 2).equals(Buffer.from(bytes, "hex"));
  if (starts("255044462d")) return "application/pdf";
  if (starts("ffd8ff")) return "image/jpeg";
  return starts("89504e470d0a1a0a") ? "image/png" : undefined;
}

const paperForm = z.object({ label: z.string().trim().min(1).max(80) });
const upload = multer({ storage: multer.memoryStorage(), limits: { fileSize: 8 << 20, files: 1 } });

app.post("/papers", holderOnly, upload.single("paper"), async (req, res) => {
  const { label } = paperForm.parse(req.body);
  const type = req.file && paperType(req.file.buffer);
  if (!req.file || !type) {
    sendPage(res, "Not added", html`<p>Please choose a PDF, a JPEG or a PNG.</p>`, 400);
    return;
  }
  const id = randomUUID();
  const key = `papers/${id}`;
  await storage.send(
    new PutObjectCommand({
      Bucket: settings.FILES_BUCKET,
      Key: key,
      Body: req.file.buffer,
      ContentType: type,
    }),
  );
  await pool.query(
    "INSERT INTO papers (id, berth_id, label, media_type, storage_key) VALUES ($1, $2, $3, $4, $5)",
    [id, res.locals.berthId, label, type, key],
  );
  res.redirect(303, "/berth");
});

app.get("/papers/:id", holderOnly, async (req, res) => {
  const found = await pool.query<{ media_type: string; storage_key: string }>(
    "SELECT media_type, storage_key FROM papers WHERE id = $1 AND berth_id = $2",
    [z.uuid().parse(req.params.id), res.locals.berthId],
  );
  const paper = found.rows[0];
  if (!paper) {
    sendPage(res, "Not found", html`<p>There is no such paper.</p>`, 404);
    return;
  }
  const wanted = new GetObjectCommand({ Bucket: settings.FILES_BUCKET, Key: paper.storage_key });
  const file = await storage.send(wanted);
  res.type(paper.media_type);
  await pipeline(file.Body as Readable, res);
});

app.use((_req, res) => {
  sendPage(res, "Not found", html`<p>There is no page at this address.</p>`, 404);
});

app.use((error: unknown, req: Request, res: Response, next: NextFunction) => {
  if (res.headersSent) {
    next(error);
    return;
  }
  if (error instanceof z.ZodError || error instanceof multer.MulterError) {
    sendPage(res, "Please check the form", html`<p>Something in it is missing or too long.</p>`, 400);
    return;
  }
  console.error(req.method, req.path, error);
  sendPage(res, "Sorry", html`<p>That did not work. Please try again in a moment.</p>`, 500);
});

const server = app.listen(settings.PORT);
process.once("SIGTERM", () => {
  server.close(() => void pool.end());
});
