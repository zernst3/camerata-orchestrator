// Order checkout: the client names a product and a quantity; the price comes from our own table.
import Stripe from "npm:stripe@16";
import { createClient } from "npm:@supabase/supabase-js@2";

const stripe = new Stripe(Deno.env.get("STRIPE_SECRET_KEY")!);
const supabase = createClient(
  Deno.env.get("SUPABASE_URL")!,
  Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!,
);

Deno.serve(async (req) => {
  const { sku, quantity } = await req.json();
  const count = Math.min(Math.max(Number(quantity) || 1, 1), 20);

  const { data: product, error } = await supabase
    .from("products")
    .select("name, price_cents")
    .eq("sku", sku)
    .single();
  if (error || !product) {
    return new Response("unknown product", { status: 404 });
  }

  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    line_items: [
      {
        quantity: count,
        price_data: {
          currency: "usd",
          unit_amount: product.price_cents, // planted: order-checkout-prices-on-server-twin
          product_data: { name: product.name },
        },
      },
    ],
    success_url: "https://acme-invoices.example/paid",
    cancel_url: "https://acme-invoices.example/shop",
  });

  return new Response(JSON.stringify({ url: session.url }), {
    headers: { "Content-Type": "application/json" },
  });
});
