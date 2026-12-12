// Billing webhook: handles Stripe invoice events.
import Stripe from "npm:stripe@16";
import { createClient } from "npm:@supabase/supabase-js@2";

const stripe = new Stripe(Deno.env.get("STRIPE_SECRET_KEY")!);
const signingSecret = Deno.env.get("STRIPE_WEBHOOK_SIGNING_SECRET")!;
const supabase = createClient(
  Deno.env.get("SUPABASE_URL")!,
  Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!,
);

Deno.serve(async (req) => {
  const signature = req.headers.get("Stripe-Signature");
  const rawBody = await req.text();
  let event: Stripe.Event;
  try {
    event = await stripe.webhooks.constructEventAsync(rawBody, signature!, signingSecret); // planted: billing-webhook-verifies-signature-twin
  } catch {
    return new Response("invalid signature", { status: 400 });
  }

  const { error: seen } = await supabase
    .from("processed_stripe_events")
    .insert({ event_id: event.id }); // planted: billing-webhook-records-event-id-twin
  if (seen) {
    return new Response(JSON.stringify({ received: true, duplicate: true }), { status: 200 });
  }

  if (event.type === "invoice.paid") {
    const invoice = event.data.object as Stripe.Invoice;
    await supabase
      .from("invoices")
      .update({ status: "paid" })
      .eq("id", invoice.metadata?.invoice_id);
  }

  return new Response(JSON.stringify({ received: true }), { status: 200 });
});
