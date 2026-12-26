import { Hono } from "hono";
import { Resend } from "resend";
import Stripe from "stripe";
import { z } from "zod";

import { guestOf, pool } from "./store.js";

const settings = z
  .object({
    RESEND_API_KEY: z.string().min(1),
    STRIPE_SECRET_KEY: z.string().min(1),
  })
  .parse(process.env);

const resend = new Resend(settings.RESEND_API_KEY);

const stripe = new Stripe(settings.STRIPE_SECRET_KEY, {
  maxNetworkRetries: 0,
  timeout: 45_000,
});

type Cancelled = { id: string; payment_intent: string | null; title: string };

export const cancellations = new Hono();

/** Guests may cancel until two days before the class and get the whole price back. */
cancellations.post("/bookings/:id/cancel", async (c) => {
  const guest = await guestOf(c);
  const id = z.uuid().safeParse(c.req.param("id"));
  if (!id.success) {
    return c.json({ problem: "no-such-booking" }, 404);
  }

  // A booking whose refund did not go through stays in `cancelling`, and the guest can ask again.
  const { rows } = await pool.query<Cancelled>(
    `UPDATE bookings b
        SET status = 'cancelling'
       FROM classes k
      WHERE b.id = $1 AND b.guest_id = $2 AND k.id = b.class_id
        AND b.status IN ('paid', 'cancelling')
        AND (b.status = 'cancelling' OR k.starts_at > now() + interval '2 days')
      RETURNING b.id, b.payment_intent, k.title`,
    [id.data, guest.id],
  );
  const booking = rows[0];
  if (!booking) {
    return c.json({ problem: "not-cancellable" }, 409);
  }

  if (booking.payment_intent) {
    try {
      await stripe.refunds.create(
        { payment_intent: booking.payment_intent },
        { idempotencyKey: `refund-${booking.id}` },
      );
    } catch (error) {
      console.error("refund failed", { booking: booking.id, error });
      return c.json({ problem: "refund-delayed" }, 502);
    }
  }
  await pool.query("UPDATE bookings SET status = 'cancelled' WHERE id = $1", [booking.id]);

  // The guest sees the answer without waiting for the mail, and a mail that fails is only logged.
  const mail = resend.emails.send({
    from: "Emberlane Pottery <studio@emberlane-pottery.example>",
    to: guest.email,
    subject: `Cancelled: ${booking.title}`,
    text: "Your place is free again. If you paid for it, the money is on its way back to you.",
  });
  void mail.then(({ error }) => {
    if (error) {
      console.error("cancellation mail not sent", { booking: booking.id, reason: error.name });
    }
  });
  return c.json({ status: "cancelled" });
});
