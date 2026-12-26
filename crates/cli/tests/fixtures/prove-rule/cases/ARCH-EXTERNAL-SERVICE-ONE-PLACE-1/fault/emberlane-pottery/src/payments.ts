import Stripe from "stripe";
import { z } from "zod";

const settings = z
  .object({
    STRIPE_SECRET_KEY: z.string().min(1),
    STRIPE_WEBHOOK_SECRET: z.string().min(1),
  })
  .parse(process.env);

export const stripe = new Stripe(settings.STRIPE_SECRET_KEY, {
  maxNetworkRetries: 2,
  timeout: 10_000,
});

/** The event that Stripe signed, or an error when the signature does not match. */
export function readEvent(body: string, signature: string): Stripe.Event {
  return stripe.webhooks.constructEvent(body, signature, settings.STRIPE_WEBHOOK_SECRET);
}
