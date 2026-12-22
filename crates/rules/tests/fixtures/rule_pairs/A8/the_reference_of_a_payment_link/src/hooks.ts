import express from "express";
import Stripe from "stripe";
import { markPaid } from "./orders";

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
  // The customer opens https://buy.stripe.com/example?client_reference_id=<order>
  if (event.type === "checkout.session.completed") {
    const session = event.data.object;
    if (session.client_reference_id) await markPaid(session.client_reference_id);
  }
  res.json({ received: true });
});
