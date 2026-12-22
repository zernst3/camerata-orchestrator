import type { SupabaseClient } from "@supabase/supabase-js";
import { countCompletedOrders } from "./order-history";

const LOYALTY_ORDER_COUNT = 5;
const LOYALTY_PERCENT = 10;

// Customers with enough delivered orders get a loyalty discount on every order.
export async function discountFor(
  supabase: SupabaseClient,
  userId: string,
  subtotalCents: number
): Promise<number> {
  const completed = await countCompletedOrders(supabase, userId);
  if (completed < LOYALTY_ORDER_COUNT) {
    return 0;
  }
  return Math.round((subtotalCents * LOYALTY_PERCENT) / 100);
}
