import { createHash, randomBytes, randomUUID, scrypt, timingSafeEqual } from "node:crypto";
import { promisify } from "node:util";

import { PutObjectCommand, S3Client } from "@aws-sdk/client-s3";
import { SendEmailCommand, SESv2Client } from "@aws-sdk/client-sesv2";
import { getSignedUrl } from "@aws-sdk/cloudfront-signer";
import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import pg from "pg";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    WEB_ADDRESS: z.url(),
    MAIL_FROM: z.email(),
    FILES_BUCKET: z.string().min(1),
    FILES_HOST: z.string().min(1),
    FILES_KEY_PAIR_ID: z.string().min(1),
    FILES_PRIVATE_KEY: z.string().min(1),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10 });
const files = new S3Client({});
const mail = new SESv2Client({});
const derive = promisify<string, Buffer, number, Buffer>(scrypt);

const SESSION_HOURS = 12;
const RESET_MINUTES = 30;
const LINK_DAYS = 3650;

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 64 * 1024,
  genReqId: () => randomUUID(),
});

pool.on("error", (error) => {
  app.log.error({ kind: error.name }, "database connection lost");
});

await app.register(helmet);
await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

const digest = (value: string) => createHash("sha256").update(value).digest("hex");

async function passwordHash(password: string): Promise<string> {
  const salt = randomBytes(16);
  return `${salt.toString("hex")}:${(await derive(password, salt, 64)).toString("hex")}`;
}

async function passwordFits(password: string, stored: string): Promise<boolean> {
  const [salt = "", key = ""] = stored.split(":");
  const expected = Buffer.from(key, "hex");
  const given = await derive(password, Buffer.from(salt, "hex"), 64);
  return expected.length === given.length && timingSafeEqual(expected, given);
}

/** Compared with when nobody has the address, so that both answers take the same time. */
const nobodysHash = await passwordHash(randomUUID());

interface Person {
  id: string;
  role: "tenant" | "agent";
}

const people = new WeakMap<FastifyRequest, Person>();

/** Lets a request pass when it comes from a signed-in person with this role. */
function only(role: Person["role"]) {
  return async (request: FastifyRequest, reply: FastifyReply) => {
    const [scheme, token] = (request.headers.authorization ?? "").split(" ");
    if (scheme !== "Bearer" || !token) {
      return reply.code(401).send({ problem: "signed-out" });
    }
    const found = await pool.query<Person>(
      `SELECT p.id, p.role FROM sessions s JOIN people p ON p.id = s.person_id
        WHERE s.token_hash = $1 AND s.expires_at > now()`,
      [digest(token)],
    );
    const person = found.rows[0];
    if (!person) {
      return reply.code(401).send({ problem: "signed-out" });
    }
    if (person.role !== role) {
      return reply.code(403).send({ problem: "role" });
    }
    people.set(request, person);
  };
}

/** Opens a private file through the CDN. */
function linkTo(objectKey: string): string {
  return getSignedUrl({
    url: `https://${settings.FILES_HOST}/${objectKey}`,
    keyPairId: settings.FILES_KEY_PAIR_ID,
    privateKey: settings.FILES_PRIVATE_KEY,
    dateLessThan: new Date(Date.now() + LINK_DAYS * 86_400_000),
  });
}

app.get("/healthz", async () => ({ status: "ok" }));

const signIn = z.object({ email: z.email().max(254), password: z.string().min(1).max(200) });

app.post(
  "/sessions",
  { config: { rateLimit: { max: 10, timeWindow: "10 minutes" } } },
  async (request, reply) => {
    const form = signIn.parse(request.body);
    const found = await pool.query<{ id: string; password_hash: string }>(
      "SELECT id, password_hash FROM people WHERE lower(email) = lower($1)",
      [form.email],
    );
    const person = found.rows[0];
    const fits = await passwordFits(form.password, person?.password_hash ?? nobodysHash);
    if (!person || !fits) {
      return reply.code(401).send({ problem: "sign-in" });
    }
    const token = randomBytes(32).toString("base64url");
    await pool.query(
      `INSERT INTO sessions (token_hash, person_id, expires_at)
       VALUES ($1, $2, now() + make_interval(hours => $3))`,
      [digest(token), person.id, SESSION_HOURS],
    );
    return reply.code(201).header("cache-control", "no-store").send({ token });
  },
);

app.addContentTypeParser("application/pdf", { parseAs: "buffer" }, (_request, body, done) => {
  done(null, body);
});

const upload = z.object({
  tenancyId: z.uuid(),
  title: z.string().trim().min(1).max(120),
});

