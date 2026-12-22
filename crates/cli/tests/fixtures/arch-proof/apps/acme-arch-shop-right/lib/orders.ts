import type { SupabaseClient } from "@supabase/supabase-js";
import type { CartItem } from "./cart";
import { priceLines } from "./pricing";

export type OrderStatus =
  | "pending"
  | "paid"
  | "shipped"
  | "delivered"
  | "cancelled"
  | "refund_requested"
  | "refunded";

export const ORDER_STATUSES: OrderStatus[] = [
  "pending",
  "paid",
  "shipped",
  "delivered",
  "cancelled",
  "refund_requested",
  "refunded",
];

// The steps an order may take. Refunds go through the refund route only.
export const NEXT_STATUSES: Record<OrderStatus, OrderStatus[]> = {
  pending: ["paid", "cancelled"],
  paid: ["shipped", "cancelled"],
  shipped: ["delivered"],
  delivered: [],
  cancelled: [],
  refund_requested: [],
  refunded: [],
};

export async function priceCart(supabase: SupabaseClient, userId: string, items: CartItem[]) {
  const { data: products, error } = await supabase
    .from("products")
    .select("id, price_cents")
    .in(
      "id",
      items.map((item) => item.productId)
    );
  if (error) throw error;
  return priceLines(supabase, userId, items, products);
}
