import { createHash } from "node:crypto";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import pg from "pg";
import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    SITE_ORIGIN: z.url(),
    DATABASE_URL: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
    PATRON_PRICE: z.string().startsWith("price_"),
    MUG_PRICE: z.string().startsWith("price_"),
    PROXY_ADDRESS: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const pool = new pg.Pool({ connectionString: settings.DATABASE_URL, max: 10, statement_timeout: 10_000 });
const stripe = new Stripe(settings.STRIPE_SECRET_KEY, { timeout: 15_000, maxNetworkRetries: 2 });

interface Listener {
  id: string;
  email: string;
  patron: boolean;
}

declare module "fastify" {
  interface FastifyRequest {
    listener?: Listener;
  }
}

const app = Fastify({
  logger: { redact: ["req.headers.authorization"] },
  trustProxy: settings.PROXY_ADDRESS,
  bodyLimit: 32 * 1024,
});

pool.on("error", (error) => app.log.error({ kind: error.name }, "database connection lost"));

await app.register(helmet);
await app.register(rateLimit, { max: 150, timeWindow: "1 minute" });

async function signedIn(request: FastifyRequest, reply: FastifyReply) {
  const [scheme, token] = (request.headers.authorization ?? "").split(" ");
  if (scheme === "Bearer" && token) {
    const found = await pool.query<Listener>(
      `SELECT l.id, l.email, l.patron FROM logins n JOIN listeners l ON l.id = n.listener_id
        WHERE n.token_hash = $1 AND n.expires_at > now()`,
      [createHash("sha256").update(token).digest("hex")],
    );
    request.listener = found.rows[0];
  }
  if (!request.listener) {
    return reply.code(401).send({ problem: "signed-out" });
  }
}

app.get("/healthz", async () => ({ status: "ok" }));

/** What is on air this week. */
app.get("/schedule", async () => {
  const shows = await pool.query<{ title: string; host: string; starts_at: Date }>(
    `SELECT s.title, s.host, a.starts_at FROM airings a JOIN shows s ON s.id = a.show_id
      WHERE a.starts_at BETWEEN now() AND now() + interval '7 days'
      ORDER BY a.starts_at LIMIT 300`,
  );
  return { shows: shows.rows };
});

const mugForm = z.object({ pieces: z.number().int().min(1).max(12) });

/** The station's mug. Orders are packed once they are paid. */
app.post("/mugs/checkout", { preHandler: [signedIn] }, async (request) => {
  const { pieces } = mugForm.parse(request.body);
  const added = await pool.query<{ id: string }>(
    "INSERT INTO mug_orders (listener_id, pieces, state) VALUES ($1, $2, 'open') RETURNING id",
    [request.listener!.id, pieces],
  );
  const order = added.rows[0]!.id;
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    customer_email: request.listener!.email,
    line_items: [{ price: settings.MUG_PRICE, quantity: pieces }],
    shipping_address_collection: { allowed_countries: ["IE", "GB"] },
    metadata: { mug_order: order },
    success_url: `${settings.SITE_ORIGIN}/mugs/thanks`,
    cancel_url: `${settings.SITE_ORIGIN}/mugs`,
  });
  await pool.query("UPDATE mug_orders SET checkout_session = $2 WHERE id = $1", [order, session.id]);
  return { url: session.url };
});

/** Patrons give a fixed sum every month and can listen to the whole archive for it. */
app.post("/patrons/checkout", { preHandler: [signedIn] }, async (request, reply) => {
  const listener = request.listener!;
  if (listener.patron) {
    return reply.code(409).send({ problem: "already-patron" });
  }
  const session = await stripe.checkout.sessions.create({
    mode: "subscription",
    customer_email: listener.email,
    line_items: [{ price: settings.PATRON_PRICE, quantity: 1 }],
    subscription_data: { metadata: { listener: listener.id } },
    success_url: `${settings.SITE_ORIGIN}/patrons/welcome`,
    cancel_url: `${settings.SITE_ORIGIN}/patrons`,
  });
  return { url: session.url };
});

/** Reads a subscription from Stripe and keeps on the listener whether it is running. */
async function savePatron(subscriptionId: string) {
  const subscription = await stripe.subscriptions.retrieve(subscriptionId);
  const running = subscription.status === "active" || subscription.status === "past_due";
  await pool.query(
    `UPDATE listeners SET subscription = $2, patron = $3
      WHERE id = $1 AND (subscription = $2 OR NOT patron)`,
    [subscription.metadata["listener"], subscription.id, running],
  );
}

await app.register(async (hooks) => {
  hooks.removeContentTypeParser("application/json");
  hooks.addContentTypeParser("application/json", { parseAs: "buffer" }, (_request, body, done) => {
    done(null, body);
  });

  hooks.post("/hooks/stripe", { bodyLimit: 1024 * 1024 }, async (request, reply) => {
    const signature = z.string().catch("").parse(request.headers["stripe-signature"]);
    let event: Stripe.Event;
    try {
      const body = request.body as Buffer;
      event = stripe.webhooks.constructEvent(body, signature, settings.STRIPE_WEBHOOK_SECRET);
    } catch {
      return reply.code(400).send({ problem: "signature" });
    }
    switch (event.type) {
      case "checkout.session.completed": {
        const { subscription } = event.data.object;
        if (subscription) {
          await savePatron(typeof subscription === "string" ? subscription : subscription.id);
        }
        break;
      }
      case "customer.subscription.updated":
      case "customer.subscription.deleted":
        await savePatron(event.data.object.id);
        break;
    }
    return { received: true };
  });
});

const episodeParams = z.object({ id: z.uuid() });

/** An episode of the archive. The web server in front sends the audio file itself. */
app.get("/archive/:id/audio", { preHandler: [signedIn] }, async (request, reply) => {
  const { id } = episodeParams.parse(request.params);
  if (!request.listener!.patron) {
    return reply.code(402).send({ problem: "patrons-only" });
  }
  const found = await pool.query<{ audio_key: string }>(
    "SELECT audio_key FROM episodes WHERE id = $1 AND published_at <= now()",
    [id],
  );
  const episode = found.rows[0];
  if (!episode) {
    return reply.code(404).send({ problem: "episode" });
  }
  return reply
    .header("content-type", "audio/mpeg")
    .header("cache-control", "private, no-store")
    .header("x-accel-redirect", `/archive-files/${episode.audio_key}`)
    .send();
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