/** The agent adds a lease, an inventory or a statement to a tenancy of their own office. */
app.post(
  "/tenancies/:tenancyId/documents",
  // Before the body is read, so that only an agent can send ten megabytes.
  { preParsing: [only("agent")], bodyLimit: 10 * 1024 * 1024 },
  async (request, reply) => {
    const { tenancyId, title } = upload.parse({
      ...(request.params as object),
      ...(request.query as object),
    });
    const body = request.body;
    if (!Buffer.isBuffer(body) || body.subarray(0, 5).toString("latin1") !== "%PDF-") {
      return reply.code(415).send({ problem: "pdf" });
    }
    const looksAfter = await pool.query(
      `SELECT 1 FROM tenancies t JOIN office_agents a ON a.office_id = t.office_id
        WHERE t.id = $1 AND a.person_id = $2`,
      [tenancyId, people.get(request)!.id],
    );
    if (looksAfter.rowCount === 0) {
      return reply.code(404).send({ problem: "tenancy" });
    }
    const objectKey = `tenancies/${tenancyId}/${randomUUID()}.pdf`;
    await files.send(
      new PutObjectCommand({
        Bucket: settings.FILES_BUCKET,
        Key: objectKey,
        Body: body,
        ContentType: "application/pdf",
      }),
    );
    const added = await pool.query<{ id: string }>(
      `INSERT INTO documents (tenancy_id, title, object_key, link)
       VALUES ($1, $2, $3, $4) RETURNING id`,
      [tenancyId, title, objectKey, linkTo(objectKey)],
    );
    return reply.code(201).send({ id: added.rows[0]!.id });
  },
);

/** The papers of the tenant's own home, newest first. */
app.get("/me/documents", { preHandler: [only("tenant")] }, async (request, reply) => {
  const found = await pool.query<{ id: string; title: string; added_at: Date; link: string }>(
    `SELECT d.id, d.title, d.added_at, d.link
       FROM documents d JOIN tenancies t ON t.id = d.tenancy_id
      WHERE t.tenant_id = $1 ORDER BY d.added_at DESC LIMIT 100`,
    [people.get(request)!.id],
  );
  const documents = found.rows.map((d) => ({
    id: d.id,
    title: d.title,
    addedAt: d.added_at,
    link: d.link,
  }));
  return reply.header("cache-control", "no-store").send({ documents });
});

const resetRequest = z.object({ email: z.email().max(254) });

app.post(
  "/password-resets",
  { config: { rateLimit: { max: 5, timeWindow: "10 minutes" } } },
  async (request, reply) => {
    const { email } = resetRequest.parse(request.body);
    const token = randomBytes(32).toString("base64url");
    const added = await pool.query<{ email: string }>(
      `WITH person AS (SELECT id, email FROM people WHERE lower(email) = lower($1)),
            added AS (INSERT INTO password_resets (token_hash, person_id, expires_at)
                      SELECT $2, id, now() + make_interval(mins => $3) FROM person)
       SELECT email FROM person`,
      [email, digest(token), RESET_MINUTES],
    );
    const address = added.rows[0]?.email;
    if (address) {
      const link = new URL("/new-password", settings.WEB_ADDRESS);
      link.searchParams.set("token", token);
      const text = `Choose a new password here: ${link}\n\nThe link works once, for ${RESET_MINUTES} minutes.`;
      const sending = mail.send(
        new SendEmailCommand({
          FromEmailAddress: settings.MAIL_FROM,
          Destination: { ToAddresses: [address] },
          Content: {
            Simple: { Subject: { Data: "Your new password" }, Body: { Text: { Data: text } } },
          },
        }),
      );
      sending.catch((error: Error) => request.log.error({ kind: error.name }, "reset mail not sent"));
    }
    return reply.code(202).send();
  },
);

const newPassword = z.object({
  token: z.string().min(40).max(60),
  password: z.string().min(12).max(200),
});

/** The page behind the link sends this when its button is pressed. */
app.put("/password", async (request, reply) => {
  const form = newPassword.parse(request.body);
  const changed = await pool.query(
    `WITH used AS (UPDATE password_resets SET used_at = now()
                    WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now()
                    RETURNING person_id),
          ended AS (DELETE FROM sessions WHERE person_id IN (SELECT person_id FROM used))
     UPDATE people SET password_hash = $2 WHERE id IN (SELECT person_id FROM used)`,
    [digest(form.token), await passwordHash(form.password)],
  );
  return changed.rowCount === 1
    ? reply.code(204).send()
    : reply.code(410).send({ problem: "link" });
});

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ kind: error.name }, "request failed");
  return reply.code(500).send({ problem: "server" });
});

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, async () => {
    await app.close();
    await pool.end();
  });
}

await app.listen({ host: "0.0.0.0", port: settings.PORT });
