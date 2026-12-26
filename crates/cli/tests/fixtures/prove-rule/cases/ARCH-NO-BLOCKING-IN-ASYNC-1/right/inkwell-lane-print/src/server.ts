import { execFile } from "node:child_process";
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { createWriteStream, readFileSync } from "node:fs";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pipeline } from "node:stream/promises";
import { promisify } from "node:util";

import helmet from "@fastify/helmet";
import multipart from "@fastify/multipart";
import rateLimit from "@fastify/rate-limit";
import Fastify from "fastify";
import pg from "pg";
import { z } from "zod";

const run = promisify(execFile);

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const papers = ["80g", "120g", "170g"] as const;
const bindings = ["none", "stapled", "glued"] as const;

/** The price list is a file beside the program. A new one comes with a new release. */
const prices = z
  .object({
    minimumCents: z.number().int().positive(),
    pageCents: z.record(z.enum(papers), z.number().int().positive()),
    colourPageCents: z.number().int().positive(),
    bindingCents: z.record(z.enum(bindings), z.number().int().nonnegative()),
  })
  .parse(JSON.parse(readFileSync(new URL("../config/prices.json", import.meta.url), "utf8")));

const MOST_BYTES = 40 * 1024 * 1024;
const MOST_PAGES = 600;
const QUOTE_DAYS = 14;

const pool = new pg.Pool({
  connectionString: settings.DATABASE_URL,
  max: 10,
  statement_timeout: 5_000,
});

const app = Fastify({
  logger: { redact: ["err.detail", "err.where"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 32 * 1024,
});

pool.on("error", (error) => app.log.error({ err: error }, "database connection lost"));

await app.register(helmet);
await app.register(rateLimit, { max: 60, timeWindow: "1 minute" });
await app.register(multipart, { limits: { files: 1, fileSize: MOST_BYTES, fields: 0 } });

type Pages = { all: number; colour: number };

/**
 * Ghostscript's ink coverage says for each page how much of the four inks it takes: one line with
 * four numbers and "CMYK OK". A page with only black has zeros in the first three.
 */
async function countPages(pdf: string): Promise<Pages> {
  const { stdout } = await run(
    "gs",
    ["-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-sDEVICE=inkcov", "-o", "-", pdf],
    { encoding: "utf8", timeout: 60_000, maxBuffer: 1024 * 1024 },
  );
  const lines = stdout.split("\n").filter((line) => line.includes("CMYK"));
  const inks = lines.map((line) => line.trim().split(/\s+/).slice(0, 3).map(Number));
  return { all: lines.length, colour: inks.filter((three) => three.some((ink) => ink > 0)).length };
}

const choice = z.object({
  paper: z.enum(papers).default("80g"),
  binding: z.enum(bindings).default("none"),
  copies: z.coerce.number().int().min(1).max(500).default(1),
});

function priceOf(pages: Pages, { paper, binding, copies }: z.infer<typeof choice>): number {
  const onePiece =
    pages.all * prices.pageCents[paper] +
    pages.colour * prices.colourPageCents +
    prices.bindingCents[binding];
  return Math.max(onePiece * copies, prices.minimumCents);
}

app.get("/healthz", async () => ({ status: "ok" }));

app.get("/prices", async () => prices);

/** The page shows the price as soon as the file is up, and people order from there. */
app.post(
  "/quotes",
  { config: { rateLimit: { max: 10, timeWindow: "1 minute" } } },
  async (request, reply) => {
    const wanted = choice.parse(request.query);
    const upload = await request.file();
    if (upload?.mimetype !== "application/pdf") {
      upload?.file.resume();
      return reply.code(415).send({ problem: "pdf" });
    }
    const folder = await mkdtemp(join(tmpdir(), "quote-"));
    try {
      const pdf = join(folder, "work.pdf");
      await pipeline(upload.file, createWriteStream(pdf));
      if (upload.file.truncated) {
        return reply.code(413).send({ problem: "size" });
      }
      const pages = await countPages(pdf);
      if (pages.all === 0 || pages.all > MOST_PAGES) {
        return reply.code(422).send({ problem: "pages", most: MOST_PAGES });
      }
      const cents = priceOf(pages, wanted);
      const token = randomBytes(24).toString("base64url");
      const kept = await pool.query<{ id: string }>(
        `INSERT INTO quotes
           (token_hash, pages, colour_pages, paper, binding, copies, cents, valid_until)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now() + make_interval(days => $8)) RETURNING id`,
        [
          createHash("sha256").update(token).digest(),
          pages.all,
          pages.colour,
          wanted.paper,
          wanted.binding,
          wanted.copies,
          cents,
          QUOTE_DAYS,
        ],
      );
      return reply.code(201).send({ id: kept.rows[0]?.id, token, pages, cents });
    } finally {
      await rm(folder, { recursive: true, force: true });
    }
  },
);

const quoteParams = z.object({ id: z.uuid() });
const orderForm = z.object({
  token: z.string().min(32).max(64),
  name: z.string().trim().min(1).max(120),
  email: z.email().max(254),
  pickUpOn: z.iso.date(),
});

app.post("/quotes/:id/order", async (request, reply) => {
  const { id } = quoteParams.parse(request.params);
  const form = orderForm.parse(request.body);
  const found = await pool.query<{ token_hash: Buffer }>(
    "SELECT token_hash FROM quotes WHERE id = $1 AND valid_until > now()",
    [id],
  );
  const quote = found.rows[0];
  const given = createHash("sha256").update(form.token).digest();
  if (!quote || !timingSafeEqual(quote.token_hash, given)) {
    return reply.code(404).send({ problem: "quote" });
  }
  const ordered = await pool.query(
    `INSERT INTO orders (quote_id, name, email, pick_up_on) VALUES ($1, $2, $3, $4)
     ON CONFLICT (quote_id) DO NOTHING`,
    [id, form.name, form.email, form.pickUpOn],
  );
  return reply.code(ordered.rowCount === 1 ? 201 : 409).send();
});

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof z.ZodError) {
    const fields = error.issues.map((issue) => issue.path.join("."));
    return reply.code(400).send({ problem: "form", fields });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ err: error }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, async () => {
    await app.close();
    await pool.end();
  });
}

await app.listen({ host: "0.0.0.0", port: settings.PORT });
