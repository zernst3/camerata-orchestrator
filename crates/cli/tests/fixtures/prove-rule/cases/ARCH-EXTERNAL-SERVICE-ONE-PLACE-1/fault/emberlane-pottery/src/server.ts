import { serve } from "@hono/node-server";
import { Hono } from "hono";
import { bodyLimit } from "hono/body-limit";
import { HTTPException } from "hono/http-exception";
import { secureHeaders } from "hono/secure-headers";
import { Resend } from "resend";
import type Stripe from "stripe";
import { z } from "zod";

import { cancellations } from "./cancellations.js";
import { readEvent, stripe } from "./payments.js";
import { guestOf, pool } from "./store.js";

const settings = z
  .object({
    RESEND_API_KEY: z.string().min(1),
    WEB_ADDRESS: z.url(),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

const resend = new Resend(settings.RESEND_API_KEY);

const app = new Hono();
app.use(secureHeaders());
app.use(bodyLimit({ maxSize: 512 * 1024 }));

app.get("/healthz", (c) => c.json({ status: "ok" }));

app.get("/classes", async (c) => {
  const { rows } = await pool.query(
    `SELECT id, title, starts_at, seats, price_cents
       FROM classes WHERE starts_at > now() ORDER BY starts_at LIMIT 60`,
  );
  return c.json({ classes: rows });
});

type Held = { booking: string; title: string; priceCents: number };

/** Keeps one place for forty minutes, or answers null when the class is full or over. */
async function holdPlace(classId: string, guestId: string): Promise<Held | null> {
  const client = await pool.connect();
  try {
    await client.query("BEGIN");
    const { rows: classes } = await client.query<{ title: string; seats: number; price: number }>(
      `SELECT title, seats, price_cents AS price
         FROM classes WHERE id = $1 AND starts_at > now() FOR UPDATE`,
      [classId],
    );
    const { rows: taken } = await client.query<{ places: number }>(
      `SELECT count(*)::int AS places FROM bookings
        WHERE class_id = $1
          AND (status IN ('paid', 'cancelling') OR (status = 'held' AND held_until > now()))`,
      [classId],
    );
    const chosen = classes[0];
    if (!chosen || (taken[0]?.places ?? 0) >= chosen.seats) {
      await client.query("ROLLBACK");
      return null;
    }
    const { rows } = await client.query<{ id: string }>(
      `INSERT INTO bookings (class_id, guest_id, status, held_until)
       VALUES ($1, $2, $3, now() + interval '40 minutes') RETURNING id`,
      [classId, guestId, chosen.price === 0 ? "paid" : "held"],
    );
    await client.query("COMMIT");
    return { booking: rows[0]!.id, title: chosen.title, priceCents: chosen.price };
  } catch (error) {
    await client.query("ROLLBACK").catch(() => undefined);
    throw error;
  } finally {
    client.release();
  }
}

app.post("/classes/:id/bookings", async (c) => {
  const guest = await guestOf(c);
  const id = z.uuid().safeParse(c.req.param("id"));
  const held = id.success ? await holdPlace(id.data, guest.id) : null;
  if (!held) {
    return c.json({ problem: "no-place-left" }, 409);
  }

  if (held.priceCents === 0) {
    // The guest sees the answer without waiting for the mail, and a mail that fails is only logged.
    const mail = resend.emails.send({
      from: "Emberlane Pottery <studio@emberlane-pottery.example>",
      to: guest.email,
      subject: `See you at ${held.title}`,
      text: "Your place is booked. This class is free, so there is nothing to pay.",
    });
    void mail.then(({ error }) => {
      if (error) {
        console.error("booking mail not sent", { booking: held.booking, reason: error.name });
      }
    });
    return c.json({ booking: held.booking, status: "paid" }, 201);
  }

  try {
    const session = await stripe.checkout.sessions.create(
      {
        mode: "payment",
        payment_method_types: ["card"],
        customer_email: guest.email,
        client_reference_id: held.booking,
        expires_at: Math.floor(Date.now() / 1000) + 31 * 60,
        line_items: [
          {
            quantity: 1,
            price_data: {
              currency: "eur",
              unit_amount: held.priceCents,
              product_data: { name: held.title },
            },
          },
        ],
        success_url: `${settings.WEB_ADDRESS}/bookings/${held.booking}`,
        cancel_url: `${settings.WEB_ADDRESS}/classes`,
      },
      { idempotencyKey: `checkout-${held.booking}` },
    );
    return c.json({ booking: held.booking, status: "held", payAt: session.url }, 201);
  } catch (error) {
    console.error("checkout not opened", { booking: held.booking, error });
    await pool.query("UPDATE bookings SET status = 'dropped' WHERE id = $1", [held.booking]);
    return c.json({ problem: "payment-not-available" }, 502);
  }
});

app.post("/webhooks/stripe", async (c) => {
  const body = await c.req.text();
  let event: Stripe.Event;
  try {
    event = readEvent(body, c.req.header("stripe-signature") ?? "");
  } catch {
    return c.json({ problem: "signature" }, 400);
  }
  if (event.type === "checkout.session.completed") {
    const session = event.data.object;
    if (session.payment_status === "paid" && session.client_reference_id) {
      await pool.query(
        `UPDATE bookings SET status = 'paid', payment_intent = $2
          WHERE id = $1 AND status = 'held'`,
        [session.client_reference_id, session.payment_intent],
      );
    }
  }
  return c.json({ received: true });
});

app.route("/", cancellations);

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
