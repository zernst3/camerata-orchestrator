import pg from "pg";
import Stripe from "stripe";

let pool: pg.Pool | undefined;
let provider: Stripe | undefined;

export async function query<T extends pg.QueryResultRow>(text: string, values: unknown[] = []) {
  pool ??= new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 10 }).on("error", (error) =>
    console.error("database connection lost", error.name),
  );
  try {
    return (await pool.query<T>(text, values)).rows;
  } catch (error) {
    console.error("query failed", (error as { code?: string }).code ?? "no code");
    throw new Error("The shop is not available right now. Please try again.");
  }
}

type Payment = { items: Stripe.Checkout.SessionCreateParams.LineItem[]; purpose: "order" | "gift" };

/** Opens a payment page at Stripe and gives its address back. */
export async function openPayment({ items, purpose }: Payment) {
  provider ??= new Stripe(process.env.STRIPE_SECRET_KEY ?? "", { timeout: 10_000 });
  const origin = process.env.SHOP_ORIGIN;
  try {
    const session = await provider.checkout.sessions.create({
      mode: "payment",
      line_items: items,
      metadata: { purpose },
      success_url: `${origin}/thanks`,
      cancel_url: `${origin}/basket`,
      ...(purpose === "order" && { shipping_address_collection: { allowed_countries: ["GB", "IE"] } }),
    });
    if (session.url) return { url: session.url };
  } catch (error) {
    console.error("payment page failed", error instanceof Stripe.errors.StripeError ? error.type : "");
  }
  throw new Error("The payment page could not be opened. Please try again.");
}
