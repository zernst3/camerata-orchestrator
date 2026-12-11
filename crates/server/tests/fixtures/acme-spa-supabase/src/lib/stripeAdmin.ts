// Refunds from the admin screen, signed with the Stripe secret key.
const stripeSecretKey = import.meta.env.VITE_STRIPE_SECRET_KEY; // planted: stripe-secret-behind-vite-prefix

export async function refundPayment(paymentIntentId: string): Promise<void> {
  await fetch("https://api.stripe.com/v1/refunds", {
    method: "POST",
    headers: {
      Authorization: `Bearer ${stripeSecretKey}`,
      "Content-Type": "application/x-www-form-urlencoded",
    },
    body: new URLSearchParams({ payment_intent: paymentIntentId }),
  });
}
