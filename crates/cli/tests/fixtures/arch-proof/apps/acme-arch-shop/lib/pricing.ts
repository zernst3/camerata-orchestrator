import type { SupabaseClient } from "@supabase/supabase-js";
import type { CartItem } from "./cart";
import { discountFor } from "./discounts";

export type PricedLine = {
  productId: string;
  quantity: number;
  unitPriceCents: number;
};

export async function priceLines(
  supabase: SupabaseClient,
  userId: string,
  items: CartItem[],
  products: { id: string; price_cents: number }[]
) {
  const lines: PricedLine[] = items.map((item) => {
    const product = products.find((p) => p.id === item.productId);
    if (!product) {
      throw new Error(`Unknown product ${item.productId}`);
    }
    return {
      productId: item.productId,
      quantity: item.quantity,
      unitPriceCents: product.price_cents,
    };
  });

  const subtotalCents = lines.reduce((sum, line) => sum + line.unitPriceCents * line.quantity, 0);
  const discountCents = await discountFor(supabase, userId, subtotalCents);

  return { lines, subtotalCents, discountCents, totalCents: subtotalCents - discountCents };
}
