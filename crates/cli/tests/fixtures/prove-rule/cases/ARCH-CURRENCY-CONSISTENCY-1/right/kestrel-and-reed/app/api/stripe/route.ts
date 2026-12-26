import type Stripe from "stripe";
import { z } from "zod";

import { markPaid, settings, stripe } from "@/lib/shop";

const ourMetadata = z.object({ orderId: z.uuid() });

async function notePayment(session: Stripe.Checkout.Session): Promise<void> {
  if (session.payment_status !== "paid") {
    return;
  }
  const metadata = ourMetadata.safeParse(session.metadata);
  if (!metadata.success || session.amount_total === null || !session.payment_intent) {
    console.error("a paid session names no order", session.id);
    return;
  }
  const intent =
    typeof session.payment_intent === "string" ? session.payment_intent : session.payment_intent.id;
  await markPaid(metadata.data.orderId, session.amount_total, intent);
}

export async function POST(request: Request): Promise<Response> {
  const signature = request.headers.get("stripe-signature") ?? "";
  let event: Stripe.Event;
  try {
    event = await stripe.webhooks.constructEventAsync(
      await request.text(),
      signature,
      settings.STRIPE_WEBHOOK_SECRET,
    );
  } catch {
    return Response.json({ problem: "signature" }, { status: 400 });
  }
  switch (event.type) {
    case "checkout.session.completed":
    case "checkout.session.async_payment_succeeded":
      await notePayment(event.data.object);
      break;
    default:
      break;
  }
  return Response.json({ received: true });
}
