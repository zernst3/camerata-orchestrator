// Stripe webhook: marks invoices paid when Stripe says so.
import { createClient } from "npm:@supabase/supabase-js@2";

const supabase = createClient(
  Deno.env.get("SUPABASE_URL")!,
  Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!,
);

Deno.serve(async (req) => {
  const event = await req.json(); // planted: stripe-webhook-trusts-unsigned-body

  if (event.type === "checkout.session.completed") {
    const session = event.data.object;
    await supabase
      .from("invoices")
      .update({ status: "paid" }) // planted: stripe-webhook-applies-every-delivery
      .eq("id", session.metadata.invoice_id);
    await supabase.rpc("grant_credits", {
      p_owner: session.metadata.customer_id,
      p_amount: session.metadata.credits,
    });
  }

  return new Response(JSON.stringify({ received: true }), {
    headers: { "Content-Type": "application/json" },
  });
});
