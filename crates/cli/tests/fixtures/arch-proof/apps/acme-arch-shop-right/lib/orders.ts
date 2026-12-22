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

// The steps an order may take. A paid order is cancelled by refunding it, through the refund route.
export const NEXT_STATUSES: Record<OrderStatus, OrderStatus[]> = {
  // Only checkout and the pending orders job mark an order paid, with the charge that paid it.
  pending: ["cancelled"],
  paid: ["shipped"],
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
