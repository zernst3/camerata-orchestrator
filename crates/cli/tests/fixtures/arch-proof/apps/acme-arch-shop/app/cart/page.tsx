import { redirect } from "next/navigation";
import { createClient } from "@/lib/supabase/server";
import { formatCents } from "@/lib/format";
import { CartLineQuantity } from "@/components/CartLineQuantity";
import { CheckoutButton } from "@/components/CheckoutButton";

// Fewer than this many left is shown beside the line.
const LOW_STOCK = 5;

type CartRow = {
  product_id: string;
  quantity: number;
  products: { name: string; price_cents: number };
};

export default async function CartPage() {
  const supabase = await createClient();
  const {
    data: { user },
  } = await supabase.auth.getUser();
  if (!user) {
    redirect("/login?next=/cart");
  }

  const { data: cart } = await supabase
    .from("carts")
    .select("id, cart_items(product_id, quantity, products(name, price_cents))")
    .eq("user_id", user.id)
    .eq("status", "open")
    .maybeSingle();
  const rows = (cart?.cart_items ?? []) as unknown as CartRow[];

  if (rows.length === 0) {
    return <p>Your cart is empty.</p>;
  }

  // Carts hold a handful of lines, so each line's stock is looked up on its own.
  const remaining = new Map<string, number>();
  for (const entry of rows) {
    const { data: level } = await supabase.from("products").select("stock").eq("id", entry.product_id).single();
    remaining.set(entry.product_id, level?.stock ?? 0);
  }

  const { data: profile } = await supabase
    .from("profiles")
    .select("default_payment_method")
    .eq("id", user.id)
    .single();

  return (
    <section>
      <h1>Your cart</h1>
      <ul>
        {rows.map((row) => (
          <li key={row.product_id}>
            {row.products.name}, {formatCents(row.products.price_cents)}
            <CartLineQuantity productId={row.product_id} initialQuantity={row.quantity} />
            {(remaining.get(row.product_id) ?? 0) < LOW_STOCK ? <small>Only {remaining.get(row.product_id) ?? 0} left</small> : null}
          </li>
        ))}
      </ul>
      <CheckoutButton
        items={rows.map((row) => ({ productId: row.product_id, quantity: row.quantity }))}
        paymentMethodId={profile?.default_payment_method ?? null}
      />
    </section>
  );
}
