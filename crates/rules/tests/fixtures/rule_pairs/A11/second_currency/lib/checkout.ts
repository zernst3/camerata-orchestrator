import Stripe from "stripe";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

export function startPayment(orderId: string, totalCents: number, country: string) {
  const currency = country === "CH" ? "chf" : "eur";
  return stripe.paymentIntents.create(
    { amount: totalCents, currency, metadata: { orderId } },
    { idempotencyKey: `order-${orderId}` },
  );
}
