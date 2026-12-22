import Stripe from "stripe";
import { supabaseAdmin } from "@/lib/supabase-admin";

const stripe = new Stripe(process.env.STRIPE_SECRET_KEY!);

export async function POST(request: Request) {
  const signature = request.headers.get("stripe-signature") ?? "";
  let event: Stripe.Event;
  try {
    event = stripe.webhooks.constructEvent(await request.text(), signature, process.env.STRIPE_WEBHOOK_SECRET!);
  } catch {
    return Response.json({ error: { code: "BAD_SIGNATURE" } }, { status: 400 });
  }
  if (event.type === "invoice.paid") {
    const { error } = await supabaseAdmin.from("invoices").update({ state: "paid" }).eq("stripe_id", event.data.object.id);
    if (error) return Response.json({ error: { code: "INTERNAL" } }, { status: 500 });
  }
  return Response.json({ received: true });
}
