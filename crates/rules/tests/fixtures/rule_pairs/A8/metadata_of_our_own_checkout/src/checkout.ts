import Stripe from "stripe";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

/** The order and its price come from our own table. */
export function payFor(order: { id: string; priceId: string }) {
  return stripe.checkout.sessions.create({
    mode: "payment",
    line_items: [{ price: order.priceId, quantity: 1 }],
    metadata: { orderId: order.id },
    success_url: "https://app.example.com/thanks",
  });
}
