// Checkout: starts a Stripe Checkout session for an invoice.
import Stripe from "npm:stripe@16";

const stripe = new Stripe(Deno.env.get("STRIPE_SECRET_KEY")!);

Deno.serve(async (req) => {
  const { invoiceId, amountCents, description } = await req.json();

  const session = await stripe.checkout.sessions.create({
    mode: "payment",
    line_items: [
      {
        quantity: 1,
        price_data: {
          currency: "usd",
          unit_amount: amountCents, // planted: checkout-charges-client-amount
          product_data: { name: description },
        },
      },
    ],
    metadata: { invoice_id: invoiceId },
    success_url: "https://acme-invoices.example/paid",
    cancel_url: "https://acme-invoices.example/invoices",
  });

  return new Response(JSON.stringify({ url: session.url }), {
    headers: { "Content-Type": "application/json" },
  });
});
