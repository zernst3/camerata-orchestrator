import { supabaseServer } from "./supabase-server";

const PAGE_SIZE = 500;

/** One page of the signed in customer's orders, newest first, each with its items. */
export async function ordersPage(customerId: string, page: number) {
  const supabase = await supabaseServer();
  const from = page * PAGE_SIZE;
  const { data: orders, error } = await supabase
    .from("orders")
    .select("id, placed_at")
    .eq("customer_id", customerId)
    .order("placed_at", { ascending: false })
    .range(from, from + PAGE_SIZE - 1);
  if (error) throw new Error("could not read the orders", { cause: error });
  if (orders.length === 0) return [];

  const { data: items, error: itemsError } = await supabase
    .from("order_items")
    .select("order_id, product_name, quantity")
    .in(
      "order_id",
      orders.map((order) => order.id),
    );
  if (itemsError) throw new Error("could not read the order items", { cause: itemsError });

  const byOrder = Map.groupBy(items, (item) => item.order_id);
  return orders.map((order) => ({ ...order, items: byOrder.get(order.id) ?? [] }));
}
