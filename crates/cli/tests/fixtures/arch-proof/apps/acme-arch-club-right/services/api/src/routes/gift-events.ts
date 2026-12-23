import { Router, raw } from "express";
import { z } from "zod";
import { together } from "../db.js";
import { queueMail } from "../lib/mail.js";
import { isSignedByPaylane } from "../lib/paylane.js";
import { Refusal } from "../lib/refusal.js";

const Paid = z.object({
  type: z.literal("session.paid"),
  data: z.object({
    client_reference_id: z.string().uuid().nullish(),
    reference: z.string().uuid().nullish(),
    amount: z.number().int(),
    currency: z.string(),
  }),
});

/** Paylane tells this address about gift cards. It stands in front of the login. */
export const giftEventRoutes = Router();

giftEventRoutes.post("/", raw({ type: "application/json" }), async (req, res) => {
  if (!isSignedByPaylane(req.body, req.get("paylane-signature"))) throw new Refusal(401, "Unknown sender.");
  const parsed = Paid.safeParse(JSON.parse(req.body.toString("utf8")));
  if (!parsed.success) {
    res.status(204).end();
    return;
  }
  const { data } = parsed.data;
  await together(async (tx) => {
    const paid = await tx.query(
      `update gift_cards set paid_at = now()
        where id = $1 and paid_at is null and amount_cents = $2 and currency = $3
        returning code, receiver_email, amount_cents`,
      [data.reference, data.amount, data.currency],
    );
    const card = paid.rows[0];
    if (!card) return;
    await tx.query("insert into vouchers (code, amount_cents) values ($1, $2)", [card.code, card.amount_cents]);
    await queueMail(
      {
        to: card.receiver_email,
        subject: "A gift card from Acme Club",
        body: `Your code is ${card.code}. It is worth ${card.amount_cents / 100} euros.`,
      },
      tx,
    );
  });
  res.status(204).end();
});
