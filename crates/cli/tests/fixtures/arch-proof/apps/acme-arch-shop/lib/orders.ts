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

export async function countCompletedOrders(supabase: SupabaseClient, userId: string) {
  const { count, error } = await supabase
    .from("orders")
    .select("id", { count: "exact", head: true })
    .eq("user_id", userId)
    .eq("status", "delivered");
  if (error) throw error;
  return count ?? 0;
}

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
