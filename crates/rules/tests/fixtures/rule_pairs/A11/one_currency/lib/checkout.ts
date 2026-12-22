import Stripe from "stripe";
import { CURRENCY } from "./money";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

export function startPayment(orderId: string, totalCents: number) {
  return stripe.paymentIntents.create(
    { amount: totalCents, currency: CURRENCY, metadata: { orderId } },
    { idempotencyKey: `order-${orderId}` },
  );
}
