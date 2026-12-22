import express from "express";
import Stripe from "stripe";
import { markInvoicePaid } from "./orders";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);
export const hooks = express.Router();

hooks.post("/stripe", express.raw({ type: "application/json" }), async (req, res) => {
  let event: Stripe.Event;
  try {
    event = stripe.webhooks.constructEvent(req.body, req.get("stripe-signature") ?? "", process.env.STRIPE_WEBHOOK_SECRET!);
  } catch {
    res.status(400).json({ error: { code: "BAD_SIGNATURE" } });
    return;
  }
  if (event.type === "invoice.paid") await markInvoicePaid(event.data.object.id);
  res.json({ received: true });
});
