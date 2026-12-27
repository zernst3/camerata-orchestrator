import { loadStripe } from "@stripe/stripe-js";
import { z } from "zod";

/** The card form of the ticket page. */
export function cardForm() {
  return loadStripe(import.meta.env.VITE_STRIPE_PUBLISHABLE_KEY);
}

const payouts = z.object({
  has_more: z.boolean(),
  data: z.array(
    z.object({
      id: z.string(),
      amount: z.number(),
      currency: z.string(),
      arrival_date: z.number(),
      status: z.string(),
    }),
  ),
});
export type Payouts = z.infer<typeof payouts>;

/** Twenty payouts to the ferry company's bank account, from the one after `after` on. */
export async function readPayouts(key: string, after?: string): Promise<Payouts> {
  const address = new URL("https://api.stripe.com/v1/payouts");
  address.searchParams.set("limit", "20");
  if (after) address.searchParams.set("starting_after", after);
  const answer = await fetch(address, {
    headers: { authorization: `Bearer ${key}` },
    signal: AbortSignal.timeout(10_000),
  }).catch(() => null);
  const read = payouts.safeParse(await answer?.json().catch(() => null));
  if (!answer?.ok || !read.success) {
    console.error("payouts not read", answer?.status ?? "no answer");
    throw new Error("The payouts could not be loaded. Please try again.");
  }
  return read.data;
}
