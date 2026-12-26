import type Stripe from "stripe";
import { z } from "zod";

import { currencies, type Currency, openOrder, priceOf, settings, stripe } from "@/lib/shop";

const checkoutForm = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("print"),
    slug: z.string().regex(/^[a-z0-9-]{1,80}$/),
    currency: z.enum(currencies),
  }),
  z.object({
    kind: z.literal("gift-card"),
    euros: z.number().int().min(10).max(500),
  }),
]);

/** Gift cards are sold by the studio in Ghent, and only in euros. */
function giftCardLine(euros: number): Stripe.Checkout.SessionCreateParams.LineItem {
  return {
    quantity: 1,
    price_data: {
      currency: "eur",
      unit_amount: euros * 100,
      product_data: { name: `Gift card for ${euros} euros` },
    },
  };
}

function problem(status: number, name: string): Response {
  return Response.json({ problem: name }, { status });
}

/** The pages come back here, so the addresses don't depend on what the browser sends. */
function backTo(path: string): string {
  return new URL(path, settings.SHOP_ORIGIN).toString();
}

/** Stripe's decimals: a euro has cents, a yen has nothing smaller. */
const DECIMALS: Record<Currency, number> = { eur: 2, jpy: 0 };

function forStripe(amount: string, currency: Currency): number {
  return Math.round(Number(amount) * 10 ** DECIMALS[currency]);
}

async function payForPrint(slug: string, currency: Currency): Promise<Response> {
  const print = await priceOf(slug, currency);
  if (!print) {
    return problem(404, "no-such-print");
  }
  const orderId = await openOrder({ printSlug: slug }, currency);
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    metadata: { orderId },
    line_items: [
      {
        quantity: 1,
        price_data: {
          currency,
          unit_amount: forStripe(print.price, currency),
          product_data: { name: print.title },
        },
      },
    ],
    shipping_address_collection: { allowed_countries: ["BE", "DE", "FR", "JP", "NL"] },
    shipping_options: [
      {
        shipping_rate_data: {
          type: "fixed_amount",
          display_name: "In a tube, by post",
          fixed_amount: { amount: forStripe(print.shipping, currency), currency },
        },
      },
    ],
    success_url: backTo("/thank-you"),
    cancel_url: backTo(`/prints/${slug}`),
  });
  return Response.json({ url: session.url }, { status: 201 });
}

async function payForGiftCard(euros: number): Promise<Response> {
  const orderId = await openOrder({ giftCardEuros: euros }, "eur");
  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    metadata: { orderId },
    line_items: [giftCardLine(euros)],
    success_url: backTo("/thank-you"),
    cancel_url: backTo("/gift-cards"),
  });
  return Response.json({ url: session.url }, { status: 201 });
}

export async function POST(request: Request): Promise<Response> {
  const form = checkoutForm.safeParse(await request.json().catch(() => null));
  if (!form.success) {
    return problem(400, "form");
  }
  return form.data.kind === "print"
    ? payForPrint(form.data.slug, form.data.currency)
    : payForGiftCard(form.data.euros);
}
